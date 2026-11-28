use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use webkit6::prelude::*;
use webkit6::{
    ContextMenuAction, ContextMenuItem, LoadEvent, NavigationPolicyDecision, PolicyDecisionType,
    ResponsePolicyDecision, WebProcessTerminationReason,
};

use super::super::{if_selected, Inner, PRIVACY_URL, SETTINGS_URL, START_URL, TRACKERS_URL};
use crate::browser::favicon::FaviconManager;
use crate::browser::permissions::{self, PermissionType};
use crate::browser::{BrowserEngine, NetworkManager};
use crate::privacy::url_cleaner::UrlCleaner;
use crate::ui::tab::BrowserTab;

impl Inner {
    pub(crate) fn attach_tab_signals(
        self: &Rc<Self>,
        tab: &Rc<BrowserTab>,
        view: &webkit6::WebView,
    ) {
        let page_weak = tab.page.downgrade();

        let chrome_update = {
            let weak = Rc::downgrade(self);
            let page_weak = page_weak.clone();
            move || {
                if let Some(this) = if_selected(&weak, &page_weak) {
                    this.schedule_sync_chrome();
                }
            }
        };

        let update = chrome_update.clone();
        view.connect_uri_notify(move |_| update());
        let update = chrome_update.clone();
        view.connect_title_notify(move |_| update());
        let update = chrome_update;
        view.connect_is_loading_notify(move |_| update());

        let weak_zoom = Rc::downgrade(self);
        let tab_zoom = Rc::downgrade(tab);
        view.connect_zoom_level_notify(move |v| {
            let Some(this) = weak_zoom.upgrade() else {
                return;
            };
            let Some(tab_zoom) = tab_zoom.upgrade() else {
                return;
            };
            let zoom = v.zoom_level();
            if let Some(curr) = this.current_tab() {
                if curr.id == tab_zoom.id {
                    if let Some(menu) = this.app_menu.borrow().as_ref() {
                        menu.set_zoom_text(&format!("{}%", (zoom * 100.0).round() as i32));
                    }
                }
            }
            let url = tab_zoom.logical_url();
            let domain = FaviconManager::extract_domain(&url);
            if !domain.is_empty()
                && !BrowserEngine::is_internal_uri(&url)
                && !tab_zoom.is_private
                && !this.is_private_mode.get()
            {
                let domain_lower = domain.to_ascii_lowercase();
                if this.domain_zooms.borrow().get(&domain_lower).copied() != Some(zoom) {
                    this.persist_domain_zoom(&domain_lower, zoom);
                }
            }
        });

        let weak_app_title = Rc::downgrade(self);
        view.connect_title_notify(move |v| {
            if let Some(this) = weak_app_title.upgrade() {
                if this.is_app_mode.get() {
                    let title = v
                        .title()
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "Take Web".to_string());
                    this.window.set_title(Some(&title));
                    this.header.app_title_label.set_label(&title);
                }
            }
        });

        let weak_audio = Rc::downgrade(self);
        let tab_audio_private = tab.is_private;
        view.connect_is_playing_audio_notify(move |v| {
            if let Some(this) = weak_audio.upgrade() {
                if let Some(ref mpris) = *this.mpris_controller.borrow() {
                    let is_playing = v.is_playing_audio();
                    let status = if is_playing {
                        mpris_server::PlaybackStatus::Playing
                    } else {
                        mpris_server::PlaybackStatus::Paused
                    };
                    if tab_audio_private || this.is_private_mode.get() {
                        mpris.update_playback(status, "Private Media", "", "");
                    } else {
                        let title = v.title().map(|t| t.to_string()).unwrap_or_default();
                        let url = v.uri().map(|u| u.to_string()).unwrap_or_default();
                        mpris.update_playback(status, &title, "", &url);
                    }
                }
            }
        });

        let weak_progress = Rc::downgrade(self);
        let page_progress = page_weak.clone();
        view.connect_estimated_load_progress_notify(move |v| {
            if let Some(this) = if_selected(&weak_progress, &page_progress) {
                this.header.set_progress(v.estimated_load_progress());
            }
        });

        let weak_fav = Rc::downgrade(self);
        let tab_fav_private = tab.is_private;
        view.connect_favicon_notify(move |v| {
            let Some(this) = weak_fav.upgrade() else {
                return;
            };
            if tab_fav_private || this.is_private_mode.get() {
                return;
            }
            let (Some(texture), Some(uri)) = (v.favicon(), v.uri()) else {
                return;
            };
            let domain = FaviconManager::extract_domain(&uri);
            if domain.is_empty() || BrowserEngine::is_internal_uri(&uri) {
                return;
            }
            FaviconManager::global().save_texture(&domain, &texture);
            if this
                .synced_favicon_domains
                .borrow_mut()
                .insert(domain.clone())
            {
                let in_library = {
                    let bms = this.bookmark_urls.borrow();
                    let rls = this.reading_list_domains.borrow();
                    bms.iter()
                        .any(|u| FaviconManager::extract_domain(u) == domain)
                        || rls.contains(&domain)
                };
                if in_library {
                    this.refresh_library();
                }
            }
        });

        let weak = Rc::downgrade(self);
        let tab_load = Rc::downgrade(tab);
        let page_load = page_weak.clone();
        view.connect_load_changed(move |view, event| {
            let Some(tab_load) = tab_load.upgrade() else {
                return;
            };
            if event == LoadEvent::Started {
                tab_load.clear_crashed();
                tab_load.blocked_trackers.borrow_mut().clear();
                if let Some(this) = weak.upgrade() {
                    let effective = tab_load.logical_url();
                    this.engine.borrow().apply_settings_for_uri(view, &effective);
                    this.sync_letterboxing_for_tab(&tab_load, Some(&effective));
                    this.refresh_shield_popover();
                }
                *tab_load.detected_lang.borrow_mut() = None;
                *tab_load.auto_translated_for_uri.borrow_mut() = None;
                if let Some(this) = if_selected(&weak, &page_load) {
                    this.update_crash_banner(None);
                    this.update_compat_banner();
                    this.permission_bar.dismiss_all();
                    this.translate_popover.reset_for_navigation();
                    this.refresh_shield_popover();
                }
            }

            if event == LoadEvent::Committed {
                tab_load.translator_injected.set(false);
                if let Some(uri) = view.uri() {
                    let logical = BrowserEngine::logical_url(&uri);
                    let prev_req = tab_load.logical_url();
                    if !logical.is_empty()
                        && logical != "about:blank"
                        && !(logical == START_URL
                            && !prev_req.is_empty()
                            && prev_req != START_URL)
                    {
                        tab_load.set_requested_url(&logical);
                    }
                }
                if let Some(this) = weak.upgrade() {
                    let effective = tab_load.logical_url();
                    this.engine.borrow().apply_settings_for_uri(view, &effective);
                }
                if let Some(this) = if_selected(&weak, &page_load) {
                    this.update_compat_banner();
                }
            }

            if event == LoadEvent::Redirected {
                if let (Some(this), Some(uri)) = (weak.upgrade(), view.uri()) {
                    this.engine.borrow().apply_settings_for_uri(view, &uri);
                    this.sync_letterboxing_for_tab(&tab_load, Some(&uri));
                }
                if let Some(this) = if_selected(&weak, &page_load) {
                    this.update_compat_banner();
                }
            }

            if event == LoadEvent::Committed || event == LoadEvent::Finished {
                if let Some(this) = weak.upgrade() {
                    if tab_load.is_error_page.get()
                        || view
                            .uri()
                            .as_deref()
                            .is_some_and(|u| u.starts_with("take:") || u.starts_with("about:"))
                    {
                        let js = this.current_data_theme_js();
                        view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }

            if event != LoadEvent::Finished {
                return;
            }
            if let Some(this) = weak.upgrade() {
                if let Some(raw_uri) = view.uri() {
                    let raw_logical = BrowserEngine::logical_url(&raw_uri);
                    let prev_req = tab_load.logical_url();
                    let logical = if raw_logical == START_URL
                        && !prev_req.is_empty()
                        && prev_req != START_URL
                    {
                        prev_req
                    } else {
                        if !raw_logical.is_empty() && raw_logical != "about:blank" {
                            tab_load.set_requested_url(&raw_logical);
                        }
                        raw_logical.clone()
                    };
                    let domain = FaviconManager::extract_domain(&logical);
                    if !domain.is_empty() && !BrowserEngine::is_internal_uri(&logical) {
                        let domain_lower = domain.to_ascii_lowercase();
                        if let Some(saved_zoom) =
                            this.domain_zooms.borrow().get(&domain_lower).copied()
                        {
                            view.set_zoom_level(saved_zoom);
                            if let Some(curr) = this.current_tab() {
                                if curr.id == tab_load.id {
                                    if let Some(menu) = this.app_menu.borrow().as_ref() {
                                        menu.set_zoom_text(&format!(
                                            "{}%",
                                            (saved_zoom * 100.0).round() as i32
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    if logical == START_URL && raw_logical == START_URL {
                        this.push_start_page_data(view);
                    } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                        this.push_trackers_page_data(view);
                    } else if logical == SETTINGS_URL || logical.starts_with("take://settings") {
                        this.push_settings_page_data(view);
                    } else if (raw_logical.starts_with("http://")
                        || raw_logical.starts_with("https://"))
                        && (logical.starts_with("http://") || logical.starts_with("https://"))
                    {
                        let title = view
                            .title()
                            .map(|t| t.to_string())
                            .filter(|t| !t.trim().is_empty())
                            .unwrap_or_else(|| logical.clone());
                        if !tab_load.is_private {
                            log::debug!("Page load finished: {} (title: {:?})", logical, title);
                            this.record_history_visit(&title, &logical);
                        }
                        this.trigger_auto_translate_if_needed(&tab_load, &logical);
                        this.schedule_excess_webprocess_reclaim();
                        if tab_load.translator_injected.get() {
                            view.evaluate_javascript(
                                "if (window.__TakeTranslator && window.__TakeTranslator.detectPageLanguage) { window.__TakeTranslator.detectPageLanguage(); }",
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    }

                    if let Some(pos) = tab_load.last_media_position.get() {
                        if pos > 1.0 {
                            let js = format!(
                                r#"(function() {{
                                    const m = document.querySelector('video, audio');
                                    if (m && Math.abs(m.currentTime - {pos:.2}) > 2) {{
                                        try {{ m.currentTime = {pos:.2}; }} catch (_) {{}}
                                    }}
                                }})();"#
                            );
                            view.evaluate_javascript(
                                &js,
                                None,
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    }
                }
            }
        });

        let weak_crash = Rc::downgrade(self);
        let tab_crash = Rc::downgrade(tab);
        let page_crash = page_weak.clone();
        view.connect_web_process_terminated(move |view, reason| {
            let Some(this) = weak_crash.upgrade() else {
                return;
            };
            let Some(tab_crash) = tab_crash.upgrade() else {
                return;
            };
            // If the tab is discarded or removed from window tabs, ignore termination completely
            if tab_crash.is_discarded() || !this.tabs.borrow().iter().any(|t| t.id == tab_crash.id)
            {
                log::debug!(
                    "WebProcess for detached or closed tab #{} terminated with reason: {:?}",
                    tab_crash.id,
                    reason
                );
                return;
            }

            log::warn!(
                "WebProcess for tab #{} terminated with reason: {:?}",
                tab_crash.id,
                reason
            );
            match reason {
                WebProcessTerminationReason::Crashed => {
                    let target_url = tab_crash.logical_url();
                    if tab_crash.should_auto_retry_crash(&target_url) {
                        if tab_crash.is_private {
                            log::info!(
                                "Auto-recovering private tab #{} from WebProcess termination",
                                tab_crash.id
                            );
                        } else {
                            log::info!(
                                "Auto-recovering tab #{} from WebProcess termination by reloading {}",
                                tab_crash.id,
                                target_url
                            );
                        }
                        if let Some(this) = weak_crash.upgrade() {
                            this.engine
                                .borrow()
                                .apply_settings_for_uri(view, &target_url);
                        }
                        let tab_reload = Rc::clone(&tab_crash);
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(30),
                            move || {
                                tab_reload.load_url(&target_url);
                            },
                        );
                        return;
                    }
                    tab_crash.mark_crashed(reason);
                    if let Some(this) = if_selected(&weak_crash, &page_crash) {
                        this.update_crash_banner(Some(reason));
                    }
                }
                WebProcessTerminationReason::ExceededMemoryLimit => {
                    tab_crash.mark_crashed(reason);
                    if let Some(this) = if_selected(&weak_crash, &page_crash) {
                        this.update_crash_banner(Some(reason));
                    }
                }
                WebProcessTerminationReason::TerminatedByApi => {
                    tab_crash.clear_crashed();
                    if let Some(this) = if_selected(&weak_crash, &page_crash) {
                        this.update_crash_banner(None);
                    }
                }
                _ => {
                    tab_crash.mark_crashed(reason);
                    if let Some(this) = if_selected(&weak_crash, &page_crash) {
                        this.update_crash_banner(Some(reason));
                    }
                }
            }
        });

        let weak = Rc::downgrade(self);
        let hover_page = page_weak.clone();
        view.connect_mouse_target_changed(move |_, hit, _| {
            if let Some(this) = if_selected(&weak, &hover_page) {
                match hit.link_uri() {
                    Some(link) => {
                        let text = link.as_str();
                        if this.status_label.text().as_str() != text {
                            this.status_label.set_text(text);
                        }
                        if !this.status_label.is_visible() {
                            this.status_label.set_visible(true);
                        }
                    }
                    None => {
                        if this.status_label.is_visible() {
                            this.status_label.set_visible(false);
                        }
                    }
                }
            }
        });

        let weak = Rc::downgrade(self);
        let opener_page = page_weak.clone();
        view.connect_create(move |opener, nav_action| {
            let opener_uri = opener.uri().map(|u| u.to_string()).unwrap_or_default();
            let target_uri = nav_action
                .request()
                .and_then(|r| r.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            if (target_uri.starts_with("take://") && !opener_uri.starts_with("take://"))
                || (target_uri.starts_with("file://") && !opener_uri.starts_with("file://"))
            {
                log::warn!(
                    "SECURITY ALERT: Blocked untrusted window.open({target_uri}) from {opener_uri}"
                );
                return None;
            }
            let this = weak.upgrade()?;
            let parent = opener_page.upgrade();
            let is_priv = this.is_private_mode.get();
            let target_view = this.tab_view();
            let web_view = if is_priv {
                this.engine
                    .borrow()
                    .create_private_web_view_related_to(Some(opener))
            } else {
                this.engine
                    .borrow()
                    .create_web_view_related_to(Some(opener))
            };
            this.is_creating_tab.set(true);
            let tab = Rc::new(if is_priv {
                BrowserTab::from_private_web_view(web_view.clone(), target_view, parent.as_ref())
            } else {
                BrowserTab::from_web_view(web_view.clone(), target_view, parent.as_ref())
            });
            if let Some(parent_tab) = parent.as_ref().and_then(|p| this.tab_for_page(p)) {
                tab.web_process_group
                    .set(parent_tab.web_process_group.get());
            }
            this.is_creating_tab.set(false);
            this.register_tab(&tab);
            let select = nav_action.mouse_button() != 2;
            if select {
                target_view.set_selected_page(&tab.page);
            }
            this.enforce_max_live_tabs();
            Some(web_view.upcast())
        });

        let weak = Rc::downgrade(self);
        view.connect_close(move |_| {
            if let (Some(this), Some(page)) = (weak.upgrade(), page_weak.upgrade()) {
                this.tab_view().close_page(&page);
            }
        });

        let weak_policy = Rc::downgrade(self);
        let tab_policy = Rc::downgrade(tab);
        view.connect_decide_policy(move |view, decision, decision_type| {
            let Some(tab_policy) = tab_policy.upgrade() else {
                return false;
            };
            match decision_type {
                PolicyDecisionType::Response => {
                    if let Some(resp_decision) = decision.downcast_ref::<ResponsePolicyDecision>() {
                        if !resp_decision.is_mime_type_supported() {
                            log::info!("DecidePolicy: unsupported response MIME type, downloading");
                            decision.download();
                            return true;
                        }
                    }
                    false
                }
                PolicyDecisionType::NavigationAction => {
                    if let Some(nav_decision) = decision.downcast_ref::<NavigationPolicyDecision>() {
                        let nav_action = nav_decision.navigation_action();
                        let is_redirect = nav_action
                            .as_ref()
                            .map(|a| a.is_redirect())
                            .unwrap_or(false);
                        let is_middle_click = nav_action
                            .as_ref()
                            .map(|a| a.mouse_button() == 2)
                            .unwrap_or(false);
                        let frame_target_top = nav_action
                            .as_ref()
                            .and_then(|a| a.frame_name())
                            .map(|f| f.is_empty() || f == "_self" || f == "_top" || f == "_main")
                            .unwrap_or(true);
                        if let Some(req) = nav_action.as_ref().and_then(|a| a.request()) {
                            if let Some(uri) = req.uri() {
                                if is_middle_click {
                                    if let Some(this) = weak_policy.upgrade() {
                                        this.open_tab(&uri, Some(&tab_policy.page), false);
                                    }
                                    decision.ignore();
                                    return true;
                                }

                                let current_view_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                                let is_from_internal_page = current_view_uri.starts_with("take://");
                                let nav_type = nav_action.as_ref().map(|a| a.navigation_type());
                                let is_user_gesture = nav_action
                                    .as_ref()
                                    .map(|a| a.is_user_gesture())
                                    .unwrap_or(false);
                                let req_url_current = tab_policy.requested_url();
                                let logical_url_current = tab_policy.logical_url();
                                let logical_target = crate::browser::BrowserEngine::logical_url(&uri);
                                let is_explicit_tab_request = (!req_url_current.is_empty()
                                    && (req_url_current == uri.as_str()
                                        || req_url_current == logical_target.as_str()
                                        || NetworkManager::enforce_https_upgrade(&req_url_current)
                                            .as_deref()
                                            == Some(uri.as_str())))
                                    || (!logical_url_current.is_empty()
                                        && (logical_url_current == uri.as_str()
                                            || logical_url_current == logical_target.as_str()
                                            || NetworkManager::enforce_https_upgrade(&logical_url_current)
                                                .as_deref()
                                                == Some(uri.as_str())));
                                let is_main_frame = frame_target_top
                                    && (current_view_uri.is_empty()
                                        || current_view_uri == "about:blank"
                                        || is_from_internal_page
                                        || is_explicit_tab_request
                                        || is_user_gesture
                                        || nav_type == Some(webkit6::NavigationType::LinkClicked)
                                        || nav_type == Some(webkit6::NavigationType::BackForward)
                                        || nav_type == Some(webkit6::NavigationType::Reload));
                                let is_get_method = req
                                    .http_method()
                                    .as_deref()
                                    .map(|m| m.eq_ignore_ascii_case("GET"))
                                    .unwrap_or(true);

                                // 0. Block remote web pages from navigating to local file:// system
                                let is_priv_nav = tab_policy.is_private
                                    || weak_policy
                                        .upgrade()
                                        .is_some_and(|w| w.is_private_mode.get());
                                if uri.starts_with("file://") && !current_view_uri.is_empty() && !current_view_uri.starts_with("file://") {
                                    if is_priv_nav {
                                        log::warn!("SECURITY ALERT: Blocked untrusted cross-origin navigation to file:// from private tab");
                                    } else {
                                        log::warn!("SECURITY ALERT: Blocked untrusted cross-origin navigation to file://: {uri} from {current_view_uri}");
                                    }
                                    decision.ignore();
                                    return true;
                                }

                                // 1. Restrict internal actions to internal origins only
                                if uri.starts_with("take://action/") {
                                    if !is_from_internal_page {
                                        if is_priv_nav {
                                            log::warn!("SECURITY ALERT: Blocked unauthorized action request from private tab");
                                        } else {
                                            log::warn!("SECURITY ALERT: Blocked unauthorized action request from non-internal origin ({current_view_uri}): {uri}");
                                        }
                                        decision.ignore();
                                        return true;
                                    }
                                    let action_path = uri.trim_start_matches("take://action/");
                                    if action_path == "clear-trackers" {
                                        if let Some(this) = weak_policy.upgrade() {
                                            this.clear_tracker_stats();
                                            this.refresh_privacy_pages();
                                        }
                                        decision.ignore();
                                        return true;
                                    }
                                    if action_path.starts_with("set-privacy") {
                                        if let Some(this) = weak_policy.upgrade() {
                                            if let Ok(parsed) = url::Url::parse(&uri) {
                                                for (k, v) in parsed.query_pairs() {
                                                    if k == "level" {
                                                        let _ = this.db.set_setting("privacy_level", &v);
                                                    }
                                                }
                                                this.refresh_privacy_pages();
                                            }
                                        }
                                        decision.ignore();
                                        return true;
                                    }
                                    decision.ignore();
                                    return true;
                                }

                                // 2. Block web pages from navigating or redirecting to internal scheme via any navigation type
                                if uri.starts_with("take://") {
                                    let is_allowed_internal = is_from_internal_page
                                        || is_explicit_tab_request
                                        || current_view_uri.is_empty()
                                        || nav_type == Some(webkit6::NavigationType::BackForward)
                                        || nav_type == Some(webkit6::NavigationType::Reload);
                                    if !is_allowed_internal {
                                        if is_priv_nav {
                                            log::warn!("SECURITY ALERT: Blocked untrusted external navigation to internal URI from private tab");
                                        } else {
                                            log::warn!("SECURITY ALERT: Blocked untrusted external navigation to internal URI: {uri} from {current_view_uri}");
                                        }
                                        decision.ignore();
                                        return true;
                                    }
                                }

                                let https_only = weak_policy
                                    .upgrade()
                                    .is_none_or(|this| this.engine.borrow().is_https_only());
                                let effective_uri = if https_only
                                    && (is_main_frame || is_from_internal_page)
                                    && is_get_method
                                {
                                    NetworkManager::enforce_https_upgrade(&uri)
                                        .unwrap_or_else(|| uri.to_string())
                                } else {
                                    uri.to_string()
                                };

                                let is_oauth_or_auth = UrlCleaner::is_auth_or_oauth_url(uri.as_str())
                                    || UrlCleaner::is_auth_or_oauth_url(&effective_uri);
                                let can_rewrite_navigation = !is_redirect
                                    && !is_oauth_or_auth
                                    && (nav_type == Some(webkit6::NavigationType::LinkClicked)
                                        || is_from_internal_page);

                                if let Some(this) = weak_policy.upgrade() {
                                    let is_priv = tab_policy.is_private || this.is_private_mode.get();
                                    let current_page_adblock_off = !current_view_uri.is_empty()
                                        && this.engine.borrow().is_adblock_disabled_for_url_with_privacy(&current_view_uri, is_priv);
                                    let is_hardened = this.engine.borrow().current_profile().enables_url_tracking_protection()
                                        && !this.engine.borrow().is_adblock_disabled_for_url_with_privacy(&effective_uri, is_priv)
                                        && !current_page_adblock_off;
                                    let cleaned_uri = if is_hardened
                                        && !is_oauth_or_auth
                                        && can_rewrite_navigation
                                        && is_get_method
                                    {
                                        let cleaned = UrlCleaner::clean_url(&effective_uri);
                                        if cleaned.is_some() {
                                            if let Ok(parsed_u) = url::Url::parse(&effective_uri) {
                                                if let Some(h) = parsed_u.host_str() {
                                                    this.record_tracker_blocked(h, "URL Tracking Protection", is_priv);
                                                    if !is_priv {
                                                        this.refresh_privacy_pages();
                                                    }
                                                }
                                            }
                                        }
                                        cleaned
                                    } else {
                                        None
                                    };

                                    let final_target = cleaned_uri.unwrap_or(effective_uri);
                                    if is_main_frame || is_from_internal_page {
                                        if !final_target.starts_with("javascript:") && final_target != "about:blank" {
                                            tab_policy.set_requested_url(&final_target);
                                        }
                                        this.engine.borrow().apply_settings_for_uri(view, &final_target);
                                    }
                                    if can_rewrite_navigation
                                        && (is_main_frame || is_from_internal_page)
                                        && is_get_method
                                        && final_target != uri.as_str()
                                        && !UrlCleaner::is_auth_or_oauth_url(&final_target)
                                    {
                                        if !is_priv {
                                            log::debug!("Navigation policy rewrite: {uri} -> {final_target}");
                                        }
                                        decision.ignore();
                                        view.load_uri(&final_target);
                                        return true;
                                    }
                                } else if can_rewrite_navigation
                                    && (is_main_frame || is_from_internal_page)
                                    && is_get_method
                                    && effective_uri != uri.as_str()
                                {
                                    if !tab_policy.is_private {
                                        log::debug!("HTTPS-Only: upgrading in-flight navigation from {uri} to {effective_uri}");
                                    }
                                    tab_policy.set_requested_url(&effective_uri);
                                    decision.ignore();
                                    view.load_uri(&effective_uri);
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
                _ => false,
            }
        });

        let weak = Rc::downgrade(self);
        view.connect_enter_fullscreen(move |_| {
            if let Some(this) = weak.upgrade() {
                this.enter_fullscreen();
            }
            true
        });

        let weak = Rc::downgrade(self);
        view.connect_leave_fullscreen(move |_| {
            if let Some(this) = weak.upgrade() {
                this.leave_fullscreen();
            }
            true
        });

        let weak_perm = Rc::downgrade(self);
        let tab_is_private = tab.is_private;
        view.connect_permission_request(move |view, request| {
            let Some(this) = weak_perm.upgrade() else {
                request.deny();
                return true;
            };

            let (perm_type, extra_details) = permissions::inspect_request(request);
            if perm_type == PermissionType::Unknown {
                log::warn!("Unhandled WebKit permission request type from view; strictly denying");
                request.deny();
                return true;
            }

            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let origin = permissions::extract_origin_from_uri(&uri);
            let perm_key = perm_type.as_str();

            // 1. Check if a decision was already persisted in SQLite for this origin and type
            // Never inherit persistent SQLite permission decisions inside Private Mode.
            if !tab_is_private && !this.is_private_mode.get() {
                if let Ok(Some(saved_state)) = this.db.get_site_permission(&origin, perm_key) {
                    if saved_state == "allow" {
                        log::debug!("Permission auto-allowed from DB: {origin} -> {perm_key}");
                        request.allow();
                        return true;
                    } else if saved_state == "deny" {
                        log::debug!("Permission auto-denied from DB: {origin} -> {perm_key}");
                        request.deny();
                        return true;
                    }
                }
            }

            // 2. If no saved decision, prompt the user with the interactive PermissionBar
            let req_clone = request.clone();
            let weak_inner = Rc::downgrade(&this);
            let origin_clone = origin.clone();

            let info = permissions::PermissionRequestInfo {
                origin,
                permission_type: perm_type,
                description: perm_type.description().to_string(),
                icon_name: perm_type.icon_name(),
                extra_details,
            };

            this.permission_bar.prompt(info, move |allowed, remember| {
                if allowed {
                    if !tab_is_private {
                        log::debug!("Permission granted by user: {origin_clone} -> {perm_key} (remember: {remember})");
                    }
                    req_clone.allow();
                } else {
                    if !tab_is_private {
                        log::debug!("Permission denied by user: {origin_clone} -> {perm_key} (remember: {remember})");
                    }
                    req_clone.deny();
                }

                if remember && !tab_is_private {
                    if let Some(inner) = weak_inner.upgrade() {
                        if !inner.is_private_mode.get() {
                            let state = if allowed { "allow" } else { "deny" };
                            let _ = inner.db.set_site_permission(&origin_clone, perm_key, state);
                        }
                    }
                }
            });

            true
        });

        let weak_cm = Rc::downgrade(self);
        view.connect_context_menu(move |view, menu, hit_test_result| {
            let Some(this) = weak_cm.upgrade() else {
                return false;
            };

            if hit_test_result.context_is_link() {
                if let Some(link_uri) = hit_test_result.link_uri() {
                    let link_str = link_uri.to_string();

                    let mut items_to_remove = Vec::new();
                    for item in &menu.items() {
                        let action = item.stock_action();
                        if action == ContextMenuAction::OpenLinkInNewWindow
                            || action == ContextMenuAction::CopyLinkToClipboard
                        {
                            items_to_remove.push(item.clone());
                        }
                    }
                    for item in items_to_remove {
                        menu.remove(&item);
                    }

                    let weak_act = Rc::downgrade(&this);
                    let link_for_tab = link_str.clone();
                    let new_tab_action = gio::SimpleAction::new("open-in-new-tab", None);
                    new_tab_action.connect_activate(move |_, _| {
                        if let Some(w) = weak_act.upgrade() {
                            w.open_tab(&link_for_tab, None, true);
                        }
                    });
                    let new_tab_item = ContextMenuItem::from_gaction(
                        &new_tab_action,
                        crate::i18n::tr("tab.open_in_new_tab"),
                        None,
                    );
                    menu.prepend(&new_tab_item);

                    let weak_copy = Rc::downgrade(&this);
                    let link_for_copy = link_str;
                    let copy_link_action = gio::SimpleAction::new("copy-link-address", None);
                    copy_link_action.connect_activate(move |_, _| {
                        if let Some(w) = weak_copy.upgrade() {
                            let is_priv = tab_is_private || w.is_private_mode.get();
                            let text_to_copy = if w
                                .engine
                                .borrow()
                                .current_profile()
                                .enables_url_tracking_protection()
                                && !w.engine.borrow().is_adblock_disabled_for_url_with_privacy(
                                    &link_for_copy,
                                    is_priv,
                                ) {
                                UrlCleaner::strip_tracking(&link_for_copy)
                            } else {
                                link_for_copy.clone()
                            };
                            w.window.clipboard().set_text(&text_to_copy);
                            w.toast(crate::i18n::tr("app.link_copied"));
                        }
                    });
                    let copy_item = ContextMenuItem::from_gaction(
                        &copy_link_action,
                        crate::i18n::tr("tab.copy_link_address"),
                        None,
                    );
                    menu.insert(&copy_item, 1);
                }
            }

            if let Some(raw_uri) = view.uri() {
                let uri_str = raw_uri.to_string();
                if !uri_str.is_empty()
                    && (uri_str.starts_with("http://")
                        || uri_str.starts_with("https://")
                        || uri_str.starts_with("file://"))
                {
                    menu.append(&ContextMenuItem::new_separator());

                    let weak_src = Rc::downgrade(&this);
                    let view_source_url = format!("view-source:{uri_str}");
                    let view_source_action = gio::SimpleAction::new("view-page-source", None);
                    view_source_action.connect_activate(move |_, _| {
                        if let Some(w) = weak_src.upgrade() {
                            w.open_tab(&view_source_url, None, true);
                        }
                    });
                    let src_item = ContextMenuItem::from_gaction(
                        &view_source_action,
                        crate::i18n::tr("tab.open_source"),
                        None,
                    );
                    menu.append(&src_item);
                }
            }

            false
        });
    }
}
