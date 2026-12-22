//! Client-side Anti-Fingerprinting Shield for Hardened profile.
//!
//! Injects a high-performance stealth UserScript into all frames at document `Start`.
//! This defeats browser fingerprinting techniques (Canvas, AudioContext, WebGL,
//! Navigator User-Agent, Hardware concurrency, Timezone, Fonts, Screen dimensions, Touch)
//! while ensuring full compatibility with standard web applications and anti-bot verification systems.

use webkit6::{UserContentInjectedFrames, UserScript, UserScriptInjectionTime};

/// Embedded stealth JavaScript payload that neutralizes fingerprinting vectors.
pub const ANTI_FINGERPRINT_SCRIPT: &str = concat!(
    include_str!("../../resources/scripts/anti_fingerprint/00_core_stealth.js"),
    include_str!("../../resources/scripts/anti_fingerprint/01_navigator_touch.js"),
    include_str!("../../resources/scripts/anti_fingerprint/02_timezone_intl.js"),
    include_str!("../../resources/scripts/anti_fingerprint/03_screen_media_telemetry.js"),
    include_str!("../../resources/scripts/anti_fingerprint/04_fonts_rects.js"),
    include_str!("../../resources/scripts/anti_fingerprint/05_canvas_webgl.js"),
    include_str!("../../resources/scripts/anti_fingerprint/06_audio_hardware.js"),
    include_str!("../../resources/scripts/anti_fingerprint/07_webrtc_network.js"),
    include_str!("../../resources/scripts/anti_fingerprint/08_workers.js"),
);

/// Fills `buf` from the OS CSPRNG. Never falls back to time/PID-derived values.
pub(crate) fn fill_csprng_bytes(buf: &mut [u8]) -> bool {
    if buf.is_empty() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        extern "C" {
            fn getrandom(buf: *mut std::ffi::c_void, buflen: usize, flags: u32) -> isize;
        }
        let mut filled = 0usize;
        while filled < buf.len() {
            let remaining = buf.len() - filled;
            let n = unsafe {
                getrandom(
                    buf[filled..].as_mut_ptr().cast::<std::ffi::c_void>(),
                    remaining,
                    0,
                )
            };
            if n > 0 {
                filled += n as usize;
            } else if n == 0 {
                break;
            } else {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
        }
        if filled == buf.len() {
            return true;
        }
    }
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(buf).is_ok() {
            return true;
        }
    }
    false
}

/// Generates a 256-bit cryptographically secure random session secret from the OS CSPRNG.
///
/// Fails closed (panics) if the OS CSPRNG is unavailable instead of returning predictable
/// time/PID-derived tokens that protect IPC authorization, anti-fingerprinting salts, and
/// private-mode isolation.
pub fn generate_session_secret() -> String {
    use std::fmt::Write;

    let mut buf = [0u8; 32];
    if !fill_csprng_bytes(&mut buf) {
        panic!("takeweb: OS CSPRNG unavailable; refusing to generate predictable security tokens");
    }
    let mut out = String::with_capacity(64);
    for b in buf {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Generates a 128-bit cryptographically secure random UUID v4 string backed by `generate_session_secret()`.
pub fn generate_csprng_uuid() -> String {
    let hex = generate_session_secret();
    let mut bytes = [0u8; 16];
    for (i, slot) in bytes.iter_mut().enumerate() {
        let idx = i * 2;
        if let Some(pair) = hex.get(idx..idx + 2) {
            *slot = u8::from_str_radix(pair, 16).unwrap_or(0);
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

pub struct AntiFpScriptOptions<'a> {
    pub secret: &'a str,
    pub bridge_token: &'a str,
    pub fp_disabled_domains: &'a [String],
    pub adblock_disabled_domains: &'a [String],
    pub standardize_language: bool,
    pub strict_fp_mode: bool,
    pub adblock_enabled: bool,
    pub web_extension_active: bool,
}

/// Builds the stealth user script with per-domain exceptions, language, and strict Linux mode options.
pub fn create_user_script_with_options(opts: &AntiFpScriptOptions<'_>) -> UserScript {
    let script = build_script(opts);
    let mut block_patterns: Vec<String> = vec!["take://*/*".to_string(), "file://*/*".to_string()];
    for d in opts.fp_disabled_domains {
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
    build_script_with_options(secret, &[], &[], false, false)
}

#[cfg(test)]
pub fn build_script_with_options(
    secret: &str,
    fp_disabled_domains: &[String],
    adblock_disabled_domains: &[String],
    standardize_language: bool,
    strict_fp_mode: bool,
) -> String {
    build_script(&AntiFpScriptOptions {
        secret,
        bridge_token: "",
        fp_disabled_domains,
        adblock_disabled_domains,
        standardize_language,
        strict_fp_mode,
        adblock_enabled: true,
        web_extension_active: false,
    })
}

/// Substitutes the session salt, bridge channel token, per-domain exception lists, and runtime flags.
pub fn build_script(opts: &AntiFpScriptOptions<'_>) -> String {
    let lang = if opts.standardize_language {
        crate::i18n::UiLanguage::En
    } else {
        crate::i18n::current_language()
    };
    let (nav_lang, nav_langs) = match lang {
        crate::i18n::UiLanguage::Ru => ("ru-RU", "['ru-RU', 'ru', 'en-US', 'en']"),
        crate::i18n::UiLanguage::En => ("en-US", "['en-US', 'en']"),
    };
    let fp_json =
        serde_json::to_string(opts.fp_disabled_domains).unwrap_or_else(|_| "[]".to_string());
    let adblock_json =
        serde_json::to_string(opts.adblock_disabled_domains).unwrap_or_else(|_| "[]".to_string());
    let strict_flag = if opts.strict_fp_mode { "true" } else { "false" };
    let adblock_flag = if opts.adblock_enabled {
        "true"
    } else {
        "false"
    };
    let web_ext_flag = if opts.web_extension_active {
        "true"
    } else {
        "false"
    };
    let bridge_prefix = if opts.bridge_token.len() >= 24 {
        &opts.bridge_token[..24]
    } else {
        opts.bridge_token
    };
    ANTI_FINGERPRINT_SCRIPT
        .replace("/*__TAKE_SESSION_SECRET__*/", opts.secret)
        .replace("/*__TAKE_BRIDGE_TOKEN__*/", bridge_prefix)
        .replace("/*__TAKE_STRICT_FP_MODE__*/", strict_flag)
        .replace("/*__TAKE_ADBLOCK_ENABLED__*/", adblock_flag)
        .replace("/*__TAKE_WEB_EXTENSION_ACTIVE__*/", web_ext_flag)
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
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("readOnlyAudioBuffers"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("clonedChannelCache"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("SESSION_SALT"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("__take_anti_fingerprint_installed__"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("__take_farbled__"));

        let secret = generate_session_secret();
        assert_eq!(secret.len(), 64);
        assert!(secret.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(secret, generate_session_secret());
        let built = build_script_with_secret(&secret);
        assert!(built.contains(&secret));
        assert!(!built.contains("/*__TAKE_SESSION_SECRET__*/"));
    }

    #[test]
    fn test_generate_csprng_uuid() {
        let u1 = generate_csprng_uuid();
        let u2 = generate_csprng_uuid();
        assert_eq!(u1.len(), 36);
        assert_eq!(u2.len(), 36);
        assert_ne!(u1, u2);
        let bytes = u1.as_bytes();
        assert_eq!(bytes[8], b'-');
        assert_eq!(bytes[13], b'-');
        assert_eq!(bytes[18], b'-');
        assert_eq!(bytes[23], b'-');
        assert_eq!(bytes[14], b'4');
        assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(u1, generate_csprng_uuid());
    }

    #[test]
    fn test_user_agent_and_platform_spoofing() {
        let balanced = build_script_with_options("secret", &[], &[], false, false);
        assert!(balanced.contains("const STRICT_FP_MODE = false;"));
        assert!(balanced.contains("X11; Linux x86_64"));
        assert!(balanced
            .contains("AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15"));
        assert!(!balanced.contains("Macintosh"));
        assert!(!balanced.contains("MacIntel"));
        assert!(balanced.contains("const TARGET_PLATFORM = 'Linux x86_64';"));
        assert!(balanced.contains("const TARGET_VENDOR = 'Apple Computer, Inc.';"));
        assert!(balanced.contains("globalPrivacyControl"));

        let strict = build_script_with_options("secret", &[], &[], true, true);
        assert!(strict.contains("const STRICT_FP_MODE = true;"));
        assert!(strict.contains(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15"
        ));
        assert!(!strict.contains("Macintosh"));
        assert!(!strict.contains("MacIntel"));
        assert!(strict.contains("const TARGET_PLATFORM = 'Linux x86_64';"));
        assert!(strict.contains("const TARGET_VENDOR = 'Apple Computer, Inc.';"));
        assert!(strict.contains("'en-US'"));
        assert!(strict.contains("['en-US', 'en']"));
    }

    #[test]
    fn test_timezone_and_date_masking() {
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("const SPOOFED_TIMEZONE = STRICT_FP_MODE ? 'UTC' : null;"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Coordinated Universal Time"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("America/New_York"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Europe/Moscow"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getTimezoneOffset"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("tzOffsetMinutes"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("utcWall"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("installDateAndIntlSpoof"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("DateTimeFormat"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("NumberFormat"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Collator"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("RelativeTimeFormat"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("PluralRules"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ListFormat"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("toLocaleString"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("toLocaleTimeString"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("toTimeString"));
    }

    #[test]
    fn test_screen_normalization() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("1920"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("1080"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("colorDepth"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("landscape-primary"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ScreenOrientation"));
    }

    #[test]
    fn test_font_shield_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("queryLocalFonts"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ALLOWED_LINUX_FONTS"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ALLOWED_STRICT_FONTS"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("FontFaceSet.prototype.check"));
        // Strict Linux DOM & CSS font probing shield
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("isAllowedStrictFont"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("FORBIDDEN_FONTS"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("offsetWidth"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("offsetHeight"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getBoundingClientRect"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getClientRects"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Range.prototype"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("measureText"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("bookman old style"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("bitstream vera sans mono"));
        let (_, allowed_sec) = ANTI_FINGERPRINT_SCRIPT
            .split_once("const ALLOWED_LINUX_FONTS = new Set([")
            .expect("ALLOWED_LINUX_FONTS present");
        let (allowed_linux, _) = allowed_sec
            .split_once("]);")
            .expect("ALLOWED_LINUX_FONTS end");
        assert!(!allowed_linux.contains("'adwaita sans'"));
        assert!(!allowed_linux.contains("'cantarell'"));
        assert!(!allowed_linux.contains("'helvetica neue'"));
        assert!(!allowed_linux.contains("'georgia'"));
        assert!(!allowed_linux.contains("'verdana'"));
        // Heuristic Guessing that caused /fonts false-positive inflation must remain removed
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("lower.includes('mono')"));
    }

    #[test]
    fn test_iframe_origin_client_rects_and_matchmedia() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getEffectiveHostname"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ancestorOrigins"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("perturbDomRect"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("perturbDomRectList"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("window.matchMedia"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("-webkit-device-pixel-ratio"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("prefers-color-scheme"));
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
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createImageBitmap"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createPrng"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getDomainSeed"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createPerturbedCanvasClone"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("applyRgbaPixelNoise"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("clearColor"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("data[pixelIdx + 3] = 1"));
    }

    #[test]
    fn test_webgl_masking_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("readPixels"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("WebGLRenderingContext"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("WebGL2RenderingContext"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("const TARGET_WEBGL_VENDOR = 'Apple Inc.';"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("const TARGET_WEBGL_RENDERER = 'Apple GPU';"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("spoofWebGLParameter"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("isBlockedWebGLExtension"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("0x8A2F"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("0x8A2B"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("0x8824"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("0x8CDF"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("return 16384"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Mesa Intel(R) UHD Graphics 620"));
    }

    #[test]
    fn test_audio_protection_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getChannelData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("copyFromChannel"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getFloatFrequencyData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getByteFrequencyData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("readOnlyAudioBuffers"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("clonedChannelCache"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("OfflineAudioCompletionEvent"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("renderedBuffer"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getDomainAudioScale"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("startRendering"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("decodeAudioData"));
    }

    #[test]
    fn test_stealth_wrappers_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("formatNativeFn"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("nativeToStringTemplate"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("registerNative"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("stealthToString"));
    }

    #[test]
    fn test_webp_feature_detection_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("data:image/webp;base64,"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("image/webp"));
    }

    #[test]
    fn test_hardware_concurrency_fixed_without_device_memory() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains(
            "const HW_CORE_POOL = STRICT_FP_MODE ? [2, 4, 6, 8, 10, 12, 16, 24] : [4, 6, 8, 12, 16];"
        ));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains(
            "const TARGET_HW_CONCURRENCY = HW_CORE_POOL[getDomainSeed() % HW_CORE_POOL.length];"
        ));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains(
            "definePropertyStealth(Navigator.prototype, 'hardwareConcurrency', TARGET_HW_CONCURRENCY)"
        ));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("delete Navigator.prototype.deviceMemory"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("'deviceMemory', 8"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("installPluginsSpoof"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("patchPluginArrayProto"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("patchMimeTypeArrayProto"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("patchPluginProto"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("patchMimeTypeProto"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ensureRealmPdfLists"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("defineNavGetter('plugins'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("defineNavGetter('mimeTypes'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("defineNavGetter('pdfViewerEnabled'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("WebKit built-in PDF"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("WebKit PDF Helper "));
    }

    #[test]
    fn test_timer_coarsening_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("performance.now"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("quantizeMs"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("requestAnimationFrame"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'timeStamp'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'timeOrigin'"));
    }

    #[test]
    fn test_media_devices_and_webrtc_protection() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("enumerateDevices"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("RTCPeerConnection"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createOffer"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("createAnswer"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("localDescription"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("currentLocalDescription"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("pendingLocalDescription"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getStats"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getGamepads"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getVoices"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("addEventListener"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("removeEventListener"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("userAgentData"));
    }

    #[test]
    fn test_network_header_safeguard_present() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("window.fetch"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("XMLHttpRequest"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("includes('q=0.01')"));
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
        let (_, worker_section) = ANTI_FINGERPRINT_SCRIPT
            .split_once("const workerPrelude =")
            .expect("workerPrelude present");
        let (worker_prelude, _) = worker_section
            .split_once("let cspBlocksBlobWorkers")
            .expect("workerPrelude end");
        assert!(worker_prelude.contains("Linux x86_64"));
        assert!(!worker_prelude.contains("MacIntel"));
        assert!(worker_prelude.contains("Apple Computer, Inc."));
        assert!(worker_prelude.contains("globalPrivacyControl"));
        assert!(worker_prelude.contains("Apple Inc."));
        assert!(worker_prelude.contains("Apple GPU"));
        assert!(!worker_prelude.contains("Mesa Intel(R) UHD Graphics 620"));
        assert!(worker_prelude.contains("HW_CONCURRENCY"));
        assert!(worker_prelude.contains("delete WorkerNavigator.prototype.deviceMemory"));
        assert!(!worker_prelude.contains("'deviceMemory', 8"));
        assert!(worker_prelude.contains("TIMER_MS"));
        assert!(worker_prelude.contains("tzOffsetMinutes"));
        assert!(worker_prelude.contains("utcWall"));
        assert!(worker_prelude.contains("installDateAndIntlSpoof"));
        assert!(worker_prelude.contains("spoofWebGLParameter"));
        assert!(worker_prelude.contains("isBlockedWebGLExtension"));
        assert!(!worker_prelude.contains("__takeWorkerInit"));
        assert!(worker_prelude.contains("wScrubStack"));
        assert!(!worker_prelude.contains("SESSION_SALT"));
        assert!(worker_prelude.contains("DOMAIN_SEED"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("decodeDataWorkerUrl"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("ServiceWorkerContainer"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("internalWorkerBlobUrls"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("revokeObjectURL"));
        assert!(!worker_prelude.contains("d[p + 3] = 1"));

        let balanced = build_script_with_options("sec", &[], &[], false, false);
        assert!(balanced.contains("const STRICT_FP_MODE = false;"));
        let strict = build_script_with_options("sec", &[], &[], false, true);
        assert!(strict.contains("const STRICT_FP_MODE = true;"));
    }

    #[test]
    fn test_stealth_getter_naming_and_dpr() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'get ' + prop"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("devicePixelRatio"));
    }

    #[test]
    fn test_isolated_world_bridge_and_webkit_masking() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("__take_bridge_"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("BRIDGE_TOKEN"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("SESSION_SALT.slice"));
        assert!(
            !include_str!("../../resources/scripts/anti_fingerprint/00_core_stealth.js")
                .contains("/*__TAKE_BRIDGE_TOKEN__*/")
        );
        assert_eq!(
            ANTI_FINGERPRINT_SCRIPT
                .matches("/*__TAKE_BRIDGE_TOKEN__*/")
                .count(),
            1
        );
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("IS_ADBLOCK_EXCEPTED"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("__fpDisabled = null;"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("__adblockDisabled = null;"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("nativeDispatchEvent"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("NativeCustomEvent"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("delete window.webkit"));

        let built = build_script(&AntiFpScriptOptions {
            secret: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            bridge_token: "bbbbbbbbbbbbbbbbbbbbbbbbcccccccccccccccccccccccccccccccccccccccc",
            fp_disabled_domains: &["example.com".to_string()],
            adblock_disabled_domains: &["ads.example".to_string()],
            standardize_language: false,
            strict_fp_mode: false,
            adblock_enabled: false,
            web_extension_active: true,
        });
        assert!(built.contains("const BRIDGE_TOKEN = \"bbbbbbbbbbbbbbbbbbbbbbbb\";"));
        assert!(!built.contains("bbbbbbbbbbbbbbbbbbbbbbbbcccccccc"));
        assert!(built.contains("const ADBLOCK_ENABLED = false;"));
        assert!(built.contains("const WEB_EXTENSION_ACTIVE = true;"));
        assert!(!built.contains("/*__TAKE_ADBLOCK_ENABLED__*/"));
        assert!(!built.contains("/*__TAKE_WEB_EXTENSION_ACTIVE__*/"));
    }

    #[test]
    fn test_record_defense_reentrancy_guard() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("nativeSetTimeout"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("nativeClearTimeout"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("inRecordDefense"));
    }

    #[test]
    fn test_dom_geometry_single_wrap_and_strict_sanitization() {
        assert_eq!(
            ANTI_FINGERPRINT_SCRIPT
                .matches("ProtoOwner.getBoundingClientRect = registerNative")
                .count(),
            1
        );
        assert_eq!(
            ANTI_FINGERPRINT_SCRIPT
                .matches("ProtoOwner.getClientRects = registerNative")
                .count(),
            1
        );
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Element.prototype.getBoundingClientRect ="));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Range.prototype.getBoundingClientRect ="));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Element.prototype.getClientRects ="));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("Range.prototype.getClientRects ="));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("sanitizeRectTarget"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("owner instanceof Range"));
    }

    #[test]
    fn test_jsc_canvas_webgl_and_realm_protections() {
        // JSC date, worker, and audio hooks
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("OrigDate.parse = nativeWrap(hookedDateParse, 'parse'"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("tzOffsetMinutes"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("JSON.stringify(absUrl)"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("_pendingMsgs"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("AudioProcessingEvent.prototype"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("'get inputBuffer'"));

        // Canvas and WebGL hooks
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("isPointInPath"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("isPointInStroke"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("getShaderPrecisionFormat"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("webgl_debug_shaders"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("haloData"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("isTinyCanary"));

        // Cross-realm iframe hooks
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("protectRealm"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("realmPatchers"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("realmToStrings"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("syncFrameRealms"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("applyCanvasAndWebGLPatch"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("applyAudioAndHardwarePatch"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("applyWebRTCAndDevicePatch"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("applyWorkerPatch"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("HTMLIFrameElement.prototype"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("iframeContentWindowDesc.get"));

        assert!(ANTI_FINGERPRINT_SCRIPT.contains("computeSubpixelJitter"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("Path2D"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("wStealthToString"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("WorkerLocation"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("workerStates"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("portStates"));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("OrigClass.prototype"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("portProxy"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("__takeBaseHref"));
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("className !== 'Worker' && className !== 'SharedWorker'"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("className !== 'Worker' ||"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("<= 4 && canvasEl.height <= 4"));
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("i += 10"));
    }

    #[test]
    fn test_exception_inheritance_checks_ancestor_origins() {
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("function hostMatchesDomainList("));
        assert!(ANTI_FINGERPRINT_SCRIPT.contains("window.location.ancestorOrigins"));
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("hostMatchesDomainList(new URL(ancestors[i]).hostname, list)"));
        assert!(ANTI_FINGERPRINT_SCRIPT
            .contains("cur.location && hostMatchesDomainList(cur.location.hostname, list)"));
    }

    #[test]
    fn test_known_tracker_domains_parity_with_privacy_crate() {
        let (_, after_decl) = ANTI_FINGERPRINT_SCRIPT
            .split_once("const KNOWN_TRACKER_DOMAINS = [")
            .expect("KNOWN_TRACKER_DOMAINS present");
        let (array_body, _) = after_decl
            .split_once("];")
            .expect("KNOWN_TRACKER_DOMAINS closing bracket");
        let js_domains: std::collections::BTreeSet<&str> = array_body
            .split('\'')
            .enumerate()
            .filter_map(|(idx, part)| (idx % 2 == 1).then_some(part))
            .collect();
        let crate_domains: std::collections::BTreeSet<&str> =
            takeweb_privacy::tracker_classify::known_tracker_domains()
                .into_iter()
                .collect();
        assert_eq!(js_domains, crate_domains);
    }

    #[test]
    fn test_built_anti_fingerprint_scripts_parse_with_node() {
        let Ok(node_check) = std::process::Command::new("node").arg("--version").output() else {
            eprintln!("Skipping JS syntax test: node not found");
            return;
        };
        if !node_check.status.success() {
            eprintln!("Skipping JS syntax test: node unavailable");
            return;
        }

        let tmp_dir = std::env::temp_dir().join(format!("takeweb-js-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).expect("create temp dir for JS check");

        for (label, strict_fp_mode) in [("balanced", false), ("strict", true)] {
            let built = build_script(&AntiFpScriptOptions {
                secret: &"a".repeat(64),
                bridge_token: &"b".repeat(24),
                fp_disabled_domains: &[],
                adblock_disabled_domains: &[],
                standardize_language: false,
                strict_fp_mode,
                adblock_enabled: true,
                web_extension_active: false,
            });
            let path = tmp_dir.join(format!("anti_fp_{label}.js"));
            std::fs::write(&path, built).expect("write built anti-fp script");
            let out = std::process::Command::new("node")
                .arg("--check")
                .arg(&path)
                .output()
                .expect("run node --check");
            let _ = std::fs::remove_file(&path);
            assert!(
                out.status.success(),
                "node --check failed for {label} mode: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_balanced_preserves_dpr_and_screen_while_strict_clamps() {
        assert!(!ANTI_FINGERPRINT_SCRIPT.contains("1055"));

        let tmp_dir =
            std::env::temp_dir().join(format!("takeweb-screen-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).expect("create temp dir for screen test");

        let harness = r#"
const vm = require('vm');
const assert = require('assert');
const fs = require('fs');

function runScript(scriptPath, initialInnerWidth, initialInnerHeight) {
    function Screen() {}
    Object.defineProperty(Screen.prototype, 'width', { get() { return 2560; }, configurable: true });
    Object.defineProperty(Screen.prototype, 'height', { get() { return 1440; }, configurable: true });
    Object.defineProperty(Screen.prototype, 'availWidth', { get() { return 2560; }, configurable: true });
    Object.defineProperty(Screen.prototype, 'availHeight', { get() { return 1410; }, configurable: true });
    Object.defineProperty(Screen.prototype, 'colorDepth', { get() { return 24; }, configurable: true });
    Object.defineProperty(Screen.prototype, 'pixelDepth', { get() { return 24; }, configurable: true });
    const screenObj = new Screen();
    function Navigator() {}
    const navObj = new Navigator();
    const origMatchMedia = function(q) { return { matches: false, media: q }; };
    const sandbox = {
        console,
        Screen,
        screen: screenObj,
        Navigator,
        navigator: navObj,
        innerWidth: initialInnerWidth,
        innerHeight: initialInnerHeight,
        devicePixelRatio: 2,
        matchMedia: origMatchMedia,
        location: { href: 'https://example.com/', hostname: 'example.com', protocol: 'https:', origin: 'https://example.com' },
        document: { createElement: () => ({ style: {} }) },
        addEventListener: () => {},
        setTimeout,
        clearTimeout,
        CustomEvent: function(t, init) { this.type = t; this.detail = init && init.detail; },
        EventTarget: function() {},
    };
    sandbox.window = sandbox;
    sandbox.self = sandbox;
    sandbox.top = sandbox;
    sandbox.parent = sandbox;
    sandbox.globalThis = sandbox;
    const code = fs.readFileSync(scriptPath, 'utf8');
    vm.runInNewContext(code, sandbox);
    return { sandbox, origMatchMedia };
}

const balancedPath = process.argv[2];
const strictPath = process.argv[3];

const bal = runScript(balancedPath, 2560, 1440);
assert.strictEqual(bal.sandbox.devicePixelRatio, 2);
assert.strictEqual(bal.sandbox.screen.width, 2560);
assert.strictEqual(bal.sandbox.screen.availHeight, 1410);
assert.strictEqual(bal.sandbox.matchMedia, bal.origMatchMedia);

const strictWide = runScript(strictPath, 2560, 1440);
assert.strictEqual(strictWide.sandbox.devicePixelRatio, 1);
assert.strictEqual(strictWide.sandbox.screen.width, 2560);
assert.strictEqual(strictWide.sandbox.screen.height, 1440);
assert.strictEqual(strictWide.sandbox.screen.availHeight, 1440);
assert.notStrictEqual(strictWide.sandbox.matchMedia, strictWide.origMatchMedia);

const strictSmall = runScript(strictPath, 1280, 800);
assert.strictEqual(strictSmall.sandbox.devicePixelRatio, 1);
assert.strictEqual(strictSmall.sandbox.screen.width, 1920);
assert.strictEqual(strictSmall.sandbox.screen.height, 1080);
assert.strictEqual(strictSmall.sandbox.screen.availHeight, 1080);
"#;

        let balanced = build_script(&AntiFpScriptOptions {
            secret: &"a".repeat(64),
            bridge_token: &"b".repeat(24),
            fp_disabled_domains: &[],
            adblock_disabled_domains: &[],
            standardize_language: false,
            strict_fp_mode: false,
            adblock_enabled: true,
            web_extension_active: false,
        });
        let strict = build_script(&AntiFpScriptOptions {
            secret: &"a".repeat(64),
            bridge_token: &"b".repeat(24),
            fp_disabled_domains: &[],
            adblock_disabled_domains: &[],
            standardize_language: false,
            strict_fp_mode: true,
            adblock_enabled: true,
            web_extension_active: false,
        });

        let bal_path = tmp_dir.join("balanced.js");
        let strict_path = tmp_dir.join("strict.js");
        let harness_path = tmp_dir.join("harness.js");
        std::fs::write(&bal_path, balanced).unwrap();
        std::fs::write(&strict_path, strict).unwrap();
        std::fs::write(&harness_path, harness).unwrap();

        let out = std::process::Command::new("node")
            .arg(&harness_path)
            .arg(&bal_path)
            .arg(&strict_path)
            .output()
            .expect("run node screen harness");

        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert!(
            out.status.success(),
            "node screen test failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn test_iframe_realm_detection_survives_native_gpc() {
        let tmp_dir =
            std::env::temp_dir().join(format!("takeweb_fp_realm_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let harness = r#"
const assert = require('assert');
const fs = require('fs');
const vm = require('vm');

function makeSandbox(withFakeIframes) {
    function CustomEvent(t, init) { this.type = t; this.detail = init && init.detail; }
    function EventTarget() { this.__listeners = Object.create(null); }
    EventTarget.prototype.addEventListener = function(type, fn) {
        if (!this.__listeners) this.__listeners = Object.create(null);
        if (!this.__listeners[type]) this.__listeners[type] = [];
        this.__listeners[type].push(fn);
    };
    EventTarget.prototype.dispatchEvent = function(ev) {
        const list = this.__listeners && this.__listeners[ev.type];
        if (list) {
            for (const fn of list) fn.call(this, ev);
        }
        return true;
    };
    function Navigator() {}
    Object.defineProperty(Navigator.prototype, 'globalPrivacyControl', { get() { return true; }, configurable: true, enumerable: true });
    Object.defineProperty(Navigator.prototype, 'hardwareConcurrency', { get() { return 32; }, configurable: true, enumerable: true });
    const navObj = new Navigator();

    function HTMLIFrameElement() {}
    const iframeCWStore = new WeakMap();
    Object.defineProperty(HTMLIFrameElement.prototype, 'contentWindow', {
        get() { return iframeCWStore.get(this) || null; },
        configurable: true
    });

    const sandbox = {
        console,
        CustomEvent,
        EventTarget,
        Navigator,
        navigator: navObj,
        HTMLIFrameElement,
        HTMLFrameElement: function() {},
        location: { href: 'https://example.com/', hostname: 'example.com', protocol: 'https:', origin: 'https://example.com' },
        document: { createElement: () => ({ style: {} }) },
        addEventListener: EventTarget.prototype.addEventListener,
        dispatchEvent: EventTarget.prototype.dispatchEvent,
        setTimeout,
        clearTimeout,
    };
    Object.setPrototypeOf(sandbox, EventTarget.prototype);
    sandbox.__listeners = Object.create(null);
    sandbox.window = sandbox;
    sandbox.self = sandbox;
    sandbox.top = sandbox;
    sandbox.parent = sandbox;
    sandbox.globalThis = sandbox;

    if (withFakeIframes) {
        const makeChildWindow = () => {
            function ChildNav() {}
            const cNav = new ChildNav();
            Object.defineProperty(ChildNav.prototype, 'globalPrivacyControl', {
                get() { return true; },
                configurable: true
            });
            Object.defineProperty(ChildNav.prototype, 'hardwareConcurrency', {
                get() { return 32; },
                configurable: true
            });
            function ChildET() { this.__listeners = Object.create(null); }
            ChildET.prototype.addEventListener = EventTarget.prototype.addEventListener;
            ChildET.prototype.dispatchEvent = EventTarget.prototype.dispatchEvent;
            const cw = {
                Navigator: ChildNav,
                navigator: cNav,
                EventTarget: ChildET,
                CustomEvent,
                location: { href: 'about:blank', hostname: '', protocol: 'about:', origin: 'null' },
                document: { createElement: () => ({ style: {} }) },
                Function: Function,
                HTMLIFrameElement: function() {},
                HTMLFrameElement: function() {},
            };
            Object.setPrototypeOf(cw, ChildET.prototype);
            cw.__listeners = Object.create(null);
            cw.window = cw;
            cw.self = cw;
            return cw;
        };

        sandbox.__makeChildWindow = makeChildWindow;
        sandbox.__iframeCWStore = iframeCWStore;
    }

    return sandbox;
}

const scriptPath = process.argv[2];
const code = fs.readFileSync(scriptPath, 'utf8');

const parent = makeSandbox(true);
vm.runInNewContext(code, parent);
assert.strictEqual(parent.navigator.globalPrivacyControl, true);
const parentCores = parent.navigator.hardwareConcurrency;
assert.ok(parentCores !== 32, 'parent should spoof hardwareConcurrency');

// Case 1: unpatched about:blank iframe whose native navigator.globalPrivacyControl is already true
const unpatchedIframe = new parent.HTMLIFrameElement();
const rawChildWin = parent.__makeChildWindow();
parent.__iframeCWStore.set(unpatchedIframe, rawChildWin);
const gotUnpatched = unpatchedIframe.contentWindow;
assert.strictEqual(gotUnpatched.navigator.globalPrivacyControl, true);
assert.strictEqual(gotUnpatched.navigator.hardwareConcurrency, parentCores, 'unpatched iframe with native GPC must still be patched');

// Case 2: iframe that already ran its own script (has REALM_PING_CH listener) must not be double-patched
const patchedIframe = new parent.HTMLIFrameElement();
const childSandbox = makeSandbox(false);
let interceptedEvents = 0;
childSandbox.EventTarget.prototype.dispatchEvent = function(ev) {
    interceptedEvents++;
    return false;
};
childSandbox.dispatchEvent = childSandbox.EventTarget.prototype.dispatchEvent;
vm.runInNewContext(code, childSandbox);
Object.defineProperty(childSandbox.Navigator.prototype, 'hardwareConcurrency', {
    get() { return 77; },
    configurable: true
});
parent.__iframeCWStore.set(patchedIframe, childSandbox);
const gotPatched = patchedIframe.contentWindow;
assert.strictEqual(gotPatched.navigator.hardwareConcurrency, 77, 'already-patched child realm must not be re-patched');
assert.strictEqual(interceptedEvents, 0, 'protectRealm must never call child mutable dispatchEvent or leak channel name');

// Case 3: distinct origins must derive distinct realm ping channels
const otherOriginSandbox = makeSandbox(false);
otherOriginSandbox.location = { href: 'https://other.example/', hostname: 'other.example', protocol: 'https:', origin: 'https://other.example' };
vm.runInNewContext(code, otherOriginSandbox);
const parentListeners = Object.keys(parent.__listeners || {});
const otherListeners = Object.keys(otherOriginSandbox.__listeners || {});
const sharedChannels = parentListeners.filter(k => k.startsWith('__take_r_') && otherListeners.includes(k));
assert.strictEqual(sharedChannels.length, 0, 'unrelated origins must not share a realm channel identifier');
"#;

        let built = build_script(&AntiFpScriptOptions {
            secret: &"c".repeat(64),
            bridge_token: &"d".repeat(24),
            fp_disabled_domains: &[],
            adblock_disabled_domains: &[],
            standardize_language: false,
            strict_fp_mode: false,
            adblock_enabled: true,
            web_extension_active: false,
        });

        let script_path = tmp_dir.join("script.js");
        let harness_path = tmp_dir.join("realm_harness.js");
        std::fs::write(&script_path, built).unwrap();
        std::fs::write(&harness_path, harness).unwrap();

        let out = std::process::Command::new("node")
            .arg(&harness_path)
            .arg(&script_path)
            .output()
            .expect("run node realm harness");

        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert!(
            out.status.success(),
            "node realm detection test failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
