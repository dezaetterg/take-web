use super::*;

fn webkit_feature_state(settings: &Settings, target_id: &str) -> Option<bool> {
    let features = Settings::all_features()?;
    for i in 0..features.length() {
        let Some(feat) = features.get(i) else {
            continue;
        };
        if feat.identifier().as_deref() == Some(target_id) {
            return Some(settings.is_feature_enabled(&feat));
        }
    }
    None
}

fn assert_feature_if_present(settings: &Settings, target_id: &str, expected: bool) {
    if let Some(actual) = webkit_feature_state(settings, target_id) {
        assert_eq!(
            actual, expected,
            "unexpected WebKitFeature {target_id} state: expected {expected}, got {actual}"
        );
    }
}

fn assert_common_hardened_and_compat_features(engine: &BrowserEngine) {
    for (id, expected) in [
        ("UseGiantTiles", false),
        ("AcceleratedCompositingForFixedPosition", false),
        ("BlobFileAccessEnforcement", true),
        ("ContentDispositionAttachmentSandbox", true),
        ("HiddenPageDOMTimerThrottlingAutoIncreases", true),
        ("ShouldDropNearSuspendedAssertionAfterDelay", true),
        ("VerifyWindowOpenUserGestureFromUIProcess", true),
        ("GlobalPrivacyControl", true),
        ("ShouldAllowUserInstalledFonts", false),
        ("EnumeratingVisibleNetworkInterfaces", false),
        ("ExposeCaptureDevicesAfterCapture", false),
        ("ExposeDefaultSpeakerAsSpecificDevice", false),
        ("Gamepads", true),
        ("SpeechSynthesisAPI", true),
    ] {
        assert_feature_if_present(&engine.web_settings, id, expected);
    }

    for (id, expected) in [
        ("UseGiantTiles", false),
        ("AcceleratedCompositingForFixedPosition", false),
        ("BlobFileAccessEnforcement", true),
        ("ContentDispositionAttachmentSandbox", true),
        ("HiddenPageDOMTimerThrottlingAutoIncreases", true),
        ("ShouldDropNearSuspendedAssertionAfterDelay", true),
        ("ShouldAllowUserInstalledFonts", true),
        ("Gamepads", true),
        ("SpeechSynthesisAPI", true),
        ("BeaconAPI", true),
    ] {
        assert_feature_if_present(&engine.compat_settings, id, expected);
    }

    // Keep Gamepads and SpeechSynthesisAPI identical across all Settings instances so
    // `view.set_settings(...)` transitions cannot trigger WebKitGTK's `createNewPage` crash.
    for id in ["Gamepads", "SpeechSynthesisAPI"] {
        assert_eq!(
            webkit_feature_state(&engine.web_settings, id),
            webkit_feature_state(&engine.internal_settings, id),
            "{id} must match between web_settings and internal_settings"
        );
        assert_eq!(
            webkit_feature_state(&engine.web_settings, id),
            webkit_feature_state(&engine.compat_settings, id),
            "{id} must match between web_settings and compat_settings"
        );
    }
}

#[test]
fn test_url_resolution() {
    assert_eq!(BrowserEngine::resolve_url(""), "take://start");
    assert_eq!(
        BrowserEngine::resolve_url("take://settings"),
        "take://settings"
    );
    assert_eq!(
        BrowserEngine::resolve_url("take://trackers"),
        "take://trackers"
    );
    assert_eq!(
        BrowserEngine::resolve_url("take://privacy"),
        "take://trackers"
    );
    assert_eq!(
        BrowserEngine::resolve_url("https://example.com"),
        "https://example.com"
    );
    assert_eq!(
        BrowserEngine::resolve_url("http://example.com"),
        "https://example.com"
    );
    assert_eq!(
        BrowserEngine::resolve_url("http://localhost:3000"),
        "http://localhost:3000"
    );
    assert_eq!(
        BrowserEngine::resolve_url("example.com"),
        "https://example.com"
    );
    assert_eq!(
        BrowserEngine::resolve_url(
            "https://example.com/search?q=rust&utm_source=twitter&utm_medium=social"
        ),
        "https://example.com/search?q=rust"
    );
    assert_eq!(
        BrowserEngine::resolve_url("example.com/item?id=42&fbclid=IwAR123&yclid=987"),
        "https://example.com/item?id=42"
    );
    assert_eq!(BrowserEngine::resolve_url("about:blank"), "about:blank");
    assert_eq!(BrowserEngine::resolve_url("about:///blank"), "about:blank");
    assert_eq!(BrowserEngine::resolve_url("about://blank"), "about:blank");
    assert_eq!(BrowserEngine::resolve_url("about://blank/"), "about:blank");
    assert_eq!(
        BrowserEngine::resolve_url("about:config"),
        "take://settings"
    );
    assert_eq!(
        BrowserEngine::resolve_url("about:settings"),
        "take://settings"
    );
    assert_eq!(BrowserEngine::resolve_url("about:start"), "take://start");
    assert_eq!(BrowserEngine::resolve_url("about:gpu"), "about:gpu");
    assert_eq!(
        BrowserEngine::resolve_url("arch linux rust"),
        "https://duckduckgo.com/?q=arch+linux+rust&kl=us-en"
    );
}

#[test]
fn test_url_resolution_with_various_engines() {
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "startpage"),
        "https://www.startpage.com/do/dsearch?q=arch+linux&cat=web&language=english"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "google"),
        "https://www.google.com/search?q=arch+linux&hl=en"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "yandex"),
        "https://yandex.ru/search/?text=arch+linux"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "bing"),
        "https://www.bing.com/search?q=arch+linux&setlang=en"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "brave"),
        "https://search.brave.com/search?q=arch+linux"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "ecosia"),
        "https://www.ecosia.org/search?q=arch+linux"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "qwant"),
        "https://www.qwant.com/?q=arch+linux"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "perplexity"),
        "https://www.perplexity.ai/search?q=arch+linux"
    );
    assert!(
        BrowserEngine::resolve_url_with_engine("arch linux", "wikipedia")
            .contains("wikipedia.org/wiki/Special:Search?search=arch+linux")
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "duckduckgo"),
        "https://duckduckgo.com/?q=arch+linux&kl=us-en"
    );
    assert_eq!(
        BrowserEngine::resolve_url_with_engine("arch linux", "https://searx.be/search?q=%s"),
        "https://searx.be/search?q=arch+linux"
    );
}

#[test]
fn test_logical_url_maps_take_scheme_and_never_spoofs_from_files() {
    assert_eq!(BrowserEngine::logical_url("take://start/"), "take://start");
    assert_eq!(
        BrowserEngine::logical_url("take://settings/#about"),
        "take://settings"
    );
    assert_eq!(
        BrowserEngine::logical_url("take://privacy/"),
        "take://trackers"
    );
    assert_eq!(
        BrowserEngine::logical_url("take://test-suite/"),
        "take://test-suite"
    );
    assert_eq!(BrowserEngine::logical_url("about:///blank"), "about:blank");
    assert_eq!(BrowserEngine::logical_url("about://blank/"), "about:blank");
    assert_eq!(
        BrowserEngine::logical_url("https://example.com/"),
        "https://example.com/"
    );
    // A local file must never be displayed as an internal page.
    assert_eq!(
        BrowserEngine::logical_url("file:///tmp/settings/index.html"),
        "file:///tmp/settings/index.html"
    );
}

#[test]
fn test_is_internal_uri_and_settings_isolation() {
    assert!(BrowserEngine::is_internal_uri("take://start"));
    assert!(BrowserEngine::is_internal_uri("take://start/"));
    assert!(BrowserEngine::is_internal_uri("take://settings"));
    assert!(BrowserEngine::is_internal_uri("take://settings/#about"));
    assert!(BrowserEngine::is_internal_uri("take://trackers"));
    assert!(BrowserEngine::is_internal_uri("about:blank"));

    assert!(!BrowserEngine::is_internal_uri("https://example.com"));
    assert!(!BrowserEngine::is_internal_uri("http://localhost:3000"));
    assert!(!BrowserEngine::is_internal_uri(
        "https://google.com/search?q=test"
    ));
}

#[test]
fn test_ipc_token_and_filter_helpers() {
    let token = glib::uuid_string_random().to_string();
    assert_eq!(token.len(), 36);
    assert_eq!(token.matches('-').count(), 4);

    let secret = crate::privacy::anti_fingerprint::generate_session_secret();
    assert!(!secret.is_empty());

    let fc_path = ensure_isolated_fontconfig_file().expect("fontconfig file generated");
    let fc_xml = std::fs::read_to_string(&fc_path).expect("read generated fontconfig");
    assert!(fc_xml.contains("<rejectfont>"));
    assert!(fc_xml.contains("<pattern></pattern>"));
    assert!(fc_xml.contains("Liberation Sans"));
    assert!(fc_xml.contains("Noto Color Emoji"));
    assert!(!fc_xml.contains("/etc/fonts/conf.d"));
    assert!(!fc_xml.contains("Helvetica Neue"));
    assert!(!fc_xml.contains("Georgia"));
    assert!(!fc_xml.contains("<glob>*/urw-base35*</glob>"));

    assert_eq!(
        BrowserEngine::content_filter_signature(b"abc"),
        BrowserEngine::content_filter_signature(b"abc")
    );
    assert_ne!(
        BrowserEngine::content_filter_signature(b"abc"),
        BrowserEngine::content_filter_signature(b"abd")
    );
    let norm = BrowserEngine::normalized_adblock_domains(&[
        "https://www.Example.COM/foo".to_string(),
        "example.com".to_string(),
        "alpha.org".to_string(),
    ]);
    assert_eq!(
        norm,
        vec!["alpha.org".to_string(), "example.com".to_string()]
    );
    assert_eq!(
        BrowserEngine::content_filter_signature_with_exceptions(b"abc", &[]),
        BrowserEngine::content_filter_signature(b"abc")
    );
    assert_ne!(
        BrowserEngine::content_filter_signature_with_exceptions(b"abc", &norm),
        BrowserEngine::content_filter_signature(b"abc")
    );
    assert_eq!(
        BrowserEngine::content_filter_signature_with_exceptions(b"abc", &norm),
        BrowserEngine::content_filter_signature_with_exceptions(
            b"abc",
            &BrowserEngine::normalized_adblock_domains(&[
                "alpha.org".to_string(),
                "example.com".to_string()
            ])
        )
    );

    let hardened_defaults = StartupPrivacyConfig::default();
    assert!(hardened_defaults.anti_fp_enabled);

    let (fp_disabled, adblock_disabled) = BrowserEngine::partition_privacy_exceptions(&[
        crate::storage::models::SitePrivacyException {
            domain: "https://www.Example.COM/path".to_string(),
            disable_adblock: true,
            disable_fingerprint: true,
            created_at: 0,
        },
        crate::storage::models::SitePrivacyException {
            domain: "ads-only.org".to_string(),
            disable_adblock: true,
            disable_fingerprint: false,
            created_at: 0,
        },
    ]);
    assert_eq!(fp_disabled, vec!["example.com".to_string()]);
    assert_eq!(
        adblock_disabled,
        vec!["example.com".to_string(), "ads-only.org".to_string()]
    );
}

#[test]
fn test_engine_webkit_profiles_and_sessions() {
    crate::ui::gtk_test::run_on_gtk_thread(|| {
        use gtk4::prelude::DisplayExt;

        let Some(display) = gtk4::gdk::Display::default() else {
            eprintln!(
                "Skipping test_engine_webkit_profiles_and_sessions: missing default GDK display"
            );
            return;
        };
        if let Err(err) = display.prepare_gl() {
            eprintln!(
                "Skipping test_engine_webkit_profiles_and_sessions: GDK GL unavailable ({err})"
            );
            return;
        }

        let hardened = BrowserEngine::new(true);
        assert_eq!(hardened.ipc_token().len(), 36);
        assert_eq!(hardened.action_token().len(), 36);
        assert_eq!(hardened.bridge_token().len(), 64);

        // Verify GTK icon theme switching logic
        crate::ui::icons::apply_icon_theme_mode(&display, "takeweb");
        let s = gtk4::Settings::for_display(&display);
        assert_eq!(s.gtk_icon_theme_name().as_deref(), Some("TakeWeb"));
        crate::ui::icons::apply_icon_theme_mode(&display, "system");
        crate::ui::icons::apply_icon_theme_mode(&display, "takeweb");
        assert_eq!(s.gtk_icon_theme_name().as_deref(), Some("TakeWeb"));
        assert_ne!(hardened.ipc_token(), hardened.action_token());
        assert_ne!(hardened.bridge_token(), hardened.ipc_token());
        assert_ne!(hardened.bridge_token(), hardened.action_token());
        let priv_sec_before = hardened.private_session_secret();
        let priv_bridge_before = hardened.private_bridge_token();
        assert_ne!(priv_sec_before, hardened.session_secret());
        assert_ne!(priv_bridge_before, hardened.bridge_token());
        hardened.wipe_ephemeral_network();
        assert_ne!(hardened.private_session_secret(), priv_sec_before);
        assert_ne!(hardened.private_bridge_token(), priv_bridge_before);
        assert!(!hardened.is_fingerprint_disabled_for_url("https://accounts.google.com/"));
        assert_eq!(
            hardened.settings_for_uri("https://accounts.google.com/"),
            &hardened.web_settings
        );
        assert_eq!(
            hardened.settings_for_uri("take://settings"),
            &hardened.internal_settings
        );

        let ex = crate::storage::models::SitePrivacyException {
            domain: "accounts.google.com".to_string(),
            disable_adblock: false,
            disable_fingerprint: true,
            created_at: 0,
        };
        hardened.sync_site_privacy_exceptions(&[ex], None::<fn()>);
        assert!(hardened.is_fingerprint_disabled_for_url("https://accounts.google.com/o/oauth2"));
        assert_eq!(
            hardened.settings_for_uri("https://accounts.google.com/o/oauth2"),
            &hardened.compat_settings
        );
        assert_eq!(
            hardened.compat_settings.user_agent().as_deref(),
            Settings::new().user_agent().as_deref()
        );
        assert_eq!(
            hardened.web_settings.user_agent().as_deref(),
            Some(crate::browser::network::HARDENED_USER_AGENT)
        );

        // Verify runtime privacy setting propagation to lazy and active ephemeral sessions,
        // plus private-mode-only fingerprint exceptions (keeps WebKit NetworkSession allocations on one thread).
        let engine = BrowserEngine::new(true);
        assert_common_hardened_and_compat_features(&engine);
        for id in ["GamepadVibrationActuator", "BeaconAPI"] {
            assert_feature_if_present(&engine.web_settings, id, true);
        }
        assert!(!engine.is_standardize_language_enabled());
        engine.set_standardize_language(true);
        assert!(engine.is_standardize_language_enabled());
        engine.set_standardize_language(false);
        assert!(!engine.is_standardize_language_enabled());
        assert!(!engine.is_strict_fingerprint_enabled());
        engine.set_anti_fingerprint(true);
        engine.set_strict_fingerprint(true);
        assert!(engine.is_strict_fingerprint_enabled());
        for id in ["GamepadVibrationActuator", "BeaconAPI"] {
            assert_feature_if_present(&engine.web_settings, id, false);
            assert_feature_if_present(&engine.compat_settings, id, true);
        }
        assert_common_hardened_and_compat_features(&engine);
        assert_eq!(
            engine.web_settings.user_agent().as_deref(),
            Some(crate::browser::network::HARDENED_USER_AGENT)
        );
        assert_eq!(
            engine.compat_settings.user_agent().as_deref(),
            Settings::new().user_agent().as_deref()
        );
        engine.set_strict_fingerprint(false);
        assert!(!engine.is_strict_fingerprint_enabled());
        for id in ["GamepadVibrationActuator", "BeaconAPI"] {
            assert_feature_if_present(&engine.web_settings, id, true);
        }
        assert_eq!(
            engine.web_settings.user_agent().as_deref(),
            Some(crate::browser::network::HARDENED_USER_AGENT)
        );

        engine.set_https_only(false);
        engine.set_itp_enabled(false);
        engine.set_cookie_policy("never");
        assert!(!engine.is_https_only());

        let eph = engine.get_or_create_ephemeral_network();
        assert!(!eph.is_https_only());
        assert!(!eph.session().is_itp_enabled());

        engine.set_https_only(true);
        engine.set_itp_enabled(true);
        assert!(engine.is_https_only());
        assert!(eph.is_https_only());
        assert!(eph.session().is_itp_enabled());

        engine.add_private_fp_exception("facebook.com");
        assert!(!engine.is_fingerprint_disabled_for_url("https://www.facebook.com/"));
        assert!(
            engine.is_fingerprint_disabled_for_url_with_privacy("https://www.facebook.com/", true)
        );
        assert_eq!(
            engine.settings_for_uri_with_privacy("https://www.facebook.com/", true),
            &engine.compat_settings
        );

        engine.wipe_ephemeral_network();
        assert!(
            !engine.is_fingerprint_disabled_for_url_with_privacy("https://www.facebook.com/", true)
        );

        let prod_like = BrowserEngine::new(false);
        assert!(!prod_like.web_settings.enables_developer_extras());
        assert!(!prod_like.compat_settings.enables_developer_extras());
        assert_eq!(
            prod_like.internal_settings.enables_developer_extras(),
            cfg!(debug_assertions)
        );
        assert!(!prod_like
            .settings_for_uri("https://example.com")
            .enables_developer_extras());
        assert_eq!(
            prod_like
                .settings_for_uri("take://settings")
                .enables_developer_extras(),
            cfg!(debug_assertions)
        );

        let startup_cfg = StartupPrivacyConfig {
            adblock_enabled: false,
            anti_fp_enabled: true,
            strict_fp_enabled: true,
            standardize_language_enabled: true,
            itp_enabled: false,
            https_only_enabled: false,
            cookie_policy: "never".to_string(),
            proxy_mode: "default".to_string(),
            proxy_url: String::new(),
            exceptions: vec![crate::storage::models::SitePrivacyException {
                domain: "example.com".to_string(),
                disable_adblock: true,
                disable_fingerprint: true,
                created_at: 0,
            }],
            enabled_filter_lists: StartupPrivacyConfig::default_filter_lists(),
        };
        let batched = BrowserEngine::with_startup_privacy(true, startup_cfg);
        assert!(batched.is_strict_fingerprint_enabled());
        assert_common_hardened_and_compat_features(&batched);
        for id in ["GamepadVibrationActuator", "BeaconAPI"] {
            assert_feature_if_present(&batched.web_settings, id, false);
        }
        assert!(batched.is_standardize_language_enabled());
        assert!(!batched.is_https_only());
        assert!(batched.is_adblock_disabled_for_url("https://sub.example.com/"));
        assert!(batched.is_fingerprint_disabled_for_url("https://sub.example.com/"));
        assert_eq!(
            batched.site_exception_flags("https://sub.example.com/", false),
            (true, true)
        );
        assert_eq!(
            batched.site_exception_flags("https://sub.example.com/", true),
            (false, false)
        );
        assert!(
            !batched.is_fingerprint_disabled_for_url_with_privacy("https://sub.example.com/", true)
        );
        assert!(BrowserEngine::should_keep_fallback_content_filter(
            true, false
        ));
        assert!(BrowserEngine::should_keep_fallback_content_filter(
            true, true
        ));
        assert!(BrowserEngine::should_keep_fallback_content_filter(
            false, true
        ));
        let filter_bytes =
            BrowserEngine::build_content_filter_bytes("[]", &["example.com".to_string()]);
        let parsed: Vec<serde_json::Value> =
            serde_json::from_slice(&filter_bytes).expect("valid content filter json");
        let ignore_idx = parsed
            .iter()
            .position(|v| v["action"]["type"] == "ignore-previous-rules")
            .expect("ignore-previous-rules present");
        let pna_block_idx = parsed
            .iter()
            .position(|v| {
                v["action"]["type"] == "block"
                    && v["trigger"]["url-filter"]
                        .as_str()
                        .is_some_and(|s| s.contains("127\\.[0-9]+"))
            })
            .expect("PNA block rule present");
        assert!(pna_block_idx > ignore_idx);
        for needle in [
            r"\.local[:/]",
            r"\.internal[:/]",
            r"\.lan[:/]",
            r"127\.[0-9]+[:/]",
            r"0x7f[0-9a-f]+[:/]",
            r"100\.6[4-9]",
            "fe[89ab]",
            "f[cd]",
            "::ffff:",
        ] {
            assert!(
                parsed[ignore_idx + 1..].iter().any(|v| {
                    v["action"]["type"] == "block"
                        && v["trigger"]["url-filter"]
                            .as_str()
                            .is_some_and(|s| s.contains(needle))
                }),
                "missing PNA rule containing {needle}"
            );
        }
        assert!(!BrowserEngine::should_include_adblock_in_content_filter(
            true, true
        ));
        assert!(!BrowserEngine::should_include_adblock_in_content_filter(
            true, false
        ));
        assert!(BrowserEngine::should_include_adblock_in_content_filter(
            false, true
        ));
        assert!(!BrowserEngine::should_include_adblock_in_content_filter(
            false, false
        ));
        let pna_only_bytes = BrowserEngine::build_content_filter_bytes_with_mode(
            include_str!("../../../resources/filters/default_rules.json"),
            &["example.com".to_string()],
            false,
        );
        let pna_only: Vec<serde_json::Value> =
            serde_json::from_slice(&pna_only_bytes).expect("valid pna-only json");
        assert_eq!(pna_only.len(), 24);
        assert!(!pna_only.iter().any(|v| {
            v["trigger"]["url-filter"]
                .as_str()
                .is_some_and(|s| s.contains("doubleclick"))
                || v["action"]["type"] == "ignore-previous-rules"
        }));
        assert!(!BrowserEngine::compute_effective_webrtc_protection(
            false, "default"
        ));
        assert!(!BrowserEngine::compute_effective_webrtc_protection(
            false, "none"
        ));
        assert!(BrowserEngine::compute_effective_webrtc_protection(
            false, "custom"
        ));
        assert!(BrowserEngine::compute_effective_webrtc_protection(
            true, "default"
        ));
        assert!(BrowserEngine::compute_effective_webrtc_protection(
            true, "custom"
        ));
        assert_eq!(
            batched.resolve_url_for("http://example.com/path?utm_source=x"),
            "http://example.com/path"
        );
        assert_eq!(
            batched.resolve_url_with_engine_for("http://example.com/login", "duckduckgo"),
            "http://example.com/login"
        );
        batched.set_https_only(true);
        assert_eq!(
            batched.resolve_url_for("http://example.com/path?utm_source=x"),
            "https://example.com/path"
        );

        let second = BrowserEngine::new(true);
        assert_ne!(batched.private_filter_dir, second.private_filter_dir);
    });
}

#[test]
fn test_active_web_context_uses_utc_override_in_strict() {
    crate::ui::gtk_test::run_on_gtk_thread(|| {
        let balanced = BrowserEngine::new(true);
        assert!(balanced
            .active_web_context(false)
            .time_zone_override()
            .is_none());
        assert!(balanced
            .active_web_context(true)
            .time_zone_override()
            .is_none());

        balanced.set_strict_fingerprint(true);
        assert_eq!(
            balanced
                .active_web_context(false)
                .time_zone_override()
                .as_deref(),
            Some("UTC")
        );
        assert_eq!(
            balanced
                .active_web_context(true)
                .time_zone_override()
                .as_deref(),
            Some("UTC")
        );

        balanced.set_strict_fingerprint(false);
        assert!(balanced
            .active_web_context(false)
            .time_zone_override()
            .is_none());
        assert!(balanced
            .active_web_context(true)
            .time_zone_override()
            .is_none());
    });
}

#[test]
fn test_youtube_shorts_smooth_scroll_script_guards() {
    let script = include_str!("../../../resources/scripts/youtube_shorts_smooth_scroll.js");
    assert!(script.contains("isShortsPage"));
    assert!(script.contains("h === 'youtube.com'"));
    assert!(script.contains("hasInnerScrollable"));
    assert!(script.contains("prefers-reduced-motion: reduce"));
    assert!(script.contains("scrollIntoView"));
    assert!(script.contains("#shorts-container"));
    assert!(script.contains("ytd-engagement-panel-section-list-renderer"));
    assert!(script.contains("removeEventListener"));
    assert!(script.contains("yt-navigate-finish"));
}
