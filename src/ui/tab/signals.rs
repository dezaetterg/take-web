use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use glib::clone;
use gtk4::prelude::*;
use libadwaita as adw;
use webkit6::prelude::*;
use webkit6::{WebProcessTerminationReason, WebView};

use super::{BrowserTab, START_URL};
use crate::browser::BrowserEngine;

impl BrowserTab {
    pub fn compute_next_zoom(current: f64, dy: f64) -> Option<f64> {
        if dy < 0.0 {
            Some(((current + 0.1).min(3.0) * 100.0).round() / 100.0)
        } else if dy > 0.0 {
            Some(((current - 0.1).max(0.3) * 100.0).round() / 100.0)
        } else {
            None
        }
    }

    /// Accumulates fine-grained touchpad scroll deltas while letting discrete wheel ticks
    /// (`|dy| >= 1.0`) step immediately once per gesture notch.
    pub fn accumulate_ctrl_scroll_step(accum: f64, dy: f64) -> (f64, i32) {
        if dy == 0.0 {
            return (accum, 0);
        }
        const STEP_THRESHOLD: f64 = 0.8;
        let base = if accum != 0.0 && accum.signum() != dy.signum() {
            0.0
        } else {
            accum
        };
        let next = base + dy;
        if next <= -STEP_THRESHOLD {
            (0.0, -1)
        } else if next >= STEP_THRESHOLD {
            (0.0, 1)
        } else {
            (next, 0)
        }
    }

    pub fn attach_ctrl_scroll_zoom(web_view: &WebView) {
        if web_view.has_css_class("take-ctrl-zoom-ready") {
            return;
        }
        web_view.add_css_class("take-ctrl-zoom-ready");

        let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
        scroll.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let view_weak = web_view.downgrade();
        let accum = Rc::new(Cell::new(0.0_f64));
        let accum_scroll = Rc::clone(&accum);
        scroll.connect_scroll(move |ctrl, _dx, dy| {
            if !ctrl
                .current_event_state()
                .contains(gtk4::gdk::ModifierType::CONTROL_MASK)
            {
                return glib::Propagation::Proceed;
            }
            let (next_accum, step) = Self::accumulate_ctrl_scroll_step(accum_scroll.get(), dy);
            accum_scroll.set(next_accum);
            if step != 0 {
                if let Some(view) = view_weak.upgrade() {
                    if let Some(next_zoom) = Self::compute_next_zoom(view.zoom_level(), step as f64)
                    {
                        view.set_zoom_level(next_zoom);
                    }
                }
            }
            glib::Propagation::Stop
        });
        scroll.connect_scroll_end(move |_| {
            accum.set(0.0);
        });
        web_view.add_controller(scroll);
    }

    pub(super) fn connect_view_signals(
        page: &adw::TabPage,
        web_view: &WebView,
        is_private: bool,
        requested_url: &Rc<RefCell<String>>,
        is_crashed: &Rc<Cell<Option<WebProcessTerminationReason>>>,
        is_error_page: &Rc<Cell<bool>>,
        error_load_pending: &Rc<Cell<bool>>,
    ) {
        Self::attach_ctrl_scroll_zoom(web_view);

        let err_state_start = Rc::clone(is_error_page);
        let err_pend_start = Rc::clone(error_load_pending);
        web_view.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started {
                err_state_start.set(err_pend_start.replace(false));
            }
        });

        web_view.connect_title_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_title(&page, view)
        ));

        let err_state_load = Rc::clone(is_error_page);
        web_view.connect_is_loading_notify(clone!(
            #[weak]
            page,
            move |view| {
                let is_blank = view.uri().as_deref() == Some("about:blank");
                let loading = if Self::is_start_page(view)
                    || Self::is_welcome_page(view)
                    || Self::is_trackers_page(view)
                    || is_blank
                {
                    false
                } else {
                    view.is_loading()
                };
                page.set_loading(loading);
                Self::sync_icon(&page, view, is_private);
                if !loading {
                    page.invalidate_thumbnail();
                    let is_internal = view
                        .uri()
                        .as_deref()
                        .is_some_and(|u| u.starts_with("take:") || u.starts_with("about:"));
                    let is_dark = libadwaita::StyleManager::default().is_dark();
                    if err_state_load.get() || is_internal {
                        let theme_str = if is_dark { "dark" } else { "light" };
                        let internal_guard = "document.documentElement && (location.protocol === 'take:' || location.protocol === 'about:' || document.documentElement.hasAttribute('data-take-error'))";
                        let js = if is_private {
                            format!("if ({internal_guard}) {{ document.documentElement.setAttribute('data-theme', '{theme_str}'); document.documentElement.setAttribute('data-private', 'true'); if (document.body) document.body.classList.add('private-session'); }}")
                        } else {
                            format!("if ({internal_guard}) document.documentElement.setAttribute('data-theme', '{theme_str}');")
                        };
                        view.evaluate_javascript(
                            &js,
                            None,
                            None,
                            None::<&gtk4::gio::Cancellable>,
                            |_| {},
                        );
                    } else {
                        Self::apply_raw_document_theme(view, is_dark);
                    }
                }
            }
        ));

        web_view.connect_favicon_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_icon(&page, view, is_private)
        ));

        let req_url = requested_url.clone();
        web_view.connect_uri_notify(clone!(
            #[weak]
            page,
            move |view| {
                if let Some(uri) = view.uri() {
                    let logical = BrowserEngine::logical_url(&uri);
                    if !logical.is_empty() && logical != "about:blank" {
                        let current_req = req_url.borrow().clone();
                        if !(logical == START_URL
                            && !current_req.is_empty()
                            && current_req.trim_end_matches('/') != START_URL)
                        {
                            *req_url.borrow_mut() = logical;
                        }
                    }
                }
                Self::sync_title(&page, view);
                Self::sync_icon(&page, view, is_private);
            }
        ));

        web_view.connect_is_playing_audio_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_audio_indicator(&page, view)
        ));

        web_view.connect_is_muted_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_audio_indicator(&page, view)
        ));

        let load_retry: Rc<RefCell<Option<(String, Instant)>>> = Rc::new(RefCell::new(None));
        let crashed_flag = Rc::clone(is_crashed);
        let err_pend_fail = Rc::clone(error_load_pending);
        web_view.connect_load_failed(clone!(
            #[weak]
            page,
            #[upgrade_or]
            false,
            move |view, _event, failing_uri, error| {
                // If the WebProcess just terminated (e.g., OOM ExceededMemoryLimit),
                // keep the crash banner visible and do not auto-retry into an OOM loop.
                if crashed_flag.get().is_some() {
                    page.set_loading(false);
                    return false;
                }
                let domain = error.domain().as_str();
                let code = error.code();
                let msg_lower = error.message().to_lowercase();
                // Don't show error page for user cancellations or download handoffs
                if (domain == "WebKitNetworkError" && code == 302)
                    || (domain == "g-io-error-quark" && code == 19)
                    || (domain == "WebKitPolicyError" && code == 102)
                    || (domain == "WebKitPluginError" && code == 204)
                    || msg_lower.contains("cancelled")
                {
                    return false;
                }

                let is_tls_cert_error =
                    (domain == "g-tls-error-quark" && code == 2) || msg_lower.contains("certificate");
                let is_http =
                    failing_uri.starts_with("http://") || failing_uri.starts_with("https://");

                if is_http && !is_tls_cert_error {
                    let now = Instant::now();
                    let should_retry = {
                        let mut guard = load_retry.borrow_mut();
                        match *guard {
                            Some((ref prev_uri, prev_time))
                                if prev_uri == failing_uri
                                    && now.duration_since(prev_time).as_secs() < 8 =>
                            {
                                *guard = None;
                                false
                            }
                            _ => {
                                *guard = Some((failing_uri.to_string(), now));
                                true
                            }
                        }
                    };
                    if should_retry {
                        if !is_private {
                            log::info!(
                                "Auto-retrying transient load failure for '{}': {error} ({domain}:{code})",
                                crate::browser::network::sanitize_url_for_log(failing_uri)
                            );
                        }
                        let view_retry = view.clone();
                        let uri_retry = failing_uri.to_string();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(60),
                            move || {
                                view_retry.load_uri(&uri_retry);
                            },
                        );
                        return true;
                    }
                }

                if is_private {
                    log::warn!("Load failed in private tab ({domain}:{code})");
                } else {
                    log::warn!(
                        "Load failed for '{}': {error} ({domain}:{code})",
                        crate::browser::network::sanitize_url_for_log(failing_uri)
                    );
                }
                page.set_loading(false);
                let html = crate::browser::error_page::render_error_page(failing_uri, error);
                err_pend_fail.set(true);
                view.load_alternate_html(&html, failing_uri, None);
                true
            }
        ));
    }
}
