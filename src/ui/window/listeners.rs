use super::menu::is_web_url;
use super::{Inner, TRACKERS_URL};
use crate::browser::BrowserEngine;
use crate::privacy::session_guard::PrivateSessionGuard;
use crate::ui::app_menu::AppMenu;
use crate::ui::history_popover::HistoryPopover;
use gtk4::gdk::Key;
use gtk4::prelude::*;
use gtk4::EventControllerKey;
use libadwaita as adw;
use std::rc::Rc;
use webkit6::prelude::*;

/// Exact host or subdomain-suffix match for WebKit `WebsiteData` domain cleanup.
/// Prevents substring collisions such as clearing `x.com` wiping `netflix.com` or `firefox.com`.
pub(crate) fn website_data_matches_domain(data_name: &str, target_domain: &str) -> bool {
    let normalize = |s: &str| {
        let trimmed = s
            .trim()
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let host = if let Ok(parsed) = url::Url::parse(&trimmed) {
            parsed.host_str().unwrap_or(&trimmed).to_string()
        } else {
            trimmed
                .split('/')
                .next()
                .unwrap_or(&trimmed)
                .split(':')
                .next()
                .unwrap_or(&trimmed)
                .to_string()
        };
        host.strip_prefix("www.").unwrap_or(&host).to_string()
    };

    let data = normalize(data_name);
    let target = normalize(target_domain);
    if data.is_empty() || target.is_empty() {
        return false;
    }

    let suffix_match = |child: &str, parent: &str| {
        child == parent
            || (child.len() > parent.len()
                && child.ends_with(parent)
                && child.as_bytes()[child.len() - parent.len() - 1] == b'.')
    };

    // Match the exact target, subdomains of target (e.g. api.example.com when clearing example.com),
    // or a parent cookie domain that explicitly scopes cookies to the target (e.g. example.com when
    // clearing sub.example.com), while never matching bare TLDs or unrelated domains.
    suffix_match(&data, &target) || (data.contains('.') && suffix_match(&target, &data))
}

pub(super) fn setup_window_listeners(
    inner: &Rc<Inner>,
    tab_bar: &adw::TabBar,
    app: &adw::Application,
) {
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
                                        let (tx, rx) = tokio::sync::oneshot::channel();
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
            .translate_popover
            .set_on_translate(move |source_lang, target_lang| {
                if let Some(this) = weak_tr.upgrade() {
                    if let Some(tab) = this.current_tab() {
                        let url = tab.logical_url();
                        if !is_web_url(&url) && !url.starts_with("file://") {
                            this.toast(crate::i18n::tr("translate_status_internal_disabled"));
                            return;
                        }
                        let js = crate::browser::translator::build_translate_page_js(
                            source_lang,
                            target_lang,
                            true,
                        );
                        if let Some(view) = tab.view() {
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
        inner.translate_popover.set_on_cancel_download(move || {
            if let Some(this) = weak_cancel_tr.upgrade() {
                if let Some(cancellable) = this.translate_download_cancellable.borrow_mut().take() {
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
            .translate_popover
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
                        this.translate_popover.update_model_status_ui();
                        this.refresh_settings_pages();
                        this.toast(crate::i18n::tr("translate_model_deleted_toast"));
                    }
                }
            });
    }
    {
        let weak_restore_tr = Rc::downgrade(inner);
        inner.translate_popover.set_on_restore(move || {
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
            .translate_popover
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
            .translate_popover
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
                        this.auto_translate_enabled.set(enabled);
                        *this.auto_translate_target.borrow_mut() = tgt.to_string();
                        let mut langs = this.auto_translate_languages.borrow_mut();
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
                                let eff = this.translate_popover.effective_source_code();
                                this.maybe_trigger_auto_translate(&tab, &eff, &url);
                            }
                        }
                    }
                }
            });
    }
    {
        let weak_pop = Rc::downgrade(inner);
        inner.translate_popover.popover().connect_show(move |_| {
            if let Some(this) = weak_pop.upgrade() {
                if let Some(tab) = this.current_tab() {
                    let detected = tab.detected_lang.borrow().clone();
                    this.translate_popover
                        .set_detected_language(detected.as_deref());
                }
                this.translate_popover.update_model_status_ui();
            }
        });
    }

    // Connect restore banner actions (restore or dismiss crashed session)
    {
        let weak_restore = Rc::downgrade(inner);
        inner
            .restore_banner
            .primary_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_restore.upgrade() {
                    this.restore_banner.set_visible_revealed(false);
                    if let Some(session) = this.last_crashed_session.borrow_mut().take() {
                        this.restore_session(&session);
                        this.toast(crate::i18n::tr("app.session_restored"));
                    }
                }
            });
    }
    {
        let weak_dismiss = Rc::downgrade(inner);
        inner
            .restore_banner
            .dismiss_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_dismiss.upgrade() {
                    this.restore_banner.set_visible_revealed(false);
                    let _ = this.last_crashed_session.borrow_mut().take();
                    let has_tabs = !this.snapshot_open_tabs().is_empty();
                    this.save_current_session(!has_tabs);
                }
            });
    }

    // Connect crash banner reload button
    {
        let weak_crash = Rc::downgrade(inner);
        inner.crash_banner.connect_button_clicked(move |banner| {
            if let Some(this) = weak_crash.upgrade() {
                banner.set_revealed(false);
                banner.set_visible(false);
                if let Some(tab) = this.current_tab() {
                    tab.clear_crashed();
                    let logical = tab.logical_url();
                    if !tab.is_private {
                        log::info!("Reloading crashed tab #{} ({logical})", tab.id);
                    } else {
                        log::info!("Reloading crashed private tab #{}", tab.id);
                    }
                    if let Some(view) = tab.view() {
                        this.engine.borrow().apply_settings_for_uri(&view, &logical);
                        if view
                            .uri()
                            .as_deref()
                            .is_none_or(|u| u.is_empty() || u == "about:blank")
                            && !logical.is_empty()
                        {
                            tab.load_url(&logical);
                        } else {
                            view.reload();
                        }
                    }
                }
            }
        });
    }

    // Connect Facebook compatibility banner actions (disable anti-FP for facebook.com or dismiss)
    {
        let weak_fb = Rc::downgrade(inner);
        inner
            .fb_compat_banner
            .primary_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_fb.upgrade() {
                    this.fb_compat_banner.set_visible_revealed(false);
                    let private = this.is_private_mode.get()
                        || this.current_tab().is_some_and(|t| t.is_private);
                    let view_weak = this
                        .current_tab()
                        .and_then(|t| t.view())
                        .map(|v| v.downgrade());
                    let logical_for_reload = this
                        .current_tab()
                        .map(|t| t.logical_url())
                        .unwrap_or_default();

                    if private {
                        this.engine
                            .borrow()
                            .add_private_fp_exception("facebook.com");
                        this.reapply_tab_settings();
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
                        this.sync_chrome();
                        this.toast(crate::i18n::tr("app.fb_fp_disabled_toast"));
                    } else {
                        let existing_disable_adblock = this
                            .db
                            .get_site_privacy_exception("facebook.com")
                            .ok()
                            .flatten()
                            .map(|e| e.disable_adblock)
                            .unwrap_or(false);
                        if let Err(e) = this.db.set_site_privacy_exception(
                            "facebook.com",
                            existing_disable_adblock,
                            true,
                        ) {
                            log::warn!("failed to add facebook.com fingerprint exception: {e}");
                        }
                        let weak_reload = Rc::downgrade(&this);
                        this.sync_site_exceptions_to_engine(Some(move || {
                            if let Some(inner_ref) = weak_reload.upgrade() {
                                inner_ref.reapply_tab_settings();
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
                                inner_ref.sync_chrome();
                                inner_ref.toast(crate::i18n::tr("app.fb_fp_disabled_toast"));
                            }
                        }));
                        this.refresh_settings_pages();
                        this.sync_chrome();
                    }
                }
            });
    }
    {
        let weak_fb_dismiss = Rc::downgrade(inner);
        inner
            .fb_compat_banner
            .dismiss_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_fb_dismiss.upgrade() {
                    this.fb_compat_dismissed.set(true);
                    this.fb_compat_banner.set_visible_revealed(false);
                    if let Err(e) = this.db.set_setting("fb_compat_dismissed", "1") {
                        log::warn!("failed to persist fb_compat_dismissed: {e}");
                    }
                }
            });
    }

    // Setup system lock & sleep listener for private session and wake theme refresh
    {
        let weak_inner = Rc::downgrade(inner);
        let guard = Rc::clone(&inner.session_guard);
        let weak_wake = Rc::downgrade(inner);
        PrivateSessionGuard::setup_system_lock_listener(
            move || {
                guard.set_locked(true);
                if let Some(this) = weak_inner.upgrade() {
                    if this.is_private_mode.get() && guard.has_password() {
                        log::info!("System locked or sleeping: auto-exiting private mode");
                        this.exit_private_browsing();
                    }
                }
            },
            move || {
                if let Some(this) = weak_wake.upgrade() {
                    let saved = this
                        .db
                        .get_setting("theme")
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| "dark".to_string());
                    this.apply_theme_setting_with_persist(&saved, false);
                    this.window.queue_draw();
                }
            },
        );
    }

    // Connect Tab Overview & Floating Dock
    {
        inner.wire_tab_overview_signals(&inner.tab_overview.borrow());

        let weak_normal = Rc::downgrade(inner);
        inner
            .overview_dock
            .normal_tabs_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_normal.upgrade() {
                    this.exit_private_browsing();
                }
            });

        let weak_priv = Rc::downgrade(inner);
        inner
            .overview_dock
            .private_tabs_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_priv.upgrade() {
                    this.enter_private_browsing();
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

    // Window-level key events (Escape for fullscreen, Alt/Super to dismiss open popovers on switch)
    let win_key_ctrl = EventControllerKey::new();
    win_key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(inner);
    win_key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
        let Some(this) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        // Alt-Tab or Super (app switcher) dismisses floating popovers
        if (keyval == Key::Tab && modifiers.contains(gtk4::gdk::ModifierType::ALT_MASK))
            || keyval == Key::Super_L
            || keyval == Key::Super_R
        {
            this.close_all_popovers();
        }

        if keyval == Key::Escape {
            this.close_all_popovers();
            if this.window.is_fullscreen() {
                this.leave_fullscreen();
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        view.evaluate_javascript(
                            "if (document.fullscreenElement) { document.exitFullscreen(); }",
                            None::<&str>,
                            None::<&str>,
                            None::<&gio::Cancellable>,
                            |_| (),
                        );
                    }
                }
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    inner.window.add_controller(win_key_ctrl);

    let weak_unmap = Rc::downgrade(inner);
    inner.window.connect_unmap(move |_| {
        if let Some(this) = weak_unmap.upgrade() {
            this.close_all_popovers();
        }
    });

    inner.connect_tab_view(tab_bar);
    inner.connect_header();
    inner.connect_sidebar();
    inner.register_tab_actions();
    inner.register_window_actions(app);

    let weak_tracker = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_tracker_block_listener(move |domain, rule, is_private| {
            if let Some(this) = weak_tracker.upgrade() {
                this.record_tracker_blocked(domain, rule, is_private);
                if !is_private {
                    this.privacy_stats_changed();
                }
            }
        });

    let weak_fp = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_fingerprint_listener(move |vector, count, is_private| {
            if let Some(this) = weak_fp.upgrade() {
                this.record_fingerprint_defended(vector, count, is_private);
                if !is_private {
                    this.privacy_stats_changed();
                }
            }
        });

    let weak_settings = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_settings_change_listener(move |key, value| {
            if let Some(this) = weak_settings.upgrade() {
                this.on_setting_changed(key, value);
            }
        });

    let weak_translate_ipc = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_translate_listener(move |json_str| {
            let Some(this) = weak_translate_ipc.upgrade() else {
                return;
            };
            let Ok(payload) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let nonce = payload.get("nonce").and_then(|v| v.as_str()).unwrap_or("");
            if nonce.is_empty() {
                log::warn!("SECURITY ALERT: Blocked takeTranslate IPC without tab nonce");
                return;
            }
            let verified_tab = {
                let mut nonces = this.translator_nonces.borrow_mut();
                nonces.retain(|_, weak| weak.strong_count() > 0);
                nonces.get(nonce).and_then(|weak| weak.upgrade()).filter(|t| {
                    this.tabs
                        .borrow()
                        .iter()
                        .any(|live| Rc::ptr_eq(live, t))
                })
            };
            let Some(verified_tab) = verified_tab else {
                log::warn!("SECURITY ALERT: Blocked takeTranslate IPC with unknown or stale tab nonce");
                return;
            };
            let msg_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match msg_type {
                "ensureModels" => {
                    let source_lang = payload
                        .get("sourceLang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("en")
                        .to_string();
                    let target_lang = payload
                        .get("targetLang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("ru")
                        .to_string();
                    let action = payload
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("page")
                        .to_string();
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("req")
                        .to_string();
                    this.start_bergamot_translation_flow_for_tab(
                        Some(verified_tab),
                        &source_lang,
                        &target_lang,
                        &action,
                        &request_id,
                    );
                }
                "translateBatch" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if request_id.is_empty() || request_id.len() > 64 {
                        return;
                    }
                    let is_pivot = payload
                        .get("isPivot")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let pairs: Vec<String> = payload
                        .get("pairs")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if pairs.is_empty()
                        || pairs.len() > 4
                        || !pairs
                            .iter()
                            .all(|p| crate::browser::translator::find_model_spec(p).is_some())
                    {
                        log::warn!("SECURITY ALERT: Blocked translateBatch with invalid pairs");
                        return;
                    }
                    let texts: Vec<String> = payload
                        .get("texts")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total_text_bytes: usize = texts.iter().map(|s| s.len()).sum();
                    if texts.is_empty() || texts.len() > 64 || total_text_bytes > 65_536 {
                        log::warn!(
                            "SECURITY ALERT: Blocked translateBatch exceeding batch limits (count={}, bytes={})",
                            texts.len(),
                            total_text_bytes
                        );
                        return;
                    }
                    if let Some(view) = verified_tab.view() {
                        this.translator_inflight_requests
                            .borrow_mut()
                            .insert(request_id.clone(), view);
                        let js = crate::browser::translator::build_host_run_job_js(
                            &request_id,
                            &pairs,
                            is_pivot,
                            &texts,
                        );
                        this.dispatch_to_translator_host(js);
                    }
                }
                "pageLanguageDetected" => {
                    let lang = payload
                        .get("lang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("en")
                        .to_string();
                    let url = verified_tab.logical_url();
                    *verified_tab.detected_lang.borrow_mut() = Some(lang.clone());
                    this.maybe_trigger_auto_translate(&verified_tab, &lang, &url);
                }
                "translationFinished"
                    if this
                        .current_tab()
                        .is_some_and(|cur| Rc::ptr_eq(&cur, &verified_tab)) =>
                {
                    this.translate_popover.mark_translated();
                    this.toast(crate::i18n::tr("translate_status_done"));
                }
                _ => {}
            }
        });

    let weak_host_ipc = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_translator_host_listener(move |json_str| {
            let Some(this) = weak_host_ipc.upgrade() else {
                return;
            };
            let Ok(payload) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let msg_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match msg_type {
                "hostReady" => {
                    this.translator_host_ready.set(true);
                    let jobs: Vec<String> = this
                        .translator_pending_jobs
                        .borrow_mut()
                        .drain(..)
                        .collect();
                    if let Some(ref view) = *this.translator_view.borrow() {
                        for js in jobs {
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
                "jobDone" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let translations: Vec<String> = payload
                        .get("translations")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(view) = this
                        .translator_inflight_requests
                        .borrow_mut()
                        .remove(request_id)
                    {
                        let js = crate::browser::translator::build_batch_result_js(
                            request_id,
                            Some(&translations),
                            None,
                        );
                        view.evaluate_javascript(
                            &js,
                            Some(crate::browser::engine::IPC_WORLD),
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                }
                "jobError" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let err_msg = payload
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Bergamot WASM error");
                    this.translate_popover.show_download_error(err_msg);
                    if let Some(view) = this
                        .translator_inflight_requests
                        .borrow_mut()
                        .remove(request_id)
                    {
                        let js = crate::browser::translator::build_batch_result_js(
                            request_id,
                            None,
                            Some(err_msg),
                        );
                        view.evaluate_javascript(
                            &js,
                            Some(crate::browser::engine::IPC_WORLD),
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                }
                _ => {}
            }
        });

    let weak_reader_ipc = Rc::downgrade(inner);
    inner.engine.borrow().setup_reader_mode_listener(
        move |active, url, theme, font_size, is_private| {
            if let Some(this) = weak_reader_ipc.upgrade() {
                this.on_reader_mode_changed(active, url, theme, font_size, is_private);
            }
        },
    );

    let weak_action_ipc = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_action_listener(move |json_str| {
            let Some(this) = weak_action_ipc.upgrade() else {
                return;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let action = val.get("action").and_then(|v| v.as_str()).unwrap_or("");
            if action == "add_favorite" {
                let title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !title.is_empty() && !url.is_empty() {
                    let full_url = if !url.contains("://") {
                        format!("https://{url}")
                    } else {
                        url.to_string()
                    };
                    if crate::storage::database::BrowserDatabase::validate_http_url(&full_url)
                        .is_none()
                    {
                        log::warn!("SECURITY: Rejected non-http/https favorite URL: {full_url}");
                        return;
                    }
                    if let Err(err) = this.db.add_bookmark(
                        title,
                        &full_url,
                        Some(crate::storage::database::FAVORITES_FOLDER),
                    ) {
                        log::warn!("failed to add favorite bookmark: {err}");
                    } else {
                        this.toast(crate::i18n::tr("app.bookmark_added"));
                        this.library_changed();
                    }
                }
            } else if action == "delete_favorite" {
                let id = val.get("id").and_then(|v| v.as_i64());
                let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
                let mut deleted = false;
                if let Some(bookmark_id) = id {
                    if let Ok(count) = this.db.delete_favorite_bookmark(bookmark_id) {
                        if count > 0 {
                            deleted = true;
                        }
                    }
                }
                if !deleted && !url.is_empty() {
                    let trimmed = url.trim_end_matches('/');
                    let with_slash = format!("{trimmed}/");
                    let c1 = this.db.delete_favorite_bookmark_by_url(url).unwrap_or(0);
                    let c2 = this
                        .db
                        .delete_favorite_bookmark_by_url(trimmed)
                        .unwrap_or(0);
                    let c3 = this
                        .db
                        .delete_favorite_bookmark_by_url(&with_slash)
                        .unwrap_or(0);
                    if c1 > 0 || c2 > 0 || c3 > 0 {
                        deleted = true;
                    }
                }
                if deleted {
                    this.toast(crate::i18n::tr("app.bookmark_deleted"));
                    this.library_changed();
                }
            }
        });

    let weak_media_ipc = Rc::downgrade(inner);
    inner.engine.borrow().setup_media_listener(
        move |event, title, artist, url, position, dirty, is_private| {
            if let Some(this) = weak_media_ipc.upgrade() {
                if event == "form_state" {
                    if let Some(is_dirty) = dirty {
                        let logical_target = BrowserEngine::logical_url(url);
                        let tabs = this.tabs.borrow();
                        for tab in tabs.iter() {
                            let tab_url = tab.logical_url();
                            if tab_url == logical_target
                                || tab.view().and_then(|v| v.uri()).as_deref() == Some(url)
                            {
                                tab.has_dirty_form.set(is_dirty);
                                break;
                            }
                        }
                    }
                    return;
                }

                if let Some(pos) = position {
                    if pos > 0.0 {
                        let logical_target = BrowserEngine::logical_url(url);
                        let tabs = this.tabs.borrow();
                        for tab in tabs.iter() {
                            let tab_url = tab.logical_url();
                            if tab_url == logical_target
                                || tab.view().and_then(|v| v.uri()).as_deref() == Some(url)
                            {
                                tab.last_media_position.set(Some(pos));
                                break;
                            }
                        }
                    }
                }

                if let Some(ref mpris) = *this.mpris_controller.borrow() {
                    let status = match event {
                        "play" => mpris_server::PlaybackStatus::Playing,
                        "pause" => mpris_server::PlaybackStatus::Paused,
                        _ => mpris_server::PlaybackStatus::Stopped,
                    };
                    if is_private || this.is_private_mode.get() {
                        mpris.update_playback(status, "Private Media", "", "");
                    } else {
                        mpris.update_playback(status, title, artist, url);
                    }
                }
            }
        },
    );

    // Load & apply saved theme setting
    let saved_theme = inner
        .db
        .get_setting("theme")
        .unwrap_or(None)
        .unwrap_or_else(|| "dark".to_string());
    inner.apply_theme_setting(&saved_theme);

    // Load & apply saved GTK interface style mode (takeweb by default)
    let saved_gtk_theme_mode = inner
        .db
        .get_setting("gtk_theme_mode")
        .unwrap_or(None)
        .unwrap_or_else(|| "takeweb".to_string());
    inner.apply_gtk_theme_mode(&saved_gtk_theme_mode);

    let weak_theme = Rc::downgrade(inner);
    adw::StyleManager::default().connect_dark_notify(move |mgr| {
        if let Some(this) = weak_theme.upgrade() {
            let saved = this
                .db
                .get_setting("theme")
                .ok()
                .flatten()
                .unwrap_or_else(|| "dark".to_string());
            if saved == "system" || saved == "auto" {
                this.sync_theme_classes(mgr.is_dark());
            }
        }
    });

    // Load and apply persisted browser settings
    if let Ok(Some(v)) = inner.db.get_setting("omnibox_suggestions") {
        inner.omnibox_suggestions_enabled.set(v != "false");
    }
    if let Ok(Some(v)) = inner.db.get_setting("open_tabs_related") {
        inner.open_tabs_related.set(v != "false");
    }
    if !inner.is_app_mode.get() {
        if let Ok(Some(v)) = inner.db.get_setting("sidebar_default_visible") {
            let show = v != "false";
            inner.sidebar_default_visible.set(show);
            super::menu::set_sidebar_visible(&inner.split_view, show);
        }
    }
    if let Ok(Some(v)) = inner.db.get_setting("close_window_with_last_tab") {
        inner.close_window_with_last_tab.set(v != "false");
    }
    if let Ok(Some(dir)) = inner.db.get_setting("download_dir") {
        inner
            .download_manager
            .set_download_dir(Some(std::path::PathBuf::from(dir)));
    }
    if let Ok(Some(ask)) = inner.db.get_setting("ask_download_location") {
        inner.download_manager.set_ask_destination(ask == "true");
    }

    // Apply WebKit engine settings
    {
        let engine = inner.engine.borrow();
        if let Ok(Some(v)) = inner.db.get_setting("hardware_acceleration") {
            engine.set_hardware_acceleration(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("smooth_scrolling") {
            engine.set_smooth_scrolling(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("enable_javascript") {
            engine.set_javascript_enabled(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("block_autoplay") {
            engine.set_block_autoplay(v == "true");
        }
        if let Ok(Some(v)) = inner.db.get_setting("webrtc_protection") {
            engine.set_webrtc_protection(v == "true");
        }
        if let Ok(Some(v)) = inner.db.get_setting("shield_adblock") {
            engine.set_adblock_enabled(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("shield_fingerprint") {
            engine.set_anti_fingerprint(v != "false");
        }
        let strict_fp = match inner.db.get_setting("shield_strict_fingerprint") {
            Ok(Some(v)) => v == "true",
            _ => matches!(
                inner
                    .db
                    .get_setting("privacy_level")
                    .ok()
                    .flatten()
                    .as_deref(),
                Some("3") | Some("4")
            ),
        };
        engine.set_strict_fingerprint(strict_fp);
        if let Ok(Some(v)) = inner.db.get_setting("shield_standardize_language") {
            engine.set_standardize_language(v == "true");
        }
        if let Ok(Some(v)) = inner.db.get_setting("shield_itp") {
            engine.set_itp_enabled(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("shield_https_only") {
            engine.set_https_only(v != "false");
        }
        if let Ok(Some(v)) = inner.db.get_setting("cookie_policy") {
            engine.set_cookie_policy(&v);
        }
    }

    {
        let weak_max = Rc::downgrade(inner);
        inner.window.connect_maximized_notify(move |_| {
            if let Some(this) = weak_max.upgrade() {
                this.notify_active_webview_resized();
            }
        });

        let weak_fs = Rc::downgrade(inner);
        inner.window.connect_fullscreened_notify(move |_| {
            if let Some(this) = weak_fs.upgrade() {
                this.notify_active_webview_resized();
            }
        });

        let weak_w = Rc::downgrade(inner);
        inner.window.connect_default_width_notify(move |_| {
            let w = weak_w.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = w.upgrade() {
                    this.sync_letterboxing_for_all_tabs();
                }
            });
        });

        let weak_h = Rc::downgrade(inner);
        inner.window.connect_default_height_notify(move |_| {
            let w = weak_h.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = w.upgrade() {
                    this.sync_letterboxing_for_all_tabs();
                }
            });
        });

        let weak_sb = Rc::downgrade(inner);
        inner.split_view.connect_show_sidebar_notify(move |_| {
            let w = weak_sb.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = w.upgrade() {
                    this.sync_letterboxing_for_all_tabs();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::website_data_matches_domain;

    #[test]
    fn website_data_domain_matching_avoids_substring_collateral() {
        assert!(website_data_matches_domain("x.com", "x.com"));
        assert!(website_data_matches_domain("api.x.com", "x.com"));
        assert!(website_data_matches_domain("www.x.com", "x.com"));
        assert!(website_data_matches_domain(".x.com", "x.com"));
        assert!(website_data_matches_domain(
            "example.com",
            "sub.example.com"
        ));

        // Must NEVER wipe unrelated domains sharing a substring!
        assert!(!website_data_matches_domain("netflix.com", "x.com"));
        assert!(!website_data_matches_domain("firefox.com", "x.com"));
        assert!(!website_data_matches_domain("dropbox.com", "x.com"));
        assert!(!website_data_matches_domain("yandex.com", "x.com"));
        assert!(!website_data_matches_domain(
            "notexample.com",
            "example.com"
        ));
        assert!(!website_data_matches_domain("com", "example.com"));
        assert!(!website_data_matches_domain("", "example.com"));
    }
}
