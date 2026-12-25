use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use webkit6::prelude::*;
use webkit6::{ContextMenuAction, ContextMenuItem, LoadEvent, WebProcessTerminationReason};

use super::super::{if_selected, Inner, PRIVACY_URL, START_URL, TRACKERS_URL, WELCOME_URL};
use crate::browser::favicon::FaviconManager;
use crate::browser::BrowserEngine;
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
        if let Some(bf_list) = view.back_forward_list() {
            let update = chrome_update.clone();
            bf_list.connect_local("changed", false, move |_| {
                update();
                None
            });
        }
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
            if this.suppress_zoom_persist.get() {
                return;
            }
            let url = tab_zoom.logical_url();
            let domain = FaviconManager::extract_domain(&url);
            if !domain.is_empty()
                && !BrowserEngine::is_internal_uri(&url)
                && !tab_zoom.is_private
                && !this.is_private_mode.get()
            {
                let domain_lower = domain.to_ascii_lowercase();
                if this
                    .library
                    .domain_zooms
                    .borrow()
                    .get(&domain_lower)
                    .copied()
                    != Some(zoom)
                {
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
                        .unwrap_or_else(|| "TakeWeb".to_string());
                    this.window.set_title(Some(&title));
                    this.header.app_title_label.set_label(&title);
                }
            }
        });

        let weak_audio = Rc::downgrade(self);
        let tab_audio_private = tab.is_private;
        view.connect_is_playing_audio_notify(move |v| {
            let Some(this) = weak_audio.upgrade() else {
                return;
            };
            if !crate::browser::mpris::should_publish_mpris(
                tab_audio_private,
                this.is_private_mode.get(),
            ) {
                return;
            }
            if let Some(ref mpris) = *this.mpris_controller.borrow() {
                let is_playing = v.is_playing_audio();
                let status = if is_playing {
                    crate::browser::mpris::PlaybackStatus::Playing
                } else {
                    crate::browser::mpris::PlaybackStatus::Paused
                };
                let title = v.title().map(|t| t.to_string()).unwrap_or_default();
                let raw_url = v.uri().map(|u| u.to_string()).unwrap_or_default();
                let clean_url = crate::browser::mpris::sanitize_mpris_url(&raw_url);
                mpris.update_playback(status, &title, "", &clean_url);
            };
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
            let weak_fav_refresh = Rc::downgrade(&this);
            let domain_for_refresh = domain.clone();
            FaviconManager::global().save_texture_with_callback(
                &domain,
                &texture,
                Some(move || {
                    if let Some(inner) = weak_fav_refresh.upgrade() {
                        let in_favorites = {
                            let bms = inner.library.bookmark_urls.borrow();
                            let rls = inner.library.reading_list_domains.borrow();
                            bms.iter()
                                .any(|u| FaviconManager::extract_domain(u) == domain_for_refresh)
                                || rls.contains(&domain_for_refresh)
                        };
                        if in_favorites {
                            inner.library_changed();
                            inner.refresh_privacy_pages();
                        }
                    }
                }),
            );
            if this
                .library
                .synced_favicon_domains
                .borrow_mut()
                .insert(domain.clone())
            {
                let in_library = {
                    let bms = this.library.bookmark_urls.borrow();
                    let rls = this.library.reading_list_domains.borrow();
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
                tab_load.blocked_tracker_set.borrow_mut().clear();
                if let Some(this) = weak.upgrade() {
                    let effective = tab_load.logical_url();
                    this.engine.borrow().apply_settings_for_uri(view, &effective);
                    this.sync_letterboxing_for_tab(&tab_load, Some(&effective));
                    this.refresh_shield_popover();
                }
                tab_load.has_dirty_form.set(false);
                *tab_load.detected_lang.borrow_mut() = None;
                *tab_load.auto_translated_for_uri.borrow_mut() = None;
                if let Some(this) = if_selected(&weak, &page_load) {
                    this.update_crash_banner(None);
                    this.update_compat_banner();
                    this.permission_bar.dismiss_all();
                    this.translator.popover.reset_for_navigation();
                    this.refresh_shield_popover();
                }
            }

            if event == LoadEvent::Committed {
                if let Some(this) = weak.upgrade() {
                    this.rotate_tab_translator_nonce(&tab_load);
                } else {
                    tab_load.translator_injected.set(false);
                }
                if let Some(uri) = view.uri() {
                    {
                        let stored_url = tab_load.last_media_url.borrow();
                        if !stored_url.is_empty()
                            && !crate::browser::mpris::media_urls_match(&uri, &stored_url)
                        {
                            drop(stored_url);
                            tab_load.last_media_position.set(None);
                            tab_load.last_media_url.borrow_mut().clear();
                        }
                    }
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
                    let is_http =
                        logical.starts_with("http://") || logical.starts_with("https://");
                    let origin_changed =
                        takeweb_privacy::ext_protocol::extract_http_origin(&prev_req)
                            != takeweb_privacy::ext_protocol::extract_http_origin(&logical);
                    if !is_http || origin_changed {
                        tab_load.theme_color.set(None);
                        if let Some(this) = if_selected(&weak, &page_load) {
                            this.sync_adaptive_chrome_color();
                        }
                    }
                }
                if let Some(this) = weak.upgrade() {
                    if let Some(uri) = view.uri() {
                        this.maybe_detach_cross_origin_process_group(&tab_load, &uri);
                    }
                    let effective = tab_load.logical_url();
                    this.engine.borrow().apply_settings_for_uri(view, &effective);
                    this.apply_expected_zoom_for_url(tab_load.id, view, &effective);
                }
                if let Some(this) = if_selected(&weak, &page_load) {
                    this.update_compat_banner();
                    this.schedule_sync_chrome();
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
            if let Some(this) = if_selected(&weak, &page_load) {
                this.schedule_sync_chrome();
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
                    this.apply_expected_zoom_for_url(tab_load.id, view, &logical);
                    if logical == START_URL && raw_logical == START_URL {
                        this.push_start_page_data(view);
                    } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                        this.push_trackers_page_data(view);
                    } else if logical == WELCOME_URL || logical.starts_with("take://welcome") {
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
                            log::debug!(
                                "Page load finished: {}",
                                crate::browser::network::sanitize_url_for_log(&logical)
                            );
                            this.record_history_visit(&title, &logical);
                        }
                        let had_translator = tab_load.translator_injected.get();
                        this.trigger_auto_translate_if_needed(&tab_load, &logical);
                        this.schedule_excess_webprocess_reclaim();
                        if !tab_load.is_error_page.get()
                            && this.prefs.adaptive_chrome_color.get()
                                != crate::ui::adaptive_color::AdaptiveColorMode::Off
                        {
                            let expected_nav_id = tab_load.navigation_id.get();
                            let weak_color = Rc::downgrade(&this);
                            let tab_color = Rc::clone(&tab_load);
                            let page_color = page_load.clone();
                            view.evaluate_javascript(
                                crate::ui::adaptive_color::extract_script(),
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                move |res| {
                                    if tab_color.navigation_id.get() != expected_nav_id
                                        || tab_color.is_error_page.get()
                                    {
                                        return;
                                    }
                                    let Ok(val) = res else {
                                        return;
                                    };
                                    let json = val.to_str();
                                    let json_str = json.as_str();
                                    if json_str.is_empty() {
                                        tab_color.theme_color.set(None);
                                    } else if let Some((color, _)) =
                                        crate::ui::adaptive_color::parse_theme_color_payload(
                                            json_str,
                                        )
                                    {
                                        tab_color.theme_color.set(color);
                                    }
                                    if let Some(win) = if_selected(&weak_color, &page_color) {
                                        win.sync_adaptive_chrome_color();
                                    }
                                },
                            );
                        }
                        if had_translator && !this.has_auto_translate_enabled() {
                            view.evaluate_javascript(
                                "if (window.__TakeTranslator && window.__TakeTranslator.detectPageLanguage) { window.__TakeTranslator.detectPageLanguage(); }",
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    }

                    if let Some(pos) = tab_load.last_media_position.take() {
                        let cur_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                        let media_url = tab_load.last_media_url.borrow();
                        if pos > 1.0 && crate::browser::mpris::media_urls_match(&cur_uri, &media_url)
                        {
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
                        let https_only = if let Some(this) = weak_crash.upgrade() {
                            let engine = this.engine.borrow();
                            engine.apply_settings_for_uri(view, &target_url);
                            engine.is_https_only()
                        } else {
                            true
                        };
                        let tab_reload = Rc::clone(&tab_crash);
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(30),
                            move || {
                                tab_reload.load_url(&target_url, https_only);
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
        let opener_tab_private = tab.is_private;
        view.connect_create(move |opener, nav_action| {
            let opener_is_private =
                opener_tab_private || opener.network_session().is_some_and(|s| s.is_ephemeral());
            let opener_uri = opener.uri().map(|u| u.to_string()).unwrap_or_default();
            let target_uri = nav_action
                .request()
                .and_then(|r| r.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let opener_lower = opener_uri.to_ascii_lowercase();
            let target_lower = target_uri.to_ascii_lowercase();
            if (target_lower.starts_with("take://") && !opener_lower.starts_with("take://"))
                || (target_lower.starts_with("file://") && !opener_lower.starts_with("file://"))
            {
                if opener_is_private {
                    log::warn!("Blocked untrusted window.open from private tab");
                } else {
                    log::warn!(
                        "Blocked untrusted window.open({}) from {}",
                        crate::browser::network::sanitize_url_for_log(&target_uri),
                        crate::browser::network::sanitize_url_for_log(&opener_uri),
                    );
                }
                return None;
            }
            let this = weak.upgrade()?;
            if !can_create_popup_tab(
                opener_is_private,
                this.is_private_mode.get(),
                this.session_guard.is_locked(),
            ) {
                return None;
            }
            let parent = opener_page.upgrade();
            let target_view = if opener_is_private {
                &this.private_tab_view
            } else {
                &this.normal_tab_view
            };
            let web_view = if opener_is_private {
                this.engine
                    .borrow()
                    .create_private_web_view_related_to(Some(opener))
            } else {
                this.engine
                    .borrow()
                    .create_web_view_related_to(Some(opener))
            };
            this.is_creating_tab.set(true);
            let tab = Rc::new(if opener_is_private {
                BrowserTab::from_private_web_view(web_view.clone(), target_view, parent.as_ref())
            } else {
                BrowserTab::from_web_view(web_view.clone(), target_view, parent.as_ref())
            });
            if !opener_lower.starts_with("take://") && !opener_lower.starts_with("file://") {
                tab.opened_by_web.set(true);
            }
            if !target_uri.is_empty() && !target_lower.eq_ignore_ascii_case("about:blank") {
                tab.set_requested_url(&target_uri);
            }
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
                let target_view = if opener_tab_private {
                    &this.private_tab_view
                } else {
                    &this.normal_tab_view
                };
                target_view.close_page(&page);
            }
        });

        self.attach_shared_security_signals(view, Some(tab), tab.is_private);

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

        self.attach_context_menu_handler(view, tab.is_private);
    }

    pub(crate) fn attach_context_menu_handler(
        self: &Rc<Self>,
        view: &webkit6::WebView,
        is_private_view: bool,
    ) {
        let weak_cm = Rc::downgrade(self);
        view.connect_context_menu(move |view, menu, hit_test_result| {
            let Some(this) = weak_cm.upgrade() else {
                return false;
            };

            let current_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();

            let stock_download_matches: Vec<(
                usize,
                ContextMenuItem,
                &'static str,
                Option<String>,
            )> = menu
                .items()
                .into_iter()
                .enumerate()
                .filter_map(|(idx, item)| match item.stock_action() {
                    ContextMenuAction::DownloadImageToDisk => Some((
                        idx,
                        item,
                        "save-image-as",
                        hit_test_result.image_uri().map(|u| u.to_string()),
                    )),
                    ContextMenuAction::DownloadVideoToDisk => Some((
                        idx,
                        item,
                        "save-video-as",
                        hit_test_result.media_uri().map(|u| u.to_string()),
                    )),
                    ContextMenuAction::DownloadAudioToDisk => Some((
                        idx,
                        item,
                        "save-audio-as",
                        hit_test_result.media_uri().map(|u| u.to_string()),
                    )),
                    ContextMenuAction::DownloadLinkToDisk => Some((
                        idx,
                        item,
                        "save-link-as",
                        hit_test_result.link_uri().map(|u| u.to_string()),
                    )),
                    _ => None,
                })
                .collect();

            for (pos, item, action_name, target_opt) in stock_download_matches.into_iter().rev() {
                if let Some(target_uri) = target_opt {
                    if !is_allowed_context_target_uri(&current_uri, &target_uri) {
                        menu.remove(&item);
                        continue;
                    }
                    let label = item
                        .title()
                        .map(|t| t.to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| crate::i18n::tr("downloads.save_file_as").to_string());
                    let weak_dl = Rc::downgrade(&this);
                    let view_weak = view.downgrade();
                    let act = gio::SimpleAction::new(action_name, None);
                    act.connect_activate(move |_, _| {
                        if let (Some(w), Some(wv)) = (weak_dl.upgrade(), view_weak.upgrade()) {
                            let effective_private = is_private_view
                                || wv.network_session().is_some_and(|s| s.is_ephemeral());
                            w.download_manager.request_save_as_for_next_download(
                                effective_private,
                                Some(&target_uri),
                            );
                            let _ = wv.download_uri(&target_uri);
                        }
                    });
                    let custom_item = ContextMenuItem::from_gaction(&act, &label, None);
                    menu.insert(&custom_item, pos as i32);
                    menu.remove(&item);
                } else if let Some(simple) = item
                    .gaction()
                    .and_then(|a| a.downcast::<gio::SimpleAction>().ok())
                {
                    let weak_dl = Rc::downgrade(&this);
                    let view_weak = view.downgrade();
                    simple.connect_activate(move |_, _| {
                        if let Some(w) = weak_dl.upgrade() {
                            let effective_private = is_private_view
                                || view_weak
                                    .upgrade()
                                    .and_then(|wv| wv.network_session())
                                    .is_some_and(|s| s.is_ephemeral());
                            w.download_manager
                                .request_save_as_for_next_download(effective_private, None);
                        }
                    });
                }
            }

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

                    if is_allowed_context_target_uri(&current_uri, &link_str) {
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
                    }

                    let weak_copy = Rc::downgrade(&this);
                    let link_for_copy = link_str;
                    let copy_link_action = gio::SimpleAction::new("copy-link-address", None);
                    copy_link_action.connect_activate(move |_, _| {
                        if let Some(w) = weak_copy.upgrade() {
                            let _ = is_private_view;
                            let text_to_copy = UrlCleaner::strip_tracking(&link_for_copy);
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

            if !current_uri.is_empty()
                && (current_uri.starts_with("http://")
                    || current_uri.starts_with("https://")
                    || current_uri.starts_with("file://"))
            {
                menu.append(&ContextMenuItem::new_separator());

                let weak_src = Rc::downgrade(&this);
                let view_source_url = format!("view-source:{current_uri}");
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

            false
        });
    }
}

pub(crate) fn is_allowed_context_target_uri(current_uri: &str, target_uri: &str) -> bool {
    let current_lower = current_uri.to_ascii_lowercase();
    let target_lower = target_uri.to_ascii_lowercase();
    !(target_lower.starts_with("file://") && !current_lower.starts_with("file://"))
        && !(target_lower.starts_with("take://") && !current_lower.starts_with("take://"))
}

pub(crate) fn can_create_popup_tab(
    opener_is_private: bool,
    window_is_private: bool,
    private_locked: bool,
) -> bool {
    opener_is_private == window_is_private && !(opener_is_private && private_locked)
}

#[cfg(test)]
mod tests {
    use super::{can_create_popup_tab, is_allowed_context_target_uri};

    #[test]
    fn popup_creation_enforces_mode_and_private_lock() {
        assert!(can_create_popup_tab(false, false, false));
        assert!(can_create_popup_tab(false, false, true));
        assert!(can_create_popup_tab(true, true, false));
        assert!(!can_create_popup_tab(true, false, false));
        assert!(!can_create_popup_tab(true, false, true));
        assert!(!can_create_popup_tab(true, true, true));
        assert!(!can_create_popup_tab(false, true, false));
    }

    #[test]
    fn context_target_uri_blocks_local_and_internal_from_web() {
        assert!(is_allowed_context_target_uri(
            "https://example.com/page",
            "https://cdn.example.com/img.png"
        ));
        assert!(!is_allowed_context_target_uri(
            "https://example.com/page",
            "file:///etc/passwd"
        ));
        assert!(!is_allowed_context_target_uri(
            "https://example.com/page",
            "take://settings"
        ));
        assert!(is_allowed_context_target_uri(
            "file:///home/user/index.html",
            "file:///home/user/pic.png"
        ));
    }
}
