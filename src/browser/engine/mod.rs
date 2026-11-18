use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use webkit6::prelude::*;
use webkit6::{
    CacheModel, HardwareAccelerationPolicy, MemoryPressureSettings, Settings, UserContentFilter,
    UserContentManager, WebContext, WebView,
};

use super::network::NetworkManager;
use super::profile::BrowserProfile;
use super::scheme_handler;

pub mod fontconfig;
pub mod url_resolver;
pub(super) mod content_filter;
pub(super) mod settings_bridge;
pub(super) mod user_scripts;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use fontconfig::*;
#[allow(unused_imports)]
pub use url_resolver::*;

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

pub struct BrowserEngine {
    pub(super) web_context: WebContext,
    pub(super) network_manager: NetworkManager,
    pub(super) ephemeral_network_manager: RefCell<Option<NetworkManager>>,
    pub(super) web_settings: Settings,
    pub(super) compat_settings: Settings,
    pub(super) internal_settings: Settings,
    pub(super) profile: Rc<RefCell<BrowserProfile>>,
    pub(super) work_user_content_manager: UserContentManager,
    pub(super) hardened_user_content_manager: UserContentManager,
    pub(super) private_work_user_content_manager: UserContentManager,
    pub(super) private_hardened_user_content_manager: UserContentManager,
    pub(super) content_filter: Rc<RefCell<Option<UserContentFilter>>>,
    pub(super) tracker_callback: Rc<RefCell<Option<TrackerCallback>>>,
    pub(super) fingerprint_callback: Rc<RefCell<Option<FingerprintCallback>>>,
    pub(super) settings_callback: Rc<RefCell<Option<SettingsChangeCallback>>>,
    pub(super) translate_callback: Rc<RefCell<Option<TranslateIpcCallback>>>,
    pub(super) translator_host_callback: Rc<RefCell<Option<TranslateIpcCallback>>>,
    pub(super) reader_mode_callback: Rc<RefCell<Option<ReaderModeCallback>>>,
    pub(super) action_callback: Rc<RefCell<Option<ActionCallback>>>,
    pub(super) media_callback: Rc<RefCell<Option<MediaIpcCallback>>>,
    pub(super) ephemeral_session_callback: Rc<RefCell<Option<EphemeralSessionCallback>>>,
    pub(super) ipc_token: String,
    pub(super) action_token: String,
    pub(super) session_secret: String,
    pub(super) test_mode: bool,
    pub(super) adblock_enabled: std::cell::Cell<bool>,
    pub(super) anti_fp_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) strict_fp_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) standardize_language_enabled: Rc<std::cell::Cell<bool>>,
    pub(super) itp_enabled: std::cell::Cell<bool>,
    pub(super) https_only_enabled: std::cell::Cell<bool>,
    pub(super) cookie_policy: RefCell<String>,
    pub(super) fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) filter_cancellable: RefCell<Option<gio::Cancellable>>,
    pub(super) filter_saves_pending: Rc<std::cell::Cell<usize>>,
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

    pub(super) fn ucms_with_privacy(&self) -> [(&UserContentManager, bool); 4] {
        [
            (&self.work_user_content_manager, false),
            (&self.hardened_user_content_manager, false),
            (&self.private_work_user_content_manager, true),
            (&self.private_hardened_user_content_manager, true),
        ]
    }

    pub(super) fn all_ucms(&self) -> [&UserContentManager; 4] {
        [
            &self.work_user_content_manager,
            &self.hardened_user_content_manager,
            &self.private_work_user_content_manager,
            &self.private_hardened_user_content_manager,
        ]
    }

    pub(super) fn page_cache_enabled_from_env() -> bool {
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

    pub fn resolve_url(input: &str) -> String {
        url_resolver::resolve_url(input)
    }

    pub fn resolve_url_with_engine(input: &str, engine: &str) -> String {
        url_resolver::resolve_url_with_engine(input, engine)
    }

    pub fn logical_url(uri: &str) -> String {
        url_resolver::logical_url(uri)
    }

    pub fn is_internal_uri(uri: &str) -> bool {
        url_resolver::is_internal_uri(uri)
    }
}
