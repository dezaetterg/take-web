use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{set_sidebar_visible, BrowserTab, Inner, WELCOME_URL};
use super::privacy_presets::PrivacyPresetLevel;

/// Setting keys that the first-run `take://welcome` page is allowed to mutate.
pub(crate) const WELCOME_ALLOWED_WEB_KEYS: &[&str] = &[
    "ui_language",
    "default_search_engine",
    "privacy_level",
    "privacy_preset",
    "shield_adblock",
    "adblock_auto_update",
    "shield_https_only",
    "shield_fingerprint",
    "shield_strict_fingerprint",
    "shield_letterboxing",
    "shield_standardize_language",
    "shield_itp",
    "cookie_policy",
    "block_autoplay",
    "webrtc_protection",
    "enable_javascript",
    "theme",
    "gtk_theme_mode",
    "adaptive_chrome_color",
    "tab_bar_mode",
    "sidebar_default_visible",
    "hardware_acceleration",
    "smooth_scrolling",
    "onboarding_completed",
];

const BOOLEAN_SETTING_KEYS: &[&str] = &[
    "omnibox_suggestions",
    "open_tabs_related",
    "close_window_with_last_tab",
    "tab_sleep_enabled",
    "sidebar_default_visible",
    "ask_download_location",
    "hardware_acceleration",
    "smooth_scrolling",
    "enable_javascript",
    "block_autoplay",
    "webrtc_protection",
    "shield_adblock",
    "shield_fingerprint",
    "shield_strict_fingerprint",
    "shield_letterboxing",
    "shield_standardize_language",
    "shield_itp",
    "shield_https_only",
    "disable_jit",
    "adblock_auto_update",
    "adblock_list_easylist",
    "adblock_list_easyprivacy",
    "adblock_list_peterlowe",
    "adblock_list_ublock",
    "adblock_list_ruadlist",
];

pub(crate) fn validate_boolean_setting(key: &str, value: &str) -> Result<(), &'static str> {
    if BOOLEAN_SETTING_KEYS.contains(&key) && value != "true" && value != "false" {
        return Err("boolean setting must be 'true' or 'false'");
    }
    Ok(())
}

pub(crate) fn validate_numeric_setting(key: &str, value: &str) -> Result<(), &'static str> {
    if key == "default_zoom" {
        let zoom: f64 = value.parse().map_err(|_| "default_zoom must be a number")?;
        if !zoom.is_finite() || !(30.0..=300.0).contains(&zoom) {
            return Err("default_zoom must be between 30 and 300");
        }
    }
    Ok(())
}

pub(crate) fn validate_enum_setting(key: &str, value: &str) -> Result<(), &'static str> {
    let allowed: Option<&[&str]> = match key {
        "ui_language" => Some(&["auto", "en", "ru"]),
        "theme" => Some(&["system", "light", "dark"]),
        "gtk_theme_mode" => Some(&["takeweb", "system"]),
        "adaptive_chrome_color" => Some(&["full", "tinted", "off"]),
        "cookie_policy" => Some(&["always", "no_third_party", "never"]),
        "proxy_mode" => Some(&["default", "none", "custom"]),
        "startup_action" => Some(&["startpage", "restore", "blank"]),
        "tab_sleep_timeout_mins" => Some(&["5", "15", "30", "60"]),
        "privacy_level" => Some(&["1", "2", "3", "4", "custom"]),
        "default_search_engine" => Some(&[
            "duckduckgo",
            "brave",
            "startpage",
            "ecosia",
            "qwant",
            "custom",
        ]),
        _ => None,
    };
    if let Some(valid) = allowed {
        if !valid.contains(&value) {
            return Err("invalid enum setting value");
        }
    }
    Ok(())
}

pub(crate) fn validate_custom_search_engine_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("invalid characters or length");
    }
    let probe = trimmed.replace("%s", "query");
    crate::storage::BrowserDatabase::validate_http_url(&probe)
        .ok_or("must be a valid http(s) URL")?;
    Ok(trimmed.to_string())
}

pub(crate) fn validate_custom_start_page_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.eq_ignore_ascii_case("take://start") {
        return Ok("take://start".to_string());
    }
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return Ok("about:blank".to_string());
    }
    if trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("invalid characters or length");
    }
    crate::storage::BrowserDatabase::validate_http_url(trimmed)
        .ok_or("must be take://start, about:blank, or a valid http(s) URL")?;
    Ok(trimmed.to_string())
}

impl Inner {
    pub(crate) fn collect_enabled_filter_lists(
        &self,
    ) -> Vec<takeweb_privacy::filter_lists::FilterListId> {
        let all = self.db.get_all_settings().unwrap_or_default();
        let standardize_lang = all
            .get("shield_standardize_language")
            .map(|v| v == "true")
            .unwrap_or_else(|| self.engine.borrow().is_standardize_language_enabled());
        let is_ru =
            !standardize_lang && crate::i18n::current_language() == crate::i18n::UiLanguage::Ru;
        takeweb_privacy::filter_lists::FilterListId::ALL
            .iter()
            .copied()
            .filter(|id| {
                all.get(id.setting_key())
                    .map(|v| v != "false")
                    .unwrap_or_else(|| id.default_enabled(is_ru))
            })
            .collect()
    }

    pub(crate) fn sync_enabled_filter_lists(self: &Rc<Self>, only_if_changed: bool) {
        let lists = self.collect_enabled_filter_lists();
        if only_if_changed && lists == self.engine.borrow().enabled_filter_lists() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.engine.borrow().set_enabled_filter_lists(
            lists,
            Some(move || {
                if let Some(this) = weak.upgrade() {
                    this.refresh_settings_pages();
                }
            }),
        );
    }

    fn toast_settings_or_window(&self, message: &str) {
        if let Some(ref sw) = *self.settings_window.borrow() {
            sw.show_toast(message);
        } else {
            self.toast(message);
        }
    }

    pub(crate) fn trigger_adblock_list_update(self: &Rc<Self>, manual: bool) {
        let enabled = self.collect_enabled_filter_lists();
        if enabled.is_empty() {
            return;
        }
        {
            let eng = self.engine.borrow();
            if eng.is_adblock_updating() {
                return;
            }
            eng.set_adblock_updating(true);
        }
        self.refresh_settings_pages();

        let weak = Rc::downgrade(self);
        let cache_root = crate::browser::adblock_updater::adblock_cache_root();
        glib::spawn_future_local(async move {
            let res =
                crate::browser::adblock_updater::update_enabled_lists(&cache_root, &enabled).await;
            if let Some(this) = weak.upgrade() {
                match res {
                    Ok(updated) => {
                        log::info!("adblock_updater: updated {updated} filter list(s)");
                        let weak_done = Rc::downgrade(&this);
                        this.engine
                            .borrow()
                            .reload_adblock_engine_async(Some(move || {
                                if let Some(inner) = weak_done.upgrade() {
                                    inner.engine.borrow().set_adblock_updating(false);
                                    inner.refresh_settings_pages();
                                    if manual {
                                        inner.toast_settings_or_window(crate::i18n::tr(
                                            "settings.filter_lists_updated_toast",
                                        ));
                                    }
                                }
                            }));
                    }
                    Err(err) => {
                        this.engine.borrow().set_adblock_updating(false);
                        this.refresh_settings_pages();
                        if manual {
                            log::warn!("adblock_updater: manual update failed: {err}");
                            this.toast_settings_or_window(crate::i18n::tr(
                                "settings.filter_lists_update_failed_toast",
                            ));
                        } else {
                            log::debug!("adblock_updater: background update skipped/failed: {err}");
                        }
                    }
                }
            }
        });
    }

    pub(crate) fn sync_site_exceptions_to_engine<F: FnOnce() + 'static>(&self, on_done: Option<F>) {
        let exceptions = self
            .db
            .get_all_site_privacy_exceptions()
            .unwrap_or_default();
        self.engine
            .borrow()
            .sync_site_privacy_exceptions(&exceptions, on_done);
        self.reapply_tab_settings();
    }

    pub(crate) fn reapply_tab_settings(&self) {
        let eng = self.engine.borrow();
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            if let Some(view) = tab.view() {
                eng.apply_settings_for_uri(&view, &logical);
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let logical = crate::browser::BrowserEngine::logical_url(&uri);
            eng.apply_settings_for_uri(view, &logical);
        }
        drop(eng);
        self.sync_letterboxing_for_all_tabs();
    }

    fn effective_letterboxing_bounds(&self, tab: &BrowserTab) -> (i32, i32) {
        let cw = tab.container.width();
        let ch = tab.container.height();
        let tab_view = self.tab_view();
        let tv_w = tab_view.width();
        let tv_h = tab_view.height();
        let avail_w = if cw > 0 {
            cw
        } else if tv_w > 0 {
            tv_w
        } else {
            self.split.paned.width()
        };
        let avail_h = if ch > 0 {
            ch
        } else if tv_h > 0 {
            tv_h
        } else {
            self.split.paned.height()
        };
        (avail_w, avail_h)
    }

    pub(crate) fn sync_letterboxing_for_tab(&self, tab: &BrowserTab, target_url: Option<&str>) {
        let enabled = self.prefs.letterboxing_enabled.get();
        let (avail_w, avail_h) = self.effective_letterboxing_bounds(tab);
        let url = target_url
            .map(str::to_string)
            .unwrap_or_else(|| tab.logical_url());
        let fp_disabled = self
            .engine
            .borrow()
            .is_fingerprint_disabled_for_url_with_privacy(&url, tab.is_private);
        tab.apply_letterboxing_for_url(&url, enabled && !fp_disabled, avail_w, avail_h);
    }

    pub(crate) fn sync_letterboxing_for_all_tabs(&self) {
        let enabled = self.prefs.letterboxing_enabled.get();
        let eng = self.engine.borrow();
        let tab_view = self.tab_view();
        let tv_w = tab_view.width();
        let tv_h = tab_view.height();
        let paned_w = self.split.paned.width();
        let paned_h = self.split.paned.height();
        for tab in self.tabs.borrow().iter() {
            let cw = tab.container.width();
            let ch = tab.container.height();
            let avail_w = if cw > 0 {
                cw
            } else if tv_w > 0 {
                tv_w
            } else {
                paned_w
            };
            let avail_h = if ch > 0 {
                ch
            } else if tv_h > 0 {
                tv_h
            } else {
                paned_h
            };
            let logical = tab.logical_url();
            let fp_disabled =
                eng.is_fingerprint_disabled_for_url_with_privacy(&logical, tab.is_private);
            tab.apply_letterboxing_for_url(&logical, enabled && !fp_disabled, avail_w, avail_h);
        }
        self.sync_letterboxing_for_split_view(None);
    }

    pub(crate) fn on_setting_changed(self: &Rc<Self>, key: &str, value: &str) {
        if !WELCOME_ALLOWED_WEB_KEYS.contains(&key) {
            log::warn!("Blocked web settingsChange IPC for restricted key: {key}");
            return;
        }
        let _ = self.apply_setting(key, value);
    }

    pub(crate) fn set_site_privacy_exception_direct(
        self: &Rc<Self>,
        domain: &str,
        disable_adblock: bool,
        disable_fingerprint: bool,
    ) -> Result<(), String> {
        self.db
            .set_site_privacy_exception(domain, disable_adblock, disable_fingerprint)
            .map_err(|e| {
                log::warn!("Failed to update site privacy exception: {e}");
                e.to_string()
            })?;
        self.sync_site_exceptions_to_engine(None::<fn()>);
        self.refresh_settings_pages();
        self.sync_chrome();
        Ok(())
    }

    pub(crate) fn apply_privacy_preset(self: &Rc<Self>, level: PrivacyPresetLevel) {
        let state = level.state();
        for (k, v) in state.to_kv_pairs() {
            let _ = self.db.set_setting(k, &v);
        }
        let _ = self.db.set_setting("privacy_level", level.as_str());

        {
            let eng = self.engine.borrow();
            eng.set_adblock_enabled(state.shield_adblock);
            eng.set_https_only(state.shield_https_only);
            eng.set_anti_fingerprint(state.shield_fingerprint);
            eng.set_strict_fingerprint(state.shield_strict_fingerprint);
            eng.set_standardize_language(state.shield_standardize_language);
            eng.set_itp_enabled(state.shield_itp);
            eng.set_cookie_policy(&state.cookie_policy);
            eng.set_block_autoplay(state.block_autoplay);
            eng.set_webrtc_protection(state.webrtc_protection);
            eng.set_javascript_enabled(state.enable_javascript);
        }
        self.prefs
            .letterboxing_enabled
            .set(state.shield_letterboxing);
        self.sync_enabled_filter_lists(true);
        self.reapply_tab_settings();
        if self.shield_popover.popover().is_visible() {
            self.refresh_shield_popover();
        }
        self.refresh_settings_pages();
        log::info!("Privacy preset applied: {}", level.as_str());
    }

    pub(crate) fn perform_clear_history(&self) -> Result<(), String> {
        self.db
            .clear_history_and_rotate_backups(self.db_path.as_deref())
            .map_err(|e| e.to_string())?;
        crate::browser::favicon::FaviconManager::global().clear_all();
        self.engine
            .borrow()
            .network_manager()
            .clear_history_traces();
        self.refresh_library();
        Ok(())
    }

    pub(crate) fn apply_setting(self: &Rc<Self>, key: &str, value: &str) -> Result<(), String> {
        if key == "download_dir" {
            log::debug!("Setting updated: download_dir");
        } else {
            log::debug!("Setting updated: {key} = {value}");
        }

        let is_known_key = matches!(
            key,
            "clear_history"
                | "clear_site_data"
                | "clear_tracker_stats"
                | "clear_site_permissions"
                | "clear_cache"
                | "check_updates"
                | "theme"
                | "gtk_theme_mode"
                | "default_zoom"
                | "omnibox_suggestions"
                | "open_tabs_related"
                | "close_window_with_last_tab"
                | "tab_sleep_enabled"
                | "tab_sleep_timeout_mins"
                | "sidebar_default_visible"
                | "tab_bar_mode"
                | "download_dir"
                | "choose_download_dir"
                | "ask_download_location"
                | "hardware_acceleration"
                | "smooth_scrolling"
                | "enable_javascript"
                | "block_autoplay"
                | "webrtc_protection"
                | "shield_adblock"
                | "shield_fingerprint"
                | "shield_strict_fingerprint"
                | "shield_letterboxing"
                | "shield_standardize_language"
                | "shield_itp"
                | "shield_https_only"
                | "adblock_list_easylist"
                | "adblock_list_easyprivacy"
                | "adblock_list_peterlowe"
                | "adblock_list_ublock"
                | "adblock_list_ruadlist"
                | "adblock_auto_update"
                | "update_adblock_lists"
                | "cookie_policy"
                | "proxy_mode"
                | "proxy_url"
                | "disable_jit"
                | "default_search_engine"
                | "custom_search_engine_url"
                | "startup_action"
                | "custom_start_page_url"
                | "privacy_level"
                | "privacy_preset"
                | "ui_language"
                | "graphics_backend"
                | "delete_bergamot_model"
                | "delete_all_bergamot_models"
                | "set_site_privacy_exception"
                | "onboarding_completed"
        );
        if !is_known_key {
            log::warn!("Rejected unknown setting key: {key}");
            return Err(format!("unknown setting key: {key}"));
        }

        if let Err(reason) = validate_boolean_setting(key, value)
            .and_then(|_| validate_numeric_setting(key, value))
            .and_then(|_| validate_enum_setting(key, value))
        {
            log::warn!("Rejected invalid setting value for {key}: {value}");
            return Err(format!("{reason}: {key}"));
        }

        if key == "privacy_preset" {
            let level = PrivacyPresetLevel::from_str_setting(value)
                .ok_or_else(|| format!("invalid privacy_preset: {value}"))?;
            self.apply_privacy_preset(level);
            return Ok(());
        }

        if key == "onboarding_completed" {
            let _ = self.db.set_setting("onboarding_completed", "true");
            if value == "finish" || value == "skip" {
                let target_url = self.effective_start_url();
                let navigate_tab = |tab: &Rc<BrowserTab>| {
                    if let Some(view) = tab.view() {
                        self.engine
                            .borrow()
                            .apply_settings_for_uri(&view, &target_url);
                    }
                    self.sync_letterboxing_for_tab(tab, Some(&target_url));
                    tab.load_url(&target_url, false);
                };
                let mut navigated = false;
                if let Some(tab) = self.current_tab() {
                    if tab.logical_url().starts_with(WELCOME_URL) {
                        navigate_tab(&tab);
                        navigated = true;
                    }
                }
                if !navigated {
                    if let Some(welcome_tab) = self
                        .tabs
                        .borrow()
                        .iter()
                        .find(|t| t.logical_url().starts_with(WELCOME_URL))
                        .cloned()
                    {
                        navigate_tab(&welcome_tab);
                    }
                }
                set_sidebar_visible(&self.split_view, self.prefs.sidebar_default_visible.get());
                self.sync_tab_bar_visibility();
            }
            return Ok(());
        }

        if key == "choose_download_dir" {
            self.open_download_dir_picker();
            return Ok(());
        }

        if key == "download_dir" {
            let path = std::path::PathBuf::from(value.trim());
            if !crate::browser::DownloadManager::is_safe_download_dir(&path) {
                log::warn!("Rejected invalid or dangerous download directory: {value}");
                self.refresh_settings_pages();
                let msg = crate::i18n::tr("settings.toast_download_dir_invalid");
                self.toast(msg);
                return Err(msg.to_string());
            }
            if !self.download_manager.set_download_dir(Some(path)) {
                self.refresh_settings_pages();
                let msg = crate::i18n::tr("settings.toast_download_dir_invalid");
                self.toast(msg);
                return Err(msg.to_string());
            }
            let _ = self.db.set_setting(key, value.trim());
            self.refresh_settings_pages();
            return Ok(());
        }

        if key == "custom_search_engine_url" {
            return match validate_custom_search_engine_url(value) {
                Ok(clean) => {
                    let _ = self.db.set_setting(key, &clean);
                    Ok(())
                }
                Err(reason) => {
                    log::warn!("Rejected invalid custom_search_engine_url: {reason}");
                    self.refresh_settings_pages();
                    Err(reason.to_string())
                }
            };
        }

        if key == "custom_start_page_url" {
            return match validate_custom_start_page_url(value) {
                Ok(clean) => {
                    let _ = self.db.set_setting(key, &clean);
                    Ok(())
                }
                Err(reason) => {
                    log::warn!("Rejected invalid custom_start_page_url: {reason}");
                    self.refresh_settings_pages();
                    Err(reason.to_string())
                }
            };
        }

        if key == "set_site_privacy_exception" {
            let obj: serde_json::Value =
                serde_json::from_str(value).map_err(|e| format!("invalid exception JSON: {e}"))?;
            let domain = obj
                .get("domain")
                .and_then(|d| d.as_str())
                .ok_or_else(|| "missing domain".to_string())?;
            let disable_adblock = obj
                .get("disable_adblock")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let disable_fingerprint = obj
                .get("disable_fingerprint")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            return self.set_site_privacy_exception_direct(
                domain,
                disable_adblock,
                disable_fingerprint,
            );
        }

        if key == "check_updates" {
            self.check_for_updates(true);
            return Ok(());
        }

        if key == "update_adblock_lists" {
            self.trigger_adblock_list_update(true);
            return Ok(());
        }

        if key == "ui_language" {
            let _ = self.db.set_setting("ui_language", value);
            if value == "auto" {
                crate::i18n::init_locale(None);
            } else {
                crate::i18n::set_language_from_code(value);
            }
            for tab in self.tabs.borrow().iter() {
                if tab.logical_url().starts_with(WELCOME_URL) {
                    tab.page.set_title(crate::i18n::tr("tab.welcome_title"));
                }
            }
            self.sync_chrome();
            let on_welcome = self
                .current_tab()
                .is_some_and(|t| t.logical_url().starts_with(WELCOME_URL));
            if !on_welcome {
                self.toast(crate::i18n::tr("settings.restart_required"));
            }
            return Ok(());
        }

        if key == "tab_bar_mode" {
            return if let Some(mode) = super::super::TabBarMode::from_setting(value) {
                let _ = self.db.set_setting("tab_bar_mode", mode.as_str());
                self.prefs.tab_bar_mode.set(mode);
                self.sync_tab_bar_visibility();
                self.refresh_settings_pages();
                Ok(())
            } else {
                log::warn!("Rejected invalid tab_bar_mode value: {value}");
                self.refresh_settings_pages();
                Err(format!("invalid tab_bar_mode: {value}"))
            };
        }

        if key == "graphics_backend" {
            let normalized = match value.trim().to_ascii_lowercase().as_str() {
                "wayland" => "wayland",
                "x11" => "x11",
                "auto" => "auto",
                _ => {
                    log::warn!("Rejected invalid graphics_backend value: {value}");
                    return Err(format!("invalid graphics_backend: {value}"));
                }
            };
            let _ = self.db.set_setting("graphics_backend", normalized);
            self.refresh_settings_pages();
            self.toast(crate::i18n::tr(
                "settings.graphics_backend_restart_required",
            ));
            return Ok(());
        }

        if key == "delete_bergamot_model" {
            return match crate::browser::translator::delete_model_pair(value) {
                Ok(_) => {
                    log::info!("Deleted Bergamot model {value} via settings");
                    self.evict_translator_host_models();
                    self.translator.popover.update_model_status_ui();
                    self.refresh_settings_pages();
                    self.toast(crate::i18n::tr("translate_model_deleted_toast"));
                    Ok(())
                }
                Err(e) => {
                    log::error!("Failed to delete Bergamot model {value}: {e}");
                    Err(e)
                }
            };
        }

        if key == "delete_all_bergamot_models" {
            return match crate::browser::translator::delete_all_models() {
                Ok(_) => {
                    log::info!("Deleted all Bergamot models via settings");
                    self.evict_translator_host_models();
                    self.translator.popover.update_model_status_ui();
                    self.refresh_settings_pages();
                    self.toast(crate::i18n::tr("translate_model_deleted_toast"));
                    Ok(())
                }
                Err(e) => {
                    log::error!("Failed to delete all Bergamot models: {e}");
                    Err(e)
                }
            };
        }

        if key == "clear_history" {
            return match self.perform_clear_history() {
                Ok(()) => {
                    log::info!("History cleared successfully via settings");
                    Ok(())
                }
                Err(e) => {
                    log::error!("Failed to clear history: {e}");
                    Err(e)
                }
            };
        }

        if key == "clear_site_data" {
            self.engine.borrow().network_manager().clear_site_data();
            log::info!("Website data cleared successfully via settings");
            return Ok(());
        }

        if key == "clear_tracker_stats" {
            self.clear_tracker_stats();
            log::info!("Tracker stats cleared successfully via settings");
            return Ok(());
        }

        if key == "clear_site_permissions" {
            return match self.db.clear_site_permissions() {
                Ok(()) => {
                    log::info!("Site permissions cleared successfully via settings");
                    Ok(())
                }
                Err(e) => {
                    log::error!("Failed to clear site permissions: {e}");
                    Err(e.to_string())
                }
            };
        }

        if key == "clear_cache" {
            self.engine.borrow().network_manager().clear_cache();
            log::info!("Browser cache cleared successfully via settings");
            return Ok(());
        }

        if key == "proxy_url" {
            let valid = crate::browser::network::NetworkManager::validate_proxy_url(value)
                .map_err(|e| format!("{e}: {key}"))?;
            let _ = self.db.set_setting(key, &valid);
            let mode = self
                .db
                .get_setting("proxy_mode")
                .ok()
                .flatten()
                .unwrap_or_else(|| "default".to_string());
            self.engine.borrow().set_proxy_settings(&mode, &valid);
            return Ok(());
        }

        let _ = self.db.set_setting(key, value);

        match key {
            "theme" => {
                self.apply_theme_setting_with_persist(value, false);
            }
            "gtk_theme_mode" => {
                let mode = if value == "system" {
                    "system"
                } else {
                    "takeweb"
                };
                self.apply_gtk_theme_mode(mode);
                self.refresh_settings_pages();
            }
            "adaptive_chrome_color" => {
                self.prefs.adaptive_chrome_color.set(
                    crate::ui::adaptive_color::AdaptiveColorMode::from_setting(value),
                );
                self.sync_adaptive_chrome_color();
            }
            "default_zoom" => {
                if let Ok(zoom_num) = value.parse::<f64>() {
                    let zoom_level = (zoom_num.clamp(30.0, 300.0) / 100.0 * 100.0).round() / 100.0;
                    self.prefs.default_zoom.set(zoom_level);
                    if let Some(tab) = self.current_tab() {
                        let url = tab.logical_url();
                        if !crate::browser::BrowserEngine::is_internal_uri(&url) {
                            let domain_lower =
                                crate::browser::favicon::FaviconManager::extract_domain(&url)
                                    .to_ascii_lowercase();
                            let has_override = !domain_lower.is_empty()
                                && self
                                    .library
                                    .domain_zooms
                                    .borrow()
                                    .contains_key(&domain_lower);
                            if !has_override {
                                if let Some(view) = tab.view() {
                                    self.suppress_zoom_persist.set(true);
                                    view.set_zoom_level(zoom_level);
                                    self.suppress_zoom_persist.set(false);
                                    if let Some(menu) = self.app_menu.borrow().as_ref() {
                                        menu.set_zoom_text(&format!(
                                            "{}%",
                                            (zoom_level * 100.0).round() as i32
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "omnibox_suggestions" => {
                let enabled = value != "false";
                self.prefs.omnibox_suggestions.set(enabled);
                if !enabled {
                    self.omnibox_popup.close();
                }
            }
            "open_tabs_related" => {
                self.prefs.open_tabs_related.set(value != "false");
            }
            "close_window_with_last_tab" => {
                self.prefs.close_window_with_last_tab.set(value != "false");
            }
            "tab_sleep_enabled" => {
                self.memory_manager.set_sleep_enabled(value != "false");
            }
            "tab_sleep_timeout_mins" => {
                if let Ok(mins) = value.parse::<u64>() {
                    self.memory_manager.set_sleep_timeout_secs(mins * 60);
                }
            }
            "sidebar_default_visible" => {
                let show = value != "false";
                self.prefs.sidebar_default_visible.set(show);
                set_sidebar_visible(&self.split_view, show);
            }
            "download_dir" => {}
            "ask_download_location" => {
                self.download_manager.set_ask_destination(value == "true");
            }
            "hardware_acceleration" => {
                self.engine
                    .borrow()
                    .set_hardware_acceleration(value != "false");
            }
            "smooth_scrolling" => {
                self.engine.borrow().set_smooth_scrolling(value != "false");
            }
            "enable_javascript" => {
                let enabled = value != "false";
                self.engine.borrow().set_javascript_enabled(enabled);
                self.reapply_tab_settings();
            }
            "block_autoplay" => {
                self.engine.borrow().set_block_autoplay(value == "true");
            }
            "webrtc_protection" => {
                self.engine.borrow().set_webrtc_protection(value == "true");
            }
            "shield_adblock" => {
                self.engine.borrow().set_adblock_enabled(value != "false");
            }
            "shield_fingerprint" => {
                self.engine.borrow().set_anti_fingerprint(value != "false");
                self.reapply_tab_settings();
            }
            "shield_strict_fingerprint" => {
                self.engine.borrow().set_strict_fingerprint(value == "true");
                self.reapply_tab_settings();
            }
            "shield_letterboxing" => {
                self.prefs.letterboxing_enabled.set(value == "true");
                self.sync_letterboxing_for_all_tabs();
            }
            "shield_standardize_language" => {
                self.engine
                    .borrow()
                    .set_standardize_language(value == "true");
                self.sync_enabled_filter_lists(true);
            }
            "shield_itp" => {
                self.engine.borrow().set_itp_enabled(value != "false");
            }
            "shield_https_only" => {
                self.engine.borrow().set_https_only(value != "false");
            }
            "adblock_list_easylist"
            | "adblock_list_easyprivacy"
            | "adblock_list_peterlowe"
            | "adblock_list_ublock"
            | "adblock_list_ruadlist" => {
                self.sync_enabled_filter_lists(false);
            }
            "cookie_policy" => {
                self.engine.borrow().set_cookie_policy(value);
            }
            "proxy_mode" => {
                let url = self
                    .db
                    .get_setting("proxy_url")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                self.engine.borrow().set_proxy_settings(value, &url);
            }
            "disable_jit" => {
                self.toast_settings_or_window(crate::i18n::tr("settings.toast_restart_required"));
            }
            "default_search_engine" => {
                self.sync_chrome();
            }
            "privacy_level" => {
                log::info!("Privacy level updated: {value}");
                if self.shield_popover.popover().is_visible() {
                    self.refresh_shield_popover();
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn open_download_dir_picker(self: &Rc<Self>) {
        let dialog = gtk4::FileDialog::new();
        dialog.set_modal(true);
        dialog.set_title(crate::i18n::tr("settings.download_dir_title"));
        let initial = self.download_manager.active_download_dir();
        if initial.is_dir() {
            dialog.set_initial_folder(Some(&gio::File::for_path(&initial)));
        }

        let weak = Rc::downgrade(self);
        dialog.select_folder(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            let Ok(file) = res else {
                return;
            };
            let Some(this) = weak.upgrade() else {
                return;
            };
            let Some(path) = file.path() else {
                this.toast_settings_or_window(crate::i18n::tr(
                    "settings.toast_download_dir_invalid",
                ));
                return;
            };
            if !crate::browser::DownloadManager::is_safe_download_dir(&path)
                || !this.download_manager.set_download_dir(Some(path.clone()))
            {
                log::warn!(
                    "Rejected invalid or dangerous download directory from picker: {}",
                    path.display()
                );
                this.toast_settings_or_window(crate::i18n::tr(
                    "settings.toast_download_dir_invalid",
                ));
                return;
            }
            let path_str = path.to_string_lossy().to_string();
            let _ = this.db.set_setting("download_dir", &path_str);
            this.refresh_settings_pages();
            let msg = crate::i18n::tr("settings.toast_download_dir").replace("{path}", &path_str);
            this.toast_settings_or_window(&msg);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_custom_search_engine_url() {
        assert_eq!(validate_custom_search_engine_url("   ").unwrap(), "");
        assert_eq!(
            validate_custom_search_engine_url(" https://kagi.com/search?q=%s ").unwrap(),
            "https://kagi.com/search?q=%s"
        );
        assert_eq!(
            validate_custom_search_engine_url("http://localhost:8080/search?q=%s").unwrap(),
            "http://localhost:8080/search?q=%s"
        );
        assert_eq!(
            validate_custom_search_engine_url("https://duckduckgo.com/?q=").unwrap(),
            "https://duckduckgo.com/?q="
        );

        assert!(validate_custom_search_engine_url("javascript:alert(1)").is_err());
        assert!(validate_custom_search_engine_url("file:///etc/passwd").is_err());
        assert!(validate_custom_search_engine_url("data:text/html,hi").is_err());
        assert!(validate_custom_search_engine_url("not a url").is_err());
        assert!(validate_custom_search_engine_url("https://example.com/a b").is_err());
        let oversized = format!("https://example.com/{}", "a".repeat(2040));
        assert!(validate_custom_search_engine_url(&oversized).is_err());
    }

    #[test]
    fn test_validate_custom_start_page_url() {
        assert_eq!(validate_custom_start_page_url("  ").unwrap(), "");
        assert_eq!(
            validate_custom_start_page_url("take://start").unwrap(),
            "take://start"
        );
        assert_eq!(
            validate_custom_start_page_url("TAKE://START").unwrap(),
            "take://start"
        );
        assert_eq!(
            validate_custom_start_page_url("about:blank").unwrap(),
            "about:blank"
        );
        assert_eq!(
            validate_custom_start_page_url("https://example.org").unwrap(),
            "https://example.org"
        );

        assert!(validate_custom_start_page_url("take://settings").is_err());
        assert!(validate_custom_start_page_url("javascript:alert(1)").is_err());
        assert!(validate_custom_start_page_url("file:///etc/passwd").is_err());
        assert!(validate_custom_start_page_url("data:text/html,x").is_err());
        assert!(validate_custom_start_page_url("https://example.org/foo bar").is_err());
        let oversized = format!("https://example.org/{}", "a".repeat(2040));
        assert!(validate_custom_start_page_url(&oversized).is_err());
    }

    #[test]
    fn welcome_allowlist_excludes_destructive_and_system_keys() {
        for forbidden in [
            "clear_history",
            "clear_site_data",
            "clear_cache",
            "clear_tracker_stats",
            "clear_site_permissions",
            "download_dir",
            "choose_download_dir",
            "delete_bergamot_model",
            "delete_all_bergamot_models",
            "set_site_privacy_exception",
            "graphics_backend",
            "custom_search_engine_url",
            "custom_start_page_url",
            "update_adblock_lists",
            "check_updates",
        ] {
            assert!(
                !WELCOME_ALLOWED_WEB_KEYS.contains(&forbidden),
                "{forbidden} must not be in WELCOME_ALLOWED_WEB_KEYS"
            );
        }
    }

    #[test]
    fn validate_enum_setting_enforces_known_variants() {
        assert!(validate_enum_setting("ui_language", "ru").is_ok());
        assert!(validate_enum_setting("ui_language", "klingon").is_err());
        assert!(validate_enum_setting("theme", "dark").is_ok());
        assert!(validate_enum_setting("theme", "neon").is_err());
        assert!(validate_enum_setting("cookie_policy", "no_third_party").is_ok());
        assert!(validate_enum_setting("cookie_policy", "anything").is_err());
        assert!(validate_enum_setting("privacy_level", "custom").is_ok());
        assert!(validate_enum_setting("privacy_level", "99").is_err());
        assert!(validate_enum_setting("default_search_engine", "duckduckgo").is_ok());
        assert!(validate_enum_setting("default_search_engine", "evil").is_err());
        for removed in ["google", "yandex", "bing"] {
            assert!(validate_enum_setting("default_search_engine", removed).is_err());
        }
        for valid in ["full", "tinted", "off"] {
            assert!(validate_enum_setting("adaptive_chrome_color", valid).is_ok());
        }
        assert!(validate_enum_setting("adaptive_chrome_color", "rainbow").is_err());
        for valid in ["5", "15", "30", "60"] {
            assert!(validate_enum_setting("tab_sleep_timeout_mins", valid).is_ok());
        }
        for invalid in ["0", "999", "abc"] {
            assert!(validate_enum_setting("tab_sleep_timeout_mins", invalid).is_err());
        }
        for valid in ["default", "none", "custom"] {
            assert!(validate_enum_setting("proxy_mode", valid).is_ok());
        }
        for invalid in ["auto", "tor", ""] {
            assert!(validate_enum_setting("proxy_mode", invalid).is_err());
        }
    }

    #[test]
    fn validate_boolean_and_numeric_settings_reject_malformed_values() {
        for key in [
            "shield_adblock",
            "shield_https_only",
            "shield_fingerprint",
            "shield_strict_fingerprint",
            "shield_letterboxing",
            "shield_standardize_language",
            "shield_itp",
            "block_autoplay",
            "webrtc_protection",
            "enable_javascript",
            "adblock_auto_update",
            "adblock_list_easylist",
            "sidebar_default_visible",
            "hardware_acceleration",
            "smooth_scrolling",
            "disable_jit",
        ] {
            assert!(validate_boolean_setting(key, "true").is_ok());
            assert!(validate_boolean_setting(key, "false").is_ok());
            for bad in ["1", "0", "yes", "TRUE", "", " false"] {
                assert!(
                    validate_boolean_setting(key, bad).is_err(),
                    "{key} accepted malformed boolean {bad:?}"
                );
            }
        }
        assert!(validate_boolean_setting("theme", "dark").is_ok());

        for good in ["30", "100", "125", "300", "100.5"] {
            assert!(validate_numeric_setting("default_zoom", good).is_ok());
        }
        for bad in ["29", "301", "NaN", "inf", "-100", "abc", ""] {
            assert!(
                validate_numeric_setting("default_zoom", bad).is_err(),
                "default_zoom accepted malformed value {bad:?}"
            );
        }
        assert!(validate_numeric_setting("theme", "garbage").is_ok());
    }
}
