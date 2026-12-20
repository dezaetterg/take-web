use super::super::Inner;
use crate::privacy::session_guard::PrivateSessionGuard;
use gtk4::gdk::Key;
use gtk4::gio;
use gtk4::prelude::*;
use gtk4::EventControllerKey;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use webkit6::prelude::*;

pub(crate) fn is_high_risk_tls_error(errors: gio::TlsCertificateFlags) -> bool {
    errors.intersects(
        gio::TlsCertificateFlags::REVOKED
            | gio::TlsCertificateFlags::INSECURE
            | gio::TlsCertificateFlags::BAD_IDENTITY
            | gio::TlsCertificateFlags::EXPIRED
            | gio::TlsCertificateFlags::NOT_ACTIVATED
            | gio::TlsCertificateFlags::UNKNOWN_CA
            | gio::TlsCertificateFlags::GENERIC_ERROR,
    )
}

pub(super) fn connect_banners(inner: &Rc<Inner>) {
    // Connect restore banner actions (restore or dismiss crashed session)
    {
        let weak_restore = Rc::downgrade(inner);
        inner
            .banners
            .restore
            .primary_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_restore.upgrade() {
                    this.close_all_popovers();
                    this.banners.restore.set_visible_revealed(false);
                    let last_crashed = this.session.last_crashed.borrow_mut().take();
                    if let Some(session) = last_crashed {
                        if this.is_private_mode.get() {
                            this.exit_private_browsing();
                        }
                        this.restore_session(&session);
                        this.toast(crate::i18n::tr("app.session_restored"));
                    }
                }
            });
    }
    {
        let weak_dismiss = Rc::downgrade(inner);
        inner
            .banners
            .restore
            .dismiss_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_dismiss.upgrade() {
                    this.close_all_popovers();
                    this.banners.restore.set_visible_revealed(false);
                    let _ = this.session.last_crashed.borrow_mut().take();
                    let has_tabs = !this.snapshot_open_tabs().is_empty();
                    this.save_current_session(!has_tabs);
                }
            });
    }

    // Connect crash banner reload button
    {
        let weak_crash = Rc::downgrade(inner);
        inner.banners.crash.connect_button_clicked(move |banner| {
            if let Some(this) = weak_crash.upgrade() {
                banner.set_revealed(false);
                banner.set_visible(false);
                if let Some(tab) = this.current_tab() {
                    tab.clear_crashed();
                    let logical = tab.logical_url();
                    if !tab.is_private {
                        log::info!(
                            "Reloading crashed tab #{} ({})",
                            tab.id,
                            crate::browser::network::sanitize_url_for_log(&logical)
                        );
                    } else {
                        log::info!("Reloading crashed private tab #{}", tab.id);
                    }
                    if let Some(view) = tab.view() {
                        let https_only = {
                            let engine = this.engine.borrow();
                            engine.apply_settings_for_uri(&view, &logical);
                            engine.is_https_only()
                        };
                        if view
                            .uri()
                            .as_deref()
                            .is_none_or(|u| u.is_empty() || u == "about:blank")
                            && !logical.is_empty()
                        {
                            tab.load_url(&logical, https_only);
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
            .banners
            .fb_compat
            .primary_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_fb.upgrade() {
                    this.banners.fb_compat.set_visible_revealed(false);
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
            .banners
            .fb_compat
            .dismiss_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_fb_dismiss.upgrade() {
                    this.banners.fb_compat_dismissed.set(true);
                    this.banners.fb_compat.set_visible_revealed(false);
                    if !this.is_private_mode.get() {
                        if let Err(e) = this.db.set_setting("fb_compat_dismissed", "1") {
                            log::warn!("failed to persist fb_compat_dismissed: {e}");
                        }
                    }
                }
            });
    }

    // Connect TLS certificate warning banner actions (allow for session or go back)
    {
        let weak_tls_allow = Rc::downgrade(inner);
        inner
            .banners
            .tls_error
            .primary_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_tls_allow.upgrade() {
                    if let Some(view) = this.active_pending_tls_view() {
                        if let Some(pending) = this.peek_pending_tls_error(&view) {
                            if is_high_risk_tls_error(pending.errors) {
                                let title = crate::i18n::tr_fmt(
                                    "app.tls_high_risk_title",
                                    &[("host", &pending.host)],
                                );
                                let reason =
                                    crate::browser::error_page::tls_error_reason(pending.errors);
                                let body = crate::i18n::tr_fmt(
                                    "app.tls_high_risk_body",
                                    &[("host", &pending.host), ("reason", &reason)],
                                );
                                let dialog = adw::AlertDialog::new(Some(&title), Some(&body));
                                dialog
                                    .add_response("cancel", crate::i18n::tr("private_lock.cancel"));
                                dialog.add_response(
                                    "confirm",
                                    crate::i18n::tr("app.tls_high_risk_confirm"),
                                );
                                dialog.set_response_appearance(
                                    "confirm",
                                    adw::ResponseAppearance::Destructive,
                                );
                                dialog.set_default_response(Some("cancel"));
                                dialog.set_close_response("cancel");

                                let weak_inner = Rc::downgrade(&this);
                                let weak_view = view.downgrade();
                                let expected_host = pending.host.clone();
                                let expected_uri = pending.failing_uri.clone();
                                *this.banners.active_tls_dialog.borrow_mut() =
                                    Some(dialog.downgrade());
                                dialog.connect_response(None, move |_, response| {
                                    if let Some(inner) = weak_inner.upgrade() {
                                        *inner.banners.active_tls_dialog.borrow_mut() = None;
                                        if response == "confirm" {
                                            if let Some(live_view) = weak_view.upgrade() {
                                                let view_is_private = live_view
                                                    .network_session()
                                                    .is_some_and(|s| s.is_ephemeral());
                                                let mode_ok = view_is_private
                                                    == inner.is_private_mode.get()
                                                    && !(view_is_private
                                                        && inner.session_guard.is_locked());
                                                let matches_pending = inner
                                                    .peek_pending_tls_error(&live_view)
                                                    .is_some_and(|cur| {
                                                        cur.host == expected_host
                                                            && cur.failing_uri == expected_uri
                                                    });
                                                if mode_ok && matches_pending {
                                                    if let Some(taken) =
                                                        inner.take_pending_tls_error(&live_view)
                                                    {
                                                        if let Some(session) =
                                                            live_view.network_session()
                                                        {
                                                            session.allow_tls_certificate_for_host(
                                                                &taken.certificate,
                                                                &taken.host,
                                                            );
                                                        }
                                                        live_view.load_uri(&taken.failing_uri);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                                dialog.present(Some(&this.window));
                            } else if let Some(taken) = this.take_pending_tls_error(&view) {
                                if let Some(session) = view.network_session() {
                                    session.allow_tls_certificate_for_host(
                                        &taken.certificate,
                                        &taken.host,
                                    );
                                }
                                view.load_uri(&taken.failing_uri);
                            }
                        }
                    } else {
                        this.banners.tls_error.set_visible_revealed(false);
                    }
                }
            });
    }
    {
        let weak_tls_back = Rc::downgrade(inner);
        inner
            .banners
            .tls_error
            .dismiss_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_tls_back.upgrade() {
                    if let Some(view) = this.active_pending_tls_view() {
                        this.clear_pending_tls_error(&view);
                        if view.can_go_back() {
                            view.go_back();
                        }
                    } else {
                        this.banners.tls_error.set_visible_revealed(false);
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
        inner.wire_tab_overview_signals(&inner.overview.overview.borrow());

        let weak_normal = Rc::downgrade(inner);
        inner
            .overview
            .dock
            .normal_tabs_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_normal.upgrade() {
                    this.exit_private_browsing();
                }
            });

        let weak_priv = Rc::downgrade(inner);
        inner
            .overview
            .dock
            .private_tabs_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_priv.upgrade() {
                    this.enter_private_browsing();
                }
            });

        let weak_new_tab = Rc::downgrade(inner);
        inner
            .overview
            .dock
            .new_tab_button
            .connect_clicked(move |_| {
                if let Some(this) = weak_new_tab.upgrade() {
                    this.overview.overview.borrow().set_open(false);
                    this.open_user_tab();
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

    // Debounced window deactivation check: closes floating popovers when switching apps via Dock
    // without dismissing newly mapped Wayland popovers during their brief transient focus handoff.
    let active_dismiss_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let weak_active = Rc::downgrade(inner);
    inner.window.connect_is_active_notify(move |win| {
        if let Some(id) = active_dismiss_timer.borrow_mut().take() {
            id.remove();
        }
        if !win.is_active() {
            let weak = weak_active.clone();
            let timer_slot = Rc::clone(&active_dismiss_timer);
            let id = glib::timeout_add_local_once(Duration::from_millis(120), move || {
                *timer_slot.borrow_mut() = None;
                if let Some(this) = weak.upgrade() {
                    if !this.window.is_active() {
                        this.close_all_popovers();
                    }
                }
            });
            *active_dismiss_timer.borrow_mut() = Some(id);
        }
    });

    // Window sizing & sidebar notifications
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
            if let Some(this) = weak_sb.upgrade() {
                this.sync_tab_bar_visibility();
            }
            let w = weak_sb.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = w.upgrade() {
                    this.sync_letterboxing_for_all_tabs();
                }
            });
        });

        let weak_paned = Rc::downgrade(inner);
        inner.split.paned.connect_position_notify(move |_| {
            let w = weak_paned.clone();
            glib::idle_add_local_once(move || {
                if let Some(this) = w.upgrade() {
                    if this.split.active.get() {
                        this.sync_letterboxing_for_all_tabs();
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::is_high_risk_tls_error;
    use gtk4::gio;

    #[test]
    fn high_risk_tls_error_flags() {
        assert!(is_high_risk_tls_error(gio::TlsCertificateFlags::REVOKED));
        assert!(is_high_risk_tls_error(gio::TlsCertificateFlags::INSECURE));
        assert!(is_high_risk_tls_error(
            gio::TlsCertificateFlags::BAD_IDENTITY
        ));
        assert!(is_high_risk_tls_error(gio::TlsCertificateFlags::EXPIRED));
        assert!(is_high_risk_tls_error(
            gio::TlsCertificateFlags::NOT_ACTIVATED
        ));
        assert!(is_high_risk_tls_error(gio::TlsCertificateFlags::UNKNOWN_CA));
        assert!(is_high_risk_tls_error(
            gio::TlsCertificateFlags::GENERIC_ERROR
        ));
        assert!(!is_high_risk_tls_error(gio::TlsCertificateFlags::empty()));
    }
}
