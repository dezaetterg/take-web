use super::{Inner, TranslatorHostSlot};
use crate::ui::tab::BrowserTab;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

pub(super) fn should_allow_model_download(
    is_private: bool,
    user_initiated: bool,
    missing_bytes: u64,
) -> bool {
    missing_bytes == 0 || !is_private || user_initiated
}

pub(super) fn needs_private_download_confirmation(
    is_private: bool,
    user_initiated: bool,
    missing_bytes: u64,
) -> bool {
    is_private && user_initiated && missing_bytes > 0
}

pub(super) fn should_share_download_cancellable(plan_ready_on_disk: bool) -> bool {
    !plan_ready_on_disk
}

pub(super) fn is_translate_callback_state_valid(
    expected_nav_id: u64,
    current_nav_id: u64,
    same_view: bool,
    expected_origin: &str,
    current_uri: &str,
) -> bool {
    if !same_view || expected_nav_id != current_nav_id {
        return false;
    }
    if expected_origin.is_empty() {
        return false;
    }
    let current_origin = takeweb_privacy::ext_protocol::extract_http_origin(current_uri);
    current_origin == expected_origin
}

pub(super) fn is_translate_callback_valid(
    tab: &BrowserTab,
    expected_nav_id: u64,
    expected_view: &webkit6::WebView,
    expected_origin: &str,
) -> bool {
    let Some(cur_view) = tab.view() else {
        return false;
    };
    let same_view = cur_view == *expected_view;
    let current_uri = cur_view.uri().map(|u| u.to_string()).unwrap_or_default();
    is_translate_callback_state_valid(
        expected_nav_id,
        tab.navigation_id.get(),
        same_view,
        expected_origin,
        &current_uri,
    )
}

impl Inner {
    pub(super) fn host_slot(&self, is_private: bool) -> &TranslatorHostSlot {
        if is_private {
            &self.translator.private_host
        } else {
            &self.translator.normal_host
        }
    }

    fn reset_translator_slot(&self, is_private: bool, terminate_process: bool) {
        let slot = self.host_slot(is_private);
        let old_idle = slot.idle_source.borrow_mut().take();
        if let Some(src) = old_idle {
            src.remove();
        }
        slot.host_ready.set(false);
        slot.pending_jobs.borrow_mut().clear();
        let old_view = slot.view.borrow_mut().take();
        if let Some(view) = old_view {
            self.content_overlay.remove_overlay(&view);
            if terminate_process {
                view.terminate_web_process();
            }
        }
        let drained: Vec<super::InflightTranslateRequest> = {
            let mut inflight = self.translator.inflight_requests.borrow_mut();
            let keys: Vec<String> = inflight
                .iter()
                .filter(|(_, req)| req.is_private == is_private)
                .map(|(k, _)| k.clone())
                .collect();
            keys.into_iter()
                .filter_map(|k| inflight.remove(&k))
                .collect()
        };
        for req in drained {
            if req.tab.upgrade().is_some_and(|t| {
                is_translate_callback_valid(&t, req.nav_id, &req.view, &req.expected_origin)
            }) {
                let js = crate::browser::translator::build_batch_result_js(
                    &req.orig_request_id,
                    None,
                    Some("Translator process restarted"),
                );
                req.view.evaluate_javascript(
                    &js,
                    Some(crate::browser::engine::IPC_WORLD),
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        }
    }

    pub(super) fn ensure_translator_view(self: &Rc<Self>, is_private: bool) {
        let slot = self.host_slot(is_private);
        if slot.view.borrow().is_some() {
            return;
        }
        slot.host_ready.set(false);
        let view = self.engine.borrow().create_translator_view(is_private);
        view.set_size_request(1, 1);
        view.set_halign(gtk4::Align::Start);
        view.set_valign(gtk4::Align::Start);
        view.set_opacity(0.0);
        view.set_can_target(false);
        view.set_can_focus(false);
        let weak_self = Rc::downgrade(self);
        view.connect_web_process_terminated(move |terminated_view, _| {
            if let Some(this) = weak_self.upgrade() {
                let matches_slot = this
                    .host_slot(is_private)
                    .view
                    .try_borrow()
                    .ok()
                    .and_then(|guard| guard.as_ref().map(|v| v == terminated_view))
                    .unwrap_or(false);
                if matches_slot {
                    this.reset_translator_slot(is_private, false);
                }
            }
        });
        self.content_overlay.add_overlay(&view);
        *slot.view.borrow_mut() = Some(view);
    }

    pub(super) fn unload_translator_view(&self, is_private: bool) {
        self.reset_translator_slot(is_private, true);
    }

    pub(super) fn touch_translator_idle_timer(self: &Rc<Self>, is_private: bool) {
        let slot = self.host_slot(is_private);
        let prev_idle = slot.idle_source.borrow_mut().take();
        if let Some(prev) = prev_idle {
            prev.remove();
        }
        let weak = Rc::downgrade(self);
        let source_id = glib::timeout_add_seconds_local_once(300, move || {
            if let Some(this) = weak.upgrade() {
                *this.host_slot(is_private).idle_source.borrow_mut() = None;
                this.unload_translator_view(is_private);
                log::info!("Unloaded idle translator WebView to reclaim RAM");
            }
        });
        *slot.idle_source.borrow_mut() = Some(source_id);
    }

    pub(super) fn dispatch_to_translator_host(self: &Rc<Self>, is_private: bool, js: String) {
        self.ensure_translator_view(is_private);
        self.touch_translator_idle_timer(is_private);
        let slot = self.host_slot(is_private);
        if slot.host_ready.get() {
            if let Some(ref view) = *slot.view.borrow() {
                view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
            }
        } else {
            slot.pending_jobs.borrow_mut().push(js);
        }
    }

    pub(super) fn evict_translator_host_models(&self) {
        for is_private in [false, true] {
            if let Some(ref view) = *self.host_slot(is_private).view.borrow() {
                view.evaluate_javascript(
                    "if (window.__bergamotHost && window.__bergamotHost.evictModels) { window.__bergamotHost.evictModels(); }",
                    None,
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        }
    }

    pub(super) fn purge_private_translator_state(&self) {
        if let Some(cancellable) = self
            .translator
            .private_download_cancellable
            .borrow_mut()
            .take()
        {
            cancellable.cancel();
        }
        self.unload_translator_view(true);
        self.translator
            .inflight_requests
            .borrow_mut()
            .retain(|_, req| !req.is_private);
        self.translator.nonces.borrow_mut().retain(|_, weak| {
            weak.strong_count() > 0 && weak.upgrade().is_some_and(|t| !t.is_private)
        });
        for tab in self.tabs.borrow().iter().filter(|t| t.is_private) {
            tab.translator_injected.set(false);
            tab.translator_user_initiated.set(false);
        }
        let live_normal_ids: std::collections::HashSet<u64> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !t.is_private)
            .map(|t| t.id)
            .collect();
        self.translator
            .tab_rate_limits
            .borrow_mut()
            .retain(|id, _| live_normal_ids.contains(id));
    }

    pub(super) fn rotate_tab_translator_nonce(&self, tab: &Rc<BrowserTab>) {
        let next_nav = tab.navigation_id.get().wrapping_add(1);
        tab.navigation_id.set(next_nav);
        tab.translator_injected.set(false);
        tab.translator_user_initiated.set(false);
        self.translator
            .nonces
            .borrow_mut()
            .retain(|_, weak| weak.upgrade().is_some_and(|t| !Rc::ptr_eq(&t, tab)));
        self.translator
            .inflight_requests
            .borrow_mut()
            .retain(|_, req| req.tab_id != tab.id);
    }

    pub(super) fn ensure_translator_injected(
        &self,
        tab: &Rc<BrowserTab>,
        web_view: &webkit6::WebView,
    ) {
        let mut nonces = self.translator.nonces.borrow_mut();
        nonces.retain(|_, weak| weak.strong_count() > 0);
        let existing_nonce = nonces.iter().find_map(|(k, weak)| {
            weak.upgrade()
                .filter(|t| Rc::ptr_eq(t, tab))
                .map(|_| k.clone())
        });
        let nonce = existing_nonce.unwrap_or_else(|| {
            let fresh = crate::privacy::anti_fingerprint::generate_csprng_uuid();
            nonces.insert(fresh.clone(), Rc::downgrade(tab));
            fresh
        });
        drop(nonces);

        let nonce_json = serde_json::to_string(&nonce).unwrap_or_else(|_| "\"\"".to_string());
        let init_js = format!(
            "window.__TAKE_TAB_NONCE__ = {nonce_json}; if (!window.__TakeTranslator) {{ {} }}",
            crate::browser::translator::PAGE_TRANSLATOR_SCRIPT
        );
        web_view.evaluate_javascript(
            &init_js,
            Some(crate::browser::engine::IPC_WORLD),
            None,
            None::<&gio::Cancellable>,
            |_| {},
        );
        tab.translator_injected.set(true);
    }

    pub(super) fn start_bergamot_translation_flow_for_tab(
        self: &Rc<Self>,
        tab_opt: Option<Rc<BrowserTab>>,
        source_lang: &str,
        target_lang: &str,
        action: &str,
        request_id: &str,
        user_initiated: bool,
    ) {
        let tab = tab_opt.or_else(|| self.current_tab());
        let Some(tab) = tab else {
            return;
        };
        let Some(plan) =
            crate::browser::translator::resolve_translation_plan(source_lang, target_lang)
        else {
            return;
        };
        let Some(web_view) = tab.view() else {
            return;
        };

        if !should_allow_model_download(tab.is_private, user_initiated, plan.missing_bytes) {
            let msg = crate::i18n::tr("translate_status_error_network");
            let js = crate::browser::translator::build_download_error_js(msg);
            web_view.evaluate_javascript(
                &js,
                Some(crate::browser::engine::IPC_WORLD),
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
            return;
        }

        let current_uri = web_view.uri().map(|u| u.to_string()).unwrap_or_default();
        let expected_origin = takeweb_privacy::ext_protocol::extract_http_origin(&current_uri);
        if expected_origin.is_empty() {
            return;
        }
        let expected_nav_id = tab.navigation_id.get();
        let action_owned = action.to_string();
        let request_id_owned = request_id.to_string();

        if needs_private_download_confirmation(tab.is_private, user_initiated, plan.missing_bytes) {
            let pairs_str = plan.pairs.join(" + ");
            let size_str = crate::browser::translator::format_bytes(plan.missing_bytes);
            let body = crate::i18n::tr_fmt(
                "translate.private_download_body",
                &[("pairs", &pairs_str), ("size", &size_str)],
            );
            let dialog = adw::AlertDialog::new(
                Some(crate::i18n::tr("translate.private_download_title")),
                Some(&body),
            );
            dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
            dialog.add_response(
                "confirm",
                crate::i18n::tr("translate.private_download_confirm"),
            );
            dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");

            let weak_this = Rc::downgrade(self);
            let weak_tab = Rc::downgrade(&tab);
            let state = std::cell::RefCell::new(Some((
                web_view.clone(),
                expected_origin.clone(),
                plan,
                action_owned,
                request_id_owned,
            )));
            dialog.connect_response(None, move |_, response| {
                let Some((view_dlg, origin_dlg, plan, action_owned, request_id_owned)) =
                    state.borrow_mut().take()
                else {
                    return;
                };
                let Some(win) = weak_this.upgrade() else {
                    return;
                };
                let Some(tab_live) = weak_tab.upgrade() else {
                    return;
                };
                if !is_translate_callback_valid(&tab_live, expected_nav_id, &view_dlg, &origin_dlg)
                {
                    return;
                }
                if response == "confirm" {
                    win.run_bergamot_translation_download(
                        tab_live,
                        view_dlg,
                        plan,
                        action_owned,
                        request_id_owned,
                        expected_nav_id,
                        origin_dlg,
                    );
                } else {
                    let msg = crate::i18n::tr("translate_status_cancelled");
                    let js = crate::browser::translator::build_download_error_js(msg);
                    view_dlg.evaluate_javascript(
                        &js,
                        Some(crate::browser::engine::IPC_WORLD),
                        None,
                        None::<&gio::Cancellable>,
                        |_| {},
                    );
                }
            });
            dialog.present(Some(&self.window));
            return;
        }

        self.run_bergamot_translation_download(
            tab,
            web_view,
            plan,
            action_owned,
            request_id_owned,
            expected_nav_id,
            expected_origin,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn run_bergamot_translation_download(
        self: &Rc<Self>,
        tab: Rc<BrowserTab>,
        web_view: webkit6::WebView,
        plan: crate::browser::translator::TranslationPlan,
        action_owned: String,
        request_id_owned: String,
        expected_nav_id: u64,
        expected_origin: String,
    ) {
        let cancellable = if should_share_download_cancellable(plan.is_ready_on_disk()) {
            let cancel_slot = if tab.is_private {
                &self.translator.private_download_cancellable
            } else {
                &self.translator.download_cancellable
            };
            let prev_cancel = cancel_slot.borrow_mut().take();
            if let Some(prev) = prev_cancel {
                prev.cancel();
            }
            let cancellable = gio::Cancellable::new();
            *cancel_slot.borrow_mut() = Some(cancellable.clone());
            cancellable
        } else {
            gio::Cancellable::new()
        };

        let weak_this = Rc::downgrade(self);
        let weak_tab = Rc::downgrade(&tab);
        let tab_is_private = tab.is_private;

        // Ensure page translator script and per-tab nonce are injected into isolated IPC_WORLD
        self.ensure_translator_injected(&tab, &web_view);

        glib::spawn_future_local(async move {
            let weak_progress = weak_this.clone();
            let weak_tab_prog = weak_tab.clone();
            let view_progress = web_view.clone();
            let origin_prog = expected_origin.clone();
            let res = crate::browser::translator::ensure_plan_downloaded(
                &plan,
                &cancellable,
                move |progress| {
                    let Some(tab_live) = weak_tab_prog.upgrade() else {
                        return;
                    };
                    if !is_translate_callback_valid(
                        &tab_live,
                        expected_nav_id,
                        &view_progress,
                        &origin_prog,
                    ) {
                        return;
                    }
                    if let Some(win) = weak_progress.upgrade() {
                        if win.is_private_mode.get() == tab_is_private {
                            win.translator.popover.show_download_progress(&progress);
                        }
                    }
                    let js = crate::browser::translator::build_download_progress_js(&progress);
                    view_progress.evaluate_javascript(
                        &js,
                        Some(crate::browser::engine::IPC_WORLD),
                        None,
                        None::<&gio::Cancellable>,
                        |_| {},
                    );
                },
            )
            .await;

            let Some(win) = weak_this.upgrade() else {
                return;
            };
            let Some(tab_live) = weak_tab.upgrade() else {
                return;
            };
            if !is_translate_callback_valid(&tab_live, expected_nav_id, &web_view, &expected_origin)
            {
                return;
            }

            match res {
                Ok(()) => {
                    win.ensure_translator_view(tab_is_private);
                    if win.is_private_mode.get() == tab_is_private {
                        win.translator.popover.mark_loading_wasm();
                    }
                    win.refresh_settings_pages();
                    let js = crate::browser::translator::build_models_ready_js(
                        &plan,
                        &action_owned,
                        &request_id_owned,
                        true,
                    );
                    web_view.evaluate_javascript(
                        &js,
                        Some(crate::browser::engine::IPC_WORLD),
                        None,
                        None::<&gio::Cancellable>,
                        |_| {},
                    );
                }
                Err(err) => {
                    let msg = err.to_string();
                    if win.is_private_mode.get() == tab_is_private {
                        win.translator.popover.show_download_error(&msg);
                        win.toast(&msg);
                    }
                    let js = crate::browser::translator::build_download_error_js(&msg);
                    web_view.evaluate_javascript(
                        &js,
                        Some(crate::browser::engine::IPC_WORLD),
                        None,
                        None::<&gio::Cancellable>,
                        |_| {},
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_translate_callback_state_valid, needs_private_download_confirmation,
        should_allow_model_download, should_share_download_cancellable,
    };

    #[test]
    fn translate_callback_guard_and_private_download_policy() {
        assert!(should_allow_model_download(false, false, 1024));
        assert!(should_allow_model_download(true, false, 0));
        assert!(!should_allow_model_download(true, false, 1024));
        assert!(should_allow_model_download(true, true, 1024));
        assert!(!needs_private_download_confirmation(false, true, 1024));
        assert!(!needs_private_download_confirmation(true, false, 1024));
        assert!(!needs_private_download_confirmation(true, true, 0));
        assert!(needs_private_download_confirmation(true, true, 1024));
        assert!(!should_share_download_cancellable(true));
        assert!(should_share_download_cancellable(false));

        assert!(is_translate_callback_state_valid(
            3,
            3,
            true,
            "https://example.com",
            "https://example.com/article"
        ));
        assert!(!is_translate_callback_state_valid(
            3,
            4,
            true,
            "https://example.com",
            "https://example.com/article"
        ));
        assert!(!is_translate_callback_state_valid(
            3,
            3,
            true,
            "https://example.com",
            "https://evil.example/article"
        ));
        assert!(!is_translate_callback_state_valid(
            3,
            3,
            false,
            "https://example.com",
            "https://example.com/article"
        ));
        assert!(!is_translate_callback_state_valid(
            3,
            3,
            true,
            "",
            "take://start/"
        ));
    }
}
