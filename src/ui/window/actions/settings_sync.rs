use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{set_sidebar_visible, Inner};

impl Inner {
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
    }

    pub(crate) fn on_setting_changed(self: &Rc<Self>, key: &str, value: &str) {
        if key == "download_dir" {
            log::debug!("Setting updated from WebKit: download_dir");
        } else {
            log::debug!("Setting updated from WebKit: {key} = {value}");
        }

        let is_known_key = matches!(
            key,
            "clear_history"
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
                | "sidebar_default_visible"
                | "download_dir"
                | "ask_download_location"
                | "hardware_acceleration"
                | "smooth_scrolling"
                | "enable_javascript"
                | "block_autoplay"
                | "webrtc_protection"
                | "shield_adblock"
                | "shield_fingerprint"
                | "shield_strict_fingerprint"
                | "shield_standardize_language"
                | "shield_itp"
                | "shield_https_only"
                | "cookie_policy"
                | "default_search_engine"
                | "startup_action"
                | "privacy_level"
                | "ui_language"
                | "delete_bergamot_model"
                | "delete_all_bergamot_models"
                | "set_site_privacy_exception"
        );
        if !is_known_key {
            log::warn!("Rejected unknown setting key: {key}");
            return;
        }

        if key == "download_dir" {
            let path = std::path::PathBuf::from(value.trim());
            if !crate::browser::DownloadManager::is_safe_download_dir(&path) {
                log::warn!("Rejected invalid or dangerous download directory: {value}");
                return;
            }
            if !self.download_manager.set_download_dir(Some(path)) {
                return;
            }
            let _ = self.db.set_setting(key, value.trim());
            if self.async_db.is_enabled() {
                self.async_db.set_setting(key, value.trim());
            }
            return;
        }

        if key == "set_site_privacy_exception" {
            if let Ok(obj) = serde_json::from_str::<serde_json::Value>(value) {
                if let Some(domain) = obj.get("domain").and_then(|d| d.as_str()) {
                    let disable_adblock = obj
                        .get("disable_adblock")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let disable_fingerprint = obj
                        .get("disable_fingerprint")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if let Err(e) = self.db.set_site_privacy_exception(
                        domain,
                        disable_adblock,
                        disable_fingerprint,
                    ) {
                        log::warn!("Failed to update site privacy exception: {e}");
                    } else {
                        self.sync_site_exceptions_to_engine(None::<fn()>);
                        self.refresh_settings_pages();
                        self.sync_chrome();
                    }
                }
            }
            return;
        }

        if key == "check_updates" {
            self.check_for_updates(true);
            return;
        }

        if key == "ui_language" {
            let _ = self.db.set_setting("ui_language", value);
            if value == "auto" {
                crate::i18n::init_locale(None);
            } else {
                crate::i18n::set_language_from_code(value);
            }
            self.toast(crate::i18n::tr("settings.restart_required"));
            return;
        }

        if key == "delete_bergamot_model" {
            if let Err(e) = crate::browser::translator::delete_model_pair(value) {
                log::error!("Failed to delete Bergamot model {value}: {e}");
            } else {
                log::info!("Deleted Bergamot model {value} via settings");
                self.evict_translator_host_models();
                self.translate_popover.update_model_status_ui();
                self.refresh_settings_pages();
                self.toast(crate::i18n::tr("translate_model_deleted_toast"));
            }
            return;
        }

        if key == "delete_all_bergamot_models" {
            if let Err(e) = crate::browser::translator::delete_all_models() {
                log::error!("Failed to delete all Bergamot models: {e}");
            } else {
                log::info!("Deleted all Bergamot models via settings");
                self.evict_translator_host_models();
                self.translate_popover.update_model_status_ui();
                self.refresh_settings_pages();
                self.toast(crate::i18n::tr("translate_model_deleted_toast"));
            }
            return;
        }

        if key == "clear_history" {
            if let Err(e) = self.db.clear_history() {
                log::error!("Failed to clear history: {e}");
            } else {
                log::info!("History cleared successfully via settings");
                self.refresh_library();
            }
            return;
        }

        if key == "clear_tracker_stats" {
            if let Err(e) = self.db.clear_tracker_stats() {
                log::error!("Failed to clear tracker stats: {e}");
            } else {
                log::info!("Tracker stats cleared successfully via settings");
            }
            return;
        }

        if key == "clear_site_permissions" {
            if let Err(e) = self.db.clear_site_permissions() {
                log::error!("Failed to clear site permissions: {e}");
            } else {
                log::info!("Site permissions cleared successfully via settings");
            }
            return;
        }

        if key == "clear_cache" {
            self.engine.borrow().network_manager().clear_cache();
            log::info!("Browser cache cleared successfully via settings");
            return;
        }

        let _ = self.db.set_setting(key, value);
        if self.async_db.is_enabled() {
            self.async_db.set_setting(key, value);
        }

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
            "default_zoom" => {
                if let Ok(zoom_num) = value.parse::<f64>() {
                    let zoom_level = zoom_num / 100.0;
                    if let Some(tab) = self.current_tab() {
                        if let Some(view) = tab.view() {
                            view.set_zoom_level(zoom_level);
                        }
                    }
                }
            }
            "omnibox_suggestions" => {
                let enabled = value != "false";
                self.omnibox_suggestions_enabled.set(enabled);
                if !enabled {
                    self.omnibox_popup.close();
                }
            }
            "open_tabs_related" => {
                self.open_tabs_related.set(value != "false");
            }
            "close_window_with_last_tab" => {
                self.close_window_with_last_tab.set(value != "false");
            }
            "sidebar_default_visible" => {
                let show = value != "false";
                self.sidebar_default_visible.set(show);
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
            "shield_standardize_language" => {
                self.engine
                    .borrow()
                    .set_standardize_language(value == "true");
            }
            "shield_itp" => {
                self.engine.borrow().set_itp_enabled(value != "false");
            }
            "shield_https_only" => {
                self.engine.borrow().set_https_only(value != "false");
            }
            "cookie_policy" => {
                self.engine.borrow().set_cookie_policy(value);
            }
            "privacy_level" => {
                log::info!("Privacy level updated: {value}");
            }
            _ => {}
        }
    }
}
