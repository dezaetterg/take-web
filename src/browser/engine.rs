use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use webkit6::prelude::*;
use webkit6::{
    CacheModel, HardwareAccelerationPolicy, MemoryPressureSettings, Settings, UserContentFilter,
    UserContentFilterStore, UserContentInjectedFrames, UserContentManager, UserScript,
    UserScriptInjectionTime, WebContext, WebView,
};

use super::network::NetworkManager;
use super::profile::BrowserProfile;
use super::scheme_handler;

pub type TrackerCallback = Rc<dyn Fn(&str, &str, bool)>;
pub type FingerprintCallback = Rc<dyn Fn(&str, u64, bool)>;
pub type SettingsChangeCallback = Rc<dyn Fn(&str, &str)>;
pub type TranslateIpcCallback = Rc<dyn Fn(&str)>;
pub type ReaderModeCallback = Rc<dyn Fn(bool, &str)>;
pub type ActionCallback = Rc<dyn Fn(&str)>;
pub type MediaIpcCallback = Rc<dyn Fn(&str, &str, &str, &str, Option<f64>, Option<bool>)>;
pub type EphemeralSessionCallback = Rc<dyn Fn(&webkit6::NetworkSession)>;

/// Dedicated isolated world name for TakeWeb internal IPC, media listeners, and extensions.
pub const IPC_WORLD: &str = "takeweb-ipc";

/// Startup privacy configuration batched into [`BrowserEngine::with_startup_privacy`]
/// to avoid redundant user-script rebuilds and content-filter compilations at boot.
#[derive(Debug, Clone)]
pub struct StartupPrivacyConfig {
    pub adblock_enabled: bool,
    pub anti_fp_enabled: bool,
    pub strict_fp_enabled: bool,
    pub standardize_language_enabled: bool,
    pub itp_enabled: bool,
    pub https_only_enabled: bool,
    pub cookie_policy: String,
    pub exceptions: Vec<crate::storage::models::SitePrivacyException>,
}

impl StartupPrivacyConfig {
    #[cfg(test)]
    pub fn default_for_profile(profile: BrowserProfile) -> Self {
        Self {
            adblock_enabled: true,
            anti_fp_enabled: profile == BrowserProfile::Hardened,
            strict_fp_enabled: false,
            standardize_language_enabled: false,
            itp_enabled: true,
            https_only_enabled: true,
            cookie_policy: "no_third_party".to_string(),
            exceptions: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct FilterTarget {
    slot: Rc<RefCell<Option<UserContentFilter>>>,
    ucms: [UserContentManager; 4],
    adblock_on: bool,
    pending: Rc<std::cell::Cell<usize>>,
}

impl FilterTarget {
    fn attach(&self, filter: UserContentFilter) {
        if let Some(old_filter) = self.slot.borrow().as_ref() {
            for ucm in &self.ucms {
                ucm.remove_filter(old_filter);
            }
        }
        if self.adblock_on {
            for ucm in &self.ucms {
                ucm.add_filter(&filter);
            }
        }
        *self.slot.borrow_mut() = Some(filter);
    }
}

pub struct BrowserEngine {
    web_context: WebContext,
    network_manager: NetworkManager,
    ephemeral_network_manager: RefCell<Option<NetworkManager>>,
    web_settings: Settings,
    compat_settings: Settings,
    internal_settings: Settings,
    profile: Rc<RefCell<BrowserProfile>>,
    work_user_content_manager: UserContentManager,
    hardened_user_content_manager: UserContentManager,
    private_work_user_content_manager: UserContentManager,
    private_hardened_user_content_manager: UserContentManager,
    content_filter: Rc<RefCell<Option<UserContentFilter>>>,
    tracker_callback: Rc<RefCell<Option<TrackerCallback>>>,
    fingerprint_callback: Rc<RefCell<Option<FingerprintCallback>>>,
    settings_callback: Rc<RefCell<Option<SettingsChangeCallback>>>,
    translate_callback: Rc<RefCell<Option<TranslateIpcCallback>>>,
    translator_host_callback: Rc<RefCell<Option<TranslateIpcCallback>>>,
    reader_mode_callback: Rc<RefCell<Option<ReaderModeCallback>>>,
    action_callback: Rc<RefCell<Option<ActionCallback>>>,
    media_callback: Rc<RefCell<Option<MediaIpcCallback>>>,
    ephemeral_session_callback: Rc<RefCell<Option<EphemeralSessionCallback>>>,
    ipc_token: String,
    action_token: String,
    session_secret: String,
    test_mode: bool,
    adblock_enabled: std::cell::Cell<bool>,
    anti_fp_enabled: Rc<std::cell::Cell<bool>>,
    strict_fp_enabled: Rc<std::cell::Cell<bool>>,
    standardize_language_enabled: Rc<std::cell::Cell<bool>>,
    itp_enabled: std::cell::Cell<bool>,
    https_only_enabled: std::cell::Cell<bool>,
    cookie_policy: RefCell<String>,
    fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    private_fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    filter_cancellable: RefCell<Option<gio::Cancellable>>,
    filter_saves_pending: Rc<std::cell::Cell<usize>>,
}

impl Drop for BrowserEngine {
    fn drop(&mut self) {
        if let Some(cancellable) = self.filter_cancellable.borrow_mut().take() {
            cancellable.cancel();
        }
        // Drain any in-flight UserContentFilterStore::save GTasks so GLib invokes
        // their async ready callbacks cleanly instead of finalizing unreturned tasks
        // when no main loop is running (e.g. headless unit tests). Skip if this thread
        // already owns/dispatches the MainContext to avoid re-entrant GTK iteration.
        if self.filter_saves_pending.get() > 0 {
            let ctx = glib::MainContext::default();
            if !ctx.is_owner() {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while self.filter_saves_pending.get() > 0 && std::time::Instant::now() < deadline {
                    if !ctx.iteration(false) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
        }
    }
}

/// Standardized Linux Fontconfig XML that hides personal user fonts and rare Ghostscript/URW
/// faces while keeping core Linux typography, Cyrillic/CJK fallbacks, and Emoji intact.
const ISOLATED_FONTCONFIG_XML: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <description>TakeWeb standardized Linux fontconfig profile</description>
  <dir>/usr/share/fonts</dir>
  <include ignore_missing="yes">/etc/fonts/conf.d</include>
  <cachedir>/var/cache/fontconfig</cachedir>
  <cachedir prefix="xdg">fontconfig</cachedir>
  <selectfont>
    <acceptfont>
      <glob>*/truetype/noto/NotoColorEmoji*</glob>
      <glob>*/truetype/noto/NotoMono*</glob>
      <glob>*/truetype/noto/NotoSans-*</glob>
      <glob>*/truetype/noto/NotoSansMono*</glob>
      <glob>*/truetype/noto/NotoSansDisplay*</glob>
      <glob>*/truetype/noto/NotoSerif-*</glob>
      <glob>*/truetype/noto/NotoSerifDisplay*</glob>
      <glob>*/truetype/noto/NotoSansMath*</glob>
      <glob>*/truetype/noto/NotoSansSymbols*</glob>
      <glob>*/truetype/noto/NotoSansArabic-*</glob>
      <glob>*/truetype/noto/NotoSansHebrew-*</glob>
      <glob>*/truetype/noto/NotoSansDevanagari-*</glob>
      <glob>*/truetype/noto/NotoSansThai-*</glob>
      <glob>*/truetype/noto/NotoSansBengali-*</glob>
      <glob>*/truetype/noto/NotoSansTamil-*</glob>
      <glob>*/truetype/noto/NotoSansGeorgian-*</glob>
      <glob>*/truetype/noto/NotoSansArmenian-*</glob>
      <glob>*/truetype/noto/NotoSansEthiopic-*</glob>
    </acceptfont>
    <rejectfont>
      <glob>*/.fonts*</glob>
      <glob>*/.local/share/fonts*</glob>
      <glob>*/X11*</glob>
      <glob>*/applefonts*</glob>
      <glob>*/hack*</glob>
      <glob>*/libreoffice*</glob>
      <glob>*/nanum*</glob>
      <glob>*/freefont*</glob>
      <glob>*/fira*</glob>
      <glob>*/lato*</glob>
      <glob>*/roboto*</glob>
      <glob>*/inter-vf*</glob>
      <glob>*/font-awesome*</glob>
      <glob>*/URWBookman*</glob>
      <glob>*/C059*</glob>
      <glob>*/P052*</glob>
      <glob>*/Z003*</glob>
      <glob>*/URWGothic*</glob>
      <glob>*/D050000L*</glob>
      <glob>*/StandardSymbolsPS*</glob>
      <glob>*/opentype/noto/NotoSerifCJK*</glob>
      <glob>*/truetype/noto/*</glob>
      <pattern><patelt name="family"><string>Apple Color Emoji</string></patelt></pattern>
    </rejectfont>
  </selectfont>
</fontconfig>
"#;

/// Writes the isolated Fontconfig profile under user cache dir and returns its directory.
pub fn ensure_isolated_fontconfig_file() -> Option<std::path::PathBuf> {
    let fc_dir = glib::user_cache_dir().join("takeweb").join("fontconfig");
    if let Err(err) = std::fs::create_dir_all(&fc_dir) {
        log::warn!("fontconfig: failed to create cache dir: {err}");
        return None;
    }
    let conf_path = fc_dir.join("takeweb-fonts.conf");
    let needs_write = std::fs::read_to_string(&conf_path)
        .map(|existing| existing != ISOLATED_FONTCONFIG_XML)
        .unwrap_or(true);
    if needs_write {
        if let Err(err) = std::fs::write(&conf_path, ISOLATED_FONTCONFIG_XML) {
            log::warn!("fontconfig: failed to write {}: {err}", conf_path.display());
            return None;
        }
    }
    Some(conf_path)
}

/// Configures `FONTCONFIG_FILE` before GTK/WebKit initialization when not explicitly overridden.
pub fn configure_isolated_fontconfig() {
    if let Some(conf_path) = ensure_isolated_fontconfig_file() {
        if std::env::var_os("FONTCONFIG_FILE").is_none() {
            std::env::set_var("FONTCONFIG_FILE", &conf_path);
            log::info!(
                "fontconfig: isolated profile active at {}",
                conf_path.display()
            );
        }
    }
}

impl BrowserEngine {
    #[cfg(test)]
    pub fn new(profile: BrowserProfile, test_mode: bool) -> Self {
        Self::with_startup_privacy(
            profile,
            test_mode,
            StartupPrivacyConfig::default_for_profile(profile),
        )
    }

    pub fn with_startup_privacy(
        profile: BrowserProfile,
        test_mode: bool,
        config: StartupPrivacyConfig,
    ) -> Self {
        let (wp_limit_mb, wp_cons, wp_strict, wp_kill) =
            super::performance::detect_web_process_memory_pressure_plan();
        let mut wp_pressure = MemoryPressureSettings::new();
        wp_pressure.set_memory_limit(wp_limit_mb);
        wp_pressure.set_conservative_threshold(wp_cons);
        wp_pressure.set_strict_threshold(wp_strict);
        wp_pressure.set_kill_threshold(wp_kill);
        wp_pressure.set_poll_interval(2.0);

        let web_context = WebContext::builder()
            .memory_pressure_settings(&wp_pressure)
            .build();
        log::info!(
            "WebProcess memory pressure configured: limit={wp_limit_mb}MB, cons={wp_cons:.2}, strict={wp_strict:.2}, kill={wp_kill:.2}, poll=2s"
        );

        // DocumentBrowser cache model provides optimal RAM economy while keeping Back/Forward PageCache.
        // It prevents gigabytes of uncompressed raster textures from bloating auxiliary processes.
        web_context.set_cache_model(CacheModel::DocumentBrowser);

        // Internal pages are served from memory over `take://`; no file:// access needed.
        scheme_handler::register(&web_context);

        // Set WebKit preferred languages according to configured UI or English standardization
        let preferred = if config.standardize_language_enabled {
            crate::i18n::UiLanguage::En.webkit_preferred_languages()
        } else {
            crate::i18n::current_language().webkit_preferred_languages()
        };
        let spell = crate::i18n::current_language().spell_checking_languages();
        web_context.set_preferred_languages(preferred);
        web_context.set_spell_checking_languages(spell);

        // WebKit Bubblewrap sandbox path configuration for fonts and system resources
        Self::configure_sandbox_paths(&web_context);

        // Persistent NetworkSession with 500 MB disk cache in ~/.cache/takeweb/http-cache/,
        // ITP enabled, and HTTPS-Only / strict TLS policy.
        let network_manager = NetworkManager::new();
        network_manager.set_itp_enabled(config.itp_enabled);
        network_manager.set_https_only(config.https_only_enabled);
        network_manager.set_cookie_policy(&config.cookie_policy);

        let ipc_token = glib::uuid_string_random().to_string();
        let action_token = glib::uuid_string_random().to_string();
        let session_secret = crate::privacy::anti_fingerprint::generate_session_secret();

        let work_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&work_user_content_manager);

        let hardened_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&hardened_user_content_manager);

        let private_work_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&private_work_user_content_manager);

        let private_hardened_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&private_hardened_user_content_manager);

        if test_mode {
            log::info!("engine: test_mode is ON, registering console interceptor handlers");
            for ucm in [
                &work_user_content_manager,
                &hardened_user_content_manager,
                &private_work_user_content_manager,
                &private_hardened_user_content_manager,
            ] {
                Self::register_console_interceptor_handlers(ucm);
            }
        } else {
            log::info!("engine: test_mode is OFF, skipping console interceptor");
        }

        let web_settings = Settings::new();
        let compat_settings = Settings::new();
        let internal_settings = Settings::new();

        // Hardware acceleration & modern web engine performance
        for s in [&web_settings, &compat_settings, &internal_settings] {
            s.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
            s.set_enable_2d_canvas_acceleration(true);
            s.set_enable_webgl(true);
            s.set_enable_javascript(true);
            s.set_enable_developer_extras(test_mode || cfg!(debug_assertions));
            s.set_enable_smooth_scrolling(true);
            s.set_enable_back_forward_navigation_gestures(true);
            s.set_enable_page_cache(Self::page_cache_enabled_from_env());
            s.set_enable_site_specific_quirks(true);
            s.set_enable_encrypted_media(true);
            s.set_enable_media_capabilities(true);
            s.set_enable_write_console_messages_to_stdout(test_mode);
            s.set_allow_file_access_from_file_urls(false);
            s.set_allow_universal_access_from_file_urls(false);
            s.set_enable_media(true);
            s.set_enable_mediasource(true);
            s.set_enable_webaudio(true);
            s.set_enable_fullscreen(true);
            s.set_media_playback_requires_user_gesture(false);
            s.set_enable_webrtc(true);
            s.set_enable_mock_capture_devices(false);
        }

        // Apply standardized Linux WebKit User-Agent strictly to fingerprinted views.
        // Compatibility views (anti-FP off globally or per-site) and internal views keep the
        // native WebKitGTK Linux User-Agent.
        web_settings.set_user_agent(Some(super::network::HARDENED_USER_AGENT));
        compat_settings.set_javascript_can_open_windows_automatically(true);

        // Internal UI pages (take://start, take://settings, take://trackers, take://translator)
        // do not require PageCache retention or GPU/WebGL compositing outside the test suite.
        internal_settings.set_enable_page_cache(false);
        if !test_mode {
            internal_settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            internal_settings.set_enable_2d_canvas_acceleration(false);
            internal_settings.set_enable_webgl(false);
        }

        let content_filter = Rc::new(RefCell::new(None));
        let (fp_disabled, adblock_disabled) =
            Self::partition_privacy_exceptions(&config.exceptions);
        let engine = Self {
            web_context,
            network_manager,
            ephemeral_network_manager: RefCell::new(None),
            web_settings,
            compat_settings,
            internal_settings,
            profile: Rc::new(RefCell::new(profile)),
            work_user_content_manager,
            hardened_user_content_manager,
            private_work_user_content_manager,
            private_hardened_user_content_manager,
            content_filter,
            tracker_callback: Rc::new(RefCell::new(None)),
            fingerprint_callback: Rc::new(RefCell::new(None)),
            settings_callback: Rc::new(RefCell::new(None)),
            translate_callback: Rc::new(RefCell::new(None)),
            translator_host_callback: Rc::new(RefCell::new(None)),
            reader_mode_callback: Rc::new(RefCell::new(None)),
            action_callback: Rc::new(RefCell::new(None)),
            media_callback: Rc::new(RefCell::new(None)),
            ephemeral_session_callback: Rc::new(RefCell::new(None)),
            ipc_token,
            action_token,
            session_secret,
            test_mode,
            adblock_enabled: std::cell::Cell::new(config.adblock_enabled),
            anti_fp_enabled: Rc::new(std::cell::Cell::new(config.anti_fp_enabled)),
            strict_fp_enabled: Rc::new(std::cell::Cell::new(config.strict_fp_enabled)),
            standardize_language_enabled: Rc::new(std::cell::Cell::new(
                config.standardize_language_enabled,
            )),
            itp_enabled: std::cell::Cell::new(config.itp_enabled),
            https_only_enabled: std::cell::Cell::new(config.https_only_enabled),
            cookie_policy: RefCell::new(config.cookie_policy),
            fp_disabled_domains: Rc::new(RefCell::new(fp_disabled)),
            private_fp_disabled_domains: Rc::new(RefCell::new(Vec::new())),
            adblock_disabled_domains: Rc::new(RefCell::new(adblock_disabled)),
            filter_cancellable: RefCell::new(None),
            filter_saves_pending: Rc::new(std::cell::Cell::new(0)),
        };
        engine.rebuild_user_scripts();
        engine.rebuild_content_filter(None::<fn()>);
        engine
    }

    /// Whitelists essential system directories in the WebKit Bubblewrap sandbox while
    /// intentionally excluding personal user font directories (~/.fonts, ~/.local/share/fonts).
    /// WebKitGTK requires these paths to exist before any web process is spawned.
    fn configure_sandbox_paths(web_context: &WebContext) {
        use std::path::PathBuf;

        let mut candidate_paths: Vec<PathBuf> = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
            PathBuf::from("/etc/fonts"),
            PathBuf::from("/var/cache/fontconfig"),
            PathBuf::from("/usr/share/icons"),
            PathBuf::from("/usr/share/pixmaps"),
        ];

        let user_data = glib::user_data_dir();
        candidate_paths.push(user_data.join("icons"));

        let user_cache = glib::user_cache_dir();
        candidate_paths.push(user_cache.join("fontconfig"));

        if let Some(conf_path) = ensure_isolated_fontconfig_file() {
            if let Some(fc_dir) = conf_path.parent() {
                candidate_paths.push(fc_dir.to_path_buf());
            }
        }

        let mut added_count = 0;
        for path in candidate_paths {
            if path.exists() {
                web_context.add_path_to_sandbox(&path, true);
                added_count += 1;
            }
        }
        log::info!(
            "engine: configured WebKit sandbox, whitelisted {added_count} system directories"
        );
    }

    fn ucms_with_privacy(&self) -> [(&UserContentManager, bool); 4] {
        [
            (&self.work_user_content_manager, false),
            (&self.hardened_user_content_manager, false),
            (&self.private_work_user_content_manager, true),
            (&self.private_hardened_user_content_manager, true),
        ]
    }

    fn all_ucms(&self) -> [&UserContentManager; 4] {
        [
            &self.work_user_content_manager,
            &self.hardened_user_content_manager,
            &self.private_work_user_content_manager,
            &self.private_hardened_user_content_manager,
        ]
    }

    pub fn rebuild_user_scripts(&self) {
        for ucm in self.all_ucms() {
            ucm.remove_all_scripts();
        }

        // Privilege separation: __TAKE_IPC_TOKEN__ is injected ONLY into take://settings
        let ipc_token_script_src = format!(
            "Object.defineProperty(window, '__TAKE_IPC_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
            self.ipc_token
        );
        let ipc_token_script = UserScript::new(
            &ipc_token_script_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &["take://settings/*", "take://settings"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&ipc_token_script);
        }

        // Privilege separation: __TAKE_ACTION_TOKEN__ is injected ONLY into take://start
        let action_token_script_src = format!(
            "Object.defineProperty(window, '__TAKE_ACTION_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
            self.action_token
        );
        let action_token_script = UserScript::new(
            &action_token_script_src,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &["take://start/*", "take://start"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&action_token_script);
        }

        // Media listener is injected into the isolated IPC_WORLD to prevent web page script interference
        let media_script = UserScript::for_world(
            super::mpris::MEDIA_LISTENER_SCRIPT,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::End,
            IPC_WORLD,
            &["http://*", "https://*"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&media_script);
        }

        // Bridge script running in IPC_WORLD to forward privacy/defense telemetry securely to Rust
        let secret_prefix = if self.session_secret.len() >= 24 {
            &self.session_secret[..24]
        } else {
            &self.session_secret
        };
        let bridge_script_src = format!(
            r#"(function() {{
                const CH = '__take_bridge_{secret_prefix}';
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
        let bridge_script = UserScript::for_world(
            &bridge_script_src,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            IPC_WORLD,
            &["http://*", "https://*"],
            &[],
        );
        for ucm in self.all_ucms() {
            ucm.add_script(&bridge_script);
        }

        if self.anti_fp_enabled.get() && self.current_profile().enables_anti_fingerprinting() {
            let fp_disabled = self.fp_disabled_domains.borrow();
            let private_fp_disabled = self.private_fp_disabled_domains.borrow();
            let adblock_disabled = self.adblock_disabled_domains.borrow();
            let standardize_lang = self.standardize_language_enabled.get();
            let fp_script = crate::privacy::anti_fingerprint::create_user_script_with_options(
                &self.session_secret,
                &fp_disabled,
                &adblock_disabled,
                standardize_lang,
                self.strict_fp_enabled.get(),
            );
            self.hardened_user_content_manager.add_script(&fp_script);
            if private_fp_disabled.is_empty() {
                self.private_hardened_user_content_manager
                    .add_script(&fp_script);
            } else {
                let mut merged_fp = fp_disabled.clone();
                for dom in private_fp_disabled.iter() {
                    if !merged_fp.contains(dom) {
                        merged_fp.push(dom.clone());
                    }
                }
                let private_fp_script =
                    crate::privacy::anti_fingerprint::create_user_script_with_options(
                        &self.session_secret,
                        &merged_fp,
                        &adblock_disabled,
                        standardize_lang,
                        self.strict_fp_enabled.get(),
                    );
                self.private_hardened_user_content_manager
                    .add_script(&private_fp_script);
            }
        }

        if self.test_mode {
            let console_script = Self::create_console_interceptor_script();
            for ucm in self.all_ucms() {
                ucm.add_script(&console_script);
            }
        }
    }

    fn hash_fnv_pair(h1: &mut u64, h2: &mut u64, bytes: &[u8]) {
        for &b in bytes {
            *h1 ^= u64::from(b);
            *h1 = h1.wrapping_mul(0x100000001b3);
            *h2 = h2.wrapping_add(u64::from(b)).rotate_left(13);
            *h2 = h2.wrapping_mul(0xbf58476d1ce4e5b9);
        }
    }

    #[cfg(test)]
    fn content_filter_signature(data: &[u8]) -> String {
        Self::content_filter_signature_with_exceptions(data, &[])
    }

    fn content_filter_signature_with_exceptions(data: &[u8], exceptions: &[String]) -> String {
        let mut h1: u64 = 0xcbf29ce484222325;
        let mut h2: u64 = 0x9e3779b97f4a7c15;
        Self::hash_fnv_pair(&mut h1, &mut h2, data);
        if exceptions.is_empty() {
            return format!("{h1:016x}-{h2:016x}-{}", data.len());
        }
        Self::hash_fnv_pair(&mut h1, &mut h2, b"\0");
        let mut extra_len = 0usize;
        for domain in exceptions {
            Self::hash_fnv_pair(&mut h1, &mut h2, domain.as_bytes());
            Self::hash_fnv_pair(&mut h1, &mut h2, b"\0");
            extra_len += domain.len() + 1;
        }
        format!("{h1:016x}-{h2:016x}-{}-{extra_len}", data.len())
    }

    fn normalized_adblock_domains(domains: &[String]) -> Vec<String> {
        let mut out: Vec<String> = domains
            .iter()
            .map(|d| crate::storage::database::BrowserDatabase::normalize_exception_domain(d))
            .filter(|d| !d.is_empty() && d.is_ascii())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    fn build_content_filter_bytes(
        embedded_default_rules: &'static str,
        exception_domains: &[String],
    ) -> glib::Bytes {
        if exception_domains.is_empty() {
            return glib::Bytes::from_static(embedded_default_rules.as_bytes());
        }
        if let Ok(mut arr) = serde_json::from_str::<Vec<serde_json::Value>>(embedded_default_rules)
        {
            let if_domain: Vec<String> =
                exception_domains.iter().map(|d| format!("*{d}")).collect();
            arr.push(serde_json::json!({
                "trigger": {
                    "url-filter": ".*",
                    "if-domain": if_domain
                },
                "action": {
                    "type": "ignore-previous-rules"
                }
            }));
            if let Ok(serialized) = serde_json::to_vec(&arr) {
                return glib::Bytes::from_owned(serialized);
            }
        }
        glib::Bytes::from_static(embedded_default_rules.as_bytes())
    }

    fn save_and_attach_filter<F: FnOnce() + 'static>(
        store: &UserContentFilterStore,
        rules_bytes: &glib::Bytes,
        sig_path: std::path::PathBuf,
        rules_sig: String,
        cancellable: &gio::Cancellable,
        target: FilterTarget,
        on_done: Option<F>,
    ) {
        target.pending.set(target.pending.get() + 1);
        store.save(
            "take_default_filters",
            rules_bytes,
            Some(cancellable),
            move |result| {
                target.pending.set(target.pending.get().saturating_sub(1));
                match result {
                    Ok(filter) => {
                        let _ = std::fs::write(&sig_path, &rules_sig);
                        target.attach(filter);
                        log::info!("Compiled and loaded WebKit content blocker rules");
                    }
                    Err(err) => {
                        log::warn!("Could not compile WebKit content blocker rules: {err}");
                    }
                }
                if let Some(done) = on_done {
                    done();
                }
            },
        );
    }

    pub fn rebuild_content_filter<F: FnOnce() + 'static>(&self, on_done: Option<F>) {
        let mut filter_dir = glib::user_cache_dir();
        filter_dir.push("takeweb");
        filter_dir.push("filters");
        if let Err(err) = std::fs::create_dir_all(&filter_dir) {
            log::warn!("could not create filter cache dir: {err}");
        }

        static EMBEDDED_DEFAULT_RULES: &str =
            include_str!("../../resources/filters/default_rules.json");

        let exception_domains =
            Self::normalized_adblock_domains(&self.adblock_disabled_domains.borrow());

        if let Some(prev) = self.filter_cancellable.borrow_mut().take() {
            prev.cancel();
        }
        let cancellable = gio::Cancellable::new();
        *self.filter_cancellable.borrow_mut() = Some(cancellable.clone());

        let rules_sig = Self::content_filter_signature_with_exceptions(
            EMBEDDED_DEFAULT_RULES.as_bytes(),
            &exception_domains,
        );
        let sig_path = filter_dir.join("take_default_filters.sig");
        let sig_matches = std::fs::read_to_string(&sig_path)
            .map(|existing| existing == rules_sig)
            .unwrap_or(false);

        let store = UserContentFilterStore::new(&filter_dir.to_string_lossy());
        let target = FilterTarget {
            slot: self.content_filter.clone(),
            ucms: [
                self.work_user_content_manager.clone(),
                self.hardened_user_content_manager.clone(),
                self.private_work_user_content_manager.clone(),
                self.private_hardened_user_content_manager.clone(),
            ],
            adblock_on: self.adblock_enabled.get(),
            pending: self.filter_saves_pending.clone(),
        };

        if sig_matches {
            let store_clone = store.clone();
            let cancel_clone = cancellable.clone();
            let target_load = target.clone();
            target.pending.set(target.pending.get() + 1);
            store.load("take_default_filters", Some(&cancellable), move |result| {
                target_load
                    .pending
                    .set(target_load.pending.get().saturating_sub(1));
                match result {
                    Ok(filter) => {
                        target_load.attach(filter);
                        log::info!("Loaded precompiled WebKit content blocker rules from cache");
                        if let Some(done) = on_done {
                            done();
                        }
                    }
                    Err(err) if !cancel_clone.is_cancelled() => {
                        log::debug!(
                            "Content filter cache miss ({err}); recompiling WebKit filter rules"
                        );
                        let rules_bytes = Self::build_content_filter_bytes(
                            EMBEDDED_DEFAULT_RULES,
                            &exception_domains,
                        );
                        Self::save_and_attach_filter(
                            &store_clone,
                            &rules_bytes,
                            sig_path,
                            rules_sig,
                            &cancel_clone,
                            target_load,
                            on_done,
                        );
                    }
                    Err(_) => {
                        if let Some(done) = on_done {
                            done();
                        }
                    }
                }
            });
        } else {
            let rules_bytes =
                Self::build_content_filter_bytes(EMBEDDED_DEFAULT_RULES, &exception_domains);
            Self::save_and_attach_filter(
                &store,
                &rules_bytes,
                sig_path,
                rules_sig,
                &cancellable,
                target,
                on_done,
            );
        }
    }

    fn partition_privacy_exceptions(
        exceptions: &[crate::storage::models::SitePrivacyException],
    ) -> (Vec<String>, Vec<String>) {
        let mut fp_disabled = Vec::new();
        let mut adblock_disabled = Vec::new();
        for ex in exceptions {
            let norm =
                crate::storage::database::BrowserDatabase::normalize_exception_domain(&ex.domain);
            if norm.is_empty() {
                continue;
            }
            if ex.disable_fingerprint {
                fp_disabled.push(norm.clone());
            }
            if ex.disable_adblock {
                adblock_disabled.push(norm);
            }
        }
        (fp_disabled, adblock_disabled)
    }

    pub fn sync_site_privacy_exceptions<F: FnOnce() + 'static>(
        &self,
        exceptions: &[crate::storage::models::SitePrivacyException],
        on_done: Option<F>,
    ) {
        let (fp_disabled, adblock_disabled) = Self::partition_privacy_exceptions(exceptions);
        *self.fp_disabled_domains.borrow_mut() = fp_disabled;
        *self.adblock_disabled_domains.borrow_mut() = adblock_disabled;
        self.rebuild_user_scripts();
        self.rebuild_content_filter(on_done);
    }

    pub fn host_matches_list(host_or_url: &str, list: &[String]) -> bool {
        let norm =
            crate::storage::database::BrowserDatabase::normalize_exception_domain(host_or_url);
        if norm.is_empty() {
            return false;
        }
        list.iter().any(|d| {
            norm == *d
                || (norm.len() > d.len()
                    && norm.ends_with(d.as_str())
                    && norm.as_bytes()[norm.len() - d.len() - 1] == b'.')
        })
    }

    pub fn is_adblock_disabled_for_url(&self, url_or_host: &str) -> bool {
        if !self.adblock_enabled.get() {
            return true;
        }
        Self::host_matches_list(url_or_host, &self.adblock_disabled_domains.borrow())
    }

    /// Returns per-site `(disable_adblock, disable_fingerprint)` exception flags purely from
    /// in-memory domain lists without hitting SQLite.
    pub fn site_exception_flags(&self, url_or_host: &str, is_private: bool) -> (bool, bool) {
        if url_or_host.is_empty() || Self::is_internal_uri(url_or_host) {
            return (false, false);
        }
        let disable_adblock =
            Self::host_matches_list(url_or_host, &self.adblock_disabled_domains.borrow());
        let disable_fp = Self::host_matches_list(url_or_host, &self.fp_disabled_domains.borrow())
            || (is_private
                && Self::host_matches_list(
                    url_or_host,
                    &self.private_fp_disabled_domains.borrow(),
                ));
        (disable_adblock, disable_fp)
    }

    #[cfg(test)]
    pub fn is_fingerprint_disabled_for_url(&self, url_or_host: &str) -> bool {
        self.is_fingerprint_disabled_for_url_with_privacy(url_or_host, false)
    }

    pub fn is_fingerprint_disabled_for_url_with_privacy(
        &self,
        url_or_host: &str,
        is_private: bool,
    ) -> bool {
        if !self.anti_fp_enabled.get() || !self.current_profile().enables_anti_fingerprinting() {
            return true;
        }
        if Self::host_matches_list(url_or_host, &self.fp_disabled_domains.borrow()) {
            return true;
        }
        is_private
            && Self::host_matches_list(url_or_host, &self.private_fp_disabled_domains.borrow())
    }

    pub fn add_private_fp_exception(&self, domain: &str) {
        let norm = crate::storage::database::BrowserDatabase::normalize_exception_domain(domain);
        if norm.is_empty()
            || !crate::storage::database::BrowserDatabase::is_valid_exception_domain(&norm)
        {
            return;
        }
        {
            let mut list = self.private_fp_disabled_domains.borrow_mut();
            if !list.contains(&norm) {
                list.push(norm);
            }
        }
        self.rebuild_user_scripts();
    }

    fn page_cache_enabled_from_env() -> bool {
        std::env::var("TAKEWEB_ENABLE_PAGE_CACHE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    /// Sends a non-critical memory pressure notification through WebKitGTK's
    /// `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)`
    /// (falling back to `triggerMemoryPressureEvent(false)`) so WebKit evicts stale
    /// cross-site processes from `WebProcessCache` without reloading open live tabs.
    #[cfg(target_os = "linux")]
    pub fn trigger_webkit_memory_pressure_relief(&self) -> bool {
        if !gtk4::glib::MainContext::default().is_owner() {
            return false;
        }
        use std::ffi::c_void;
        use std::os::raw::{c_char, c_int};
        use std::sync::OnceLock;

        type SingletonFn = unsafe extern "C" fn() -> *mut c_void;
        type ReleaseMemoryFn = unsafe extern "C" fn(*mut c_void, c_int, c_int);
        type TriggerEventFn = unsafe extern "C" fn(*mut c_void, bool);

        struct ResolvedSymbols {
            singleton: SingletonFn,
            release_memory: Option<ReleaseMemoryFn>,
            trigger_event: Option<TriggerEventFn>,
        }

        static SYMBOLS: OnceLock<Option<ResolvedSymbols>> = OnceLock::new();
        let Some(syms) = SYMBOLS
            .get_or_init(|| unsafe {
                extern "C" {
                    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
                }
                let singleton_ptr = dlsym(
                    std::ptr::null_mut(),
                    c"_ZN3WTF21MemoryPressureHandler9singletonEv".as_ptr(),
                );
                if singleton_ptr.is_null() {
                    return None;
                }
                let rel_ptr = dlsym(
                    std::ptr::null_mut(),
                    c"_ZN3WTF21MemoryPressureHandler13releaseMemoryENS_8CriticalENS_11SynchronousE"
                        .as_ptr(),
                );
                let trig_ptr = dlsym(
                    std::ptr::null_mut(),
                    c"_ZN3WTF21MemoryPressureHandler26triggerMemoryPressureEventEb".as_ptr(),
                );
                Some(ResolvedSymbols {
                    singleton: std::mem::transmute::<*mut c_void, SingletonFn>(singleton_ptr),
                    release_memory: (!rel_ptr.is_null())
                        .then(|| std::mem::transmute::<*mut c_void, ReleaseMemoryFn>(rel_ptr)),
                    trigger_event: (!trig_ptr.is_null())
                        .then(|| std::mem::transmute::<*mut c_void, TriggerEventFn>(trig_ptr)),
                })
            })
            .as_ref()
        else {
            return false;
        };

        unsafe {
            let handler = (syms.singleton)();
            if handler.is_null() {
                return false;
            }
            if let Some(release_memory) = syms.release_memory {
                // Critical::No (0), Synchronous::No (0) bypasses triggerMemoryPressureEvent's hold-off timer.
                release_memory(handler, 0, 0);
                return true;
            }
            if let Some(trigger_event) = syms.trigger_event {
                trigger_event(handler, false);
                return true;
            }
            false
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn trigger_webkit_memory_pressure_relief(&self) -> bool {
        false
    }

    /// Dynamically updates WebKit cache model and page cache state when host memory pressure changes.
    pub fn update_memory_pressure_mode(&self, low_mem: bool) {
        if low_mem {
            self.web_context.set_cache_model(CacheModel::DocumentViewer);
            self.web_settings.set_enable_page_cache(false);
            self.compat_settings.set_enable_page_cache(false);
            if self.trigger_webkit_memory_pressure_relief() {
                log::info!("engine: evicted WebProcessCache via MemoryPressureHandler");
            }
        } else {
            let page_cache = Self::page_cache_enabled_from_env();
            self.web_context
                .set_cache_model(CacheModel::DocumentBrowser);
            self.web_settings.set_enable_page_cache(page_cache);
            self.compat_settings.set_enable_page_cache(page_cache);
        }
        log::info!("engine: cache_model updated (low_mem={low_mem})");
    }

    /// Returns the session-scoped secret IPC token required for first-party IPC communications.
    #[cfg(test)]
    pub fn ipc_token(&self) -> &str {
        &self.ipc_token
    }

    /// Returns the action token required for takeAction IPC messages from internal startpage.
    #[allow(dead_code)]
    pub fn action_token(&self) -> &str {
        &self.action_token
    }

    /// Registers the message handlers used by first-party pages.
    pub fn setup_internal_handlers(_ucm: &UserContentManager) {
        // Obsolete unauthenticated handlers removed. All first-party IPC is now authenticated
        // through `settingsChange` with session token verification.
    }

    /// Registers the trackerBlocked message handler to observe and record blocked tracker attempts.
    pub fn setup_tracker_block_listener<F: Fn(&str, &str, bool) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.tracker_callback.borrow_mut() = Some(callback.clone());
        for (ucm, is_private) in self.ucms_with_privacy() {
            ucm.register_script_message_handler("trackerBlocked", Some(IPC_WORLD));
            let cb = callback.clone();
            ucm.connect_script_message_received(Some("trackerBlocked"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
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
                            cb(&domain, &classified_rule, is_private);
                        } else if let Ok(parsed_url) = url::Url::parse(url) {
                            if let Some(host) = parsed_url.host_str() {
                                cb(host, rule, is_private);
                            }
                        } else if url.contains("gen_204") {
                            cb(
                                "google.com/gen_204",
                                "Google Telemetry (gen_204)",
                                is_private,
                            );
                        } else if url.contains("client_204") {
                            cb(
                                "google.com/client_204",
                                "Google Telemetry (client_204)",
                                is_private,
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
            ucm.connect_script_message_received(Some("fingerprintDefended"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    if let Some(vector) = obj.get("vector").and_then(|v| v.as_str()) {
                        let is_valid = matches!(
                            vector,
                            "canvas"
                                | "webgl"
                                | "audio"
                                | "fonts"
                                | "screen"
                                | "navigator"
                                | "timezone"
                                | "touch"
                                | "webrtc"
                                | "timers"
                        );
                        if !is_valid {
                            log::warn!(
                                "SECURITY: fingerprintDefended rejected invalid vector {vector:?}"
                            );
                            return;
                        }
                        let count = obj
                            .get("count")
                            .and_then(|c| c.as_u64())
                            .unwrap_or(1)
                            .clamp(1, 100);
                        cb(vector, count, is_private);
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
            ucm.register_script_message_handler("settingsChange", None);
            let cb = callback.clone();
            let token_clone = expected_token.clone();
            ucm.connect_script_message_received(Some("settingsChange"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let msg_token = obj.get("token").and_then(|t| t.as_str()).unwrap_or("");
                    if msg_token.is_empty() || msg_token != token_clone.as_str() {
                        log::warn!("SECURITY ALERT: Blocked unauthorized settingsChange IPC message (invalid or missing session token)!");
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
    pub fn setup_translator_host_listener<F: Fn(&str) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.translator_host_callback.borrow_mut() = Some(callback);
    }

    /// Registers the `takeReaderMode` IPC handler for Reader Mode status updates.
    pub fn setup_reader_mode_listener<F: Fn(bool, &str) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.reader_mode_callback.borrow_mut() = Some(callback.clone());
        for ucm in self.all_ucms() {
            ucm.register_script_message_handler("takeReaderMode", Some(IPC_WORLD));
            let cb = callback.clone();
            ucm.connect_script_message_received(Some("takeReaderMode"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let active = obj.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
                    let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    cb(active, url);
                }
            });
        }
    }

    /// Registers the `takeAction` IPC handler for internal pages (e.g. adding a favorite from start page).
    pub fn setup_action_listener<F: Fn(&str) + 'static>(&self, callback: F) {
        let callback = Rc::new(callback);
        *self.action_callback.borrow_mut() = Some(callback.clone());
        let expected_token = self.action_token.clone();
        for ucm in self.all_ucms() {
            ucm.register_script_message_handler("takeAction", None);
            let cb = callback.clone();
            let token_clone = expected_token.clone();
            ucm.connect_script_message_received(Some("takeAction"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let msg_token = obj.get("token").and_then(|t| t.as_str()).unwrap_or("");
                    if msg_token.is_empty() || msg_token != token_clone.as_str() {
                        log::warn!("SECURITY ALERT: Blocked unauthorized takeAction IPC message (invalid or missing action token)!");
                        return;
                    }
                    cb(json_str);
                }
            });
        }
    }

    /// Registers the `takeMedia` IPC handler for WebKit audio/video playback and mediaSession metadata.
    pub fn setup_media_listener<
        F: Fn(&str, &str, &str, &str, Option<f64>, Option<bool>) + 'static,
    >(
        &self,
        callback: F,
    ) {
        let callback = Rc::new(callback);
        *self.media_callback.borrow_mut() = Some(callback.clone());
        for ucm in self.all_ucms() {
            ucm.register_script_message_handler("takeMedia", Some(IPC_WORLD));
            let cb = callback.clone();
            ucm.connect_script_message_received(Some("takeMedia"), move |_, val| {
                let raw = val.to_str();
                let json_str = raw.as_str();
                if let Ok(obj) = serde_json::from_str::<serde_json::Value>(json_str) {
                    let event = obj.get("event").and_then(|v| v.as_str()).unwrap_or("");
                    let title = obj.get("title").and_then(|v| v.as_str()).unwrap_or("");
                    let artist = obj.get("artist").and_then(|v| v.as_str()).unwrap_or("");
                    let url = obj.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    let position = obj.get("position").and_then(|v| v.as_f64());
                    let dirty = obj.get("dirty").and_then(|v| v.as_bool());
                    cb(event, title, artist, url, position, dirty);
                }
            });
        }
    }

    /// Creates a dedicated internal WebView running `take://translator/index.html`
    /// so Bergamot WASM executes in an isolated first-party context immune to website CSP.
    pub fn create_translator_view(&self) -> WebView {
        let ucm = UserContentManager::new();
        ucm.register_script_message_handler("takeTranslatorHost", None);
        let host_cb_slot = self.translator_host_callback.clone();
        ucm.connect_script_message_received(Some("takeTranslatorHost"), move |_, val| {
            let raw = val.to_str();
            let json_str = raw.as_str();
            if json_str.len() <= 262_144 {
                if let Some(ref cb) = *host_cb_slot.borrow() {
                    cb(json_str);
                }
            }
        });

        let view = WebView::builder()
            .web_context(&self.web_context)
            .network_session(self.network_manager.session())
            .settings(&self.internal_settings)
            .user_content_manager(&ucm)
            .build();
        view.load_uri("take://translator/index.html");
        view
    }

    fn create_console_interceptor_script() -> UserScript {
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

    fn register_console_interceptor_handlers(ucm: &UserContentManager) {
        ucm.register_script_message_handler("consoleMessage", None);
        ucm.register_script_message_handler("testRunner", None);

        fn process_console_message(value: &webkit6::javascriptcore::Value) {
            let raw = value.to_str();
            let text = raw.as_str();
            if let Some(json_payload) = text.strip_prefix("TEST_RESULT: ") {
                log::info!("TEST_RESULT: {}", json_payload);
                println!("TEST_RESULT: {}", json_payload);
            }
        }

        ucm.connect_script_message_received(Some("consoleMessage"), move |_, val| {
            process_console_message(val);
        });

        ucm.connect_script_message_received(Some("testRunner"), move |_, val| {
            process_console_message(val);
        });
    }

    /// Sets a callback to be invoked whenever a new ephemeral NetworkSession is created.
    pub fn set_on_ephemeral_session_created<F: Fn(&webkit6::NetworkSession) + 'static>(
        &self,
        f: F,
    ) {
        *self.ephemeral_session_callback.borrow_mut() = Some(Rc::new(f));
    }

    /// Returns the shared ephemeral NetworkManager for private browsing, creating one if needed.
    pub fn get_or_create_ephemeral_network(&self) -> NetworkManager {
        let mut slot = self.ephemeral_network_manager.borrow_mut();
        if let Some(ref nm) = *slot {
            nm.clone()
        } else {
            let nm = NetworkManager::new_ephemeral();
            nm.set_itp_enabled(self.itp_enabled.get());
            nm.set_https_only(self.https_only_enabled.get());
            nm.set_cookie_policy(&self.cookie_policy.borrow());
            if let Some(ref cb) = *self.ephemeral_session_callback.borrow() {
                cb(nm.session());
            }
            *slot = Some(nm.clone());
            nm
        }
    }

    /// Wipes the ephemeral NetworkSession, purging in-RAM cookies, storage, and cache.
    pub fn wipe_ephemeral_network(&self) {
        if let Some(ref nm) = *self.ephemeral_network_manager.borrow() {
            if let Some(dm) = nm.session().website_data_manager() {
                dm.clear(
                    webkit6::WebsiteDataTypes::ALL,
                    glib::TimeSpan::from_seconds(0),
                    None::<&gio::Cancellable>,
                    |res| {
                        if let Err(err) = res {
                            log::warn!("Failed to clear ephemeral website data: {err}");
                        } else {
                            log::info!("Ephemeral website data purged from RAM");
                        }
                    },
                );
            }
        }
        *self.ephemeral_network_manager.borrow_mut() = None;
        let had_private_exceptions = !self.private_fp_disabled_domains.borrow().is_empty();
        if had_private_exceptions {
            self.private_fp_disabled_domains.borrow_mut().clear();
            self.rebuild_user_scripts();
        }
    }

    pub fn create_web_view(&self) -> WebView {
        self.create_web_view_related_to(None)
    }

    /// A related view shares the opener's web process, which window.open() requires
    /// for the opened page to keep `window.opener`.
    pub fn create_web_view_related_to(&self, related: Option<&WebView>) -> WebView {
        self.create_web_view_with_session(self.network_manager.session(), related)
    }

    /// Creates an isolated private browsing WebView bound to the ephemeral RAM-only session.
    pub fn create_private_web_view(&self) -> WebView {
        self.create_private_web_view_related_to(None)
    }

    /// Creates a related private browsing WebView for window.open() in private mode.
    pub fn create_private_web_view_related_to(&self, related: Option<&WebView>) -> WebView {
        let ephemeral_nm = self.get_or_create_ephemeral_network();
        self.create_web_view_with_session(ephemeral_nm.session(), related)
    }

    fn create_web_view_with_session(
        &self,
        session: &webkit6::NetworkSession,
        related: Option<&WebView>,
    ) -> WebView {
        let active_profile = *self.profile.borrow();
        let is_ephemeral = session.is_ephemeral();
        let ucm = match (active_profile, is_ephemeral) {
            (BrowserProfile::Work, false) => &self.work_user_content_manager,
            (BrowserProfile::Hardened, false) => &self.hardened_user_content_manager,
            (BrowserProfile::Work, true) => &self.private_work_user_content_manager,
            (BrowserProfile::Hardened, true) => &self.private_hardened_user_content_manager,
        };

        let initial_settings = if let Some(opener) = related {
            opener
                .uri()
                .filter(|u| !u.is_empty() && u.as_str() != "about:blank")
                .map(|u| self.settings_for_uri_with_privacy(&u, is_ephemeral))
                .unwrap_or_else(|| {
                    if self.is_fingerprint_disabled_for_url_with_privacy("", is_ephemeral) {
                        &self.compat_settings
                    } else {
                        &self.web_settings
                    }
                })
        } else {
            &self.internal_settings
        };

        let view = match related {
            Some(opener) => WebView::builder()
                .settings(initial_settings)
                .user_content_manager(ucm)
                .related_view(opener)
                .build(),
            None => WebView::builder()
                .web_context(&self.web_context)
                .network_session(session)
                .settings(initial_settings)
                .user_content_manager(ucm)
                .build(),
        };

        // Network-level header sanitization for Hardened profile and WebKit Content Filter failure tracking
        let profile_ref = self.profile.clone();
        let anti_fp_ref = self.anti_fp_enabled.clone();
        let standardize_lang_ref = self.standardize_language_enabled.clone();
        let fp_disabled_ref = self.fp_disabled_domains.clone();
        let private_fp_disabled_ref = self.private_fp_disabled_domains.clone();
        let adblock_disabled_ref = self.adblock_disabled_domains.clone();
        let tracker_cb_slot = self.tracker_callback.clone();
        view.connect_resource_load_started(move |view, resource, request| {
            let profile = *profile_ref.borrow();
            let want_fp = profile.enables_anti_fingerprinting() && anti_fp_ref.get();
            let want_lang_spoof = standardize_lang_ref.get();
            let want_adblock = profile.enables_content_blocker();
            if !want_fp && !want_lang_spoof && !want_adblock {
                return;
            }

            let page_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let req_uri = request.uri().map(|u| u.to_string()).unwrap_or_default();
            let host_to_check = if !page_uri.is_empty() {
                page_uri.as_str()
            } else {
                req_uri.as_str()
            };

            if want_fp || want_lang_spoof {
                let fp_excepted = {
                    let list = fp_disabled_ref.borrow();
                    let matches_persistent = !list.is_empty()
                        && ((!page_uri.is_empty() && Self::host_matches_list(&page_uri, &list))
                            || (!req_uri.is_empty() && Self::host_matches_list(&req_uri, &list)));
                    if matches_persistent {
                        true
                    } else if is_ephemeral {
                        let priv_list = private_fp_disabled_ref.borrow();
                        !priv_list.is_empty()
                            && ((!page_uri.is_empty()
                                && Self::host_matches_list(&page_uri, &priv_list))
                                || (!req_uri.is_empty()
                                    && Self::host_matches_list(&req_uri, &priv_list)))
                    } else {
                        false
                    }
                };
                if !fp_excepted {
                    NetworkManager::sanitize_request_headers(request, want_fp, want_lang_spoof);
                }
            }

            if want_adblock && !req_uri.is_empty() {
                let adblock_excepted = {
                    let list = adblock_disabled_ref.borrow();
                    !list.is_empty() && Self::host_matches_list(host_to_check, &list)
                };
                if !adblock_excepted {
                    let uri_str = req_uri;
                    let cb_slot = tracker_cb_slot.clone();
                    resource.connect_failed(move |_res, error| {
                        let err_msg = error.message();
                        let err_lower = err_msg.to_lowercase();
                        if err_lower.contains("cancelled") || err_lower.contains("blocked") {
                            if let Some((domain, rule)) =
                                crate::privacy::tracker_stats::classify_tracker(&uri_str)
                            {
                                if let Some(cb) = cb_slot.borrow().as_ref() {
                                    cb(&domain, &rule, is_ephemeral);
                                }
                            } else if let Ok(parsed) = url::Url::parse(&uri_str) {
                                if let Some(host) = parsed.host_str() {
                                    if host.contains("track")
                                        || host.contains("analytics")
                                        || host.contains("telemetry")
                                        || host.contains("pixel")
                                        || host.contains("adservice")
                                        || host.contains("adsystem")
                                    {
                                        if let Some(cb) = cb_slot.borrow().as_ref() {
                                            cb(host, "Content Filter", is_ephemeral);
                                        }
                                    }
                                }
                            }
                        }
                    });
                }
            }
        });

        view
    }

    pub fn network_manager(&self) -> &NetworkManager {
        &self.network_manager
    }

    pub fn current_profile(&self) -> BrowserProfile {
        *self.profile.borrow()
    }

    /// Checks if a URI represents an internal browser interface (take:// or about:).
    pub fn is_internal_uri(uri: &str) -> bool {
        let logical = Self::logical_url(uri);
        logical.starts_with("take://") || uri.starts_with("take://") || uri.starts_with("about:")
    }

    #[cfg(test)]
    pub fn settings_for_uri(&self, uri: &str) -> &Settings {
        self.settings_for_uri_with_privacy(uri, false)
    }

    pub fn settings_for_uri_with_privacy(&self, uri: &str, is_private: bool) -> &Settings {
        if Self::is_internal_uri(uri) {
            &self.internal_settings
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

    pub fn set_adblock_enabled(&self, enabled: bool) {
        if self.adblock_enabled.get() == enabled {
            return;
        }
        self.adblock_enabled.set(enabled);
        if let Some(filter) = self.content_filter.borrow().as_ref() {
            for ucm in self.all_ucms() {
                if enabled {
                    ucm.add_filter(filter);
                } else {
                    ucm.remove_filter(filter);
                }
            }
            log::info!("Adblock content filter set to: {enabled}");
        }
    }

    /// Returns the active hardened-profile User-Agent for main browsing tabs.
    fn active_hardened_user_agent(&self) -> &'static str {
        super::network::HARDENED_USER_AGENT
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
        log::info!("Anti-fingerprinting mode set to: {enabled}");
    }

    /// Enables or disables Strict Linux fingerprinting protection (DOM/CSS font shielding + 20ms timer).
    pub fn set_strict_fingerprint(&self, enabled: bool) {
        if self.strict_fp_enabled.get() == enabled {
            return;
        }
        self.strict_fp_enabled.set(enabled);
        self.web_settings
            .set_user_agent(Some(self.active_hardened_user_agent()));
        self.compat_settings.set_user_agent(None);
        self.rebuild_user_scripts();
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
        self.rebuild_user_scripts();
        log::info!("Standardize language (en-US) set to: {enabled}");
    }

    #[cfg(test)]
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
    }

    pub fn is_https_only(&self) -> bool {
        self.network_manager.is_https_only()
    }

    pub fn resolve_url(input: &str) -> String {
        Self::resolve_url_with_engine(input, "duckduckgo")
    }

    pub fn resolve_url_with_engine(input: &str, engine: &str) -> String {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return "take://start".to_string();
        }

        // Handle all about: URIs and their GIO canonicalizations (about:///blank, about://blank, about:blank, etc.)
        if let Some(rest) = trimmed.strip_prefix("about:") {
            let target = rest.trim_start_matches('/').trim_end_matches('/');
            return match target {
                "" | "blank" => "about:blank".to_string(),
                "start" | "home" | "newtab" => "take://start".to_string(),
                "settings" | "config" | "preferences" => "take://settings".to_string(),
                "trackers" | "privacy" => "take://trackers".to_string(),
                "test-suite" => "take://test-suite".to_string(),
                "translator" => "take://translator".to_string(),
                other => format!("about:{other}"),
            };
        }

        if trimmed.starts_with("take://") && scheme_handler::canonical_load_url(trimmed).is_some() {
            // Fold aliases such as privacy -> trackers
            return trimmed.replacen("take://privacy", "take://trackers", 1);
        }

        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("file://")
        {
            let candidate = if let Some(upgraded) = NetworkManager::enforce_https_upgrade(trimmed) {
                upgraded
            } else {
                trimmed.to_string()
            };
            return crate::privacy::url_cleaner::UrlCleaner::strip_tracking(&candidate);
        }

        // Domain check (e.g. "github.com", "archlinux.org", "localhost:3000")
        if (trimmed.contains('.') && !trimmed.contains(' ')) || trimmed.starts_with("localhost") {
            let candidate = format!("https://{}", trimmed);
            return crate::privacy::url_cleaner::UrlCleaner::strip_tracking(&candidate);
        }

        let encoded = urlencoding::encode(trimmed);
        if engine.contains("%s") {
            return engine.replace("%s", &encoded);
        }
        if engine.starts_with("http://") || engine.starts_with("https://") {
            if engine.ends_with('=') || engine.ends_with('?') || engine.ends_with('/') {
                return format!("{}{}", engine, encoded);
            } else {
                return format!("{}?q={}", engine, encoded);
            }
        }

        let lang = crate::i18n::current_language();
        let (google_hl, startpage_lang, bing_lang, ddg_kl) = match lang {
            crate::i18n::UiLanguage::Ru => ("ru", "russian", "ru", "ru-ru"),
            crate::i18n::UiLanguage::En => ("en", "english", "en", "us-en"),
        };

        match engine.to_lowercase().as_str() {
            "google" => format!(
                "https://www.google.com/search?q={}&hl={}",
                encoded, google_hl
            ),
            "startpage" => format!(
                "https://www.startpage.com/do/dsearch?q={}&cat=web&language={}",
                encoded, startpage_lang
            ),
            "yandex" => format!("https://yandex.ru/search/?text={}", encoded),
            "bing" => format!(
                "https://www.bing.com/search?q={}&setlang={}",
                encoded, bing_lang
            ),
            "brave" => format!("https://search.brave.com/search?q={}", encoded),
            "ecosia" => format!("https://www.ecosia.org/search?q={}", encoded),
            "qwant" => format!("https://www.qwant.com/?q={}", encoded),
            _ => format!("https://duckduckgo.com/?q={}&kl={}", encoded, ddg_kl),
        }
    }

    /// Maps the real location of bundled pages back to their take:// address.
    pub fn logical_url(uri: &str) -> String {
        if let Some(logical) = scheme_handler::logical_from_uri(uri) {
            return if logical == "take://privacy" {
                "take://trackers".to_string()
            } else {
                logical
            };
        }
        if let Some(rest) = uri.strip_prefix("about:") {
            let target = rest.trim_start_matches('/').trim_end_matches('/');
            if target == "blank" || target.is_empty() {
                return "about:blank".to_string();
            }
        }
        uri.to_string()
    }
}

// Lightweight URL encoder to avoid extra dependencies
mod urlencoding {
    pub fn encode(s: &str) -> String {
        let mut result = String::with_capacity(s.len() * 3);
        for b in s.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    result.push(b as char);
                }
                b' ' => result.push('+'),
                _ => {
                    result.push_str(&format!("%{:02X}", b));
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(fc_xml.contains("<glob>*/.fonts*</glob>"));
        assert!(!fc_xml.contains("<glob>*/urw-base35*</glob>"));
        assert!(fc_xml.contains("<glob>*/applefonts*</glob>"));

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

        let work_defaults = StartupPrivacyConfig::default_for_profile(BrowserProfile::Work);
        assert!(!work_defaults.anti_fp_enabled);
        let hardened_defaults = StartupPrivacyConfig::default_for_profile(BrowserProfile::Hardened);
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
        use gtk4::prelude::DisplayExt;

        if gtk4::init().is_err() {
            eprintln!(
                "Skipping test_engine_webkit_profiles_and_sessions: no GDK display available"
            );
            return;
        }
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

        let work_engine = BrowserEngine::new(BrowserProfile::Work, true);
        assert_eq!(work_engine.ipc_token().len(), 36);
        assert_eq!(work_engine.action_token().len(), 36);
        assert_ne!(work_engine.ipc_token(), work_engine.action_token());
        assert!(work_engine.is_fingerprint_disabled_for_url("https://accounts.google.com/"));
        assert_eq!(
            work_engine.settings_for_uri("https://accounts.google.com/"),
            &work_engine.compat_settings
        );

        let hardened = BrowserEngine::new(BrowserProfile::Hardened, true);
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
        let engine = BrowserEngine::new(BrowserProfile::Hardened, true);
        assert!(!engine.is_standardize_language_enabled());
        engine.set_standardize_language(true);
        assert!(engine.is_standardize_language_enabled());
        engine.set_standardize_language(false);
        assert!(!engine.is_standardize_language_enabled());
        assert!(!engine.is_strict_fingerprint_enabled());
        engine.set_anti_fingerprint(true);
        engine.set_strict_fingerprint(true);
        assert!(engine.is_strict_fingerprint_enabled());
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

        let startup_cfg = StartupPrivacyConfig {
            adblock_enabled: false,
            anti_fp_enabled: true,
            strict_fp_enabled: true,
            standardize_language_enabled: true,
            itp_enabled: false,
            https_only_enabled: false,
            cookie_policy: "never".to_string(),
            exceptions: vec![crate::storage::models::SitePrivacyException {
                domain: "example.com".to_string(),
                disable_adblock: true,
                disable_fingerprint: true,
                created_at: 0,
            }],
        };
        let batched =
            BrowserEngine::with_startup_privacy(BrowserProfile::Hardened, true, startup_cfg);
        assert!(batched.is_strict_fingerprint_enabled());
        assert!(batched.is_standardize_language_enabled());
        assert!(!batched.is_https_only());
        assert!(batched.is_adblock_disabled_for_url("https://sub.example.com/"));
        assert!(batched.is_fingerprint_disabled_for_url("https://sub.example.com/"));
    }
}
