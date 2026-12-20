use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::{AdwDialogExt, AlertDialogExt};
use webkit6::prelude::*;
use webkit6::{NavigationPolicyDecision, PolicyDecisionType, ResponsePolicyDecision};

use super::super::Inner;
use crate::browser::permissions::{self, PermissionType};
use crate::browser::NetworkManager;
use crate::privacy::url_cleaner::UrlCleaner;
use crate::ui::tab::BrowserTab;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PolicyHttpsAction {
    Allow,
    Block,
    RewriteMainFrame,
    DeferToExtensionUpgrade,
}

pub(crate) fn resolve_policy_https_action(
    https_upgraded: bool,
    is_get_method: bool,
    is_main_frame: bool,
    is_redirect: bool,
    current_view_is_https: bool,
    web_extension_loaded: bool,
) -> PolicyHttpsAction {
    if !https_upgraded {
        return PolicyHttpsAction::Allow;
    }
    if !is_get_method || (is_redirect && current_view_is_https) {
        return PolicyHttpsAction::Block;
    }
    if is_main_frame {
        PolicyHttpsAction::RewriteMainFrame
    } else if web_extension_loaded {
        PolicyHttpsAction::DeferToExtensionUpgrade
    } else {
        PolicyHttpsAction::Block
    }
}

pub(crate) fn should_persist_permission(
    pane_is_private: bool,
    window_is_private: bool,
    origin: &str,
    persistence_key: Option<&str>,
) -> bool {
    !pane_is_private
        && !window_is_private
        && crate::browser::permissions::is_persistable_origin(origin)
        && persistence_key.is_some()
}

impl Inner {
    pub(crate) fn canonicalize_internal_navigation_uri(uri: &str) -> Option<String> {
        let parsed = url::Url::parse(uri).ok()?;
        if parsed.scheme() != crate::browser::scheme_handler::SCHEME {
            return None;
        }
        let host = parsed.host_str()?.to_ascii_lowercase();
        let path = parsed.path();
        if path == "/" {
            if host == "privacy" {
                let mut rewritten = parsed;
                let _ = rewritten.set_host(Some("trackers"));
                return Some(rewritten.to_string());
            }
            return None;
        }
        if !path.is_empty() {
            return None;
        }
        crate::browser::scheme_handler::canonical_load_url(uri)?;
        let mut rewritten = parsed;
        if host == "privacy" {
            let _ = rewritten.set_host(Some("trackers"));
        }
        rewritten.set_path("/");
        let canonical = rewritten.to_string();
        (canonical != uri).then_some(canonical)
    }

    fn is_active_prompt_view(&self, view: &webkit6::WebView, pane_is_private: bool) -> bool {
        if pane_is_private != self.is_private_mode.get() {
            return false;
        }
        let is_active_tab = self.current_tab().is_some_and(|t| {
            t.is_private == self.is_private_mode.get() && t.view().as_ref() == Some(view)
        });
        let is_active_split = self.split.active.get()
            && !self.split.picker_open.get()
            && self.split.web_view.borrow().as_ref() == Some(view);
        is_active_tab || is_active_split
    }

    pub(crate) fn format_file_chooser_title(uri: Option<&str>) -> String {
        let fallback = crate::i18n::tr("app.file_chooser_title").to_string();
        let Some(parsed) = uri.and_then(|u| url::Url::parse(u).ok()) else {
            return fallback;
        };
        match parsed.scheme() {
            "http" | "https" => parsed
                .host_str()
                .filter(|h| !h.is_empty())
                .map(|h| crate::i18n::tr_fmt("app.file_chooser_title_host", &[("host", h)]))
                .unwrap_or(fallback),
            "take" => crate::i18n::tr_fmt("app.file_chooser_title_host", &[("host", "TakeWeb")]),
            _ => fallback,
        }
    }

    fn handle_file_chooser_request(
        &self,
        view: &webkit6::WebView,
        request: &webkit6::FileChooserRequest,
        pane_is_private: bool,
    ) {
        if !self.is_active_prompt_view(view, pane_is_private) {
            request.cancel();
            return;
        }
        let primary_filter = if !request.mime_types().is_empty() {
            let mimes = request.mime_types();
            request.mime_types_filter().inspect(|mime_filter| {
                if mime_filter.name().is_none() {
                    let is_image = mimes.iter().any(|m| m.starts_with("image/"));
                    mime_filter.set_name(Some(if is_image {
                        crate::i18n::tr("app.file_chooser_images")
                    } else {
                        crate::i18n::tr("app.file_chooser_supported")
                    }));
                }
            })
        } else {
            None
        };
        let dialog = Self::create_filtered_file_dialog(primary_filter);
        dialog.set_title(&Self::format_file_chooser_title(view.uri().as_deref()));

        let req = request.clone();
        if request.selects_multiple() {
            dialog.open_multiple(
                Some(&self.window),
                None::<&gio::Cancellable>,
                move |res| match res {
                    Ok(model) => {
                        let paths: Vec<String> = (0..model.n_items())
                            .filter_map(|i| {
                                model
                                    .item(i)
                                    .and_downcast::<gio::File>()
                                    .and_then(|f| f.path())
                                    .map(|p| p.to_string_lossy().into_owned())
                            })
                            .collect();
                        if paths.is_empty() {
                            req.cancel();
                        } else {
                            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                            req.select_files(&refs);
                        }
                    }
                    Err(_) => req.cancel(),
                },
            );
        } else {
            dialog.open(
                Some(&self.window),
                None::<&gio::Cancellable>,
                move |res| match res {
                    Ok(file) => {
                        if let Some(path) = file.path() {
                            let p = path.to_string_lossy();
                            req.select_files(&[p.as_ref()]);
                        } else {
                            req.cancel();
                        }
                    }
                    Err(_) => req.cancel(),
                },
            );
        }
    }
    /// Connects shared navigation policy filtering (HTTPS-Only, URL tracker cleaning,
    /// internal scheme isolation, file:// blocking) and permission prompts for either
    /// a regular `BrowserTab` or the right-hand Split View pane (`tab = None`).
    pub(crate) fn attach_shared_security_signals(
        self: &Rc<Self>,
        view: &webkit6::WebView,
        tab: Option<&Rc<BrowserTab>>,
        pane_is_private: bool,
    ) {
        let weak_policy = Rc::downgrade(self);
        let tab_policy = tab.map(Rc::downgrade);
        view.connect_decide_policy(move |view, decision, decision_type| {
            let tab_ref = match &tab_policy {
                Some(w) => match w.upgrade() {
                    Some(t) => Some(t),
                    None => return false,
                },
                None => None,
            };

            match decision_type {
                PolicyDecisionType::Response => {
                    if let Some(resp_decision) = decision.downcast_ref::<ResponsePolicyDecision>() {
                        let resp = resp_decision.response();
                        let uri = resp.as_ref().and_then(|r| r.uri());
                        let suggested = resp.as_ref().and_then(|r| r.suggested_filename());
                        let mime_type = resp.as_ref().and_then(|r| r.mime_type());
                        if let ResponseMimeAction::ConfirmDownload {
                            host,
                            filename,
                            mime,
                        } = classify_unsupported_mime_response(
                            resp_decision.is_mime_type_supported(),
                            uri.as_deref(),
                            suggested.as_deref(),
                            mime_type.as_deref(),
                        ) {
                            let Some(this) = weak_policy.upgrade() else {
                                decision.ignore();
                                return true;
                            };
                            if !this.is_active_prompt_view(view, pane_is_private) {
                                decision.ignore();
                                return true;
                            }
                            let already_open = this
                                .banners
                                .active_mime_dialog
                                .borrow()
                                .as_ref()
                                .and_then(|w| w.upgrade())
                                .is_some();
                            if already_open {
                                decision.ignore();
                                return true;
                            }
                            let dec = decision.clone();
                            let weak_clear = Rc::downgrade(&this);
                            let dialog = build_mime_download_dialog(
                                &host,
                                &filename,
                                &mime,
                                move |allow| {
                                    if let Some(t) = weak_clear.upgrade() {
                                        *t.banners.active_mime_dialog.borrow_mut() = None;
                                    }
                                    if allow {
                                        dec.download();
                                    } else {
                                        dec.ignore();
                                    }
                                },
                            );
                            *this.banners.active_mime_dialog.borrow_mut() =
                                Some(dialog.downgrade());
                            dialog.present(Some(&this.window));
                            return true;
                        }
                    }
                    false
                }
                PolicyDecisionType::NavigationAction => {
                    let Some(nav_decision) = decision.downcast_ref::<NavigationPolicyDecision>()
                    else {
                        return false;
                    };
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
                    let Some(req) = nav_action.as_ref().and_then(|a| a.request()) else {
                        return false;
                    };
                    let Some(uri) = req.uri() else {
                        return false;
                    };

                    let current_view_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                    let current_view_lower = current_view_uri.to_ascii_lowercase();
                    let uri_lower = uri.to_ascii_lowercase();
                    let is_from_internal_page = current_view_lower.starts_with("take://");
                    let tab_opened_by_web = tab_ref.as_ref().is_some_and(|t| t.opened_by_web.get());
                    let is_priv_nav = pane_is_private
                        || weak_policy
                            .upgrade()
                            .is_some_and(|w| w.is_private_mode.get());

                    if uri_lower.starts_with("file://")
                        && (tab_opened_by_web
                            || (!current_view_lower.is_empty()
                                && !current_view_lower.starts_with("file://")))
                    {
                        if is_priv_nav {
                            log::warn!(
                                "Blocked untrusted cross-origin navigation to file:// from private view"
                            );
                        } else {
                            log::warn!(
                                "Blocked untrusted cross-origin navigation to file://: {} from {}",
                                crate::browser::network::sanitize_url_for_log(&uri),
                                crate::browser::network::sanitize_url_for_log(&current_view_uri),
                            );
                        }
                        decision.ignore();
                        return true;
                    }

                    if uri_lower.starts_with("take://") && is_middle_click && !is_from_internal_page {
                        if is_priv_nav {
                            log::warn!(
                                "Blocked middle-click navigation to internal URI from private view"
                            );
                        } else {
                            log::warn!(
                                "Blocked middle-click navigation to internal URI from {}",
                                crate::browser::network::sanitize_url_for_log(&current_view_uri),
                            );
                        }
                        decision.ignore();
                        return true;
                    }

                    if is_middle_click {
                        if let Some(this) = weak_policy.upgrade() {
                            let parent_page = tab_ref.as_ref().map(|t| &t.page);
                            this.open_tab(&uri, parent_page, false);
                        }
                        decision.ignore();
                        return true;
                    }

                    let nav_type = nav_action.as_ref().map(|a| a.navigation_type());
                    let logical_target = crate::browser::BrowserEngine::logical_url(&uri);

                    let is_explicit_tab_request = if let Some(ref t) = tab_ref {
                        let req_url_current = t.requested_url();
                        let logical_url_current = t.logical_url();
                        (!req_url_current.is_empty()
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
                                        == Some(uri.as_str())))
                    } else if let Some(this) = weak_policy.upgrade() {
                        let split_req = this.split.requested_url.borrow();
                        !split_req.is_empty()
                            && (split_req.as_str() == uri.as_str()
                                || split_req.as_str() == logical_target.as_str()
                                || NetworkManager::enforce_https_upgrade(split_req.as_str())
                                    .as_deref()
                                    == Some(uri.as_str()))
                    } else {
                        false
                    };

                    let web_ext_loaded = weak_policy
                        .upgrade()
                        .is_some_and(|this| this.engine.borrow().is_web_extension_loaded());
                    let is_main_frame = frame_target_top
                        && (((current_view_uri.is_empty() || current_view_uri == "about:blank")
                            && !tab_opened_by_web)
                            || is_from_internal_page
                            || is_explicit_tab_request);
                    let is_get_method = req
                        .http_method()
                        .as_deref()
                        .map(|m| m.eq_ignore_ascii_case("GET"))
                        .unwrap_or(true);

                    if uri_lower.starts_with("take://action/") {
                        if is_priv_nav {
                            log::warn!("Blocked take://action request from private tab");
                        } else {
                            log::warn!(
                                "Blocked deprecated take://action navigation ({}): {}",
                                crate::browser::network::sanitize_url_for_log(&current_view_uri),
                                crate::browser::network::sanitize_url_for_log(&uri),
                            );
                        }
                        decision.ignore();
                        return true;
                    }

                    if uri_lower.starts_with("take://") {
                        let is_allowed_internal = is_from_internal_page
                            || is_explicit_tab_request
                            || (current_view_uri.is_empty() && !tab_opened_by_web)
                            || nav_type == Some(webkit6::NavigationType::BackForward)
                            || nav_type == Some(webkit6::NavigationType::Reload);
                        if !is_allowed_internal {
                            if is_priv_nav {
                                log::warn!(
                                    "Blocked untrusted external navigation to internal URI from private view"
                                );
                            } else {
                                log::warn!(
                                    "Blocked untrusted external navigation to internal URI: {} from {}",
                                    crate::browser::network::sanitize_url_for_log(&uri),
                                    crate::browser::network::sanitize_url_for_log(&current_view_uri),
                                );
                            }
                            decision.ignore();
                            return true;
                        }
                        if nav_type != Some(webkit6::NavigationType::BackForward) {
                            if let Some(canonical) = Self::canonicalize_internal_navigation_uri(&uri)
                            {
                                if let Some(ref t) = tab_ref {
                                    t.set_requested_url(&canonical);
                                } else if let Some(this) = weak_policy.upgrade() {
                                    *this.split.requested_url.borrow_mut() = canonical.clone();
                                }
                                if let Some(this) = weak_policy.upgrade() {
                                    this.engine
                                        .borrow()
                                        .apply_settings_for_uri(view, &canonical);
                                }
                                decision.ignore();
                                view.load_uri(&canonical);
                                return true;
                            }
                        }
                    }

                    let https_only = weak_policy
                        .upgrade()
                        .is_none_or(|this| this.engine.borrow().is_https_only());
                    let https_upgraded = if https_only {
                        NetworkManager::enforce_https_upgrade(&uri)
                    } else {
                        None
                    };
                    let tab_requested_is_https = tab_ref.as_ref().is_some_and(|t| {
                        t.requested_url()
                            .get(..8)
                            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                    }) || (tab_ref.is_none()
                        && weak_policy.upgrade().is_some_and(|this| {
                            this.split
                                .requested_url
                                .borrow()
                                .get(..8)
                                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                        }));
                    let current_view_is_https =
                        current_view_lower.starts_with("https://") || tab_requested_is_https;
                    let https_action = resolve_policy_https_action(
                        https_upgraded.is_some(),
                        is_get_method,
                        is_main_frame,
                        is_redirect,
                        current_view_is_https,
                        web_ext_loaded,
                    );
                    if https_action == PolicyHttpsAction::Block {
                        if is_priv_nav {
                            log::warn!(
                                "HTTPS-Only: blocked insecure non-GET, downgrade, or subframe http:// request from private view"
                            );
                        } else {
                            log::warn!(
                                "HTTPS-Only: blocked insecure non-GET, downgrade, or subframe http:// request to {}",
                                crate::browser::network::sanitize_url_for_log(&uri),
                            );
                        }
                        decision.ignore();
                        return true;
                    }
                    let effective_uri = if https_action == PolicyHttpsAction::RewriteMainFrame {
                        https_upgraded.clone().unwrap_or_else(|| uri.to_string())
                    } else {
                        uri.to_string()
                    };

                    let is_oauth_or_auth = UrlCleaner::is_auth_or_oauth_url(uri.as_str())
                        || UrlCleaner::is_auth_or_oauth_url(&effective_uri);
                    let can_rewrite_navigation = !is_redirect
                        && !is_oauth_or_auth
                        && nav_type != Some(webkit6::NavigationType::BackForward)
                        && (nav_type == Some(webkit6::NavigationType::LinkClicked)
                            || is_from_internal_page);

                    if let Some(this) = weak_policy.upgrade() {
                        let is_priv = pane_is_private || this.is_private_mode.get();
                        let cleaned_uri = if !is_oauth_or_auth
                            && can_rewrite_navigation
                            && is_get_method
                            && (is_main_frame || is_from_internal_page)
                        {
                            let cleaned = UrlCleaner::clean_url(&effective_uri);
                            if cleaned.is_some() {
                                if let Ok(parsed_u) = url::Url::parse(&effective_uri) {
                                    if let Some(h) = parsed_u.host_str() {
                                        this.record_tracker_blocked(
                                            h,
                                            "URL Tracking Protection",
                                            is_priv,
                                            Some(view.page_id()),
                                        );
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
                            if !final_target.starts_with("javascript:")
                                && final_target != "about:blank"
                            {
                                if let Some(ref t) = tab_ref {
                                    t.set_requested_url(&final_target);
                                } else {
                                    *this.split.requested_url.borrow_mut() = final_target.clone();
                                }
                            }
                            this.engine
                                .borrow()
                                .apply_settings_for_uri(view, &final_target);
                        }
                        let should_rewrite = https_action == PolicyHttpsAction::RewriteMainFrame
                            || (can_rewrite_navigation
                                && (is_main_frame || is_from_internal_page)
                                && is_get_method
                                && final_target != uri.as_str()
                                && !UrlCleaner::is_auth_or_oauth_url(&final_target));
                        if should_rewrite {
                            if !is_priv {
                                log::debug!(
                                    "Navigation policy rewrite: {} -> {}",
                                    crate::browser::network::sanitize_url_for_log(&uri),
                                    crate::browser::network::sanitize_url_for_log(&final_target),
                                );
                            }
                            decision.ignore();
                            view.load_uri(&final_target);
                            return true;
                        }
                    } else if https_action == PolicyHttpsAction::RewriteMainFrame {
                        if let Some(ref t) = tab_ref {
                            if !t.is_private {
                                log::debug!(
                                    "HTTPS-Only: upgrading in-flight navigation from {} to {}",
                                    crate::browser::network::sanitize_url_for_log(&uri),
                                    crate::browser::network::sanitize_url_for_log(&effective_uri),
                                );
                            }
                            t.set_requested_url(&effective_uri);
                        }
                        decision.ignore();
                        view.load_uri(&effective_uri);
                        return true;
                    }
                    false
                }
                _ => false,
            }
        });

        let weak_perm = Rc::downgrade(self);
        view.connect_permission_request(move |view, request| {
            let Some(this) = weak_perm.upgrade() else {
                request.deny();
                return true;
            };
            if !this.is_active_prompt_view(view, pane_is_private) {
                request.deny();
                return true;
            }

            let inspected = permissions::inspect_request_detailed(request);
            if inspected.perm_type == PermissionType::Unknown {
                log::warn!("Unhandled WebKit permission request type from view; strictly denying");
                request.deny();
                return true;
            }

            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let origin = permissions::extract_origin_from_uri(&uri);
            let can_persist = should_persist_permission(
                pane_is_private,
                this.is_private_mode.get(),
                &origin,
                inspected.persistence_key.as_deref(),
            );

            // Never inherit persistent SQLite permission decisions inside Private Mode.
            if can_persist {
                if let Some(ref persist_key) = inspected.persistence_key {
                    if let Ok(Some(saved_state)) = this.db.get_site_permission(&origin, persist_key)
                    {
                        if saved_state == "allow" {
                            log::debug!(
                                "Permission auto-allowed from DB: {origin} -> {persist_key}"
                            );
                            request.allow();
                            return true;
                        } else if saved_state == "deny" {
                            log::debug!(
                                "Permission auto-denied from DB: {origin} -> {persist_key}"
                            );
                            request.deny();
                            return true;
                        }
                    }
                }
            }

            let req_clone = request.clone();
            let weak_inner = Rc::downgrade(&this);
            let origin_clone = origin.clone();
            let persist_key = inspected.persistence_key;
            let label_key = persist_key
                .as_deref()
                .unwrap_or_else(|| inspected.perm_type.as_str())
                .to_string();

            let info = permissions::PermissionRequestInfo {
                origin,
                permission_type: inspected.perm_type,
                description: inspected.perm_type.description().to_string(),
                icon_name: inspected.perm_type.icon_name(),
                extra_details: inspected.extra_details,
                allow_remember: can_persist,
            };

            this.permission_bar.prompt(info, move |allowed, remember| {
                if allowed {
                    if !pane_is_private {
                        log::debug!(
                            "Permission granted by user: {origin_clone} -> {label_key} (remember: {remember})"
                        );
                    }
                    req_clone.allow();
                } else {
                    if !pane_is_private {
                        log::debug!(
                            "Permission denied by user: {origin_clone} -> {label_key} (remember: {remember})"
                        );
                    }
                    req_clone.deny();
                }

                if remember && can_persist {
                    if let Some(ref key) = persist_key {
                        if let Some(inner) = weak_inner.upgrade() {
                            if !inner.is_private_mode.get() {
                                let state = if allowed { "allow" } else { "deny" };
                                if inner.async_db.is_enabled() {
                                    inner.async_db.set_site_permission(&origin_clone, key, state);
                                } else {
                                    let _ = inner.db.set_site_permission(&origin_clone, key, state);
                                }
                            }
                        }
                    }
                }
            });

            true
        });

        let weak_fc = Rc::downgrade(self);
        view.connect_run_file_chooser(move |view, request| {
            let Some(this) = weak_fc.upgrade() else {
                request.cancel();
                return true;
            };
            this.handle_file_chooser_request(view, request, pane_is_private);
            true
        });

        let weak_tls = Rc::downgrade(self);
        let tab_tls = tab.map(Rc::downgrade);
        view.connect_load_failed_with_tls_errors(move |view, failing_uri, certificate, errors| {
            let Some(this) = weak_tls.upgrade() else {
                return false;
            };
            let Some(host) = Inner::extract_tls_host(failing_uri) else {
                return false;
            };
            if pane_is_private {
                log::warn!("TLS certificate verification failed in private tab ({errors:?})");
            } else {
                log::warn!(
                    "TLS certificate verification failed for '{}' (host={host}): {errors:?}",
                    crate::browser::network::sanitize_url_for_log(failing_uri),
                );
            }
            if let Some(ref t_weak) = tab_tls {
                if let Some(t) = t_weak.upgrade() {
                    t.mark_error_load_pending();
                }
            }
            this.record_pending_tls_error(
                view,
                super::super::PendingTlsError {
                    failing_uri: failing_uri.to_string(),
                    host,
                    certificate: certificate.clone(),
                    errors,
                    expecting_alternate_load: true,
                },
            );
            let html = crate::browser::error_page::render_tls_error_page(failing_uri, errors);
            view.load_alternate_html(&html, failing_uri, None);
            true
        });

        let weak_tls_load = Rc::downgrade(self);
        view.connect_load_changed(move |view, event| {
            if event == webkit6::LoadEvent::Started {
                if let Some(this) = weak_tls_load.upgrade() {
                    this.consume_tls_alternate_load_or_clear(view);
                }
            }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResponseMimeAction {
    Allow,
    ConfirmDownload {
        host: String,
        filename: String,
        mime: String,
    },
}

fn sanitize_display_meta(raw: &str, max_chars: usize, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    *c,
                    '\u{200B}'
                        ..='\u{200F}'
                            | '\u{202A}'
                            ..='\u{202E}'
                            | '\u{2066}'
                            ..='\u{2069}'
                            | '\u{FEFF}'
                )
        })
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn classify_unsupported_mime_response(
    is_mime_supported: bool,
    uri: Option<&str>,
    suggested_filename: Option<&str>,
    mime_type: Option<&str>,
) -> ResponseMimeAction {
    if is_mime_supported {
        return ResponseMimeAction::Allow;
    }
    let parsed = uri.and_then(|u| url::Url::parse(u).ok());
    let raw_host = parsed
        .as_ref()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    let host = sanitize_display_meta(&raw_host, 128, "unknown");
    let raw_filename = suggested_filename
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            parsed.as_ref().and_then(|u| {
                u.path_segments().and_then(|mut s| {
                    s.next_back()
                        .filter(|seg| !seg.is_empty())
                        .map(str::to_string)
                })
            })
        })
        .unwrap_or_else(|| "file".to_string());
    let safe_filename =
        crate::browser::download_manager::DownloadManager::sanitize_filename(&raw_filename);
    let filename = sanitize_display_meta(&safe_filename, 128, "file");
    let raw_mime = mime_type
        .filter(|m| !m.is_empty())
        .unwrap_or("application/octet-stream");
    let mime = sanitize_display_meta(raw_mime, 80, "application/octet-stream");
    ResponseMimeAction::ConfirmDownload {
        host,
        filename,
        mime,
    }
}

pub(crate) fn build_mime_download_dialog(
    host: &str,
    filename: &str,
    mime: &str,
    on_decision: impl Fn(bool) + 'static,
) -> adw::AlertDialog {
    let body = crate::i18n::tr_fmt(
        "app.mime_download_body",
        &[("filename", filename), ("host", host), ("mime", mime)],
    );
    let dialog = adw::AlertDialog::new(
        Some(crate::i18n::tr("app.mime_download_title")),
        Some(&body),
    );
    dialog.add_response("cancel", crate::i18n::tr("app.mime_download_cancel"));
    dialog.add_response("download", crate::i18n::tr("app.mime_download_confirm"));
    dialog.set_response_appearance("download", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    let resolved = Rc::new(std::cell::Cell::new(false));
    dialog.connect_response(None, move |_, response| {
        if !resolved.replace(true) {
            on_decision(response == "download");
        }
    });
    dialog
}

#[cfg(test)]
mod tests {
    use super::Inner;

    #[test]
    fn canonicalize_internal_navigation_uri_adds_trailing_slash_when_missing() {
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://start").as_deref(),
            Some("take://start/")
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://start?private=1").as_deref(),
            Some("take://start/?private=1")
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://privacy#section").as_deref(),
            Some("take://trackers/#section")
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://privacy/").as_deref(),
            Some("take://trackers/")
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://start/"),
            None
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("take://start/startpage.css"),
            None
        );
        assert_eq!(
            Inner::canonicalize_internal_navigation_uri("https://example.com"),
            None
        );
    }

    #[test]
    fn format_file_chooser_title_includes_origin_host() {
        let base = crate::i18n::tr("app.file_chooser_title");
        assert_eq!(
            Inner::format_file_chooser_title(Some("https://example.com/upload")),
            crate::i18n::tr_fmt("app.file_chooser_title_host", &[("host", "example.com")])
        );
        assert_eq!(
            Inner::format_file_chooser_title(Some("http://localhost:8080/a")),
            crate::i18n::tr_fmt("app.file_chooser_title_host", &[("host", "localhost")])
        );
        assert_eq!(
            Inner::format_file_chooser_title(Some("take://start/")),
            crate::i18n::tr_fmt("app.file_chooser_title_host", &[("host", "TakeWeb")])
        );
        assert_eq!(Inner::format_file_chooser_title(Some("about:blank")), base);
        assert_eq!(Inner::format_file_chooser_title(None), base);
    }

    #[test]
    fn https_only_policy_does_not_rewrite_main_frame_for_subframes() {
        use super::{resolve_policy_https_action, PolicyHttpsAction};

        assert_eq!(
            resolve_policy_https_action(false, true, false, false, true, true),
            PolicyHttpsAction::Allow
        );
        assert_eq!(
            resolve_policy_https_action(true, true, true, false, false, true),
            PolicyHttpsAction::RewriteMainFrame
        );
        assert_eq!(
            resolve_policy_https_action(true, true, false, false, true, true),
            PolicyHttpsAction::DeferToExtensionUpgrade
        );
        assert_eq!(
            resolve_policy_https_action(true, true, false, false, true, false),
            PolicyHttpsAction::Block
        );
        assert_eq!(
            resolve_policy_https_action(true, false, true, false, false, true),
            PolicyHttpsAction::Block
        );
        assert_eq!(
            resolve_policy_https_action(true, true, true, true, true, true),
            PolicyHttpsAction::Block
        );
    }

    #[test]
    fn permission_persistence_blocks_private_non_http_and_ephemeral_types() {
        use super::should_persist_permission;

        assert!(should_persist_permission(
            false,
            false,
            "https://meet.example",
            Some("microphone")
        ));
        assert!(!should_persist_permission(
            true,
            false,
            "https://meet.example",
            Some("microphone")
        ));
        assert!(!should_persist_permission(
            false,
            true,
            "https://meet.example",
            Some("microphone")
        ));
        assert!(!should_persist_permission(
            false,
            false,
            "https://meet.example",
            None
        ));
        assert!(!should_persist_permission(
            false,
            false,
            "file:///tmp/page.html",
            Some("geolocation")
        ));
    }

    #[test]
    fn unsupported_mime_classification_never_auto_downloads_and_extracts_metadata() {
        use super::{classify_unsupported_mime_response, ResponseMimeAction};

        assert_eq!(
            classify_unsupported_mime_response(
                true,
                Some("https://example.com/page"),
                None,
                Some("text/html")
            ),
            ResponseMimeAction::Allow
        );
        assert_eq!(
            classify_unsupported_mime_response(
                false,
                Some("https://downloads.example.com/get?id=1"),
                Some("archive.tar.xz"),
                Some("application/x-xz")
            ),
            ResponseMimeAction::ConfirmDownload {
                host: "downloads.example.com".into(),
                filename: "archive.tar.xz".into(),
                mime: "application/x-xz".into(),
            }
        );
        assert_eq!(
            classify_unsupported_mime_response(
                false,
                Some("https://example.com/files/report.pdf"),
                None,
                Some("application/pdf")
            ),
            ResponseMimeAction::ConfirmDownload {
                host: "example.com".into(),
                filename: "report.pdf".into(),
                mime: "application/pdf".into(),
            }
        );
        assert_eq!(
            classify_unsupported_mime_response(false, None, None, None),
            ResponseMimeAction::ConfirmDownload {
                host: "unknown".into(),
                filename: "file".into(),
                mime: "application/octet-stream".into(),
            }
        );

        let long_host = format!("{}.example.com", "a".repeat(200));
        let long_url = format!("https://{long_host}/dir/file.bin");
        let nasty_name = format!("ev\u{202E}il\n\t{}.bin", "b".repeat(200));
        let nasty_mime = format!("application/x-test\r\n\u{200F}{}", "c".repeat(120));
        match classify_unsupported_mime_response(
            false,
            Some(&long_url),
            Some(&nasty_name),
            Some(&nasty_mime),
        ) {
            ResponseMimeAction::ConfirmDownload {
                host,
                filename,
                mime,
            } => {
                assert!(host.chars().count() <= 128);
                assert!(filename.chars().count() <= 128);
                assert!(!filename.contains('\u{202E}'));
                assert!(!filename.contains('\n'));
                assert!(mime.chars().count() <= 80);
                assert!(!mime.contains('\r'));
                assert!(!mime.contains('\u{200F}'));
            }
            ResponseMimeAction::Allow => panic!("expected ConfirmDownload"),
        }
    }

    #[test]
    fn mime_download_dialog_defaults_to_cancel_and_resolves_once() {
        use super::build_mime_download_dialog;
        use gtk4::glib::object::ObjectExt;
        use libadwaita::prelude::AlertDialogExt;
        use std::cell::RefCell;
        use std::rc::Rc;

        crate::ui::gtk_test::run_on_gtk_thread(|| {
            if gtk4::gdk::Display::default().is_none() {
                eprintln!("Skipping MIME dialog test: missing GDK display");
                return;
            }

            let cancel_calls = Rc::new(RefCell::new(Vec::new()));
            let cancel_out = Rc::clone(&cancel_calls);
            let cancel_dialog = build_mime_download_dialog(
                "example.com",
                "setup.bin",
                "application/octet-stream",
                move |allow| cancel_out.borrow_mut().push(allow),
            );
            assert_eq!(cancel_dialog.default_response().as_deref(), Some("cancel"));
            assert_eq!(cancel_dialog.close_response().as_str(), "cancel");
            cancel_dialog.emit_by_name::<()>("response", &[&"cancel"]);
            cancel_dialog.emit_by_name::<()>("response", &[&"download"]);
            assert_eq!(*cancel_calls.borrow(), vec![false]);

            let accept_calls = Rc::new(RefCell::new(Vec::new()));
            let accept_out = Rc::clone(&accept_calls);
            let accept_dialog = build_mime_download_dialog(
                "example.com",
                "release.tar.gz",
                "application/gzip",
                move |allow| accept_out.borrow_mut().push(allow),
            );
            accept_dialog.emit_by_name::<()>("response", &[&"download"]);
            accept_dialog.emit_by_name::<()>("response", &[&"cancel"]);
            assert_eq!(*accept_calls.borrow(), vec![true]);
        });
    }
}
