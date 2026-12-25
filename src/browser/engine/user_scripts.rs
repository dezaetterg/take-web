use std::rc::Rc;
use subtle::ConstantTimeEq;
use webkit6::{
    UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime,
    UserStyleLevel, UserStyleSheet,
};

const MAX_COSMETIC_ORIGINS: usize = 64;
const MAX_COSMETIC_CSS_BYTES_PER_ORIGIN: usize = 256 * 1024;

fn cosmetic_origin_pattern(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    if let Some(port) = parsed.port() {
        Some(format!("{scheme}://{host}:{port}/*"))
    } else {
        Some(format!("{scheme}://{host}/*"))
    }
}

fn apply_cosmetic_stylesheet(
    ucm: &UserContentManager,
    sheets: &std::cell::RefCell<std::collections::HashMap<String, (String, UserStyleSheet)>>,
    pattern: &str,
    css_chunk: &str,
) {
    if css_chunk.is_empty() {
        return;
    }
    let mut map = sheets.borrow_mut();
    if let Some((existing_css, old_sheet)) = map.remove(pattern) {
        if existing_css.contains(css_chunk)
            || existing_css.len() >= MAX_COSMETIC_CSS_BYTES_PER_ORIGIN
        {
            map.insert(pattern.to_string(), (existing_css, old_sheet));
            return;
        }
        ucm.remove_style_sheet(&old_sheet);
        let merged = format!("{existing_css}\n{css_chunk}");
        let sheet = UserStyleSheet::new(
            &merged,
            UserContentInjectedFrames::AllFrames,
            UserStyleLevel::User,
            &[pattern],
            &[],
        );
        ucm.add_style_sheet(&sheet);
        map.insert(pattern.to_string(), (merged, sheet));
        return;
    }
    if map.len() >= MAX_COSMETIC_ORIGINS {
        if let Some(evict_key) = map.keys().next().cloned() {
            if let Some((_, old_sheet)) = map.remove(&evict_key) {
                ucm.remove_style_sheet(&old_sheet);
            }
        }
    }
    let sheet = UserStyleSheet::new(
        css_chunk,
        UserContentInjectedFrames::AllFrames,
        UserStyleLevel::User,
        &[pattern],
        &[],
    );
    ucm.add_style_sheet(&sheet);
    map.insert(pattern.to_string(), (css_chunk.to_string(), sheet));
}

use super::{BrowserEngine, IPC_WORLD};

impl BrowserEngine {
    pub fn rebuild_user_scripts(&self) {
        for ucm in self.all_ucms() {
            ucm.remove_all_scripts();
        }

        // Privilege separation: __TAKE_IPC_TOKEN__ is injected ONLY into take://welcome
        let ipc_token_script_src = format!(
            "Object.defineProperty(window, '__TAKE_IPC_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
            self.ipc_token
        );
        let ipc_token_script = UserScript::new(
            &ipc_token_script_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &["take://welcome/*", "take://welcome"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&ipc_token_script);
        }

        // Privilege separation: __TAKE_ACTION_TOKEN__ is injected ONLY into take://start, take://trackers, and take://privacy
        let action_token_script_src = format!(
            "Object.defineProperty(window, '__TAKE_ACTION_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
            self.action_token
        );
        let action_token_script = UserScript::new(
            &action_token_script_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &[
                "take://start/*",
                "take://start",
                "take://trackers/*",
                "take://trackers",
                "take://privacy/*",
                "take://privacy",
            ],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&action_token_script);
        }

        // Isolated-world bridge for internal pages (`take://welcome`, `take://start`, `take://trackers`, `take://privacy`),
        // keeping `settingsChange` and `takeAction` messageHandlers hidden from web pages.
        let internal_ipc_bridge_src = r#"(function() {
            window.addEventListener('__take_internal_ipc', function(e) {
                try {
                    if (e && e.stopImmediatePropagation) e.stopImmediatePropagation();
                    const d = e.detail;
                    if (!d || (d.channel !== 'settingsChange' && d.channel !== 'takeAction')) return;
                    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers[d.channel]) {
                        window.webkit.messageHandlers[d.channel].postMessage(d.payload);
                    }
                } catch (_) {}
            }, true);
        })();"#;
        let internal_ipc_bridge_script = UserScript::for_world(
            internal_ipc_bridge_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            IPC_WORLD,
            &[
                "take://welcome/*",
                "take://welcome",
                "take://start/*",
                "take://start",
                "take://trackers/*",
                "take://trackers",
                "take://privacy/*",
                "take://privacy",
            ],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&internal_ipc_bridge_script);
        }

        // Media listener is injected into the isolated IPC_WORLD to prevent web page script interference
        let media_script = UserScript::for_world(
            crate::browser::mpris::MEDIA_LISTENER_SCRIPT,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::End,
            IPC_WORLD,
            &["http://*/*", "https://*/*"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&media_script);
        }

        let theme_color_src = crate::ui::adaptive_color::build_observer_script();
        let theme_color_script = UserScript::for_world(
            &theme_color_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            IPC_WORLD,
            &["http://*/*", "https://*/*"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&theme_color_script);
        }

        // Bridge scripts running in IPC_WORLD with separate normal vs private channel tokens
        let token_prefix = |tok: &str| -> String {
            if tok.len() >= 24 {
                tok[..24].to_string()
            } else {
                tok.to_string()
            }
        };
        let bridge_prefix = token_prefix(&self.bridge_token);
        let private_bridge_tok = self.private_bridge_token.borrow().clone();
        let private_bridge_prefix = token_prefix(&private_bridge_tok);
        let make_bridge_script = |prefix: &str| {
            let src = format!(
                r#"(function() {{
                    const CH = '__take_bridge_{prefix}';
                    window.addEventListener(CH, function(e) {{
                        try {{
                            if (e && e.stopImmediatePropagation) e.stopImmediatePropagation();
                            const d = e.detail;
                            if (!d) return;
                            if (d.type === 'fingerprintDefended' && window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.fingerprintDefended) {{
                                window.webkit.messageHandlers.fingerprintDefended.postMessage(JSON.stringify(d.payload));
                            }} else if (d.type === 'trackerBlocked' && window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.trackerBlocked) {{
                                window.webkit.messageHandlers.trackerBlocked.postMessage(JSON.stringify(d.payload));
                            }}
                        }} catch (_) {{}}
                    }}, true);
                }})();"#
            );
            UserScript::for_world(
                &src,
                UserContentInjectedFrames::AllFrames,
                UserScriptInjectionTime::Start,
                IPC_WORLD,
                &[],
                &["take://*/*", "file://*/*"],
            )
        };
        let bridge_script = make_bridge_script(&bridge_prefix);
        self.hardened_user_content_manager
            .add_script(&bridge_script);
        let private_bridge_script = make_bridge_script(&private_bridge_prefix);
        self.private_hardened_user_content_manager
            .add_script(&private_bridge_script);

        if self.anti_fp_enabled.get() {
            let fp_disabled = self.fp_disabled_domains.borrow();
            let private_fp_disabled = self.private_fp_disabled_domains.borrow();
            let adblock_disabled = self.adblock_disabled_domains.borrow();
            let private_adblock_disabled = self.private_adblock_disabled_domains.borrow();
            let standardize_lang = self.standardize_language_enabled.get();
            let adblock_enabled = self.adblock_enabled.get();
            let fp_script = crate::privacy::anti_fingerprint::create_user_script_with_options(
                &crate::privacy::anti_fingerprint::AntiFpScriptOptions {
                    secret: &self.session_secret,
                    bridge_token: &bridge_prefix,
                    fp_disabled_domains: &fp_disabled,
                    adblock_disabled_domains: &adblock_disabled,
                    standardize_language: standardize_lang,
                    strict_fp_mode: self.strict_fp_enabled.get(),
                    adblock_enabled,
                    web_extension_active: self.web_extension_loaded,
                },
            );
            self.hardened_user_content_manager.add_script(&fp_script);

            let private_secret = self.private_session_secret.borrow().clone();
            let private_fp_script =
                crate::privacy::anti_fingerprint::create_user_script_with_options(
                    &crate::privacy::anti_fingerprint::AntiFpScriptOptions {
                        secret: &private_secret,
                        bridge_token: &private_bridge_prefix,
                        fp_disabled_domains: &private_fp_disabled,
                        adblock_disabled_domains: &private_adblock_disabled,
                        standardize_language: standardize_lang,
                        strict_fp_mode: self.strict_fp_enabled.get(),
                        adblock_enabled,
                        web_extension_active: self.web_extension_loaded,
                    },
                );
            self.private_hardened_user_content_manager
                .add_script(&private_fp_script);
        }

        if self.adblock_enabled.get() {
            static COSMETIC_FILTER_SCRIPT: &str =
                include_str!("../../../resources/scripts/cosmetic_filter.js");
            let cosmetic_script = UserScript::for_world(
                COSMETIC_FILTER_SCRIPT,
                UserContentInjectedFrames::AllFrames,
                UserScriptInjectionTime::Start,
                IPC_WORLD,
                &[],
                &["take://*/*", "file://*/*"],
            );
            for ucm in self.all_ucms() {
                ucm.add_script(&cosmetic_script);
            }
        }

        #[cfg(any(debug_assertions, test))]
        if self.test_mode {
            let console_script = Self::create_console_interceptor_script();
            for ucm in self.all_ucms() {
                ucm.add_script(&console_script);
            }
        }

        static SHORTS_SMOOTH_WHEEL_SCRIPT: &str =
            include_str!("../../../resources/scripts/youtube_shorts_smooth_scroll.js");
        let shorts_wheel_script = UserScript::for_world(
            SHORTS_SMOOTH_WHEEL_SCRIPT,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            IPC_WORLD,
            &["https://*.youtube.com/*", "https://youtube.com/*"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&shorts_wheel_script);
        }
    }

    /// Registers the message handlers used by first-party pages.
    pub fn setup_internal_handlers(_ucm: &UserContentManager) {
        // Obsolete unauthenticated handlers removed. All first-party IPC is now authenticated
        // through `settingsChange` with session token verification.
    }

    /// Removes tracked cosmetic `UserStyleSheet`s from the normal and/or private UCMs.
    pub fn clear_cosmetic_sheets(&self, private_only: Option<bool>) {
        if private_only != Some(true) {
            let mut map = self.cosmetic_sheets.borrow_mut();
            for (_, (_, sheet)) in map.drain() {
                self.hardened_user_content_manager
                    .remove_style_sheet(&sheet);
            }
        }
        if private_only != Some(false) {
            let mut map = self.private_cosmetic_sheets.borrow_mut();
            for (_, (_, sheet)) in map.drain() {
                self.private_hardened_user_content_manager
                    .remove_style_sheet(&sheet);
            }
        }
    }

    /// Registers the `takeCosmetic` IPC handler (with reply) for isolated-world cosmetic CSS
    /// and dynamic class/id hiding applied via native `UserStyleSheet` (invisible in page DOM).
    pub(super) fn setup_cosmetic_handlers(&self) {
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler_with_reply("takeCosmetic", Some(IPC_WORLD));
            let adblock_on = self.adblock_enabled.clone();
            let engine_slot = self.adblock_engine.clone();
            let ab_disabled = self.adblock_disabled_domains.clone();
            let priv_ab_disabled = self.private_adblock_disabled_domains.clone();
            let sheets_slot = if is_private {
                self.private_cosmetic_sheets.clone()
            } else {
                self.cosmetic_sheets.clone()
            };
            let ucm_clone = ucm.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_with_reply_received(
                Some("takeCosmetic"),
                move |_, val, reply| {
                    let Some(ctx) = val.context() else {
                        reply.return_error_message("missing JSC context");
                        return true;
                    };
                    if !allow_rate_limited_event(
                        &rate,
                        std::time::Instant::now(),
                        MAX_COSMETIC_IPC_PER_SEC,
                    ) {
                        let jsc_val = webkit6::javascriptcore::Value::new_string(&ctx, Some("{}"));
                        reply.return_value(&jsc_val);
                        return true;
                    }
                    let raw = val.to_str();
                    let json_str = raw.as_str();
                    if json_str.len() > MAX_COSMETIC_IPC_BYTES {
                        let jsc_val = webkit6::javascriptcore::Value::new_string(&ctx, Some("{}"));
                        reply.return_value(&jsc_val);
                        return true;
                    }
                    let Ok(req) = serde_json::from_str::<serde_json::Value>(json_str) else {
                        let jsc_val = webkit6::javascriptcore::Value::new_string(
                            &ctx,
                            Some("{\"disabled\":true}"),
                        );
                        reply.return_value(&jsc_val);
                        return true;
                    };
                    let url = req.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let excepted = !adblock_on.get()
                        || if is_private {
                            Self::host_matches_list(url, &priv_ab_disabled.borrow())
                        } else {
                            Self::host_matches_list(url, &ab_disabled.borrow())
                        };
                    if excepted || url.is_empty() {
                        let jsc_val = webkit6::javascriptcore::Value::new_string(
                            &ctx,
                            Some("{\"disabled\":true}"),
                        );
                        reply.return_value(&jsc_val);
                        return true;
                    }

                    let msg_type = req
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let url_owned = url.to_string();
                    let pattern_opt = cosmetic_origin_pattern(&url_owned);
                    let (classes, ids, exceptions) = if msg_type == "survey" {
                        (
                            bounded_cosmetic_tokens(req.get("classes"), MAX_COSMETIC_CLASSES),
                            bounded_cosmetic_tokens(req.get("ids"), MAX_COSMETIC_IDS),
                            bounded_cosmetic_tokens(req.get("exceptions"), MAX_COSMETIC_EXCEPTIONS),
                        )
                    } else {
                        (Vec::new(), Vec::new(), Vec::new())
                    };

                    let engine_clone = engine_slot.clone();
                    let sheets_async = sheets_slot.clone();
                    let ucm_async = ucm_clone.clone();
                    let reply_clone = reply.clone();
                    let ctx_clone = ctx.clone();
                    glib::spawn_future_local(async move {
                        let (css, response_json) = gtk4::gio::spawn_blocking(move || {
                            let guard = engine_clone.read().unwrap_or_else(|e| e.into_inner());
                            let Some(eng) = guard.as_ref() else {
                                return (String::new(), "{}".to_string());
                            };
                            if msg_type == "init" {
                                let plan = eng.cosmetic_plan_for_url(&url_owned);
                                let json = serde_json::json!({
                                    "applied": !plan.css.is_empty(),
                                    "generichide": plan.generichide,
                                    "exceptions": plan.exceptions,
                                })
                                .to_string();
                                (plan.css, json)
                            } else if msg_type == "survey" {
                                let css = eng.hidden_class_id_css(&classes, &ids, &exceptions);
                                let json =
                                    serde_json::json!({ "applied": !css.is_empty() }).to_string();
                                (css, json)
                            } else {
                                (String::new(), "{}".to_string())
                            }
                        })
                        .await
                        .unwrap_or_else(|_| (String::new(), "{}".to_string()));

                        if let Some(pattern) = pattern_opt {
                            if !css.is_empty() {
                                apply_cosmetic_stylesheet(
                                    &ucm_async,
                                    &sheets_async,
                                    &pattern,
                                    &css,
                                );
                            }
                        }

                        let jsc_val = webkit6::javascriptcore::Value::new_string(
                            &ctx_clone,
                            Some(&response_json),
                        );
                        reply_clone.return_value(&jsc_val);
                    });
                    true
                },
            );
        }
    }

    /// Registers the trackerBlocked message handler to observe and record blocked tracker attempts.
    pub fn setup_tracker_block_listener<F: Fn(&str, &str, bool, Option<u64>) + 'static>(
        &self,
        callback: F,
    ) {
        let callback = Rc::new(callback);
        *self.tracker_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("trackerBlocked", Some(IPC_WORLD));
            let cb = callback.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("trackerBlocked"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > 8_192 {
                    return;
                }
                let now = std::time::Instant::now();
                let (win_start, count) = rate.get();
                if now.duration_since(win_start) >= std::time::Duration::from_secs(1) {
                    rate.set((now, 1));
                } else if count >= 60 {
                    return;
                } else {
                    rate.set((win_start, count + 1));
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    if let Some(url) = obj.get("url").and_then(|u| u.as_str()) {
                        if url.len() > 2048 {
                            log::warn!(
                                "SECURITY: trackerBlocked ignored URL exceeding 2048 characters"
                            );
                            return;
                        }
                        let rule = obj
                            .get("rule")
                            .and_then(|r| r.as_str())
                            .unwrap_or("Content Filter");
                        if rule.len() > 128 {
                            return;
                        }
                        if let Some((domain, classified_rule)) =
                            crate::privacy::tracker_stats::classify_tracker(url)
                        {
                            cb(&domain, &classified_rule, is_private, None);
                        } else if let Ok(parsed_url) = url::Url::parse(url) {
                            if let Some(host) = parsed_url.host_str() {
                                cb(host, rule, is_private, None);
                            }
                        } else if url.contains("gen_204") {
                            cb(
                                "google.com/gen_204",
                                "Google Telemetry (gen_204)",
                                is_private,
                                None,
                            );
                        } else if url.contains("client_204") {
                            cb(
                                "google.com/client_204",
                                "Google Telemetry (client_204)",
                                is_private,
                                None,
                            );
                        }
                    }
                }
            });
        }
    }

    /// Registers the fingerprintDefended message handler to receive client-side protection stats.
    pub fn setup_fingerprint_listener<F: Fn(&str, u64, bool) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.fingerprint_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("fingerprintDefended", Some(IPC_WORLD));
            let cb = callback.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("fingerprintDefended"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > MAX_FINGERPRINT_IPC_BYTES {
                    return;
                }
                if !allow_rate_limited_event(
                    &rate,
                    std::time::Instant::now(),
                    MAX_FINGERPRINT_IPC_PER_SEC,
                ) {
                    return;
                }
                match parse_fingerprint_ipc_payload(json_str) {
                    Ok(Some((vector, count))) => cb(vector, count, is_private),
                    Ok(None) => {}
                    Err(invalid) => {
                        log::warn!(
                            "SECURITY: fingerprintDefended rejected invalid vector {invalid:?}"
                        );
                    }
                }
            });
        }
    }

    /// Registers the settingsChange message handler to observe and persist settings from first-party pages.
    /// Strictly requires a matching session token to prevent untrusted web pages from mutating browser configuration.
    pub fn setup_settings_change_listener<F: Fn(&str, &str) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.settings_callback.borrow_mut() = Some(callback.clone());
        let expected_token = self.ipc_token.clone();
        for ucm in self.all_ucms() {
            ucm.register_script_message_handler("settingsChange", Some(IPC_WORLD));
            let cb = callback.clone();
            let token_clone = expected_token.clone();
            ucm.connect_script_message_received(Some("settingsChange"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > 4_096 {
                    return;
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let msg_token = obj.get("token").and_then(|t| t.as_str()).unwrap_or("");
                    let token_matches = !msg_token.is_empty()
                        && msg_token.len() == token_clone.len()
                        && bool::from(msg_token.as_bytes().ct_eq(token_clone.as_bytes()));
                    if !token_matches {
                        log::warn!("Blocked unauthorized settingsChange IPC message (invalid or missing session token)");
                        return;
                    }
                    if let (Some(k), Some(v)) = (
                        obj.get("key").and_then(|k| k.as_str()),
                        obj.get("value").and_then(|v| v.as_str()),
                    ) {
                        cb(k, v);
                    }
                }
            });
        }
    }

    /// Registers the `takeTranslate` IPC handler for the local Bergamot WASM translator.
    pub fn setup_translate_listener<F: Fn(&str) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.translate_callback.borrow_mut() = Some(callback.clone());
        for ucm in self.all_ucms() {
            ucm.register_script_message_handler("takeTranslate", Some(IPC_WORLD));
            let cb = callback.clone();
            ucm.connect_script_message_received(Some("takeTranslate"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() <= 262_144 {
                    cb(json_str);
                }
            });
        }
    }

    /// Registers the `takeTranslatorHost` IPC handler for the internal Bergamot WASM host WebView.
    pub fn setup_translator_host_listener<F: Fn(&str, bool, u64) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.translator_host_callback.borrow_mut() = Some(callback);
    }

    /// Registers the `takeReaderMode` IPC handler for Reader Mode status and preference updates.
    pub fn setup_reader_mode_listener<
        F: Fn(bool, &str, Option<&str>, Option<u32>, bool) + 'static,
    >(
        &self,
        callback: F,
    ) {
        let callback = Rc::new(callback);
        *self.reader_mode_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("takeReaderMode", Some(IPC_WORLD));
            let cb = callback.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("takeReaderMode"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > MAX_READER_IPC_BYTES
                    || !allow_rate_limited_event(
                        &rate,
                        std::time::Instant::now(),
                        MAX_READER_IPC_PER_SEC,
                    )
                {
                    return;
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let active = obj.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
                    let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let theme = obj.get("theme").and_then(|v| v.as_str());
                    let font_size = obj
                        .get("fontSize")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u32::try_from(n).ok());
                    cb(active, url, theme, font_size, is_private);
                }
            });
        }
    }

    /// Registers the `takeAction` IPC handler for internal pages (e.g. adding a favorite from start page).
    pub fn setup_action_listener<F: Fn(&str, bool) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.action_callback.borrow_mut() = Some(callback.clone());
        let expected_token = self.action_token.clone();
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("takeAction", Some(IPC_WORLD));
            let cb = callback.clone();
            let token_clone = expected_token.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("takeAction"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > MAX_ACTION_IPC_BYTES
                    || !allow_rate_limited_event(
                        &rate,
                        std::time::Instant::now(),
                        MAX_ACTION_IPC_PER_SEC,
                    )
                {
                    return;
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let msg_token = obj.get("token").and_then(|t| t.as_str()).unwrap_or("");
                    if !verify_action_token(&token_clone, msg_token) {
                        log::warn!("Blocked unauthorized takeAction IPC message (invalid or missing action token)");
                        return;
                    }
                    cb(json_str, is_private);
                }
            });
        }
    }

    /// Registers the `takeMedia` IPC handler for WebKit audio/video playback and mediaSession metadata.
    pub fn setup_media_listener<
        F: Fn(&str, &str, &str, &str, Option<f64>, Option<bool>, bool) + 'static,
    >(
        &self,
        callback: F,
    ) {
        let callback = Rc::new(callback);
        *self.media_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("takeMedia", Some(IPC_WORLD));
            let cb = callback.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("takeMedia"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > 16_384 {
                    return;
                }
                let now = std::time::Instant::now();
                let (win_start, count) = rate.get();
                if now.duration_since(win_start) >= std::time::Duration::from_secs(1) {
                    rate.set((now, 1));
                } else if count >= 20 {
                    return;
                } else {
                    rate.set((win_start, count + 1));
                }
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let event = obj.get("event").and_then(|v| v.as_str()).unwrap_or("");
                    let title = obj.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    let artist = obj.get("artist").and_then(|v| v.as_str()).unwrap_or("");
                    let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let position = obj.get("position").and_then(|v| v.as_f64());
                    let dirty = obj.get("dirty").and_then(|v| v.as_bool());
                    cb(event, title, artist, url, position, dirty, is_private);
                }
            });
        }
    }

    /// Registers the `takeThemeColor` IPC handler in `IPC_WORLD` for adaptive chrome colors.
    pub fn setup_theme_color_listener<
        F: Fn(Option<crate::ui::adaptive_color::Rgb>, &str, bool) + 'static,
    >(
        &self,
        callback: F,
    ) {
        let callback = Rc::new(callback);
        *self.theme_color_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("takeThemeColor", Some(IPC_WORLD));
            let cb = callback.clone();
            let rate = Rc::new(std::cell::Cell::new((std::time::Instant::now(), 0u32)));
            ucm.connect_script_message_received(Some("takeThemeColor"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if json_str.len() > 2048 {
                    return;
                }
                let now = std::time::Instant::now();
                let (win_start, count) = rate.get();
                if now.duration_since(win_start) >= std::time::Duration::from_secs(1) {
                    rate.set((now, 1));
                } else if count >= 5 {
                    return;
                } else {
                    rate.set((win_start, count + 1));
                }
                if let Some((color, href)) =
                    crate::ui::adaptive_color::parse_theme_color_payload(json_str)
                {
                    cb(color, &href, is_private);
                }
            });
        }
    }

    #[cfg(any(debug_assertions, test))]
    pub(super) fn create_console_interceptor_script() -> UserScript {
        let script_source = r#"
        (function() {
            if (window.__take_console_hooked__) return;
            window.__take_console_hooked__ = true;
            const origLog = console.log;
            console.log = function(...args) {
                origLog.apply(console, args);
                try {
                    const msg = args.map(a => (typeof a === 'object' && a !== null) ? JSON.stringify(a) : String(a)).join(' ');
                    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.consoleMessage) {
                        window.webkit.messageHandlers.consoleMessage.postMessage(msg);
                    }
                } catch(e) {}
            };
        })();
        "#;

        UserScript::new(
            script_source,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        )
    }

    #[cfg(any(debug_assertions, test))]
    pub(super) fn register_console_interceptor_handlers(ucm: &UserContentManager, test_mode: bool) {
        ucm.register_script_message_handler("consoleMessage", None);
        ucm.register_script_message_handler("testRunner", None);

        let process_console_message = move |value: &webkit6::javascriptcore::Value| {
            use std::io::Write;
            use std::sync::atomic::{AtomicBool, Ordering};
            static TEST_EXIT_SCHEDULED: AtomicBool = AtomicBool::new(false);

            let raw = value.to_str();
            let text = raw.as_str();
            if let Some(json_payload) = text.strip_prefix("TEST_RESULT: ") {
                log::info!("TEST_RESULT: {}", json_payload);
                println!("TEST_RESULT: {}", json_payload);
                let _ = std::io::stdout().flush();
                if test_mode && !TEST_EXIT_SCHEDULED.swap(true, Ordering::SeqCst) {
                    let all_passed = serde_json::from_str::<serde_json::Value>(json_payload)
                        .ok()
                        .and_then(|v| v.get("all_passed").and_then(|b| b.as_bool()))
                        .unwrap_or(false);
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(100),
                        move || {
                            std::process::exit(if all_passed { 0 } else { 1 });
                        },
                    );
                }
            }
        };

        ucm.connect_script_message_received(Some("consoleMessage"), move |_, val| {
            process_console_message(val);
        });

        ucm.connect_script_message_received(Some("testRunner"), move |_, val| {
            process_console_message(val);
        });
    }
}

const MAX_FINGERPRINT_IPC_BYTES: usize = 256;
const MAX_FINGERPRINT_IPC_PER_SEC: u32 = 20;
const MAX_ACTION_IPC_BYTES: usize = 16_384;
const MAX_ACTION_IPC_PER_SEC: u32 = 20;
const MAX_READER_IPC_BYTES: usize = 4_096;
const MAX_READER_IPC_PER_SEC: u32 = 10;
const MAX_COSMETIC_IPC_BYTES: usize = 65_536;
const MAX_COSMETIC_IPC_PER_SEC: u32 = 15;
const MAX_COSMETIC_CLASSES: usize = 500;
const MAX_COSMETIC_IDS: usize = 200;
const MAX_COSMETIC_EXCEPTIONS: usize = 256;
const MAX_COSMETIC_TOKEN_LEN: usize = 128;

fn verify_action_token(expected: &str, provided: &str) -> bool {
    !expected.is_empty()
        && !provided.is_empty()
        && bool::from(expected.as_bytes().ct_eq(provided.as_bytes()))
}

fn bounded_cosmetic_tokens(val: Option<&serde_json::Value>, max_items: usize) -> Vec<String> {
    val.and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_str()
                        .filter(|s| !s.is_empty() && s.len() <= MAX_COSMETIC_TOKEN_LEN)
                        .map(str::to_string)
                })
                .take(max_items)
                .collect()
        })
        .unwrap_or_default()
}

fn allow_rate_limited_event(
    rate: &std::cell::Cell<(std::time::Instant, u32)>,
    now: std::time::Instant,
    max_per_sec: u32,
) -> bool {
    let (win_start, count) = rate.get();
    if now.duration_since(win_start) >= std::time::Duration::from_secs(1) {
        rate.set((now, 1));
        true
    } else if count >= max_per_sec {
        false
    } else {
        rate.set((win_start, count + 1));
        true
    }
}

fn parse_fingerprint_ipc_payload(json_str: &str) -> Result<Option<(&'static str, u64)>, String> {
    if json_str.len() > MAX_FINGERPRINT_IPC_BYTES {
        return Ok(None);
    }
    let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Ok(None);
    };
    let Some(raw_vector) = obj.get("vector").and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    let vector = match raw_vector {
        "canvas" => "canvas",
        "webgl" => "webgl",
        "audio" => "audio",
        "fonts" => "fonts",
        "screen" => "screen",
        "navigator" => "navigator",
        "timezone" => "timezone",
        "touch" => "touch",
        "webrtc" => "webrtc",
        "timers" => "timers",
        other => return Err(other.to_string()),
    };
    let count = obj
        .get("count")
        .and_then(|c| c.as_u64())
        .unwrap_or(1)
        .clamp(1, 100);
    Ok(Some((vector, count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_ipc_enforces_size_vector_clamp_and_rate_limit() {
        assert_eq!(
            parse_fingerprint_ipc_payload(r#"{"vector":"canvas","count":500}"#),
            Ok(Some(("canvas", 100)))
        );
        assert!(parse_fingerprint_ipc_payload(r#"{"vector":"bogus","count":1}"#).is_err());

        let oversized = format!(r#"{{"vector":"canvas","pad":"{}"}}"#, "a".repeat(300));
        assert!(oversized.len() > MAX_FINGERPRINT_IPC_BYTES);
        assert_eq!(parse_fingerprint_ipc_payload(&oversized), Ok(None));

        let t0 = std::time::Instant::now();
        let rate = std::cell::Cell::new((t0, 0u32));
        for _ in 0..MAX_FINGERPRINT_IPC_PER_SEC {
            assert!(allow_rate_limited_event(
                &rate,
                t0,
                MAX_FINGERPRINT_IPC_PER_SEC
            ));
        }
        assert!(!allow_rate_limited_event(
            &rate,
            t0 + std::time::Duration::from_millis(500),
            MAX_FINGERPRINT_IPC_PER_SEC
        ));
        assert!(allow_rate_limited_event(
            &rate,
            t0 + std::time::Duration::from_secs(1),
            MAX_FINGERPRINT_IPC_PER_SEC
        ));
    }

    #[test]
    fn action_token_cosmetic_and_reader_ipc_bounds() {
        assert!(verify_action_token("secret-token-123", "secret-token-123"));
        assert!(!verify_action_token("secret-token-123", ""));
        assert!(!verify_action_token("", "secret-token-123"));
        assert!(!verify_action_token("secret-token-123", "wrong-token"));

        let huge = "x".repeat(MAX_COSMETIC_TOKEN_LEN + 1);
        let arr = serde_json::json!(["banner-ad", huge, "", "sponsor"]);
        let filtered = bounded_cosmetic_tokens(Some(&arr), 2);
        assert_eq!(
            filtered,
            vec!["banner-ad".to_string(), "sponsor".to_string()]
        );

        assert_eq!(MAX_ACTION_IPC_BYTES, 16_384);
        assert_eq!(MAX_READER_IPC_BYTES, 4_096);
        assert_eq!(MAX_COSMETIC_IPC_BYTES, 65_536);

        assert_eq!(
            cosmetic_origin_pattern("https://example.com/news?a=1").as_deref(),
            Some("https://example.com/*")
        );
        assert_eq!(
            cosmetic_origin_pattern("http://localhost:8080/page").as_deref(),
            Some("http://localhost:8080/*")
        );
        assert_eq!(cosmetic_origin_pattern("take://start/"), None);
        assert_eq!(cosmetic_origin_pattern("file:///tmp/a.html"), None);
    }
}
