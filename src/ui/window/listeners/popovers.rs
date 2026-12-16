use super::super::menu::is_web_url;
use super::super::{Inner, TRACKERS_URL};
use super::website_data_matches_domain;
use crate::ui::app_menu::AppMenu;
use crate::ui::history_popover::HistoryPopover;
use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

pub(super) fn connect_popovers(inner: &Rc<Inner>) {
    {
        let weak_shield = Rc::downgrade(inner);
        inner.shield_popover.set_on_toggle_granular_protection(
            move |domain, adblock_active, fp_active| {
                if let Some(this) = weak_shield.upgrade() {
                    let disable_adblock = !adblock_active;
                    let disable_fp = !fp_active;
                    let private = this.is_private_mode.get()
                        || this.current_tab().is_some_and(|t| t.is_private);
                    let weak_reload = Rc::downgrade(&this);
                    let view_weak = this
                        .current_tab()
                        .and_then(|t| t.view())
                        .map(|v| v.downgrade());
                    let logical_for_reload = this
                        .current_tab()
                        .map(|t| t.logical_url())
                        .unwrap_or_default();
                    let on_done = move || {
                        if let Some(inner_ref) = weak_reload.upgrade() {
                            inner_ref.reapply_tab_settings();
                            inner_ref.refresh_shield_popover();
                        }
                        if let Some(vw) = view_weak {
                            if let Some(view) = vw.upgrade() {
                                if !logical_for_reload.is_empty()
                                    && view
                                        .uri()
                                        .as_deref()
                                        .is_none_or(|u| u.is_empty() || u == "about:blank")
                                {
                                    view.load_uri(&logical_for_reload);
                                } else {
                                    view.reload();
                                }
                            }
                        }
                    };
                    if private {
                        this.engine.borrow().set_private_site_exception(
                            domain,
                            disable_adblock,
                            disable_fp,
                            Some(on_done),
                        );
                    } else {
                        if let Err(e) =
                            this.db
                                .set_site_privacy_exception(domain, disable_adblock, disable_fp)
                        {
                            log::warn!("failed to set site privacy exception: {e}");
                        }
                        this.sync_site_exceptions_to_engine(Some(on_done));
                        this.refresh_settings_pages();
                    }
                }
            },
        );
    }

    {
        let weak_clear = Rc::downgrade(inner);
        inner.shield_popover.set_on_clear_site_data(move |domain| {
            if let Some(this) = weak_clear.upgrade() {
                let domain_owned = domain.to_string();
                if let Some(tab) = this.current_tab() {
                    let is_private_tab = tab.is_private || this.is_private_mode.get();
                    let maybe_view = tab.view();
                    let js = "try { localStorage.clear(); sessionStorage.clear(); } catch(e){}";
                    if let Some(ref view) = maybe_view {
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }

                    let engine = this.engine.borrow();
                    let session_opt = if is_private_tab {
                        engine.ephemeral_session()
                    } else {
                        Some(engine.network_manager().session().clone())
                    };
                    if let Some(dm) = session_opt.and_then(|s| s.website_data_manager()) {
                        let view_opt = maybe_view.clone();
                        let dm_clone = dm.clone();
                        dm.fetch(
                            webkit6::WebsiteDataTypes::ALL,
                            None::<&gio::Cancellable>,
                            move |res| {
                                if let Ok(data_list) = res {
                                    let matched: Vec<&webkit6::WebsiteData> = data_list
                                        .iter()
                                        .filter(|d| {
                                            d.name()
                                                .map(|n| {
                                                    website_data_matches_domain(
                                                        n.as_str(),
                                                        &domain_owned,
                                                    )
                                                })
                                                .unwrap_or(false)
                                        })
                                        .collect();
                                    if !matched.is_empty() {
                                        let (tx, rx) =
                                            crate::browser::async_util::oneshot::channel();
                                        let v_opt = view_opt.clone();
                                        glib::spawn_future_local(async move {
                                            if rx.await.is_ok() {
                                                if let Some(v) = v_opt {
                                                    v.reload();
                                                }
                                            }
                                        });
                                        dm_clone.remove(
                                            webkit6::WebsiteDataTypes::ALL,
                                            &matched,
                                            None::<&gio::Cancellable>,
                                            move |_| {
                                                let _ = tx.send(());
                                            },
                                        );
                                    } else if let Some(v) = view_opt {
                                        v.reload();
                                    }
                                } else if let Some(v) = view_opt {
                                    v.reload();
                                }
                            },
                        );
                    } else if let Some(v) = maybe_view {
                        v.reload();
                    }
                    this.toast(&crate::i18n::tr_fmt(
                        "app.domain_cleared",
                        &[("domain", domain)],
                    ));
                }
            }
        });
    }

    {
        let weak_priv = Rc::downgrade(inner);
        inner.shield_popover.set_on_open_privacy_settings(move || {
            if let Some(this) = weak_priv.upgrade() {
                this.open_tab(TRACKERS_URL, None, true);
            }
        });
        let weak_shield_map = Rc::downgrade(inner);
        inner.shield_popover.popover().connect_map(move |_| {
            if let Some(this) = weak_shield_map.upgrade() {
                this.refresh_shield_popover();
            }
        });
    }

    // Connect Translate Popover actions (local Bergamot WASM page translator)
    {
        let weak_tr = Rc::downgrade(inner);
        inner
            .translator
            .popover
            .set_on_translate(move |source_lang, target_lang| {
                if let Some(this) = weak_tr.upgrade() {
                    if let Some(tab) = this.current_tab() {
                        let url = tab.logical_url();
                        let view_opt = tab.view();
                        let has_http_view = view_opt.as_ref().is_some_and(|v| {
                            v.uri().as_deref().is_some_and(|u| {
                                !takeweb_privacy::ext_protocol::extract_http_origin(u).is_empty()
                            })
                        });
                        if !is_web_url(&url) || !has_http_view {
                            this.toast(crate::i18n::tr("translate_status_internal_disabled"));
                            return;
                        }
                        let js = crate::browser::translator::build_translate_page_js(
                            source_lang,
                            target_lang,
                            true,
                        );
                        if let Some(view) = view_opt {
                            tab.translator_user_initiated.set(true);
                            this.ensure_translator_injected(&tab, &view);
                            view.evaluate_javascript(
                                &js,
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                        this.toast(crate::i18n::tr("translate_status_translating"));
                    }
                }
            });
    }
    {
        let weak_cancel_tr = Rc::downgrade(inner);
        inner.translator.popover.set_on_cancel_download(move || {
            if let Some(this) = weak_cancel_tr.upgrade() {
                let slot = if this.is_private_mode.get() {
                    &this.translator.private_download_cancellable
                } else {
                    &this.translator.download_cancellable
                };
                let prev_cancellable = slot.borrow_mut().take();
                if let Some(cancellable) = prev_cancellable {
                    cancellable.cancel();
                }
                if let Some(tab) = this.current_tab() {
                    let js = crate::browser::translator::build_download_error_js(crate::i18n::tr(
                        "translate_status_cancelled",
                    ));
                    if let Some(view) = tab.view() {
                        view.evaluate_javascript(
                            &js,
                            Some(crate::browser::engine::IPC_WORLD),
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                }
                this.toast(crate::i18n::tr("translate_status_cancelled"));
            }
        });
    }
    {
        let weak_del_tr = Rc::downgrade(inner);
        inner
            .translator
            .popover
            .set_on_delete_model(move |source_lang, target_lang| {
                if let Some(this) = weak_del_tr.upgrade() {
                    if let Some(plan) = crate::browser::translator::resolve_translation_plan(
                        source_lang,
                        target_lang,
                    ) {
                        for pair in &plan.pairs {
                            if let Err(err) = crate::browser::translator::delete_model_pair(pair) {
                                log::warn!("Failed to delete Bergamot model {pair}: {err}");
                            }
                        }
                        this.evict_translator_host_models();
                        this.translator.popover.update_model_status_ui();
                        this.refresh_settings_pages();
                        this.toast(crate::i18n::tr("translate_model_deleted_toast"));
                    }
                }
            });
    }
    {
        let weak_restore_tr = Rc::downgrade(inner);
        inner.translator.popover.set_on_restore(move || {
            if let Some(this) = weak_restore_tr.upgrade() {
                if let Some(tab) = this.current_tab() {
                    let js = crate::browser::translator::build_restore_page_js();
                    if let Some(view) = tab.view() {
                        view.evaluate_javascript(
                            js,
                            Some(crate::browser::engine::IPC_WORLD),
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                    this.toast(crate::i18n::tr("translate_status_restored"));
                }
            }
        });
    }
    {
        let weak_check_auto = Rc::downgrade(inner);
        inner
            .translator
            .popover
            .set_check_auto_translate_fn(move |src_lang| {
                if let Some(this) = weak_check_auto.upgrade() {
                    this.auto_translate_target_for(src_lang).is_some()
                        || this.has_auto_translate_enabled()
                } else {
                    false
                }
            });
    }
    {
        let weak_auto_tr = Rc::downgrade(inner);
        inner
            .translator
            .popover
            .set_on_toggle_auto(move |src, tgt, enabled| {
                if let Some(this) = weak_auto_tr.upgrade() {
                    if !this.is_private_mode.get() {
                        let _ = this.db.set_setting(
                            "translate_auto_enabled",
                            if enabled { "true" } else { "false" },
                        );
                        let _ = this.db.set_setting("translate_auto_target_lang", tgt);
                        let _ = this.db.set_auto_translate_language(
                            src,
                            if enabled { Some(tgt) } else { None },
                        );
                        if enabled {
                            let _ = this.db.set_auto_translate_language("auto", Some(tgt));
                        } else {
                            let _ = this.db.set_auto_translate_language("auto", None);
                        }
                        this.translator.auto_enabled.set(enabled);
                        *this.translator.auto_target.borrow_mut() = tgt.to_string();
                        let mut langs = this.translator.auto_languages.borrow_mut();
                        if enabled {
                            langs.insert(src.to_string(), tgt.to_string());
                            langs.insert("auto".to_string(), tgt.to_string());
                        } else {
                            langs.remove(src);
                            langs.remove("auto");
                        }
                    }
                    if enabled {
                        if let Some(tab) = this.current_tab() {
                            let url = tab.logical_url();
                            *tab.auto_translated_for_uri.borrow_mut() = None;
                            this.trigger_auto_translate_if_needed(&tab, &url);
                            if tab.detected_lang.borrow().is_none() {
                                let eff = this.translator.popover.effective_source_code();
                                this.maybe_trigger_auto_translate(&tab, &eff, &url);
                            }
                        }
                    }
                }
            });
    }
    {
        let weak_pop = Rc::downgrade(inner);
        inner.translator.popover.popover().connect_show(move |_| {
            if let Some(this) = weak_pop.upgrade() {
                if let Some(tab) = this.current_tab() {
                    let detected = tab.detected_lang.borrow().clone();
                    this.translator
                        .popover
                        .set_detected_language(detected.as_deref());
                }
                this.translator.popover.update_model_status_ui();
            }
        });
    }

    // Initialize history popover
    let history_popover = {
        let weak = Rc::downgrade(inner);
        HistoryPopover::new(
            Rc::new({
                let weak = weak.clone();
                move |url| {
                    if let Some(this) = weak.upgrade() {
                        this.open_in_current_tab(url);
                    }
                }
            }),
            Rc::new({
                let weak = weak.clone();
                move |url| {
                    if let Some(this) = weak.upgrade() {
                        this.open_tab(url, None, false);
                    }
                }
            }),
            Rc::new({
                let weak = weak.clone();
                move |query| {
                    if let Some(this) = weak.upgrade() {
                        this.load_history_for_popover(query)
                    } else {
                        Vec::new()
                    }
                }
            }),
            Rc::new({
                let weak = weak.clone();
                move || {
                    if let Some(this) = weak.upgrade() {
                        this.clear_history_from_popover();
                    }
                }
            }),
        )
    };
    history_popover
        .popover()
        .set_parent(&inner.header.container);
    *inner.history_popover.borrow_mut() = Some(history_popover);

    // Initialize app burger menu
    let app_menu = {
        let weak = Rc::downgrade(inner);
        AppMenu::new(Rc::new(move |action| {
            if let Some(this) = weak.upgrade() {
                this.handle_app_menu_action(action);
            }
        }))
    };
    inner
        .header
        .burger_button
        .set_popover(Some(&app_menu.popover));
    *inner.app_menu.borrow_mut() = Some(app_menu);

    // Initialize one-off search engine picker
    {
        let weak = Rc::downgrade(inner);
        inner.search_engine_popover.set_on_select(move |engine| {
            if let Some(this) = weak.upgrade() {
                this.handle_one_off_engine_selected(engine);
            }
        });
    }
}
