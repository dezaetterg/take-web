pub(crate) mod actions;
mod bootstrap;
mod layout;
mod listeners;
mod menu;
mod omnibox;
mod session;
mod tab_controller;
mod translation;

use menu::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Label, Overlay, Paned};
use libadwaita as adw;
use libadwaita::prelude::{AdwDialogExt, AlertDialogExt};
use webkit6::prelude::*;
use webkit6::WebProcessTerminationReason;

pub(crate) use layout::ActionBanner;
pub(crate) use session::{ClosedTab, TabRecord};

use super::app_menu::AppMenu;
use super::downloads_popover::DownloadsPopover;
use super::find_bar::FindBar;
use super::header_bar::BrowserHeaderBar;
use super::history_popover::HistoryPopover;
use super::omnibox_popup::OmniboxPopup;
use super::permission_bar::PermissionBar;
use super::search_engine_popover::SearchEnginePopover;
use super::shield_popover::ShieldPopover;
use super::sidebar::BrowserSidebar;
use super::tab::BrowserTab;
use super::tab_overview_dock::TabOverviewDock;
use super::translate_popover::TranslatePopover;
use crate::browser::session_manager::{SessionManager, SessionState};
use crate::browser::{BrowserEngine, DownloadManager, MemoryManager};
use crate::privacy::PrivateSessionGuard;
use crate::storage::{AsyncDb, BrowserDatabase};

pub(super) const START_URL: &str = "take://start";
pub(super) const WELCOME_URL: &str = "take://welcome";
pub(super) const TRACKERS_URL: &str = "take://trackers";
pub(super) const PRIVACY_URL: &str = "take://privacy";

/// Grabs the first paragraph long enough to be article text for the reading list card.
pub(super) const PREVIEW_SCRIPT: &str = r#"
(function () {
    const paragraphs = document.querySelectorAll('article p, main p, p');
    for (const p of paragraphs) {
        const text = (p.innerText || '').trim().replace(/\s+/g, ' ');
        if (text.length > 60) { return text.slice(0, 240); }
    }
    return '';
})()
"#;

pub(super) struct SplitPaneState {
    pub(super) active: Cell<bool>,
    pub(super) focused: Cell<bool>,
    pub(super) picker_open: Cell<bool>,
    pub(super) paned: Paned,
    pub(super) container: RefCell<Option<GtkBox>>,
    pub(super) web_view: RefCell<Option<webkit6::WebView>>,
    pub(super) requested_url: RefCell<String>,
}

pub(super) struct TranslatorHostSlot {
    pub(super) view: RefCell<Option<webkit6::WebView>>,
    pub(super) idle_source: RefCell<Option<glib::SourceId>>,
    pub(super) host_ready: Cell<bool>,
    pub(super) pending_jobs: RefCell<Vec<String>>,
}

impl TranslatorHostSlot {
    pub(super) fn new() -> Self {
        Self {
            view: RefCell::new(None),
            idle_source: RefCell::new(None),
            host_ready: Cell::new(false),
            pending_jobs: RefCell::new(Vec::new()),
        }
    }
}

pub(super) struct InflightTranslateRequest {
    pub(super) tab_id: u64,
    pub(super) is_private: bool,
    pub(super) nav_id: u64,
    pub(super) expected_origin: String,
    pub(super) orig_request_id: String,
    pub(super) tab: std::rc::Weak<BrowserTab>,
    pub(super) view: webkit6::WebView,
}

pub(super) struct TranslatorState {
    pub(super) popover: Rc<TranslatePopover>,
    pub(super) download_cancellable: RefCell<Option<gio::Cancellable>>,
    pub(super) private_download_cancellable: RefCell<Option<gio::Cancellable>>,
    pub(super) normal_host: TranslatorHostSlot,
    pub(super) private_host: TranslatorHostSlot,
    pub(super) inflight_requests:
        RefCell<std::collections::HashMap<String, InflightTranslateRequest>>,
    pub(super) nonces: RefCell<std::collections::HashMap<String, std::rc::Weak<BrowserTab>>>,
    pub(super) tab_rate_limits: RefCell<std::collections::HashMap<u64, (std::time::Instant, u32)>>,
    pub(super) auto_enabled: Cell<bool>,
    pub(super) auto_target: RefCell<String>,
    pub(super) auto_languages: RefCell<std::collections::HashMap<String, String>>,
}

pub(super) struct SessionPersistence {
    pub(super) path: Option<std::path::PathBuf>,
    pub(super) pending_save: RefCell<Option<(std::path::PathBuf, SessionState)>>,
    pub(super) save_inflight: Cell<bool>,
    pub(super) last_crashed: RefCell<Option<SessionState>>,
}

pub(super) struct LibraryCache {
    pub(super) bookmark_urls: RefCell<std::collections::HashSet<String>>,
    pub(super) reading_list_domains: RefCell<std::collections::HashSet<String>>,
    pub(super) synced_favicon_domains: RefCell<std::collections::HashSet<String>>,
    pub(super) domain_zooms: RefCell<std::collections::HashMap<String, f64>>,
    pub(super) cached_group_counts: RefCell<Vec<(String, String, usize)>>,
}

pub(super) struct OverviewState {
    pub(super) overview: RefCell<adw::TabOverview>,
    pub(super) overlay: Overlay,
    pub(super) dock: Rc<TabOverviewDock>,
}

impl OverviewState {
    pub(super) fn detach_for_view_switch(&self) -> bool {
        let old_overview = self.overview.borrow().clone();
        let was_open = old_overview.is_open();
        if was_open {
            old_overview.set_open(false);
        }
        // Unparent before clearing view so Libadwaita skips/finishes any close animation on the old TabView.
        self.overlay.set_child(None::<&gtk4::Widget>);
        old_overview.set_child(None::<&gtk4::Widget>);
        old_overview.set_view(None::<&adw::TabView>);
        was_open
    }

    pub(super) fn mount(
        &self,
        toolbar_view: &adw::ToolbarView,
        target_view: &adw::TabView,
    ) -> adw::TabOverview {
        let new_overview = adw::TabOverview::new();
        new_overview.set_view(Some(target_view));
        new_overview.set_enable_search(true);
        new_overview.set_enable_new_tab(false);
        new_overview.set_child(Some(toolbar_view));
        new_overview.add_css_class("take-tab-overview");
        *self.overview.borrow_mut() = new_overview.clone();
        self.overlay.set_child(Some(&new_overview));
        new_overview
    }

    pub(super) fn finish_view_switch(&self, target_view: &adw::TabView, was_open: bool) {
        let overview = self.overview.borrow().clone();
        if was_open && target_view.n_pages() > 0 {
            overview.set_open(true);
        }
        self.dock.set_visible(overview.is_open());
    }
}

#[derive(Clone)]
pub(super) struct PendingTlsError {
    pub(super) failing_uri: String,
    pub(super) host: String,
    pub(super) certificate: gio::TlsCertificate,
    pub(super) errors: gio::TlsCertificateFlags,
    pub(super) expecting_alternate_load: bool,
}

pub(super) struct WindowBanners {
    pub(super) crash: adw::Banner,
    pub(super) restore: ActionBanner,
    pub(super) fb_compat: ActionBanner,
    pub(super) fb_compat_dismissed: Cell<bool>,
    pub(super) tls_error: ActionBanner,
    pub(super) pending_tls_errors: RefCell<Vec<(glib::WeakRef<webkit6::WebView>, PendingTlsError)>>,
    pub(super) active_tls_dialog: RefCell<Option<glib::WeakRef<adw::AlertDialog>>>,
    pub(super) active_mime_dialog: RefCell<Option<glib::WeakRef<adw::AlertDialog>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabBarMode {
    Auto,
    Always,
    Never,
}

impl TabBarMode {
    pub(crate) fn from_setting(val: &str) -> Option<Self> {
        match val.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    pub(crate) fn is_visible(
        self,
        is_app_mode: bool,
        reveals_top_bars: bool,
        shows_sidebar: bool,
    ) -> bool {
        if is_app_mode || !reveals_top_bars {
            return false;
        }
        match self {
            Self::Auto => !shows_sidebar,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

pub(super) struct WindowPrefs {
    pub(super) omnibox_suggestions: Cell<bool>,
    pub(super) open_tabs_related: Cell<bool>,
    pub(super) sidebar_default_visible: Cell<bool>,
    pub(super) close_window_with_last_tab: Cell<bool>,
    pub(super) letterboxing_enabled: Cell<bool>,
    pub(super) default_zoom: Cell<f64>,
    pub(super) theme_dark: Cell<bool>,
    pub(super) gtk_theme_mode: RefCell<String>,
    pub(super) adaptive_chrome_color: Cell<crate::ui::adaptive_color::AdaptiveColorMode>,
    pub(super) tab_bar_mode: Cell<TabBarMode>,
}

pub(crate) struct Inner {
    pub(super) window: adw::ApplicationWindow,
    pub(super) is_test_suite: bool,
    pub(super) is_creating_tab: Cell<bool>,
    pub(super) header: BrowserHeaderBar,
    pub(super) sidebar: BrowserSidebar,
    pub(super) normal_tab_view: adw::TabView,
    pub(super) private_tab_view: adw::TabView,
    pub(super) content_overlay: Overlay,
    pub(super) is_private_mode: Cell<bool>,
    pub(super) pending_private_urls: RefCell<Vec<String>>,
    pub(super) session_guard: Rc<PrivateSessionGuard>,
    pub(super) tab_bar: adw::TabBar,
    pub(super) toolbar_view: adw::ToolbarView,
    pub(super) overview: OverviewState,
    pub(super) split_view: adw::OverlaySplitView,
    pub(super) toast_overlay: adw::ToastOverlay,
    pub(super) status_label: Label,
    pub(super) find_bar: Rc<FindBar>,
    pub(super) permission_bar: Rc<PermissionBar>,
    pub(super) banners: WindowBanners,
    pub(super) session: SessionPersistence,
    pub(super) download_manager: Rc<DownloadManager>,
    pub(super) downloads_popover: Rc<DownloadsPopover>,
    pub(super) shield_popover: Rc<ShieldPopover>,
    pub(super) search_engine_popover: Rc<SearchEnginePopover>,
    pub(super) one_off_search_engine: RefCell<Option<String>>,
    pub(super) translator: TranslatorState,
    pub(super) history_popover: RefCell<Option<Rc<HistoryPopover>>>,
    pub(super) app_menu: RefCell<Option<Rc<AppMenu>>>,
    pub(super) omnibox_popup: Rc<OmniboxPopup>,
    pub(super) prefs: WindowPrefs,
    pub(super) suppress_omnibox_search: Cell<bool>,
    pub(super) suppress_zoom_persist: Cell<bool>,
    pub(super) fullscreen_prev_sidebar: Cell<bool>,
    pub(super) engine: RefCell<BrowserEngine>,
    pub(super) memory_manager: Rc<MemoryManager>,
    pub(super) db: BrowserDatabase,
    pub(super) db_path: Option<std::path::PathBuf>,
    pub(super) async_db: AsyncDb,
    pub(super) tabs: RefCell<Vec<Rc<BrowserTab>>>,
    pub(super) closed_tabs: RefCell<Vec<ClosedTab>>,
    pub(super) pending_archive_deletes: RefCell<Vec<std::path::PathBuf>>,
    pub(super) active_group: RefCell<Option<String>>,
    pub(super) ungrouped_snapshot: RefCell<Vec<TabRecord>>,
    pub(super) context_page: RefCell<Option<adw::TabPage>>,
    pub(super) switching_group: Cell<bool>,
    pub(super) refresh_pending: Cell<bool>,
    pub(super) reorder_refresh_source: RefCell<Option<glib::SourceId>>,
    pub(super) stats_refresh_pending: Cell<bool>,
    pub(super) sync_chrome_pending: Cell<bool>,
    pub(super) reclaim_source: RefCell<Option<glib::SourceId>>,
    pub(super) reclaim_inflight: Cell<bool>,
    pub(super) post_close_reclaim_retries: Cell<u8>,
    pub(super) last_webprocess_reclaim: Cell<Option<std::time::Instant>>,
    pub(super) library: LibraryCache,
    pub(super) is_app_mode: Cell<bool>,
    pub(super) split: SplitPaneState,
    pub(super) is_reader_active: Cell<bool>,
    pub(super) mpris_controller: RefCell<Option<Arc<crate::browser::mpris::MprisController>>>,
    pub(super) latest_update: RefCell<Option<crate::browser::updater::ReleaseUpdateInfo>>,
    pub(crate) settings_window: RefCell<Option<Rc<crate::ui::settings_window::SettingsWindow>>>,
    pub(crate) last_settings_section: Cell<crate::ui::settings_window::SettingsSection>,
}

pub struct BrowserWindow {
    pub(crate) inner: Rc<Inner>,
}

thread_local! {
    pub(super) static MPRIS_ACTIVE_WINDOW: std::cell::RefCell<Option<std::rc::Weak<Inner>>> = const { std::cell::RefCell::new(None) };
    pub(super) static LIVE_WINDOWS: RefCell<Vec<Rc<Inner>>> = const { RefCell::new(Vec::new()) };
}

impl BrowserWindow {
    #[cfg(test)]
    pub fn is_dangerous_system_dir(p: &std::path::Path) -> bool {
        DownloadManager::is_dangerous_system_dir(p)
    }

    pub fn new(
        app: &adw::Application,
        is_test_suite: bool,
        start_urls: &[String],
        start_private: bool,
    ) -> Self {
        Self::new_internal(app, is_test_suite, start_urls, start_private, false, false)
    }

    pub fn new_empty(app: &adw::Application, is_test_suite: bool, start_private: bool) -> Self {
        Self::new_internal(app, is_test_suite, &[], start_private, true, false)
    }

    pub fn new_app_mode(app: &adw::Application, app_url: &str) -> Self {
        Self::new_internal(app, false, &[app_url.to_string()], false, false, true)
    }

    pub fn tab_view(&self) -> &adw::TabView {
        self.inner.tab_view()
    }

    pub fn active_or_first() -> Option<Self> {
        LIVE_WINDOWS.with(|windows| {
            let list = windows.borrow();
            let chosen = list
                .iter()
                .find(|w| w.window.is_active())
                .or_else(|| list.iter().rfind(|w| !w.is_app_mode.get()))
                .or_else(|| list.last());
            chosen.map(|inner| Self {
                inner: Rc::clone(inner),
            })
        })
    }

    pub(crate) fn has_other_normal_window(current: &Rc<Inner>) -> bool {
        LIVE_WINDOWS.with(|windows| {
            windows.borrow().iter().any(|w| {
                !Rc::ptr_eq(w, current) && !w.is_private_mode.get() && !w.is_app_mode.get()
            })
        })
    }

    fn new_internal(
        app: &adw::Application,
        is_test_suite: bool,
        start_urls: &[String],
        start_private: bool,
        is_empty: bool,
        is_app_mode: bool,
    ) -> Self {
        let (db, db_path, db_outcome) = Self::open_database(is_test_suite);
        let async_db = AsyncDb::open(db_path.as_deref());

        let settings = db.get_all_settings().unwrap_or_default();
        let initial_is_dark =
            crate::ui::styles::resolve_initial_is_dark(settings.get("theme").map(|s| s.as_str()));
        let gtk_theme_mode = settings
            .get("gtk_theme_mode")
            .cloned()
            .unwrap_or_else(|| "takeweb".to_string());
        let adaptive_chrome_color = settings
            .get("adaptive_chrome_color")
            .map(|v| crate::ui::adaptive_color::AdaptiveColorMode::from_setting(v))
            .unwrap_or(crate::ui::adaptive_color::AdaptiveColorMode::Full);
        crate::ui::styles::apply_style(&gtk_theme_mode, initial_is_dark);

        let fb_compat_dismissed = settings
            .get("fb_compat_dismissed")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let layout = layout::build_window_layout(
            app,
            is_test_suite,
            is_app_mode,
            &gtk_theme_mode,
            fb_compat_dismissed,
        );

        let (startup_privacy, letterboxing_enabled, adblock_auto_update) =
            bootstrap::build_startup_privacy_config(&db, &settings);
        let engine = BrowserEngine::with_startup_privacy(is_test_suite, startup_privacy);
        bootstrap::wire_download_sessions(
            &engine,
            &layout.download_manager,
            &layout.downloads_popover,
            &layout.header,
        );
        layout.downloads_popover.set_private_mode(start_private);

        let memory_manager = MemoryManager::new();
        let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        if let Some(ratio) = crate::browser::performance::parse_meminfo_ratio(&meminfo) {
            memory_manager.set_low_memory_mode(crate::browser::performance::low_memory(ratio));
        }

        let session_path = if is_test_suite || is_safe_mode() {
            None
        } else {
            Some(SessionManager::default_session_path())
        };

        let previous_session = session_path
            .as_ref()
            .and_then(|p| SessionManager::load_session(p).ok().flatten());

        let had_crash = previous_session
            .as_ref()
            .map(|s| !s.clean_shutdown && !s.tabs.is_empty())
            .unwrap_or(false);

        let last_crashed_session = if had_crash {
            previous_session.clone()
        } else {
            None
        };

        let auto_translate_enabled = settings
            .get("translate_auto_enabled")
            .is_some_and(|v| v == "true");
        let auto_translate_target = settings
            .get("translate_auto_target_lang")
            .cloned()
            .unwrap_or_else(|| "ru".to_string());
        let auto_translate_languages: std::collections::HashMap<String, String> = settings
            .get("translate_auto_languages")
            .and_then(|json_str| serde_json::from_str(json_str).ok())
            .unwrap_or_default();
        let bookmark_urls = db.get_all_bookmark_urls().unwrap_or_default();
        let domain_zooms = db.get_all_domain_zooms().unwrap_or_default();
        let cached_group_counts = db.get_tab_group_counts().unwrap_or_default();

        let session_guard = Rc::new(PrivateSessionGuard::new());
        let tab_bar_for_listeners = layout.tab_bar.clone();

        let inner = Rc::new(Inner {
            window: layout.window,
            is_test_suite,
            is_creating_tab: Cell::new(false),
            header: layout.header,
            sidebar: layout.sidebar,
            normal_tab_view: layout.normal_tab_view,
            private_tab_view: layout.private_tab_view,
            content_overlay: layout.content_overlay,
            is_private_mode: Cell::new(false),
            session_guard: Rc::clone(&session_guard),
            tab_bar: layout.tab_bar,
            toolbar_view: layout.toolbar_view,
            overview: layout.overview,
            split_view: layout.split_view,
            toast_overlay: layout.toast_overlay,
            status_label: layout.status_label,
            find_bar: layout.find_bar,
            permission_bar: layout.permission_bar,
            banners: layout.banners,
            session: SessionPersistence {
                path: session_path,
                pending_save: RefCell::new(None),
                save_inflight: Cell::new(false),
                last_crashed: RefCell::new(last_crashed_session),
            },
            download_manager: layout.download_manager,
            downloads_popover: layout.downloads_popover,
            shield_popover: Rc::clone(&layout.shield_popover),
            search_engine_popover: Rc::clone(&layout.search_engine_popover),
            one_off_search_engine: RefCell::new(None),
            translator: TranslatorState {
                popover: Rc::clone(&layout.translate_popover),
                download_cancellable: RefCell::new(None),
                private_download_cancellable: RefCell::new(None),
                normal_host: TranslatorHostSlot::new(),
                private_host: TranslatorHostSlot::new(),
                inflight_requests: RefCell::new(std::collections::HashMap::new()),
                nonces: RefCell::new(std::collections::HashMap::new()),
                tab_rate_limits: RefCell::new(std::collections::HashMap::new()),
                auto_enabled: Cell::new(auto_translate_enabled),
                auto_target: RefCell::new(auto_translate_target),
                auto_languages: RefCell::new(auto_translate_languages),
            },
            history_popover: RefCell::new(None),
            app_menu: RefCell::new(None),
            omnibox_popup: layout.omnibox_popup,
            prefs: WindowPrefs {
                omnibox_suggestions: Cell::new(true),
                open_tabs_related: Cell::new(true),
                sidebar_default_visible: Cell::new(true),
                close_window_with_last_tab: Cell::new(true),
                letterboxing_enabled: Cell::new(letterboxing_enabled),
                default_zoom: Cell::new(1.0),
                theme_dark: Cell::new(true),
                gtk_theme_mode: RefCell::new(gtk_theme_mode),
                adaptive_chrome_color: Cell::new(adaptive_chrome_color),
                tab_bar_mode: Cell::new(TabBarMode::Auto),
            },
            suppress_omnibox_search: Cell::new(false),
            suppress_zoom_persist: Cell::new(false),
            fullscreen_prev_sidebar: Cell::new(true),
            engine: RefCell::new(engine),
            memory_manager,
            db,
            db_path,
            async_db,
            tabs: RefCell::new(Vec::new()),
            closed_tabs: RefCell::new(Vec::new()),
            pending_archive_deletes: RefCell::new(Vec::new()),
            pending_private_urls: RefCell::new(Vec::new()),
            active_group: RefCell::new(None),
            ungrouped_snapshot: RefCell::new(Vec::new()),
            context_page: RefCell::new(None),
            switching_group: Cell::new(false),
            refresh_pending: Cell::new(false),
            reorder_refresh_source: RefCell::new(None),
            stats_refresh_pending: Cell::new(false),
            sync_chrome_pending: Cell::new(false),
            reclaim_source: RefCell::new(None),
            reclaim_inflight: Cell::new(false),
            post_close_reclaim_retries: Cell::new(0),
            last_webprocess_reclaim: Cell::new(None),
            library: LibraryCache {
                bookmark_urls: RefCell::new(bookmark_urls),
                reading_list_domains: RefCell::new(std::collections::HashSet::new()),
                synced_favicon_domains: RefCell::new(std::collections::HashSet::new()),
                domain_zooms: RefCell::new(domain_zooms),
                cached_group_counts: RefCell::new(cached_group_counts),
            },
            is_app_mode: Cell::new(is_app_mode),
            split: SplitPaneState {
                active: Cell::new(false),
                focused: Cell::new(false),
                picker_open: Cell::new(false),
                paned: layout.view_paned,
                container: RefCell::new(None),
                web_view: RefCell::new(None),
                requested_url: RefCell::new(String::new()),
            },
            is_reader_active: Cell::new(false),
            mpris_controller: RefCell::new(None),
            latest_update: RefCell::new(None),
            settings_window: RefCell::new(None),
            last_settings_section: Cell::new(crate::ui::settings_window::SettingsSection::General),
        });

        bootstrap::wire_runtime_hooks(&inner, &tab_bar_for_listeners, app);
        bootstrap::open_initial_tabs_and_timers(
            &inner,
            start_urls,
            start_private,
            is_empty,
            is_test_suite,
            had_crash,
            adblock_auto_update,
        );

        if db_outcome != crate::storage::database::DbStartupOutcome::Ok {
            let weak_inner = Rc::downgrade(&inner);
            glib::idle_add_local_once(move || {
                let Some(this) = weak_inner.upgrade() else {
                    return;
                };
                match db_outcome {
                    crate::storage::database::DbStartupOutcome::Ok => {}
                    crate::storage::database::DbStartupOutcome::RecoveredFromBackup => {
                        let dialog = adw::AlertDialog::new(
                            Some(crate::i18n::tr("app.db_recovered_title")),
                            Some(crate::i18n::tr("app.db_recovered_body")),
                        );
                        dialog.add_response("ok", crate::i18n::tr("app.ok"));
                        dialog.set_default_response(Some("ok"));
                        dialog.set_close_response("ok");
                        dialog.present(Some(&this.window));
                    }
                    crate::storage::database::DbStartupOutcome::StartedFreshAfterCorruption => {
                        let dialog = adw::AlertDialog::new(
                            Some(crate::i18n::tr("app.db_reset_title")),
                            Some(crate::i18n::tr("app.db_reset_body")),
                        );
                        dialog.add_response("ok", crate::i18n::tr("app.ok"));
                        dialog.set_default_response(Some("ok"));
                        dialog.set_close_response("ok");
                        dialog.present(Some(&this.window));
                    }
                    crate::storage::database::DbStartupOutcome::Unavailable => {
                        let dialog = adw::AlertDialog::new(
                            Some(crate::i18n::tr("app.db_unavailable_title")),
                            Some(crate::i18n::tr("app.db_unavailable_body")),
                        );
                        dialog.add_response("quit", crate::i18n::tr("app.db_quit"));
                        dialog.add_response("continue", crate::i18n::tr("app.db_continue_temp"));
                        dialog.set_response_appearance(
                            "continue",
                            adw::ResponseAppearance::Destructive,
                        );
                        dialog.set_default_response(Some("quit"));
                        dialog.set_close_response("quit");
                        let weak_win = this.window.downgrade();
                        dialog.connect_response(None, move |_, resp| {
                            if resp == "quit" {
                                if let Some(win) = weak_win.upgrade() {
                                    win.close();
                                }
                            }
                        });
                        dialog.present(Some(&this.window));
                    }
                }
            });
        }

        Self { inner }
    }

    fn open_database(
        is_test_suite: bool,
    ) -> (
        BrowserDatabase,
        Option<std::path::PathBuf>,
        crate::storage::database::DbStartupOutcome,
    ) {
        use crate::storage::database::DbStartupOutcome;
        let (db, path, outcome) = if cfg!(any(debug_assertions, test)) && is_test_suite {
            (
                BrowserDatabase::in_memory().unwrap_or_else(|err| {
                    log::error!("cannot initialise SQLite: {err}");
                    std::process::exit(1);
                }),
                None,
                DbStartupOutcome::Ok,
            )
        } else {
            let dir = glib::user_data_dir().join("takeweb");
            match crate::browser::fs_util::ensure_private_dir(&dir) {
                Ok(()) => {
                    let path = dir.join("browser.db");
                    match BrowserDatabase::open_with_recovery(&path) {
                        (Some(db), outcome) => (db, Some(path), outcome),
                        (None, outcome) => (
                            BrowserDatabase::in_memory().unwrap_or_else(|err| {
                                log::error!("cannot initialise SQLite: {err}");
                                std::process::exit(1);
                            }),
                            None,
                            outcome,
                        ),
                    }
                }
                Err(err) => {
                    log::error!("cannot create {}: {err}", dir.display());
                    (
                        BrowserDatabase::in_memory().unwrap_or_else(|db_err| {
                            log::error!("cannot initialise SQLite: {db_err}");
                            std::process::exit(1);
                        }),
                        None,
                        DbStartupOutcome::Unavailable,
                    )
                }
            }
        };

        if let Err(err) = db.seed_defaults_once() {
            log::warn!("cannot seed default favorites: {err}");
        }
        (db, path, outcome)
    }

    pub fn present(&self) {
        self.inner.window.present();
    }

    pub fn open_tab(&self, url: &str, switch_to: bool) {
        let resolved = self.inner.engine.borrow().resolve_url_for(url);
        self.inner.open_tab(&resolved, None, switch_to);
    }

    pub fn enter_private_mode(&self) {
        self.inner.enter_private_browsing();
    }

    pub fn open_private_tabs(&self, urls: &[String]) {
        let resolved: Vec<String> = {
            let engine = self.inner.engine.borrow();
            urls.iter().map(|u| engine.resolve_url_for(u)).collect()
        };
        self.inner.enter_private_browsing_with_urls(resolved);
    }
}

impl Inner {
    pub(crate) fn apply_gtk_theme_mode(&self, mode: &str) {
        let normalized = if mode == "system" {
            "system"
        } else {
            "takeweb"
        };
        crate::ui::styles::apply_style(normalized, self.prefs.theme_dark.get());
        *self.prefs.gtk_theme_mode.borrow_mut() = normalized.to_string();
        if normalized == "system" {
            self.window.remove_css_class("takeweb-standalone");
            self.window.add_css_class("takeweb-system-theme");
        } else {
            self.window.remove_css_class("takeweb-system-theme");
            self.window.add_css_class("takeweb-standalone");
        }
        self.sync_adaptive_chrome_color();
    }

    pub(super) fn toast(&self, text: &str) {
        self.toast_overlay.add_toast(adw::Toast::new(text));
    }

    pub(super) fn toast_with_undo(
        &self,
        text: &str,
        on_undo: impl Fn() + 'static,
        on_dismiss: impl Fn() + 'static,
    ) {
        self.toast_overlay
            .add_toast(build_undo_toast(text, on_undo, on_dismiss));
    }

    pub(super) fn show_update_toast(self: &Rc<Self>, release_url: &str) {
        let toast = adw::Toast::new(crate::i18n::tr("app.update_available"));
        toast.set_button_label(Some(crate::i18n::tr("app.update_download")));
        toast.set_timeout(12);
        let weak = Rc::downgrade(self);
        let url = release_url.to_string();
        toast.connect_button_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.open_tab(&url, None, true);
            }
        });
        self.toast_overlay.add_toast(toast);
    }

    pub(super) fn check_for_updates(self: &Rc<Self>, manual: bool) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = crate::browser::updater::fetch_latest_release().await;
            let Some(this) = weak.upgrade() else {
                return;
            };
            match result {
                Ok(info) => {
                    let is_newer = info.is_newer;
                    let release_url = info.release_url.clone();
                    *this.latest_update.borrow_mut() = Some(info);
                    this.refresh_settings_pages();
                    if is_newer {
                        this.show_update_toast(&release_url);
                    } else if manual {
                        this.toast(crate::i18n::tr("app.update_up_to_date"));
                    }
                }
                Err(err) => {
                    log::debug!("Update check failed: {err}");
                    if manual {
                        this.toast(crate::i18n::tr("app.update_check_failed"));
                    }
                }
            }
        });
    }

    pub(super) fn update_crash_banner(&self, reason: Option<WebProcessTerminationReason>) {
        match reason {
            Some(WebProcessTerminationReason::ExceededMemoryLimit) => {
                self.banners
                    .crash
                    .set_title(crate::i18n::tr("app.crash_oom"));
                self.banners.crash.set_visible(true);
                self.banners.crash.set_revealed(true);
            }
            Some(WebProcessTerminationReason::Crashed) => {
                self.banners
                    .crash
                    .set_title(crate::i18n::tr("app.crash_process"));
                self.banners.crash.set_visible(true);
                self.banners.crash.set_revealed(true);
            }
            Some(WebProcessTerminationReason::TerminatedByApi) | None => {
                self.banners.crash.set_revealed(false);
                self.banners.crash.set_visible(false);
            }
            _ => {
                self.banners
                    .crash
                    .set_title(crate::i18n::tr("app.crash_killed"));
                self.banners.crash.set_visible(true);
                self.banners.crash.set_revealed(true);
            }
        }
    }

    pub(super) fn is_facebook_url(url: &str) -> bool {
        let trimmed = url.trim();
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return false;
        }
        let host = crate::storage::database::BrowserDatabase::normalize_exception_domain(trimmed);
        host == "facebook.com" || host.ends_with(".facebook.com")
    }

    /// Pure visibility predicate for the Facebook compatibility banner.
    pub(super) fn should_show_fb_compat_banner(
        is_facebook: bool,
        crashed: bool,
        fp_disabled_for_site: bool,
        dismissed: bool,
    ) -> bool {
        !dismissed && !crashed && is_facebook && !fp_disabled_for_site
    }

    pub(super) fn update_compat_banner(&self) {
        let should_show = if self.banners.fb_compat_dismissed.get() {
            false
        } else if let Some(tab) = self.current_tab() {
            let url = {
                let logical = tab.logical_url();
                if !logical.is_empty() && logical != "about:blank" {
                    logical
                } else {
                    tab.view()
                        .and_then(|v| v.uri())
                        .map(|u| u.to_string())
                        .unwrap_or_default()
                }
            };
            Self::should_show_fb_compat_banner(
                Self::is_facebook_url(&url),
                tab.crashed_reason().is_some(),
                self.engine
                    .borrow()
                    .is_fingerprint_disabled_for_url_with_privacy(&url, tab.is_private),
                false,
            )
        } else {
            false
        };
        self.banners.fb_compat.set_visible_revealed(should_show);
    }

    pub(super) fn extract_tls_host(uri: &str) -> Option<String> {
        if let Some(host) = glib::Uri::parse(uri, glib::UriFlags::NONE)
            .ok()
            .and_then(|u| u.host())
            .map(|h| h.to_string())
            .filter(|h| !h.is_empty())
        {
            return Some(host);
        }
        url::Url::parse(uri)
            .ok()
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches('[').trim_end_matches(']').to_string())
            })
            .filter(|h| !h.is_empty())
    }

    pub(super) fn record_pending_tls_error(&self, view: &webkit6::WebView, entry: PendingTlsError) {
        {
            let mut list = self.banners.pending_tls_errors.borrow_mut();
            list.retain(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v != *view));
            list.push((view.downgrade(), entry));
        }
        self.update_tls_banner();
    }

    pub(super) fn consume_tls_alternate_load_or_clear(&self, view: &webkit6::WebView) {
        let mut changed = false;
        {
            let mut list = self.banners.pending_tls_errors.borrow_mut();
            list.retain(|(weak_v, _)| weak_v.upgrade().is_some());
            if let Some(pos) = list
                .iter()
                .position(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v == *view))
            {
                if list[pos].1.expecting_alternate_load {
                    list[pos].1.expecting_alternate_load = false;
                } else {
                    list.remove(pos);
                    changed = true;
                }
            }
        }
        if changed {
            self.update_tls_banner();
        }
    }

    pub(super) fn clear_pending_tls_error(&self, view: &webkit6::WebView) {
        let removed = {
            let mut list = self.banners.pending_tls_errors.borrow_mut();
            let before = list.len();
            list.retain(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v != *view));
            list.len() != before
        };
        if removed {
            self.update_tls_banner();
        }
    }

    pub(super) fn peek_pending_tls_error(
        &self,
        view: &webkit6::WebView,
    ) -> Option<PendingTlsError> {
        let mut list = self.banners.pending_tls_errors.borrow_mut();
        list.retain(|(weak_v, _)| weak_v.upgrade().is_some());
        list.iter()
            .find(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v == *view))
            .map(|(_, entry)| entry.clone())
    }

    pub(super) fn maybe_clear_private_custom_wallpaper(&self) {
        let any_other_private = LIVE_WINDOWS.with(|windows| {
            windows.borrow().iter().any(|w| {
                !std::ptr::eq(w.as_ref(), self)
                    && (w.is_private_mode.get() || w.tabs.borrow().iter().any(|t| t.is_private))
            })
        });
        if !any_other_private {
            crate::browser::scheme_handler::clear_private_custom_wallpaper();
        }
    }

    pub(super) fn take_pending_tls_error(
        &self,
        view: &webkit6::WebView,
    ) -> Option<PendingTlsError> {
        let taken = {
            let mut list = self.banners.pending_tls_errors.borrow_mut();
            list.retain(|(weak_v, _)| weak_v.upgrade().is_some());
            list.iter()
                .position(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v == *view))
                .map(|pos| list.remove(pos).1)
        };
        if taken.is_some() {
            self.update_tls_banner();
        }
        taken
    }

    pub(super) fn active_pending_tls_view(&self) -> Option<webkit6::WebView> {
        let mut list = self.banners.pending_tls_errors.borrow_mut();
        list.retain(|(weak_v, _)| weak_v.upgrade().is_some());

        let tab_view = self.current_tab().and_then(|t| t.view());
        let split_view = if self.split.active.get() && !self.split.picker_open.get() {
            self.split.web_view.borrow().clone()
        } else {
            None
        };

        let active_candidate = if self.split.active.get() && self.split.focused.get() {
            split_view
        } else {
            tab_view
        };

        active_candidate.filter(|candidate| {
            list.iter()
                .any(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v == *candidate))
        })
    }

    pub(super) fn update_tls_banner(&self) {
        let active_view = self.active_pending_tls_view();
        let banner_text = active_view.and_then(|target| {
            let list = self.banners.pending_tls_errors.borrow();
            list.iter()
                .find(|(weak_v, _)| weak_v.upgrade().is_some_and(|v| v == target))
                .map(|(_, entry)| {
                    let reason = crate::browser::error_page::tls_error_reason(entry.errors);
                    crate::i18n::tr_fmt(
                        "app.tls_banner",
                        &[("host", &entry.host), ("reason", &reason)],
                    )
                })
        });
        match banner_text {
            Some(text) => {
                self.banners.tls_error.label.set_text(&text);
                self.banners.tls_error.set_visible_revealed(true);
            }
            None => {
                self.banners.tls_error.set_visible_revealed(false);
            }
        }
    }

    pub(super) fn tab_view(&self) -> &adw::TabView {
        if self.is_private_mode.get() {
            &self.private_tab_view
        } else {
            &self.normal_tab_view
        }
    }

    pub(super) fn current_tab(&self) -> Option<Rc<BrowserTab>> {
        self.tab_view()
            .selected_page()
            .and_then(|page| self.tab_for_page(&page))
    }

    pub(super) fn pages(&self) -> Vec<adw::TabPage> {
        (0..self.tab_view().n_pages())
            .map(|index| self.tab_view().nth_page(index))
            .collect()
    }

    pub(super) fn tab_for_page(&self, page: &adw::TabPage) -> Option<Rc<BrowserTab>> {
        self.tabs
            .borrow()
            .iter()
            .find(|tab| tab.page == *page)
            .cloned()
    }

    pub(super) fn refresh_settings_pages(&self) {
        if let Some(ref sw) = *self.settings_window.borrow() {
            sw.refresh_from_inner(self);
        }
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            if logical.starts_with(WELCOME_URL) {
                if let Some(view) = tab.view() {
                    self.push_settings_page_data(&view);
                }
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let logical = crate::browser::BrowserEngine::logical_url(&uri);
            if logical.starts_with(WELCOME_URL) {
                self.push_settings_page_data(view);
            }
        }
    }
}

pub(crate) fn is_safe_mode() -> bool {
    std::env::var("TAKEWEB_SAFE_MODE").is_ok_and(|v| v == "1")
}

pub(crate) fn build_undo_toast(
    text: &str,
    on_undo: impl Fn() + 'static,
    on_dismiss: impl Fn() + 'static,
) -> adw::Toast {
    let toast = adw::Toast::new(text);
    toast.set_button_label(Some(crate::i18n::tr("app.undo")));
    toast.set_timeout(6);
    let undone = Rc::new(Cell::new(false));
    let undone_btn = Rc::clone(&undone);
    toast.connect_button_clicked(move |_| {
        if !undone_btn.replace(true) {
            on_undo();
        }
    });
    let undone_dismiss = Rc::clone(&undone);
    toast.connect_dismissed(move |_| {
        if !undone_dismiss.get() {
            on_dismiss();
        }
    });
    toast
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dangerous_system_dir_detection() {
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/etc")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/bin")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/root")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/sys")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/proc")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/var/run")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/etc/cron.d")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/usr/local/bin")
        ));
        assert!(BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/home/user/../../etc")
        ));

        assert!(!BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/home/user/Downloads")
        ));
        assert!(!BrowserWindow::is_dangerous_system_dir(
            std::path::Path::new("/tmp/my_downloads")
        ));
    }

    #[test]
    fn test_is_facebook_url() {
        assert!(Inner::is_facebook_url("https://www.facebook.com/"));
        assert!(Inner::is_facebook_url("https://facebook.com/r.php"));
        assert!(Inner::is_facebook_url("http://m.facebook.com/login"));
        assert!(!Inner::is_facebook_url("https://notfacebook.com/"));
        assert!(!Inner::is_facebook_url("https://facebook.com.evil.com/"));
        assert!(!Inner::is_facebook_url("https://www.reddit.com/"));
        assert!(!Inner::is_facebook_url("take://settings"));
    }

    #[test]
    fn test_should_show_fb_compat_banner() {
        assert!(Inner::should_show_fb_compat_banner(
            true, false, false, false
        ));
        assert!(!Inner::should_show_fb_compat_banner(
            true, false, false, true
        ));
        assert!(!Inner::should_show_fb_compat_banner(
            true, false, true, false
        ));
        assert!(!Inner::should_show_fb_compat_banner(
            true, true, false, false
        ));
        assert!(!Inner::should_show_fb_compat_banner(
            false, false, false, false
        ));
    }

    #[test]
    fn test_extract_tls_host() {
        assert_eq!(
            Inner::extract_tls_host("https://router.local:8443/admin").as_deref(),
            Some("router.local")
        );
        assert_eq!(
            Inner::extract_tls_host("https://192.168.1.1:8443/login").as_deref(),
            Some("192.168.1.1")
        );
        assert_eq!(
            Inner::extract_tls_host("https://[::1]:8443/").as_deref(),
            Some("::1")
        );
        assert_eq!(Inner::extract_tls_host("not a valid uri"), None);
    }

    #[test]
    fn test_tab_bar_mode_parsing_and_visibility() {
        assert_eq!(TabBarMode::from_setting("auto"), Some(TabBarMode::Auto));
        assert_eq!(
            TabBarMode::from_setting(" ALWAYS "),
            Some(TabBarMode::Always)
        );
        assert_eq!(TabBarMode::from_setting("Never"), Some(TabBarMode::Never));
        assert_eq!(TabBarMode::from_setting("unknown"), None);

        assert_eq!(TabBarMode::Auto.as_str(), "auto");
        assert_eq!(TabBarMode::Always.as_str(), "always");
        assert_eq!(TabBarMode::Never.as_str(), "never");

        // Auto hides when sidebar is shown and shows when sidebar is hidden.
        assert!(!TabBarMode::Auto.is_visible(false, true, true));
        assert!(TabBarMode::Auto.is_visible(false, true, false));

        // Always keeps top tab bar visible regardless of sidebar state.
        assert!(TabBarMode::Always.is_visible(false, true, true));
        assert!(TabBarMode::Always.is_visible(false, true, false));

        // Never always hides top tab bar.
        assert!(!TabBarMode::Never.is_visible(false, true, true));
        assert!(!TabBarMode::Never.is_visible(false, true, false));

        // App mode and fullscreen (reveals_top_bars = false) hide top tab bar in all modes.
        for mode in [TabBarMode::Auto, TabBarMode::Always, TabBarMode::Never] {
            assert!(!mode.is_visible(true, true, false));
            assert!(!mode.is_visible(false, false, false));
        }
    }
}
