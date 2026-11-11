//! Client-side Anti-Fingerprinting Shield for Hardened profile.
//!
//! Injects a high-performance stealth UserScript into all frames at document `Start`.
//! This defeats browser fingerprinting techniques (Canvas, AudioContext, WebGL,
//! Navigator User-Agent, Hardware concurrency, Timezone, Fonts, Screen dimensions, Touch)
//! while ensuring full compatibility with standard web applications and anti-bot verification systems.

use webkit6::{UserContentInjectedFrames, UserScript, UserScriptInjectionTime};

/// Embedded stealth JavaScript payload that neutralizes fingerprinting vectors.
pub const ANTI_FINGERPRINT_SCRIPT: &str =
    include_str!("../../resources/scripts/anti_fingerprint.js");

/// Generates a 256-bit cryptographically secure random session secret from /dev/urandom.
pub fn generate_session_secret() -> String {
    let mut buf = [0u8; 32];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        if f.read_exact(&mut buf).is_ok() {
            return buf.iter().map(|b| format!("{:02x}", b)).collect();
        }
    }
    format!("{:016x}{:016x}", glib::monotonic_time(), std::process::id())
}

/// Builds the stealth user script with per-domain exceptions for anti-fingerprinting and adblock.
pub fn create_user_script_with_exceptions(
    secret: &str,
    fp_disabled_domains: &[String],
    adblock_disabled_domains: &[String],
) -> UserScript {
    let script =
        build_script_with_exceptions(secret, fp_disabled_domains, adblock_disabled_domains);
    let mut block_patterns: Vec<String> = Vec::new();
    for d in fp_disabled_domains {
        let clean = d.trim().to_ascii_lowercase();
        if !clean.is_empty() {
            block_patterns.push(format!("https://{clean}/*"));
            block_patterns.push(format!("https://*.{clean}/*"));
            block_patterns.push(format!("http://{clean}/*"));
            block_patterns.push(format!("http://*.{clean}/*"));
        }
    }
    let block_refs: Vec<&str> = block_patterns.iter().map(|s| s.as_str()).collect();
    UserScript::new(
        &script,
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        &[],
        &block_refs,
    )
}

#[cfg(test)]
pub fn build_script_with_secret(secret: &str) -> String {
    build_script_with_exceptions(secret, &[], &[])
}

/// Substitutes the session salt and per-domain exception lists into the stealth JavaScript payload.
pub fn build_script_with_exceptions(
    secret: &str,
    fp_disabled_domains: &[String],
    adblock_disabled_domains: &[String],
) -> String {
    let lang = crate::i18n::current_language();
    let (nav_lang, nav_langs) = match lang {
        crate::i18n::UiLanguage::Ru => ("ru-RU", "['ru-RU', 'ru', 'en-US', 'en']"),
        crate::i18n::UiLanguage::En => ("en-US", "['en-US', 'en']"),
    };
    let fp_json = serde_json::to_string(fp_disabled_domains).unwrap_or_else(|_| "[]".to_string());
    let adblock_json =
        serde_json::to_string(adblock_disabled_domains).unwrap_or_else(|_| "[]".to_string());
    ANTI_FINGERPRINT_SCRIPT
        .replace("/*__TAKE_SESSION_SECRET__*/", secret)
        .replace("/*__TAKE_NAV_LANG__*/", nav_lang)
        .replace("/*__TAKE_NAV_LANGS__*/", nav_langs)
        .replace("/*__TAKE_FP_DISABLED_DOMAINS__*/[]", &fp_json)
        .replace("/*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[]", &adblock_json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_is_non_empty_and_valid() {
        assert!(!ANTI_FINGERPRINT_SCRIPT.trim().is_empty());
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("farbledCanvases"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("SESSION_SALT"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("__take_anti_fingerprint_installed__"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("__take_farbled__"));

        let secret = generate_session_secret();
        assert_eq!(secret.len(), 64);
        let built = build_script_with_secret(&secret);
        assert!(built.contains(&secret));
        assert!(!built.contains("/*__TAKE_SESSION_SECRET__*/"));
    }

    #[test]
    fn test_user_agent_and_platform_spoofing() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Macintosh; Intel Mac OS X 10_15_7"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("MacIntel"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Apple Computer, Inc."));
    }

    #[test]
    fn test_timezone_and_date_masking() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("America/New_York"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getTimezoneOffset"));
    }

    #[test]
    fn test_screen_normalization() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("1920"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("1080"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("colorDepth"));
    }

    #[test]
    fn test_font_shield_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("fonts.check"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("queryLocalFonts"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ALLOWED_MACOS_FONTS"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'courier'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'palatino'"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("offsetWidth"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("offsetHeight"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("getBoundingClientRect"));
    }

    #[test]
    fn test_touch_support_disabled() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("maxTouchPoints"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ontouchstart"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("TouchEvent"));
    }

    #[test]
    fn test_canvas_protection_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getImageData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("toDataURL"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("toBlob"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createPrng"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getDomainSeed"));
    }

    #[test]
    fn test_webgl_masking_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("UNMASKED_VENDOR_WEBGL"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("UNMASKED_RENDERER_WEBGL"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Apple Inc."));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Apple GPU"));
    }

    #[test]
    fn test_audio_protection_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getChannelData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("copyFromChannel"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getFloatFrequencyData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getByteFrequencyData"));
    }

    #[test]
    fn test_stealth_wrappers_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("[native code]"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("registerNative"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("stealthToString"));
    }

    #[test]
    fn test_webp_feature_detection_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("data:image/webp;base64,"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("image/webp"));
    }

    #[test]
    fn test_hardware_concurrency_and_device_memory_fixed() {
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("definePropertyStealth(Navigator.prototype, 'hardwareConcurrency', 8)"));
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("definePropertyStealth(Navigator.prototype, 'deviceMemory', 8)"));
    }

    #[test]
    fn test_timer_coarsening_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("TIMER_RESOLUTION_MS = 20"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("performance.now"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("requestAnimationFrame"));
    }

    #[test]
    fn test_media_devices_and_webrtc_protection() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("enumerateDevices"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("RTCPeerConnection"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("userAgentData"));
    }

    #[test]
    fn test_network_header_safeguard_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("setRequestHeader"));
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"));
    }

    #[test]
    fn test_fingerprint_defense_telemetry_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("fingerprintDefended"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("recordDefense"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("flushFingerprintBatch"));
    }

    #[test]
    fn test_worker_insulation_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("WorkerNavigator"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("wrapWorkerConstructor"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("SharedWorker"));
    }

    #[test]
    fn test_stealth_getter_naming_and_dpr() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'get ' + prop"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("devicePixelRatio"));
    }

    #[test]
    fn test_isolated_world_bridge_and_webkit_masking() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("__take_bridge_"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("delete window.webkit"));
    }
}
