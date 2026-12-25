use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, RwLock};

use gtk4::gio;
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::ExtensionConfig;
use takeweb_privacy::filter_lists::FilterListId;
use webkit6::prelude::*;
use webkit6::{
    CacheModel, HardwareAccelerationPolicy, LoadEvent, MemoryPressureSettings, Settings,
    UserContentFilter, UserContentManager, WebContext, WebView,
};

use super::network::NetworkManager;
use super::scheme_handler;

pub(super) mod content_filter;
pub mod fontconfig;
pub(super) mod settings_bridge;
pub mod url_resolver;
pub(super) mod user_scripts;
pub(super) mod web_extension;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use fontconfig::*;
#[allow(unused_imports)]
pub use url_resolver::*;

pub type TrackerCallback = Rc<dyn Fn(&str, &str, bool, Option<u64>)>;
pub type FingerprintCallback = Rc<dyn Fn(&str, u64, bool)>;
pub type SettingsChangeCallback = Rc<dyn Fn(&str, &str)>;
pub type TranslateIpcCallback = Rc<dyn Fn(&str)>;
pub type TranslatorHostCallback = Rc<dyn Fn(&str, bool, u64)>;
pub type ReaderModeCallback = Rc<dyn Fn(bool, &str, Option<&str>, Option<u32>, bool)>;
pub type ActionCallback = Rc<dyn Fn(&str, bool)>;
pub type MediaIpcCallback = Rc<dyn Fn(&str, &str, &str, &str, Option<f64>, Option<bool>, bool)>;
pub type ThemeColorCallback = Rc<dyn Fn(Option<crate::ui::adaptive_color::Rgb>, &str, bool)>;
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
    pub proxy_mode: String,
    pub proxy_url: String,
    pub exceptions: Vec<crate::storage::models::SitePrivacyException>,
    pub enabled_filter_lists: Vec<FilterListId>,
}

impl StartupPrivacyConfig {
    #[cfg(test)]
    pub fn default_filter_lists() -> Vec<FilterListId> {
        let is_ru = crate::i18n::current_language() == crate::i18n::UiLanguage::Ru;
        FilterListId::ALL
            .iter()
            .copied()
            .filter(|id| id.default_enabled(is_ru))
            .collect()
    }
}

#[cfg(test)]
impl Default for StartupPrivacyConfig {
    fn default() -> Self {
        Self {
            adblock_enabled: true,
            anti_fp_enabled: true,
            strict_fp_enabled: false,
            standardize_language_enabled: false,
            itp_enabled: true,
            https_only_enabled: true,
            cookie_policy: "no_third_party".to_string(),
            proxy_mode: "default".to_string(),
            proxy_url: String::new(),
            exceptions: Vec::new(),
            enabled_filter_lists: Self::default_filter_lists(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EngineFeatureProfile {
    Hardened { strict_fp: bool },
    Compat,
}

pub struct BrowserEngine {
    pub(super) web_context: WebContext,
    pub(super) private_web_context: WebContext,
    pub(super) strict_web_context: WebContext,
    pub(super) strict_private_web_context: WebContext,
    pub(super) network_manager: NetworkManager,
    pub(super) ephemeral_network_manager: RefCell<Option<NetworkManager>>,
    pub(super) web_settings: Settings,
    pub(super) compat_settings: Settings,
    pub(super) internal_settings: Settings,
    pub(super) offline_settings: Settings,
    pub(super) hardened_user_content_manager: UserContentManager,
    pub(super) private_hardened_user_content_manager: UserContentManager,
    pub(super) content_filter: Rc<RefCell<Option<UserContentFilter>>>,
    pub(super) private_content_filter: Rc<RefCell<Option<UserContentFilter>>>,
    pub(super) tracker_callback: Rc<RefCell<Option<TrackerCallback>>>,
    pub(super) fingerprint_callback: Rc<RefCell<Option<FingerprintCallback>>>,
    pub(super) settings_callback: Rc<RefCell<Option<SettingsChangeCallback>>>,
    pub(super) translate_callback: Rc<RefCell<Option<TranslateIpcCallback>>>,
    pub(super) translator_host_callback: Rc<RefCell<Option<TranslatorHostCallback>>>,
    pub(super) reader_mode_callback: Rc<RefCell<Option<ReaderModeCallback>>>,
    pub(super) action_callback: Rc<RefCell<Option<ActionCallback>>>,
    pub(super) media_callback: Rc<RefCell<Option<MediaIpcCallback>>>,
    pub(super) theme_color_callback: Rc<RefCell<Option<ThemeColorCallback>>>,
    pub(super) ephemeral_session_callback: Rc<RefCell<Option<EphemeralSessionCallback>>>,
    pub(super) ipc_token: String,
    pub(super) action_token: String,
    pub(super) bridge_token: String,
    pub(super) session_secret: String,
    pub(super) private_bridge_token: RefCell<String>,
    pub(super) private_session_secret: RefCell<String>,
    #[cfg(any(debug_assertions, test))]
    pub(super) test_mode: bool,
    pub(super) adblock_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) anti_fp_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) strict_fp_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) standardize_language_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) itp_enabled: std::cell::Cell<bool>,
    pub(super) https_only_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) cookie_policy: RefCell<String>,
    pub(super) proxy_mode: RefCell<String>,
    pub(super) proxy_url: RefCell<String>,
    pub(super) webrtc_protection_pref: std::cell::Cell<bool>,
    pub(super) fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) cosmetic_sheets:
        Rc<RefCell<std::collections::HashMap<String, (String, webkit6::UserStyleSheet)>>>,
    pub(super) private_cosmetic_sheets:
        Rc<RefCell<std::collections::HashMap<String, (String, webkit6::UserStyleSheet)>>>,
    pub(super) filter_cancellable: Rc<RefCell<Option<gio::Cancellable>>>,
    pub(super) private_filter_cancellable: Rc<RefCell<Option<gio::Cancellable>>>,
    pub(super) filter_gen: Rc<std::cell::Cell<u64>>,
    pub(super) private_filter_gen: Rc<std::cell::Cell<u64>>,
    pub(super) filter_saves_pending: Rc<std::cell::Cell<usize>>,
    pub(super) adblock_engine: Arc<RwLock<Option<AdblockEngine>>>,
    pub(super) enabled_filter_lists: Rc<RefCell<Vec<FilterListId>>>,
    pub(super) adblock_dat_path: Rc<RefCell<Option<String>>>,
    pub(super) adblock_dat_version: Rc<std::cell::Cell<u64>>,
    pub(super) adblock_reload_gen: Rc<std::cell::Cell<u64>>,
    pub(super) adblock_rule_count: Rc<std::cell::Cell<usize>>,
    pub(super) adblock_updating: Rc<std::cell::Cell<bool>>,
    pub(super) private_page_ids: Rc<RefCell<Vec<u64>>>,
    pub(super) extension_config: Rc<RefCell<ExtensionConfig>>,
    pub(super) private_extension_config: Rc<RefCell<ExtensionConfig>>,
    pub(super) web_extension_loaded: bool,
    pub(super) adblock_cache_dir: std::path::PathBuf,
    pub(super) private_filter_dir: std::path::PathBuf,
}

impl Drop for BrowserEngine {
    fn drop(&mut self) {
        if let Some(cancellable) = self.filter_cancellable.borrow_mut().take() {
            cancellable.cancel();
        }
        if let Some(cancellable) = self.private_filter_cancellable.borrow_mut().take() {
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
        let _ = std::fs::remove_dir_all(&self.private_filter_dir);
    }
}

impl BrowserEngine {
    #[cfg(test)]
    pub fn new(test_mode: bool) -> Self {
        Self::with_startup_privacy(test_mode, StartupPrivacyConfig::default())
    }

    pub fn with_startup_privacy(test_mode: bool, config: StartupPrivacyConfig) -> Self {
        let test_mode = cfg!(any(debug_assertions, test)) && test_mode;
        let (wp_limit_mb, wp_cons, wp_strict, wp_kill) =
            super::performance::detect_web_process_memory_pressure_plan();
        let mut wp_pressure = MemoryPressureSettings::new();
        wp_pressure.set_memory_limit(wp_limit_mb);
        wp_pressure.set_conservative_threshold(wp_cons);
        wp_pressure.set_strict_threshold(wp_strict);
        wp_pressure.set_kill_threshold(wp_kill);
        wp_pressure.set_poll_interval(4.0);

        let preferred = if config.standardize_language_enabled {
            crate::i18n::UiLanguage::En.webkit_preferred_languages()
        } else {
            crate::i18n::current_language().webkit_preferred_languages()
        };
        let spell = crate::i18n::current_language().spell_checking_languages();
        let ext_dir = web_extension::resolve_web_extension_dir();
        let adblock_cache_dir = crate::browser::adblock_updater::adblock_cache_root();
        let adblock_net_dir =
            takeweb_privacy::adblock_engine::network_dat_subdir(&adblock_cache_dir);
        let _ = std::fs::create_dir_all(&adblock_net_dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &adblock_cache_dir,
                std::fs::Permissions::from_mode(0o700),
            );
            let _ =
                std::fs::set_permissions(&adblock_net_dir, std::fs::Permissions::from_mode(0o700));
        }
        let private_filter_dir = Self::alloc_private_filter_dir();

        let web_context = Self::build_web_context(
            &wp_pressure,
            false,
            test_mode,
            preferred,
            spell,
            ext_dir.as_deref(),
            &adblock_cache_dir,
        );
        let private_web_context = Self::build_web_context(
            &wp_pressure,
            false,
            test_mode,
            preferred,
            spell,
            ext_dir.as_deref(),
            &adblock_cache_dir,
        );
        let strict_web_context = Self::build_web_context(
            &wp_pressure,
            true,
            test_mode,
            preferred,
            spell,
            ext_dir.as_deref(),
            &adblock_cache_dir,
        );
        let strict_private_web_context = Self::build_web_context(
            &wp_pressure,
            true,
            test_mode,
            preferred,
            spell,
            ext_dir.as_deref(),
            &adblock_cache_dir,
        );
        log::info!(
            "WebProcess memory pressure configured: limit={wp_limit_mb}MB, cons={wp_cons:.2}, strict={wp_strict:.2}, kill={wp_kill:.2}, poll=4s"
        );

        let tracker_callback: Rc<RefCell<Option<TrackerCallback>>> = Rc::new(RefCell::new(None));
        let private_page_ids: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
        let extension_config = Rc::new(RefCell::new(ExtensionConfig::default()));
        let private_extension_config = Rc::new(RefCell::new(ExtensionConfig::default()));
        let web_extension_loaded = if let Some(ref dir) = ext_dir {
            for ctx in [&web_context, &strict_web_context] {
                web_extension::attach_web_extension(
                    ctx,
                    dir,
                    extension_config.clone(),
                    tracker_callback.clone(),
                    private_page_ids.clone(),
                    false,
                );
            }
            for ctx in [&private_web_context, &strict_private_web_context] {
                web_extension::attach_web_extension(
                    ctx,
                    dir,
                    private_extension_config.clone(),
                    tracker_callback.clone(),
                    private_page_ids.clone(),
                    true,
                );
            }
            log::info!(
                "engine: WebProcess extension attached from {}",
                dir.display()
            );
            true
        } else {
            log::warn!(
                "engine: libtakeweb_web_extension.so not found; falling back to UserContentFilterStore"
            );
            false
        };

        // Persistent NetworkSession with 500 MB disk cache in ~/.cache/takeweb/http-cache/,
        // ITP enabled, and HTTPS-Only / strict TLS policy.
        let network_manager = NetworkManager::new();
        network_manager.set_itp_enabled(config.itp_enabled);
        network_manager.set_https_only(config.https_only_enabled);
        network_manager.set_cookie_policy(&config.cookie_policy);
        network_manager.apply_proxy_settings(&config.proxy_mode, &config.proxy_url);

        let ipc_token = crate::privacy::anti_fingerprint::generate_csprng_uuid();
        let action_token = crate::privacy::anti_fingerprint::generate_csprng_uuid();
        let bridge_token = crate::privacy::anti_fingerprint::generate_session_secret();
        let session_secret = crate::privacy::anti_fingerprint::generate_session_secret();
        let private_bridge_token =
            RefCell::new(crate::privacy::anti_fingerprint::generate_session_secret());
        let private_session_secret =
            RefCell::new(crate::privacy::anti_fingerprint::generate_session_secret());

        let hardened_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&hardened_user_content_manager);

        let private_hardened_user_content_manager = UserContentManager::new();
        Self::setup_internal_handlers(&private_hardened_user_content_manager);

        #[cfg(any(debug_assertions, test))]
        if test_mode {
            log::info!("engine: test_mode is ON, registering console interceptor handlers");
            for ucm in [
                &hardened_user_content_manager,
                &private_hardened_user_content_manager,
            ] {
                Self::register_console_interceptor_handlers(ucm, test_mode);
            }
        } else {
            log::info!("engine: test_mode is OFF, skipping console interceptor");
        }

        let web_settings = Settings::new();
        let compat_settings = Settings::new();
        let internal_settings = Settings::new();
        let offline_settings = Settings::new();

        // Hardware acceleration & modern web engine performance
        for s in [
            &web_settings,
            &compat_settings,
            &internal_settings,
            &offline_settings,
        ] {
            s.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
            s.set_enable_2d_canvas_acceleration(true);
            s.set_enable_webgl(true);
            s.set_enable_javascript(true);
            s.set_enable_developer_extras(false);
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

        let force_compositing = super::performance::gpu::should_force_compositing_mode();
        Self::configure_engine_features(
            &web_settings,
            EngineFeatureProfile::Hardened {
                strict_fp: config.strict_fp_enabled,
            },
            force_compositing,
        );
        Self::configure_engine_features(
            &compat_settings,
            EngineFeatureProfile::Compat,
            force_compositing,
        );

        // Apply standardized Linux WebKit User-Agent strictly to fingerprinted views.
        // Compatibility views (anti-FP off globally or per-site) and internal views keep the
        // native WebKitGTK Linux User-Agent.
        web_settings.set_user_agent(Some(super::network::HARDENED_USER_AGENT));

        // Internal UI pages disable page cache and unneeded WebGL/2D canvas acceleration outside tests,
        // while keeping compositor hardware acceleration enabled so backdrop-filter blur stays smooth.
        internal_settings.set_enable_page_cache(false);
        internal_settings.set_enable_developer_extras(test_mode || cfg!(debug_assertions));
        if !test_mode {
            internal_settings.set_enable_2d_canvas_acceleration(false);
            internal_settings.set_enable_webgl(false);
        }

        offline_settings.set_enable_javascript(false);
        offline_settings.set_enable_page_cache(false);
        offline_settings.set_enable_developer_extras(false);
        offline_settings.set_enable_2d_canvas_acceleration(false);
        offline_settings.set_enable_webgl(false);
        offline_settings.set_allow_file_access_from_file_urls(false);
        offline_settings.set_allow_universal_access_from_file_urls(false);

        let content_filter = Rc::new(RefCell::new(None));
        let private_content_filter = Rc::new(RefCell::new(None));
        let (fp_disabled, adblock_disabled) =
            Self::partition_privacy_exceptions(&config.exceptions);
        let engine = Self {
            web_context,
            private_web_context,
            strict_web_context,
            strict_private_web_context,
            network_manager,
            ephemeral_network_manager: RefCell::new(None),
            web_settings,
            compat_settings,
            internal_settings,
            offline_settings,
            hardened_user_content_manager,
            private_hardened_user_content_manager,
            content_filter,
            private_content_filter,
            tracker_callback,
            fingerprint_callback: Rc::new(RefCell::new(None)),
            settings_callback: Rc::new(RefCell::new(None)),
            translate_callback: Rc::new(RefCell::new(None)),
            translator_host_callback: Rc::new(RefCell::new(None)),
            reader_mode_callback: Rc::new(RefCell::new(None)),
            action_callback: Rc::new(RefCell::new(None)),
            media_callback: Rc::new(RefCell::new(None)),
            theme_color_callback: Rc::new(RefCell::new(None)),
            ephemeral_session_callback: Rc::new(RefCell::new(None)),
            ipc_token,
            action_token,
            bridge_token,
            session_secret,
            private_bridge_token,
            private_session_secret,
            #[cfg(any(debug_assertions, test))]
            test_mode,
            adblock_enabled: Rc::new(std::cell::Cell::new(config.adblock_enabled)),
            anti_fp_enabled: Rc::new(std::cell::Cell::new(config.anti_fp_enabled)),
            strict_fp_enabled: Rc::new(std::cell::Cell::new(config.strict_fp_enabled)),
            standardize_language_enabled: Rc::new(std::cell::Cell::new(
                config.standardize_language_enabled,
            )),
            itp_enabled: std::cell::Cell::new(config.itp_enabled),
            https_only_enabled: Rc::new(std::cell::Cell::new(config.https_only_enabled)),
            cookie_policy: RefCell::new(config.cookie_policy),
            proxy_mode: RefCell::new(config.proxy_mode),
            proxy_url: RefCell::new(config.proxy_url),
            webrtc_protection_pref: std::cell::Cell::new(false),
            fp_disabled_domains: Rc::new(RefCell::new(fp_disabled)),
            private_fp_disabled_domains: Rc::new(RefCell::new(Vec::new())),
            adblock_disabled_domains: Rc::new(RefCell::new(adblock_disabled)),
            private_adblock_disabled_domains: Rc::new(RefCell::new(Vec::new())),
            cosmetic_sheets: Rc::new(RefCell::new(std::collections::HashMap::new())),
            private_cosmetic_sheets: Rc::new(RefCell::new(std::collections::HashMap::new())),
            filter_cancellable: Rc::new(RefCell::new(None)),
            private_filter_cancellable: Rc::new(RefCell::new(None)),
            filter_gen: Rc::new(std::cell::Cell::new(0)),
            private_filter_gen: Rc::new(std::cell::Cell::new(0)),
            filter_saves_pending: Rc::new(std::cell::Cell::new(0)),
            adblock_engine: Arc::new(RwLock::new(None)),
            enabled_filter_lists: Rc::new(RefCell::new(config.enabled_filter_lists)),
            adblock_dat_path: Rc::new(RefCell::new(None)),
            adblock_dat_version: Rc::new(std::cell::Cell::new(0)),
            adblock_reload_gen: Rc::new(std::cell::Cell::new(0)),
            adblock_rule_count: Rc::new(std::cell::Cell::new(0)),
            adblock_updating: Rc::new(std::cell::Cell::new(false)),
            private_page_ids,
            extension_config,
            private_extension_config,
            web_extension_loaded,
            adblock_cache_dir,
            private_filter_dir,
        };
        engine.apply_effective_webrtc_protection();
        engine.setup_cosmetic_handlers();
        engine.initialize_adblock_engine();
        engine.rebuild_user_scripts();
        engine.rebuild_content_filter(None::<fn()>);
        engine.broadcast_extension_config();
        engine
    }

    /// Whitelists essential system directories in the WebKit Bubblewrap sandbox while
    /// intentionally excluding personal user font directories (~/.fonts, ~/.local/share/fonts).
    /// WebKitGTK requires these paths to exist before any web process is spawned.
    fn configure_sandbox_paths(
        web_context: &WebContext,
        ext_dir: Option<&std::path::Path>,
        adblock_cache_dir: &std::path::Path,
    ) {
        use std::path::PathBuf;

        let mut candidate_paths: Vec<PathBuf> = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/run/host/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
            PathBuf::from("/etc/fonts"),
            PathBuf::from("/var/cache/fontconfig"),
            PathBuf::from("/usr/share/icons"),
            PathBuf::from("/usr/share/pixmaps"),
        ];

        candidate_paths.push(takeweb_privacy::adblock_engine::network_dat_subdir(
            adblock_cache_dir,
        ));
        if let Some(dir) = ext_dir {
            candidate_paths.push(dir.to_path_buf());
        }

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

    pub(super) fn ucms_with_privacy(&self) -> [(&UserContentManager, bool); 2] {
        [
            (&self.hardened_user_content_manager, false),
            (&self.private_hardened_user_content_manager, true),
        ]
    }

    pub fn is_web_extension_loaded(&self) -> bool {
        self.web_extension_loaded
    }

    pub(super) fn all_ucms(&self) -> [&UserContentManager; 2] {
        [
            &self.hardened_user_content_manager,
            &self.private_hardened_user_content_manager,
        ]
    }

    pub(super) fn page_cache_enabled_from_env() -> bool {
        std::env::var("TAKEWEB_ENABLE_PAGE_CACHE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    fn apply_features_if_present(
        settings: &Settings,
        mut resolve: impl FnMut(&str) -> Option<bool>,
    ) {
        let Some(features) = Settings::all_features() else {
            return;
        };
        for i in 0..features.length() {
            let Some(feat) = features.get(i) else {
                continue;
            };
            let Some(id) = feat.identifier() else {
                continue;
            };
            if let Some(enabled) = resolve(id.as_str()) {
                settings.set_feature_enabled(&feat, enabled);
            }
        }
    }

    pub(super) fn configure_engine_features(
        settings: &Settings,
        profile: EngineFeatureProfile,
        force_compositing: bool,
    ) {
        Self::apply_features_if_present(settings, |id| match id {
            // Compositing & smooth scroll (keep UseGiantTiles and AcceleratedCompositingForFixedPosition at upstream defaults)
            "EventHandlerDrivenSmoothKeyboardScrolling"
            | "UseDamagingInformationForCompositing" => Some(true),
            "ForceCompositingMode" if force_compositing => Some(true),
            // Security & background power/CPU throttling (shared across profiles)
            "BlobFileAccessEnforcement"
            | "ContentDispositionAttachmentSandbox"
            | "HiddenPageDOMTimerThrottlingAutoIncreases"
            | "ShouldDropNearSuspendedAssertionAfterDelay" => Some(true),
            // Hardened-only privacy & anti-popunder enforcement
            "VerifyWindowOpenUserGestureFromUIProcess" | "GlobalPrivacyControl" => {
                matches!(profile, EngineFeatureProfile::Hardened { .. }).then_some(true)
            }
            "ShouldAllowUserInstalledFonts"
            | "EnumeratingVisibleNetworkInterfaces"
            | "ExposeCaptureDevicesAfterCapture"
            | "ExposeDefaultSpeakerAsSpecificDevice"
            | "LinkPreconnect"
            | "LinkPreconnectEarlyHints"
            | "PrivateClickMeasurement"
            | "PrivateTokenUsageByThirdParty"
            | "SpeculationRulesPrefetch"
            | "StorageAccessAPI" => {
                matches!(profile, EngineFeatureProfile::Hardened { .. }).then_some(false)
            }
            // Extra fingerprinting / tracking surfaces stripped in Strict mode.
            // Note: intentionally do NOT toggle native `Gamepads` or `SpeechSynthesisAPI` here —
            // in WebKitGTK 2.54.4, differing values across `set_settings()` swaps (e.g. internal/compat
            // -> strict web_settings) trigger a UI-process SIGSEGV in `WebPageProxy::createNewPage`
            // (`newPage->m_mainFrame == NULL`) on `window.open()` OAuth popups. Both APIs are still
            // masked in JS (`07_webrtc_network.js`).
            "GamepadVibrationActuator" | "BeaconAPI" => match profile {
                EngineFeatureProfile::Hardened { strict_fp } => Some(!strict_fp),
                EngineFeatureProfile::Compat => None,
            },
            _ => None,
        });
    }

    pub(super) fn configure_strict_privacy_features(settings: &Settings, strict_fp: bool) {
        Self::apply_features_if_present(settings, |id| {
            matches!(id, "GamepadVibrationActuator" | "BeaconAPI").then_some(!strict_fp)
        });
    }

    /// Safely triggers memory pressure relief and evicts idle `WebProcessCache` children via
    /// `libtakeweb_web_extension.so`, avoiding unexported C++ WTF symbols that can trigger
    /// render-tree SEGV on proprietary NVIDIA drivers.
    #[cfg(target_os = "linux")]
    pub fn trigger_webkit_memory_pressure_relief(&self) -> bool {
        crate::browser::performance::trim_process_memory();
        true
    }

    #[cfg(target_os = "linux")]
    pub fn trigger_webkit_memory_pressure_relief_with_pages(
        &self,
        normal_pages: &[takeweb_privacy::ext_protocol::ActivePageRef],
        private_pages: &[takeweb_privacy::ext_protocol::ActivePageRef],
    ) -> bool {
        self.reap_idle_web_processes(normal_pages, private_pages, true)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn trigger_webkit_memory_pressure_relief(&self) -> bool {
        false
    }

    #[cfg(not(target_os = "linux"))]
    pub fn trigger_webkit_memory_pressure_relief_with_pages(
        &self,
        _normal_pages: &[takeweb_privacy::ext_protocol::ActivePageRef],
        _private_pages: &[takeweb_privacy::ext_protocol::ActivePageRef],
    ) -> bool {
        false
    }

    fn build_web_context(
        wp_pressure: &MemoryPressureSettings,
        utc_override: bool,
        test_mode: bool,
        preferred: &[&str],
        spell: &[&str],
        ext_dir: Option<&std::path::Path>,
        adblock_cache_dir: &std::path::Path,
    ) -> WebContext {
        let mut builder = WebContext::builder().memory_pressure_settings(wp_pressure);
        if utc_override {
            builder = builder.time_zone_override("UTC");
        }
        let ctx = builder.build();
        ctx.set_cache_model(CacheModel::DocumentBrowser);
        scheme_handler::register(&ctx, test_mode);
        ctx.set_preferred_languages(preferred);
        ctx.set_spell_checking_languages(spell);
        Self::configure_sandbox_paths(&ctx, ext_dir, adblock_cache_dir);
        ctx
    }

    pub(super) fn active_web_context(&self, is_ephemeral: bool) -> &WebContext {
        let use_strict = self.anti_fp_enabled.get() && self.strict_fp_enabled.get();
        match (use_strict, is_ephemeral) {
            (true, true) => &self.strict_private_web_context,
            (true, false) => &self.strict_web_context,
            (false, true) => &self.private_web_context,
            (false, false) => &self.web_context,
        }
    }

    pub(super) fn all_web_contexts(&self) -> [&WebContext; 4] {
        [
            &self.web_context,
            &self.private_web_context,
            &self.strict_web_context,
            &self.strict_private_web_context,
        ]
    }

    /// Dynamically updates WebKit cache model and page cache state when host memory pressure changes.
    pub fn update_memory_pressure_mode(&self, low_mem: bool) {
        if low_mem {
            for ctx in self.all_web_contexts() {
                ctx.set_cache_model(CacheModel::DocumentViewer);
            }
            self.web_settings.set_enable_page_cache(false);
            self.compat_settings.set_enable_page_cache(false);
            let _ = self.trigger_webkit_memory_pressure_relief();
        } else {
            let page_cache = Self::page_cache_enabled_from_env();
            for ctx in self.all_web_contexts() {
                ctx.set_cache_model(CacheModel::DocumentBrowser);
            }
            self.web_settings.set_enable_page_cache(page_cache);
            self.compat_settings.set_enable_page_cache(page_cache);
        }
        log::debug!("engine: cache_model updated (low_mem={low_mem})");
    }

    /// Returns the session-scoped secret IPC token required for first-party IPC communications.
    pub fn ipc_token(&self) -> &str {
        &self.ipc_token
    }

    /// Returns the action token required for takeAction IPC messages from internal startpage.
    #[allow(dead_code)]
    pub fn action_token(&self) -> &str {
        &self.action_token
    }

    #[cfg(test)]
    pub fn bridge_token(&self) -> &str {
        &self.bridge_token
    }

    #[cfg(test)]
    pub fn session_secret(&self) -> &str {
        &self.session_secret
    }

    #[cfg(test)]
    pub fn private_bridge_token(&self) -> String {
        self.private_bridge_token.borrow().clone()
    }

    #[cfg(test)]
    pub fn private_session_secret(&self) -> String {
        self.private_session_secret.borrow().clone()
    }

    /// Creates a dedicated internal WebView running `take://translator/index.html`
    /// so Bergamot WASM executes in an isolated first-party context immune to website CSP.
    pub fn create_translator_view(&self, is_private: bool) -> WebView {
        let ucm = UserContentManager::new();
        ucm.register_script_message_handler("takeTranslatorHost", None);
        let host_cb_slot = self.translator_host_callback.clone();
        let host_view_weak: Rc<RefCell<glib::WeakRef<WebView>>> =
            Rc::new(RefCell::new(glib::WeakRef::new()));
        let host_view_weak_cb = host_view_weak.clone();
        ucm.connect_script_message_received(Some("takeTranslatorHost"), move |_, val| {
            let pid = host_view_weak_cb
                .borrow()
                .upgrade()
                .map(|v| v.page_id())
                .unwrap_or(0);
            if pid == 0 {
                return;
            }
            let raw = val.to_str();
            let json_str = raw.as_str();
            if json_str.len() <= 262_144 {
                if let Some(ref cb) = *host_cb_slot.borrow() {
                    cb(json_str, is_private, pid);
                }
            }
        });

        let ephemeral_nm = if is_private {
            Some(self.get_or_create_ephemeral_network())
        } else {
            None
        };
        let session = ephemeral_nm
            .as_ref()
            .map(|nm| nm.session())
            .unwrap_or_else(|| self.network_manager.session());

        let context = self.active_web_context(is_private);

        let view = WebView::builder()
            .web_context(context)
            .network_session(session)
            .settings(&self.internal_settings)
            .user_content_manager(&ucm)
            .build();
        *host_view_weak.borrow_mut() = view.downgrade();

        if is_private {
            let page_id = view.page_id();
            let tracked_page_id = Rc::new(std::cell::Cell::new(page_id));
            {
                let mut ids = self.private_page_ids.borrow_mut();
                if !ids.contains(&page_id) {
                    ids.push(page_id);
                }
            }
            self.broadcast_extension_config();
            let priv_ids_nav = self.private_page_ids.clone();
            let tracked_nav = tracked_page_id.clone();
            view.connect_load_changed(move |v, event| {
                if event != LoadEvent::Committed {
                    return;
                }
                let current_id = v.page_id();
                let prev_id = tracked_nav.get();
                if current_id != prev_id {
                    let mut ids = priv_ids_nav.borrow_mut();
                    ids.retain(|&id| id != prev_id);
                    if !ids.contains(&current_id) {
                        ids.push(current_id);
                    }
                    tracked_nav.set(current_id);
                }
            });
            let ctx = self.shared_extension_ctx();
            view.connect_destroy(move |_| {
                let id_to_remove = tracked_page_id.get();
                ctx.private_page_ids
                    .borrow_mut()
                    .retain(|&id| id != id_to_remove);
                ctx.broadcast();
            });
        }

        view.connect_decide_policy(|_, decision, decision_type| {
            use webkit6::{NavigationPolicyDecision, PolicyDecisionType, ResponsePolicyDecision};
            let uri = match decision_type {
                PolicyDecisionType::NavigationAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|nav| nav.navigation_action())
                    .and_then(|act| act.request())
                    .and_then(|req| req.uri()),
                PolicyDecisionType::Response => decision
                    .downcast_ref::<ResponsePolicyDecision>()
                    .and_then(|resp| resp.request())
                    .and_then(|req| req.uri()),
                PolicyDecisionType::NewWindowAction => {
                    decision.ignore();
                    return true;
                }
                _ => None,
            };
            let allowed = uri.as_deref().is_some_and(|u| {
                u.starts_with("take://translator/")
                    || u == "take://translator"
                    || u.starts_with("take-bergamot://")
            });
            if !allowed {
                decision.ignore();
                return true;
            }
            false
        });
        view.connect_create(|_, _| None);
        view.connect_permission_request(|_, request| {
            request.deny();
            true
        });

        let target_uri = if is_private {
            "take://translator/index.html?private=1"
        } else {
            "take://translator/index.html"
        };
        view.load_uri(target_uri);
        view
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
            nm.apply_proxy_settings(&self.proxy_mode.borrow(), &self.proxy_url.borrow());
            if let Some(ref cb) = *self.ephemeral_session_callback.borrow() {
                cb(nm.session());
            }
            *slot = Some(nm.clone());
            nm
        }
    }

    /// Updates proxy settings on both normal and active private NetworkSessions.
    pub fn set_proxy_settings(&self, mode: &str, url: &str) {
        *self.proxy_mode.borrow_mut() = mode.to_string();
        *self.proxy_url.borrow_mut() = url.to_string();
        self.network_manager.apply_proxy_settings(mode, url);
        if let Some(ref nm) = *self.ephemeral_network_manager.borrow() {
            nm.apply_proxy_settings(mode, url);
        }
        self.apply_effective_webrtc_protection();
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
        let had_private_fp = !self.private_fp_disabled_domains.borrow().is_empty();
        let had_private_adblock = !self.private_adblock_disabled_domains.borrow().is_empty();
        if had_private_fp {
            self.private_fp_disabled_domains.borrow_mut().clear();
        }
        if had_private_adblock {
            self.private_adblock_disabled_domains.borrow_mut().clear();
            self.reset_private_content_filter();
        }
        self.clear_cosmetic_sheets(Some(true));
        self.private_page_ids.borrow_mut().clear();
        *self.private_session_secret.borrow_mut() =
            crate::privacy::anti_fingerprint::generate_session_secret();
        *self.private_bridge_token.borrow_mut() =
            crate::privacy::anti_fingerprint::generate_session_secret();
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
    }

    /// Returns the ephemeral `NetworkSession` if a private session is active.
    pub fn ephemeral_session(&self) -> Option<webkit6::NetworkSession> {
        self.ephemeral_network_manager
            .borrow()
            .as_ref()
            .map(|nm| nm.session().clone())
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
        let is_ephemeral = session.is_ephemeral();
        let ucm = if is_ephemeral {
            &self.private_hardened_user_content_manager
        } else {
            &self.hardened_user_content_manager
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

        let context = self.active_web_context(is_ephemeral);
        let view = match related {
            Some(opener) => WebView::builder()
                .settings(initial_settings)
                .user_content_manager(ucm)
                .related_view(opener)
                .build(),
            None => WebView::builder()
                .web_context(context)
                .network_session(session)
                .settings(initial_settings)
                .user_content_manager(ucm)
                .build(),
        };

        let page_id = view.page_id();
        if is_ephemeral {
            let tracked_page_id = Rc::new(std::cell::Cell::new(page_id));
            {
                let mut ids = self.private_page_ids.borrow_mut();
                if !ids.contains(&page_id) {
                    ids.push(page_id);
                }
            }
            self.broadcast_extension_config();
            let priv_ids_nav = self.private_page_ids.clone();
            let tracked_nav = tracked_page_id.clone();
            view.connect_load_changed(move |v, event| {
                if event != LoadEvent::Committed {
                    return;
                }
                let current_id = v.page_id();
                let prev_id = tracked_nav.get();
                if current_id != prev_id {
                    let mut ids = priv_ids_nav.borrow_mut();
                    ids.retain(|&id| id != prev_id);
                    if !ids.contains(&current_id) {
                        ids.push(current_id);
                    }
                    tracked_nav.set(current_id);
                }
            });
            let priv_ids_destroy = self.private_page_ids.clone();
            view.connect_destroy(move |_| {
                let id_to_remove = tracked_page_id.get();
                priv_ids_destroy
                    .borrow_mut()
                    .retain(|&id| id != id_to_remove);
            });
        }

        // Inject adblock scriptlets (##+js(...)) into main world on LoadEvent::Committed
        // so page CSP cannot block defensive scriptlets.
        {
            let adblock_enabled_ref = self.adblock_enabled.clone();
            let adblock_engine_ref = self.adblock_engine.clone();
            let adblock_disabled_ref = self.adblock_disabled_domains.clone();
            let private_adblock_disabled_ref = self.private_adblock_disabled_domains.clone();
            view.connect_load_changed(move |v, event| {
                if event != LoadEvent::Committed {
                    return;
                }
                if !adblock_enabled_ref.get() {
                    return;
                }
                let Some(uri) = v.uri() else {
                    return;
                };
                if !uri.starts_with("http://") && !uri.starts_with("https://") {
                    return;
                }
                let excepted = if is_ephemeral {
                    Self::host_matches_list(&uri, &private_adblock_disabled_ref.borrow())
                } else {
                    Self::host_matches_list(&uri, &adblock_disabled_ref.borrow())
                };
                if excepted {
                    return;
                }
                let script = {
                    let guard = adblock_engine_ref.read().unwrap_or_else(|e| e.into_inner());
                    guard
                        .as_ref()
                        .map(|eng| eng.scriptlet_for_url(&uri))
                        .unwrap_or_default()
                };
                if !script.is_empty() {
                    v.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
                }
            });
        }

        // Fallback WebKit Content Filter failure tracking when WebProcess extension is unavailable
        if !self.web_extension_loaded {
            let adblock_enabled_ref = self.adblock_enabled.clone();
            let adblock_disabled_ref = self.adblock_disabled_domains.clone();
            let private_adblock_disabled_ref = self.private_adblock_disabled_domains.clone();
            let tracker_cb_slot = self.tracker_callback.clone();
            view.connect_resource_load_started(move |view, resource, request| {
                let want_adblock = adblock_enabled_ref.get();
                if !want_adblock {
                    return;
                }

                let page_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                let req_uri = request.uri().map(|u| u.to_string()).unwrap_or_default();
                let host_to_check = if !page_uri.is_empty() {
                    page_uri.as_str()
                } else {
                    req_uri.as_str()
                };

                if !req_uri.is_empty() {
                    let adblock_excepted = if is_ephemeral {
                        let priv_list = private_adblock_disabled_ref.borrow();
                        !priv_list.is_empty() && Self::host_matches_list(host_to_check, &priv_list)
                    } else {
                        let list = adblock_disabled_ref.borrow();
                        !list.is_empty() && Self::host_matches_list(host_to_check, &list)
                    };
                    if !adblock_excepted {
                        let uri_str = req_uri;
                        let page_id = view.page_id();
                        let cb_slot = tracker_cb_slot.clone();
                        let adblock_flag = adblock_enabled_ref.clone();
                        resource.connect_failed(move |_res, error| {
                            if !adblock_flag.get() {
                                return;
                            }
                            let err_msg = error.message();
                            let err_lower = err_msg.to_lowercase();
                            if err_lower.contains("blocked") {
                                if let Some((domain, rule)) =
                                    crate::privacy::tracker_stats::classify_tracker(&uri_str)
                                {
                                    if let Some(cb) = cb_slot.borrow().as_ref() {
                                        cb(&domain, &rule, is_ephemeral, Some(page_id));
                                    }
                                } else if let Ok(parsed) = url::Url::parse(&uri_str) {
                                    if let Some(host) = parsed.host_str() {
                                        if let Some(cb) = cb_slot.borrow().as_ref() {
                                            cb(host, "Content Filter", is_ephemeral, Some(page_id));
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            });
        }

        view
    }

    pub fn network_manager(&self) -> &NetworkManager {
        &self.network_manager
    }

    #[cfg(test)]
    pub fn resolve_url(input: &str) -> String {
        url_resolver::resolve_url(input)
    }

    #[cfg(test)]
    pub fn resolve_url_with_engine(input: &str, engine: &str) -> String {
        url_resolver::resolve_url_with_engine(input, engine)
    }

    pub fn resolve_url_for(&self, input: &str) -> String {
        url_resolver::resolve_url_with_options(input, "duckduckgo", self.is_https_only())
    }

    pub fn resolve_url_with_engine_for(&self, input: &str, engine: &str) -> String {
        url_resolver::resolve_url_with_options(input, engine, self.is_https_only())
    }

    pub fn logical_url(uri: &str) -> String {
        url_resolver::logical_url(uri)
    }

    pub fn is_internal_uri(uri: &str) -> bool {
        url_resolver::is_internal_uri(uri)
    }
}
