use super::Inner;
use crate::ui::tab::BrowserTab;
use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

impl Inner {
    pub(super) fn ensure_translator_view(&self) {
        if self.translator.view.borrow().is_some() {
            return;
        }
        let view = self.engine.borrow().create_translator_view();
        view.set_size_request(1, 1);
        view.set_halign(gtk4::Align::Start);
        view.set_valign(gtk4::Align::Start);
        view.set_opacity(0.0);
        view.set_can_target(false);
        view.set_can_focus(false);
        self.content_overlay.add_overlay(&view);
        *self.translator.view.borrow_mut() = Some(view);
    }

    pub(super) fn unload_translator_view(&self) {
        if let Some(src) = self.translator.idle_source.borrow_mut().take() {
            src.remove();
        }
        self.translator.host_ready.set(false);
        self.translator.pending_jobs.borrow_mut().clear();
        if let Some(view) = self.translator.view.borrow_mut().take() {
            self.content_overlay.remove_overlay(&view);
            view.terminate_web_process();
        }
    }

    pub(super) fn touch_translator_idle_timer(self: &Rc<Self>) {
        if let Some(prev) = self.translator.idle_source.borrow_mut().take() {
            prev.remove();
        }
        let weak = Rc::downgrade(self);
        let source_id = glib::timeout_add_seconds_local_once(300, move || {
            if let Some(this) = weak.upgrade() {
                *this.translator.idle_source.borrow_mut() = None;
                this.unload_translator_view();
                log::info!("Unloaded idle translator WebView to reclaim RAM");
            }
        });
        *self.translator.idle_source.borrow_mut() = Some(source_id);
    }

    pub(super) fn dispatch_to_translator_host(self: &Rc<Self>, js: String) {
        self.ensure_translator_view();
        self.touch_translator_idle_timer();
        if self.translator.host_ready.get() {
            if let Some(ref view) = *self.translator.view.borrow() {
                view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
            }
        } else {
            self.translator.pending_jobs.borrow_mut().push(js);
        }
    }

    pub(super) fn evict_translator_host_models(&self) {
        if let Some(ref view) = *self.translator.view.borrow() {
            view.evaluate_javascript(
                "if (window.__bergamotHost && window.__bergamotHost.evictModels) { window.__bergamotHost.evictModels(); }",
                None,
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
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

        if let Some(prev) = self.translator.download_cancellable.borrow_mut().take() {
            prev.cancel();
        }
        let cancellable = gio::Cancellable::new();
        *self.translator.download_cancellable.borrow_mut() = Some(cancellable.clone());

        let weak_this = Rc::downgrade(self);
        let Some(web_view) = tab.view() else {
            return;
        };
        let action_owned = action.to_string();
        let request_id_owned = request_id.to_string();

        // Ensure page translator script and per-tab nonce are injected into isolated IPC_WORLD
        self.ensure_translator_injected(&tab, &web_view);

        glib::spawn_future_local(async move {
            let weak_progress = weak_this.clone();
            let view_progress = web_view.clone();
            let res = crate::browser::translator::ensure_plan_downloaded(
                &plan,
                &cancellable,
                move |progress| {
                    if let Some(win) = weak_progress.upgrade() {
                        win.translator.popover.show_download_progress(&progress);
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

            match res {
                Ok(()) => {
                    win.ensure_translator_view();
                    win.translator.popover.mark_loading_wasm();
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
                    win.translator.popover.show_download_error(&msg);
                    win.toast(&msg);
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
