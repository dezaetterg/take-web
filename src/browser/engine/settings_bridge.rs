use webkit6::prelude::*;
use webkit6::{HardwareAccelerationPolicy, Settings, WebView};

use super::BrowserEngine;

impl BrowserEngine {
    #[cfg(test)]
    pub fn settings_for_uri(&self, uri: &str) -> &Settings {
        self.settings_for_uri_with_privacy(uri, false)
    }

    pub fn settings_for_uri_with_privacy(&self, uri: &str, is_private: bool) -> &Settings {
        if Self::is_internal_uri(uri) {
            &self.internal_settings
        } else if uri
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
        {
            &self.offline_settings
        } else if self.is_fingerprint_disabled_for_url_with_privacy(uri, is_private) {
            &self.compat_settings
        } else {
            &self.web_settings
        }
    }

    /// Dynamically binds either internal_settings (where JS is always enabled for browser UI),
    /// compat_settings (native UA when anti-FP is disabled globally or per-site), or web_settings.
    pub fn apply_settings_for_uri(&self, view: &WebView, uri: &str) {
        let is_private = view.network_session().is_some_and(|s| s.is_ephemeral());
        let target = self.settings_for_uri_with_privacy(uri, is_private);
        if Self::is_internal_uri(uri) && !target.enables_developer_extras() {
            if let Some(inspector) = view.inspector() {
                inspector.close();
            }
        }
        if webkit6::prelude::WebViewExt::settings(view).as_ref() != Some(target) {
            view.set_settings(target);
        }
    }

    pub fn set_hardware_acceleration(&self, enabled: bool) {
        let policy = if enabled {
            HardwareAccelerationPolicy::Always
        } else {
            HardwareAccelerationPolicy::Never
        };
        for s in [&self.web_settings, &self.compat_settings] {
            s.set_hardware_acceleration_policy(policy);
            s.set_enable_2d_canvas_acceleration(enabled);
            s.set_enable_webgl(enabled);
        }
        log::info!("Hardware acceleration set to: {enabled}");
    }

    pub fn set_smooth_scrolling(&self, enabled: bool) {
        self.web_settings.set_enable_smooth_scrolling(enabled);
        self.compat_settings.set_enable_smooth_scrolling(enabled);
        self.internal_settings.set_enable_smooth_scrolling(enabled);
        log::info!("Smooth scrolling set to: {enabled}");
    }

    pub fn set_javascript_enabled(&self, enabled: bool) {
        self.web_settings.set_enable_javascript(enabled);
        self.compat_settings.set_enable_javascript(enabled);
        // Internal settings must ALWAYS keep JavaScript enabled for settings, start page, etc.
        self.internal_settings.set_enable_javascript(true);
        log::info!(
            "JavaScript execution for web set to: {enabled} (internal pages always enabled)"
        );
    }

    pub fn set_block_autoplay(&self, block: bool) {
        self.web_settings
            .set_media_playback_requires_user_gesture(block);
        self.compat_settings
            .set_media_playback_requires_user_gesture(block);
        log::info!("Block media autoplay set to: {block}");
    }

    pub fn set_webrtc_protection(&self, protect: bool) {
        self.web_settings.set_enable_webrtc(!protect);
        self.compat_settings.set_enable_webrtc(!protect);
        log::info!("WebRTC protection set to: {protect}");
    }

    pub fn is_adblock_enabled(&self) -> bool {
        self.adblock_enabled.get()
    }

    pub fn set_adblock_enabled(&self, enabled: bool) {
        if self.adblock_enabled.get() == enabled {
            return;
        }
        self.adblock_enabled.set(enabled);
        if !enabled {
            self.clear_cosmetic_sheets(None);
        }
        let has_private_filter = self.private_content_filter.borrow().is_some();
        let has_normal_exceptions = !self.adblock_disabled_domains.borrow().is_empty();
        if let Some(filter) = self.content_filter.borrow().as_ref() {
            if enabled {
                self.hardened_user_content_manager.add_filter(filter);
                if !has_private_filter && !has_normal_exceptions {
                    self.private_hardened_user_content_manager
                        .add_filter(filter);
                }
            } else {
                for ucm in self.all_ucms() {
                    ucm.remove_filter(filter);
                }
            }
            log::info!("Adblock content filter set to: {enabled}");
        }
        if let Some(priv_filter) = self.private_content_filter.borrow().as_ref() {
            let ucm = &self.private_hardened_user_content_manager;
            if enabled {
                ucm.add_filter(priv_filter);
            } else {
                ucm.remove_filter(priv_filter);
            }
        }
        if enabled {
            if self.adblock_dat_path.borrow().is_none() {
                self.rebuild_content_filter(None::<fn()>);
            }
            let needs_load = self
                .adblock_engine
                .read()
                .map(|g| g.is_none())
                .unwrap_or(false)
                && !self.enabled_filter_lists.borrow().is_empty();
            if needs_load {
                self.initialize_adblock_engine();
            }
        } else {
            self.adblock_reload_gen
                .set(self.adblock_reload_gen.get().wrapping_add(1));
            self.filter_gen.set(self.filter_gen.get().wrapping_add(1));
            self.private_filter_gen
                .set(self.private_filter_gen.get().wrapping_add(1));
            if let Some(prev) = self.filter_cancellable.borrow_mut().take() {
                prev.cancel();
            }
            if let Some(prev) = self.private_filter_cancellable.borrow_mut().take() {
                prev.cancel();
            }
            if let Ok(mut guard) = self.adblock_engine.write() {
                *guard = None;
            }
            *self.adblock_dat_path.borrow_mut() = None;
            self.adblock_rule_count.set(0);
            self.adblock_dat_version
                .set(self.adblock_dat_version.get() + 1);
            crate::browser::performance::trim_process_memory();
        }
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
    }

    pub fn set_enabled_filter_lists<F: FnOnce() + 'static>(
        &self,
        lists: Vec<takeweb_privacy::filter_lists::FilterListId>,
        on_done: Option<F>,
    ) {
        *self.enabled_filter_lists.borrow_mut() = lists;
        self.reload_adblock_engine_async(on_done);
    }

    /// Returns the active hardened-profile User-Agent for main browsing tabs.
    fn active_hardened_user_agent(&self) -> &'static str {
        crate::browser::network::HARDENED_USER_AGENT
    }

    /// Sets whether anti-fingerprinting protection is enabled.
    pub fn set_anti_fingerprint(&self, enabled: bool) {
        if self.anti_fp_enabled.get() == enabled {
            return;
        }
        self.anti_fp_enabled.set(enabled);
        self.web_settings
            .set_user_agent(Some(self.active_hardened_user_agent()));
        self.web_settings.set_enable_mock_capture_devices(false);
        self.compat_settings.set_user_agent(None);
        self.compat_settings.set_enable_mock_capture_devices(false);
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
        log::info!("Anti-fingerprinting mode set to: {enabled}");
    }

    /// Enables or disables Strict Linux fingerprinting protection (DOM/CSS font shielding + 20ms timer).
    pub fn set_strict_fingerprint(&self, enabled: bool) {
        if self.strict_fp_enabled.get() == enabled {
            return;
        }
        self.strict_fp_enabled.set(enabled);
        Self::configure_strict_privacy_features(&self.web_settings, enabled);
        self.web_settings
            .set_user_agent(Some(self.active_hardened_user_agent()));
        self.compat_settings.set_user_agent(None);
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
        log::info!("Strict anti-fingerprinting mode set to: {enabled}");
    }

    #[cfg(test)]
    pub fn is_strict_fingerprint_enabled(&self) -> bool {
        self.strict_fp_enabled.get()
    }

    /// Standardizes HTTP Accept-Language and navigator.language/languages to `en-US` when enabled.
    pub fn set_standardize_language(&self, enabled: bool) {
        if self.standardize_language_enabled.get() == enabled {
            return;
        }
        self.standardize_language_enabled.set(enabled);
        let preferred = if enabled {
            crate::i18n::UiLanguage::En.webkit_preferred_languages()
        } else {
            crate::i18n::current_language().webkit_preferred_languages()
        };
        self.web_context.set_preferred_languages(preferred);
        self.private_web_context.set_preferred_languages(preferred);
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
        log::info!("Standardize language (en-US) set to: {enabled}");
    }

    pub fn is_standardize_language_enabled(&self) -> bool {
        self.standardize_language_enabled.get()
    }

    pub fn set_itp_enabled(&self, enabled: bool) {
        if self.itp_enabled.get() == enabled {
            return;
        }
        self.itp_enabled.set(enabled);
        self.network_manager.set_itp_enabled(enabled);
        if let Some(ref eph) = *self.ephemeral_network_manager.borrow() {
            eph.set_itp_enabled(enabled);
        }
    }

    pub fn set_cookie_policy(&self, policy: &str) {
        if *self.cookie_policy.borrow() == policy {
            return;
        }
        *self.cookie_policy.borrow_mut() = policy.to_string();
        self.network_manager.set_cookie_policy(policy);
        if let Some(ref eph) = *self.ephemeral_network_manager.borrow() {
            eph.set_cookie_policy(policy);
        }
    }

    pub fn set_https_only(&self, enabled: bool) {
        if self.https_only_enabled.get() == enabled {
            return;
        }
        self.https_only_enabled.set(enabled);
        self.network_manager.set_https_only(enabled);
        if let Some(ref eph) = *self.ephemeral_network_manager.borrow() {
            eph.set_https_only(enabled);
        }
        self.broadcast_extension_config();
    }

    pub fn is_https_only(&self) -> bool {
        self.network_manager.is_https_only()
    }
}
