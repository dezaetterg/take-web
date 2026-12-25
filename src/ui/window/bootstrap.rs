use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gtk4::prelude::*;
use libadwaita as adw;

use super::{
    listeners, BrowserHeaderBar, DownloadsPopover, Inner, LIVE_WINDOWS, MPRIS_ACTIVE_WINDOW,
    WELCOME_URL,
};
use crate::browser::session_manager::SessionManager;
use crate::browser::{BrowserEngine, DownloadManager};
use crate::storage::BrowserDatabase;

pub(super) fn build_startup_privacy_config(
    db: &BrowserDatabase,
    settings: &HashMap<String, String>,
) -> (crate::browser::engine::StartupPrivacyConfig, bool, bool) {
    let strict_fp = match settings
        .get("shield_strict_fingerprint")
        .map(|s| s.as_str())
    {
        Some(val) => val == "true",
        None => matches!(
            settings.get("privacy_level").map(|s| s.as_str()),
            Some("3") | Some("4")
        ),
    };
    let letterboxing_enabled = match settings.get("shield_letterboxing").map(|s| s.as_str()) {
        Some(val) => val == "true",
        None => strict_fp,
    };
    let standardize_language_enabled = settings
        .get("shield_standardize_language")
        .map(|v| v == "true")
        .unwrap_or(false);
    let is_ru_ui = !standardize_language_enabled
        && crate::i18n::current_language() == crate::i18n::UiLanguage::Ru;
    let enabled_filter_lists: Vec<takeweb_privacy::filter_lists::FilterListId> =
        takeweb_privacy::filter_lists::FilterListId::ALL
            .iter()
            .copied()
            .filter(|id| {
                settings
                    .get(id.setting_key())
                    .map(|v| v != "false")
                    .unwrap_or_else(|| id.default_enabled(is_ru_ui))
            })
            .collect();
    let adblock_auto_update = settings
        .get("adblock_auto_update")
        .map(|v| v == "true")
        .unwrap_or(false);
    let startup_privacy = crate::browser::engine::StartupPrivacyConfig {
        adblock_enabled: settings
            .get("shield_adblock")
            .map(|v| v != "false")
            .unwrap_or(true),
        anti_fp_enabled: settings
            .get("shield_fingerprint")
            .map(|v| v != "false")
            .unwrap_or(true),
        strict_fp_enabled: strict_fp,
        standardize_language_enabled,
        itp_enabled: settings
            .get("shield_itp")
            .map(|v| v != "false")
            .unwrap_or(true),
        https_only_enabled: settings
            .get("shield_https_only")
            .map(|v| v != "false")
            .unwrap_or(true),
        cookie_policy: settings
            .get("cookie_policy")
            .cloned()
            .unwrap_or_else(|| "no_third_party".to_string()),
        proxy_mode: settings
            .get("proxy_mode")
            .cloned()
            .unwrap_or_else(|| "default".to_string()),
        proxy_url: settings.get("proxy_url").cloned().unwrap_or_default(),
        exceptions: db.get_all_site_privacy_exceptions().unwrap_or_default(),
        enabled_filter_lists,
    };
    (startup_privacy, letterboxing_enabled, adblock_auto_update)
}

pub(super) fn wire_download_sessions(
    engine: &BrowserEngine,
    download_manager: &Rc<DownloadManager>,
    downloads_popover: &Rc<DownloadsPopover>,
    header: &BrowserHeaderBar,
) {
    let dl_popover_ui = Rc::clone(downloads_popover);
    let dl_header_ui = header.clone();
    download_manager.set_on_download_committed(move |is_private| {
        if dl_popover_ui.current_private_mode() == is_private {
            dl_header_ui.downloads_button.set_visible(true);
            dl_popover_ui.popup();
        }
    });

    let dl_mgr = Rc::clone(download_manager);
    engine
        .network_manager()
        .session()
        .connect_download_started(move |_session, download| {
            dl_mgr.handle_download(download, false);
        });

    let dl_mgr_eph = Rc::clone(download_manager);
    engine.set_on_ephemeral_session_created(move |session| {
        let mgr = Rc::clone(&dl_mgr_eph);
        session.connect_download_started(move |_session, download| {
            mgr.handle_download(download, true);
        });
    });
}

pub(super) fn wire_runtime_hooks(inner: &Rc<Inner>, tab_bar: &adw::TabBar, app: &adw::Application) {
    // Connect dynamic memory pressure tuning to the engine
    {
        let weak_engine = Rc::downgrade(inner);
        inner
            .memory_manager
            .set_on_low_memory_mode_changed(move |low| {
                if let Some(this) = weak_engine.upgrade() {
                    this.engine.borrow().update_memory_pressure_mode(low);
                }
            });
    }

    // Connect tab discarding callback to truly drop WebView and destroy child WebKitWebProcess
    {
        let weak_inner = Rc::downgrade(inner);
        inner.memory_manager.set_on_discard_tab(move |tab_id| {
            if let Some(this) = weak_inner.upgrade() {
                this.discard_tab(tab_id)
            } else {
                false
            }
        });
    }
    {
        let weak_tick = Rc::downgrade(inner);
        inner.memory_manager.set_on_tick(move || {
            if let Some(this) = weak_tick.upgrade() {
                this.enforce_max_live_tabs();
            }
        });
    }

    // Track focus when clicking left pane in Split View
    for tv in [&inner.normal_tab_view, &inner.private_tab_view] {
        let click_left = gtk4::GestureClick::new();
        click_left.set_propagation_phase(gtk4::PropagationPhase::Capture);
        click_left.set_button(0);
        let weak_left = Rc::downgrade(inner);
        click_left.connect_pressed(move |gesture, _, _, _| {
            gesture.set_state(gtk4::EventSequenceState::Denied);
            if let Some(this) = weak_left.upgrade() {
                if this.split.active.get() && this.split.focused.get() {
                    this.set_split_pane_focused(false);
                }
            }
        });
        tv.add_controller(click_left);
    }

    // Initialize MPRIS media playback controller
    let weak_mpris = Rc::downgrade(inner);
    MPRIS_ACTIVE_WINDOW.with(|w| {
        *w.borrow_mut() = Some(weak_mpris);
    });

    {
        let weak_focus = Rc::downgrade(inner);
        inner.window.connect_is_active_notify(move |win| {
            if win.is_active() {
                let weak = weak_focus.clone();
                MPRIS_ACTIVE_WINDOW.with(|w| {
                    *w.borrow_mut() = Some(weak);
                });
            }
        });
    }

    let mpris_controller = Arc::new(crate::browser::mpris::MprisController::new(move |cmd| {
        glib::idle_add_once(move || {
            MPRIS_ACTIVE_WINDOW.with(|w| {
                if let Some(ref weak) = *w.borrow() {
                    if let Some(this) = weak.upgrade() {
                        this.dispatch_media_command(cmd);
                    }
                }
            });
        });
    }));
    *inner.mpris_controller.borrow_mut() = Some(mpris_controller);

    LIVE_WINDOWS.with(|windows| {
        windows.borrow_mut().push(Rc::clone(inner));
    });
    {
        let weak_destroy = Rc::downgrade(inner);
        inner.window.connect_destroy(move |_| {
            let Some(destroyed) = weak_destroy.upgrade() else {
                return;
            };
            if let Some(id) = destroyed.reorder_refresh_source.borrow_mut().take() {
                id.remove();
            }
            if let Some(id) = destroyed.reclaim_source.borrow_mut().take() {
                id.remove();
            }
            if let Some(id) = destroyed
                .translator
                .normal_host
                .idle_source
                .borrow_mut()
                .take()
            {
                id.remove();
            }
            if let Some(id) = destroyed
                .translator
                .private_host
                .idle_source
                .borrow_mut()
                .take()
            {
                id.remove();
            }
            let next_active = LIVE_WINDOWS.with(|windows| {
                let mut list = windows.borrow_mut();
                list.retain(|w| !Rc::ptr_eq(w, &destroyed));
                list.last().map(Rc::downgrade)
            });
            MPRIS_ACTIVE_WINDOW.with(|slot| {
                let replace = slot
                    .borrow()
                    .as_ref()
                    .and_then(|w| w.upgrade())
                    .is_none_or(|cur| Rc::ptr_eq(&cur, &destroyed));
                if replace {
                    *slot.borrow_mut() = next_active;
                }
            });
        });
    }

    // Connect Reader Mode header button
    {
        let weak_reader = Rc::downgrade(inner);
        inner.header.reader_button.connect_clicked(move |_| {
            if let Some(this) = weak_reader.upgrade() {
                this.toggle_reader_mode();
            }
        });
    }

    // Connect Shield Popover and window-level listeners
    listeners::setup_window_listeners(inner, tab_bar, app);
}

/// Returns true only on a genuine first-run desktop launch (no CLI URL, private/app/test flags,
/// or explicit blank/restore startup preference, and `onboarding_completed != "true"`).
pub(crate) fn should_show_onboarding(
    has_explicit_target: bool,
    start_private: bool,
    is_test_suite: bool,
    is_app_mode: bool,
    startup_action: &str,
    onboarding_completed: Option<&str>,
    skip_env: bool,
) -> bool {
    !has_explicit_target
        && !start_private
        && !is_test_suite
        && !is_app_mode
        && !skip_env
        && startup_action != "blank"
        && startup_action != "restore"
        && onboarding_completed != Some("true")
}

pub(super) fn open_initial_tabs_and_timers(
    inner: &Rc<Inner>,
    start_urls: &[String],
    start_private: bool,
    is_empty: bool,
    is_test_suite: bool,
    had_crash: bool,
    adblock_auto_update: bool,
) {
    if !is_empty {
        let test_url = std::env::var("TAKEWEB_TEST_URL").ok();
        let target = start_urls.first().cloned().or(test_url.clone());
        let startup_action = inner
            .db
            .get_setting("startup_action")
            .unwrap_or(None)
            .unwrap_or_else(|| "startpage".to_string());

        if start_private {
            inner.session_guard.set_has_prompted(true);
            let private_urls: Vec<String> = if !start_urls.is_empty() {
                start_urls
                    .iter()
                    .map(|u| inner.engine.borrow().resolve_url_for(u))
                    .collect()
            } else if let Some(ref url) = test_url {
                vec![inner.engine.borrow().resolve_url_for(url)]
            } else {
                Vec::new()
            };
            inner.enter_private_browsing_with_urls(private_urls);
        } else {
            let onboarding_completed = inner.db.get_setting("onboarding_completed").unwrap_or(None);
            let skip_env = std::env::var_os("TAKEWEB_SKIP_ONBOARDING").is_some();
            let show_onboarding = should_show_onboarding(
                target.is_some(),
                start_private,
                is_test_suite,
                inner.is_app_mode.get(),
                &startup_action,
                onboarding_completed.as_deref(),
                skip_env,
            );
            let initial_url = match (target.as_deref(), is_test_suite, show_onboarding) {
                (Some(url), _, _) => inner.engine.borrow().resolve_url_for(url),
                (None, true, _) => "take://test-suite".to_string(),
                (None, false, true) => WELCOME_URL.to_string(),
                (None, false, false) => match startup_action.as_str() {
                    "blank" => "about:blank".to_string(),
                    _ => inner.effective_start_url(),
                },
            };
            inner.open_tab(&initial_url, None, true);
            if show_onboarding && initial_url == WELCOME_URL {
                super::set_sidebar_visible(&inner.split_view, false);
                inner.sync_tab_bar_visibility();
            }

            if start_urls.len() > 1 {
                for extra_url in &start_urls[1..] {
                    let resolved = inner.engine.borrow().resolve_url_for(extra_url);
                    inner.open_tab(&resolved, None, false);
                }
            }
        }

        inner.refresh_library();
        inner.refresh_tabs_and_groups();

        if std::env::var("TAKEWEB_TEST_CYCLE_TABS").is_ok() {
            let cycle_ms: u64 = std::env::var("TAKEWEB_TEST_CYCLE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|&ms| ms >= 100)
                .unwrap_or(1200);
            let inner_cycle = Rc::clone(inner);
            glib::timeout_add_seconds_local(2, move || {
                let idx = Rc::new(std::cell::Cell::new(0u32));
                let inner_step = Rc::clone(&inner_cycle);
                glib::timeout_add_local(std::time::Duration::from_millis(cycle_ms), move || {
                    let view = inner_step.tab_view();
                    let n = view.n_pages() as u32;
                    let current = idx.get();
                    if current >= n {
                        return glib::ControlFlow::Break;
                    }
                    let page = view.nth_page(current as i32);
                    view.set_selected_page(&page);
                    idx.set(current + 1);
                    if current + 1 >= n {
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
                glib::ControlFlow::Break
            });
        }

        let safe_mode = super::is_safe_mode();
        if !start_private
            && !safe_mode
            && target.is_none()
            && !is_test_suite
            && startup_action == "restore"
        {
            let session_path = SessionManager::default_session_path();
            if let Ok(Some(session)) = SessionManager::load_session(&session_path) {
                inner.restore_session(&session);
            }
        } else if !start_private && !safe_mode && had_crash && target.is_none() && !is_test_suite {
            inner.banners.restore.set_visible_revealed(true);
        }

        if !start_private {
            inner.save_current_session(false);
        }
    } else {
        if start_private {
            inner.session_guard.set_has_prompted(true);
            inner.enter_private_browsing();
        }
        inner.refresh_library();
        inner.refresh_tabs_and_groups();
    }

    // Pre-warm thumbnail rendering on first launch so the very first
    // transition to Tab Overview doesn't freeze the compositor.
    {
        let weak_warm = Rc::downgrade(inner);
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            if let Some(this) = weak_warm.upgrade() {
                if let Some(page) = this.tab_view().selected_page() {
                    page.invalidate_thumbnail();
                }
            }
        });
    }

    // Background AdBlock filter list auto-update (deferred 3-5m after startup, max once per 48h).
    let adblock_on_boot = inner.engine.borrow().is_adblock_enabled();
    if !is_test_suite
        && !super::is_safe_mode()
        && adblock_on_boot
        && adblock_auto_update
        && !start_private
    {
        let mut seed_bytes = [0u8; 8];
        let seed = if crate::privacy::anti_fingerprint::fill_csprng_bytes(&mut seed_bytes) {
            u64::from_le_bytes(seed_bytes)
        } else {
            0
        };
        let delay_secs = crate::browser::adblock_updater::compute_auto_update_delay_secs(seed);
        let weak_adblock = Rc::downgrade(inner);
        glib::timeout_add_seconds_local_once(delay_secs, move || {
            if let Some(this) = weak_adblock.upgrade() {
                if this.is_private_mode.get() || !this.engine.borrow().is_adblock_enabled() {
                    return;
                }
                let cache_root = crate::browser::adblock_updater::adblock_cache_root();
                if crate::browser::adblock_updater::should_auto_update(&cache_root, true) {
                    this.trigger_adblock_list_update(false);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::should_show_onboarding;

    #[test]
    fn onboarding_shows_only_on_clean_first_run() {
        assert!(should_show_onboarding(
            false,
            false,
            false,
            false,
            "startpage",
            None,
            false
        ));
        assert!(should_show_onboarding(
            false,
            false,
            false,
            false,
            "startpage",
            Some("false"),
            false
        ));
        assert!(!should_show_onboarding(
            false,
            false,
            false,
            false,
            "startpage",
            Some("true"),
            false
        ));
        assert!(!should_show_onboarding(
            true,
            false,
            false,
            false,
            "startpage",
            None,
            false
        ));
        assert!(!should_show_onboarding(
            false,
            true,
            false,
            false,
            "startpage",
            None,
            false
        ));
        assert!(!should_show_onboarding(
            false,
            false,
            true,
            false,
            "startpage",
            None,
            false
        ));
        assert!(!should_show_onboarding(
            false,
            false,
            false,
            true,
            "startpage",
            None,
            false
        ));
        assert!(!should_show_onboarding(
            false, false, false, false, "blank", None, false
        ));
        assert!(!should_show_onboarding(
            false, false, false, false, "restore", None, false
        ));
        assert!(!should_show_onboarding(
            false,
            false,
            false,
            false,
            "startpage",
            None,
            true
        ));
    }
}
