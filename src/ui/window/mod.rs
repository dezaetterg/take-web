mod actions;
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
use gtk4::{Box as GtkBox, Label, Orientation, Overlay, Paned};
use libadwaita as adw;
use webkit6::prelude::*;
use webkit6::WebProcessTerminationReason;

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
use crate::browser::{BrowserEngine, BrowserProfile, DownloadManager, MemoryManager};
use crate::privacy::PrivateSessionGuard;
use crate::storage::{AsyncDb, BrowserDatabase};

pub(super) const START_URL: &str = "take://start";
pub(super) const TRACKERS_URL: &str = "take://trackers";
pub(super) const PRIVACY_URL: &str = "take://privacy";
pub(super) const SETTINGS_URL: &str = "take://settings";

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

/// Top notification banner bar with primary action and dismiss buttons.
pub(super) struct ActionBanner {
    pub(super) revealer: gtk4::Revealer,
    pub(super) primary_button: gtk4::Button,
    pub(super) dismiss_button: gtk4::Button,
}

impl ActionBanner {
    /// Builds a slide-down top banner bar with primary and dismiss buttons.
    pub(super) fn new(
        label_text: &str,
        primary_text: &str,
        dismiss_text: &str,
        banner_class: &str,
        label_class: &str,
        primary_btn_class: &str,
    ) -> Self {
        let label = Label::new(Some(label_text));
        label.add_css_class(label_class);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        label.set_halign(gtk4::Align::Center);
        label.set_margin_start(12);
        label.set_margin_end(12);
        label.set_can_target(false);

        let left_spacer = GtkBox::new(Orientation::Horizontal, 0);
        left_spacer.set_hexpand(true);
        left_spacer.set_can_target(false);

        let right_spacer = GtkBox::new(Orientation::Horizontal, 0);
        right_spacer.set_hexpand(true);
        right_spacer.set_can_target(false);

        let dismiss_button = gtk4::Button::with_label(dismiss_text);
        dismiss_button.add_css_class("take-restore-dismiss-btn");
        dismiss_button.set_focus_on_click(false);

        let primary_button = gtk4::Button::with_label(primary_text);
        primary_button.add_css_class(primary_btn_class);
        primary_button.set_focus_on_click(false);

        let actions_box = GtkBox::new(Orientation::Horizontal, 8);
        actions_box.set_valign(gtk4::Align::Center);
        actions_box.append(&dismiss_button);
        actions_box.append(&primary_button);

        let bar = GtkBox::new(Orientation::Horizontal, 8);
        bar.add_css_class(banner_class);
        bar.set_hexpand(true);
        bar.append(&left_spacer);
        bar.append(&label);
        bar.append(&right_spacer);
        bar.append(&actions_box);

        let revealer = gtk4::Revealer::new();
        revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
        revealer.set_transition_duration(150);
        revealer.set_child(Some(&bar));
        revealer.set_reveal_child(false);
        revealer.set_can_target(false);
        revealer.set_visible(false);

        Self {
            revealer,
            primary_button,
            dismiss_button,
        }
    }

    /// Shows or collapses the banner without leaving residual height or stale input targets.
    pub(super) fn set_visible_revealed(&self, visible: bool) {
        self.revealer.set_can_target(visible);
        self.revealer.set_visible(visible);
        self.revealer.set_reveal_child(visible);
    }
}

pub(super) struct SplitPaneState {
    pub(super) active: Cell<bool>,
    pub(super) focused: Cell<bool>,
    pub(super) paned: Paned,
    pub(super) container: RefCell<Option<GtkBox>>,
    pub(super) web_view: RefCell<Option<webkit6::WebView>>,
    pub(super) requested_url: RefCell<String>,
}

pub(super) struct TranslatorState {
    pub(super) popover: Rc<TranslatePopover>,
    pub(super) download_cancellable: RefCell<Option<gio::Cancellable>>,
    pub(super) view: RefCell<Option<webkit6::WebView>>,
    pub(super) idle_source: RefCell<Option<glib::SourceId>>,
    pub(super) host_ready: Cell<bool>,
    pub(super) pending_jobs: RefCell<Vec<String>>,
    pub(super) inflight_requests:
        RefCell<std::collections::HashMap<String, (u64, String, webkit6::WebView)>>,
    pub(super) nonces: RefCell<std::collections::HashMap<String, std::rc::Weak<BrowserTab>>>,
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

pub(super) struct WindowBanners {
    pub(super) crash: adw::Banner,
    pub(super) restore: ActionBanner,
    pub(super) fb_compat: ActionBanner,
    pub(super) fb_compat_dismissed: Cell<bool>,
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
    pub(super) async_db: AsyncDb,
    pub(super) tabs: RefCell<Vec<Rc<BrowserTab>>>,
    pub(super) closed_tabs: RefCell<Vec<ClosedTab>>,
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
    pub(super) last_webprocess_reclaim: Cell<Option<std::time::Instant>>,
    pub(super) library: LibraryCache,
    pub(super) is_app_mode: Cell<bool>,
    pub(super) split: SplitPaneState,
    pub(super) is_reader_active: Cell<bool>,
    pub(super) mpris_controller: RefCell<Option<Arc<crate::browser::mpris::MprisController>>>,
    pub(super) latest_update: RefCell<Option<crate::browser::updater::ReleaseUpdateInfo>>,
}

pub struct BrowserWindow {
    pub(crate) inner: Rc<Inner>,
}

thread_local! {
    static MPRIS_ACTIVE_WINDOW: std::cell::RefCell<Option<std::rc::Weak<Inner>>> = const { std::cell::RefCell::new(None) };
    static LIVE_WINDOWS: RefCell<Vec<Rc<Inner>>> = const { RefCell::new(Vec::new()) };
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
        let (db, db_path) = Self::open_database(is_test_suite);
        let async_db = AsyncDb::open(db_path.as_deref());

        let initial_is_dark = crate::ui::styles::resolve_initial_is_dark(
            db.get_setting("theme").ok().flatten().as_deref(),
        );
        let gtk_theme_mode = db
            .get_setting("gtk_theme_mode")
            .ok()
            .flatten()
            .unwrap_or_else(|| "takeweb".to_string());
        crate::ui::styles::apply_style(&gtk_theme_mode, initial_is_dark);

        let header = BrowserHeaderBar::new();
        let sidebar = BrowserSidebar::new();

        let normal_tab_view = adw::TabView::new();
        normal_tab_view.set_hexpand(true);
        normal_tab_view.set_vexpand(true);

        let private_tab_view = adw::TabView::new();
        private_tab_view.set_hexpand(true);
        private_tab_view.set_vexpand(true);

        let tab_bar = adw::TabBar::new();
        tab_bar.set_view(Some(&normal_tab_view));
        tab_bar.set_autohide(false);
        tab_bar.set_expand_tabs(true);
        tab_bar.set_end_action_widget(Some(&header.new_tab_button));
        tab_bar.add_css_class("take-tab-bar");

        let progress = header.progress_bar.clone();
        progress.set_can_target(false);

        let status_label = Label::new(None);
        status_label.add_css_class("take-status-pill");
        status_label.set_halign(gtk4::Align::Start);
        status_label.set_valign(gtk4::Align::End);
        status_label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        status_label.set_max_width_chars(80);
        status_label.set_can_target(false);
        status_label.set_visible(false);

        let find_bar = FindBar::new();
        let permission_bar = PermissionBar::new();
        let crash_banner = adw::Banner::new(crate::i18n::tr("app.crash_banner"));
        crash_banner.set_button_label(Some(crate::i18n::tr("app.crash_reload")));
        crash_banner.set_revealed(false);
        crash_banner.set_visible(false);
        crash_banner.add_css_class("take-crash-banner");

        let restore_banner = ActionBanner::new(
            crate::i18n::tr("app.restore_banner"),
            crate::i18n::tr("app.restore_tabs"),
            crate::i18n::tr("app.restore_dismiss"),
            "take-restore-banner",
            "take-restore-label",
            "take-restore-confirm-btn",
        );

        let fb_compat_banner = ActionBanner::new(
            crate::i18n::tr("app.fb_fp_banner"),
            crate::i18n::tr("app.fb_fp_disable_btn"),
            crate::i18n::tr("app.restore_dismiss"),
            "take-compat-banner",
            "take-compat-label",
            "take-compat-confirm-btn",
        );

        let view_paned = Paned::new(Orientation::Horizontal);
        view_paned.set_hexpand(true);
        view_paned.set_vexpand(true);
        view_paned.set_start_child(Some(&normal_tab_view));
        view_paned.set_shrink_start_child(true);
        view_paned.set_resize_start_child(true);
        view_paned.set_shrink_end_child(true);
        view_paned.set_resize_end_child(true);
        view_paned.add_css_class("take-view-paned");

        let content_overlay = Overlay::new();
        content_overlay.set_child(Some(&view_paned));
        content_overlay.add_overlay(&progress);
        content_overlay.add_overlay(&status_label);
        content_overlay.add_overlay(find_bar.widget());
        content_overlay.add_overlay(permission_bar.widget());

        let split_view = adw::OverlaySplitView::new();
        split_view.set_sidebar(Some(&sidebar.container));
        split_view.set_content(Some(&content_overlay));
        split_view.set_min_sidebar_width(220.0);
        split_view.set_max_sidebar_width(320.0);
        split_view.set_sidebar_width_fraction(0.2);
        split_view.set_show_sidebar(true);
        split_view.set_enable_hide_gesture(true);
        // One-way binding (sidebar -> button); the button drives the sidebar through
        // `set_sidebar_visible` so the show/hide skips the width animation.
        split_view
            .bind_property("show-sidebar", &header.sidebar_toggle, "active")
            .sync_create()
            .build();
        {
            let split = split_view.clone();
            let paned_for_sidebar = view_paned.clone();
            header.sidebar_toggle.connect_toggled(move |btn| {
                set_sidebar_visible(&split, btn.is_active());
                if paned_for_sidebar.end_child().is_some() {
                    let p = paned_for_sidebar.clone();
                    glib::idle_add_local_once(move || {
                        let w = p.width();
                        if w > 100 {
                            p.set_position(w / 2);
                        }
                    });
                }
            });
        }

        if is_app_mode {
            tab_bar.set_visible(false);
            header.sidebar_toggle.set_visible(false);
            header.back_button.set_visible(false);
            header.forward_button.set_visible(false);
            header.reload_button.set_visible(false);
            header.address_capsule.set_visible(false);
            header.app_title_label.set_visible(true);
            header.new_tab_button.set_visible(false);
            header.tab_overview_button.set_visible(false);
            header.burger_button.set_visible(false);
            header.downloads_button.set_visible(false);
            split_view.set_show_sidebar(false);
            split_view.set_enable_hide_gesture(false);
        }

        let toast_overlay = adw::ToastOverlay::new();
        toast_overlay.set_child(Some(&split_view));

        let toolbar_view = adw::ToolbarView::new();
        toolbar_view.set_top_bar_style(adw::ToolbarStyle::Flat);
        toolbar_view.add_top_bar(&header.container);
        if !is_app_mode {
            toolbar_view.add_top_bar(&tab_bar);
        }
        toolbar_view.add_top_bar(&restore_banner.revealer);
        toolbar_view.add_top_bar(&crash_banner);
        toolbar_view.add_top_bar(&fb_compat_banner.revealer);
        toolbar_view.set_content(Some(&toast_overlay));

        let tab_overview = adw::TabOverview::new();
        tab_overview.set_view(Some(&normal_tab_view));
        tab_overview.set_enable_search(true);
        tab_overview.set_enable_new_tab(false);
        tab_overview.set_child(Some(&toolbar_view));
        tab_overview.add_css_class("take-tab-overview");

        let overview_dock = Rc::new(TabOverviewDock::new());

        let overview_overlay = Overlay::new();
        overview_overlay.add_css_class("take-overview-overlay");
        overview_overlay.set_child(Some(&tab_overview));
        overview_overlay.add_overlay(&overview_dock.container);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(if is_test_suite {
                "Take Test Suite"
            } else {
                "Take Web"
            })
            .default_width(1280)
            .default_height(840)
            .content(&overview_overlay)
            .icon_name("takeweb")
            .build();
        window.set_resizable(true);
        window.add_css_class("take-browser-window");
        if gtk_theme_mode == "system" {
            window.add_css_class("takeweb-system-theme");
        } else {
            window.add_css_class("takeweb-standalone");
        }
        if is_app_mode {
            window.add_css_class("take-app-mode-window");
        }

        let download_manager = DownloadManager::new();
        download_manager.set_parent_window(Some(window.clone().upcast::<gtk4::Window>()));
        let downloads_popover = DownloadsPopover::new(Rc::clone(&download_manager));
        header
            .downloads_button
            .set_popover(Some(downloads_popover.popover()));

        let omnibox_popup = OmniboxPopup::new(&header.address_capsule);

        let shield_popover = ShieldPopover::new();
        let search_engine_popover = SearchEnginePopover::new();
        header
            .security_button
            .set_popover(Some(search_engine_popover.popover()));
        header
            .security_button
            .set_tooltip_text(Some(crate::i18n::tr("header.search_engine_picker_tooltip")));

        let translate_popover = TranslatePopover::new();
        header
            .translate_button
            .set_popover(Some(translate_popover.popover()));

        let settings = db.get_all_settings().unwrap_or_default();
        let strict_fp = match settings
            .get("shield_strict_fingerprint")
            .map(|s| s.as_str())
        {
            Some(val) => val == "true",
            None => matches!(
                settings.get("privacy_level").map(|s| s.as_str()),
                Some("3") | Some("4")
            ),
        };
        let letterboxing_enabled = match settings.get("shield_letterboxing").map(|s| s.as_str()) {
            Some(val) => val == "true",
            None => strict_fp,
        };
        let is_ru_ui = crate::i18n::current_language() == crate::i18n::UiLanguage::Ru;
        let enabled_filter_lists: Vec<takeweb_privacy::filter_lists::FilterListId> =
            takeweb_privacy::filter_lists::FilterListId::ALL
                .iter()
                .copied()
                .filter(|id| {
                    settings
                        .get(id.setting_key())
                        .map(|v| v != "false")
                        .unwrap_or_else(|| id.default_enabled(is_ru_ui))
                })
                .collect();
        let adblock_auto_update = settings
            .get("adblock_auto_update")
            .map(|v| v != "false")
            .unwrap_or(true);
        let startup_privacy = crate::browser::engine::StartupPrivacyConfig {
            adblock_enabled: settings
                .get("shield_adblock")
                .map(|v| v != "false")
                .unwrap_or(true),
            anti_fp_enabled: settings
                .get("shield_fingerprint")
                .map(|v| v != "false")
                .unwrap_or(true),
            strict_fp_enabled: strict_fp,
            standardize_language_enabled: settings
                .get("shield_standardize_language")
                .map(|v| v == "true")
                .unwrap_or(false),
            itp_enabled: settings
                .get("shield_itp")
                .map(|v| v != "false")
                .unwrap_or(true),
            https_only_enabled: settings
                .get("shield_https_only")
                .map(|v| v != "false")
                .unwrap_or(true),
            cookie_policy: settings
                .get("cookie_policy")
                .cloned()
                .unwrap_or_else(|| "no_third_party".to_string()),
            exceptions: db.get_all_site_privacy_exceptions().unwrap_or_default(),
            enabled_filter_lists,
        };
        let engine = BrowserEngine::with_startup_privacy(
            BrowserProfile::Hardened,
            is_test_suite,
            startup_privacy,
        );
        let dl_mgr = Rc::clone(&download_manager);
        let dl_popover = Rc::clone(&downloads_popover);
        let dl_header = header.clone();
        engine
            .network_manager()
            .session()
            .connect_download_started(move |_session, download| {
                dl_header.downloads_button.set_visible(true);
                dl_mgr.handle_download(download, false);
                dl_popover.popup();
            });

        let dl_mgr_eph = Rc::clone(&download_manager);
        let dl_popover_eph = Rc::clone(&downloads_popover);
        let dl_header_eph = header.clone();
        engine.set_on_ephemeral_session_created(move |session| {
            let mgr = Rc::clone(&dl_mgr_eph);
            let popover = Rc::clone(&dl_popover_eph);
            let hdr = dl_header_eph.clone();
            session.connect_download_started(move |_session, download| {
                hdr.downloads_button.set_visible(true);
                mgr.handle_download(download, true);
                popover.popup();
            });
        });

        let memory_manager = MemoryManager::new();
        let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        if let Some(ratio) = crate::browser::performance::parse_meminfo_ratio(&meminfo) {
            memory_manager.set_low_memory_mode(crate::browser::performance::low_memory(ratio));
        }

        let session_path = if is_test_suite {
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

        let fb_compat_dismissed = settings
            .get("fb_compat_dismissed")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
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

        let inner = Rc::new(Inner {
            window,
            is_test_suite,
            is_creating_tab: Cell::new(false),
            header,
            sidebar,
            normal_tab_view,
            private_tab_view,
            content_overlay,
            is_private_mode: Cell::new(false),
            session_guard: Rc::clone(&session_guard),
            tab_bar: tab_bar.clone(),
            toolbar_view,
            overview: OverviewState {
                overview: RefCell::new(tab_overview),
                overlay: overview_overlay,
                dock: overview_dock,
            },
            split_view,
            toast_overlay,
            status_label,
            find_bar,
            permission_bar,
            banners: WindowBanners {
                crash: crash_banner,
                restore: restore_banner,
                fb_compat: fb_compat_banner,
                fb_compat_dismissed: Cell::new(fb_compat_dismissed),
            },
            session: SessionPersistence {
                path: session_path,
                pending_save: RefCell::new(None),
                save_inflight: Cell::new(false),
                last_crashed: RefCell::new(last_crashed_session),
            },
            download_manager,
            downloads_popover,
            shield_popover: Rc::clone(&shield_popover),
            search_engine_popover: Rc::clone(&search_engine_popover),
            one_off_search_engine: RefCell::new(None),
            translator: TranslatorState {
                popover: Rc::clone(&translate_popover),
                download_cancellable: RefCell::new(None),
                view: RefCell::new(None),
                idle_source: RefCell::new(None),
                host_ready: Cell::new(false),
                pending_jobs: RefCell::new(Vec::new()),
                inflight_requests: RefCell::new(std::collections::HashMap::new()),
                nonces: RefCell::new(std::collections::HashMap::new()),
                auto_enabled: Cell::new(auto_translate_enabled),
                auto_target: RefCell::new(auto_translate_target),
                auto_languages: RefCell::new(auto_translate_languages),
            },
            history_popover: RefCell::new(None),
            app_menu: RefCell::new(None),
            omnibox_popup,
            prefs: WindowPrefs {
                omnibox_suggestions: Cell::new(true),
                open_tabs_related: Cell::new(true),
                sidebar_default_visible: Cell::new(true),
                close_window_with_last_tab: Cell::new(true),
                letterboxing_enabled: Cell::new(letterboxing_enabled),
                default_zoom: Cell::new(1.0),
                theme_dark: Cell::new(true),
                gtk_theme_mode: RefCell::new(gtk_theme_mode),
            },
            suppress_omnibox_search: Cell::new(false),
            suppress_zoom_persist: Cell::new(false),
            fullscreen_prev_sidebar: Cell::new(true),
            engine: RefCell::new(engine),
            memory_manager,
            db,
            async_db,
            tabs: RefCell::new(Vec::new()),
            closed_tabs: RefCell::new(Vec::new()),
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
                paned: view_paned,
                container: RefCell::new(None),
                web_view: RefCell::new(None),
                requested_url: RefCell::new(String::new()),
            },
            is_reader_active: Cell::new(false),
            mpris_controller: RefCell::new(None),
            latest_update: RefCell::new(None),
        });

        // Connect dynamic memory pressure tuning to the engine
        {
            let weak_engine = Rc::downgrade(&inner);
            inner
                .memory_manager
                .set_on_low_memory_mode_changed(move |low| {
                    if let Some(this) = weak_engine.upgrade() {
                        this.engine.borrow().update_memory_pressure_mode(low);
                    }
                });
        }

        // Connect tab discarding callback to truly drop WebView and destroy child WebKitWebProcess
        {
            let weak_inner = Rc::downgrade(&inner);
            inner.memory_manager.set_on_discard_tab(move |tab_id| {
                if let Some(this) = weak_inner.upgrade() {
                    this.discard_tab(tab_id)
                } else {
                    false
                }
            });
        }
        {
            let weak_tick = Rc::downgrade(&inner);
            inner.memory_manager.set_on_tick(move || {
                if let Some(this) = weak_tick.upgrade() {
                    this.enforce_max_live_tabs();
                }
            });
        }

        // Track focus when clicking left pane in Split View
        for tv in [&inner.normal_tab_view, &inner.private_tab_view] {
            let click_left = gtk4::GestureClick::new();
            click_left.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click_left.set_button(0);
            let weak_left = Rc::downgrade(&inner);
            click_left.connect_pressed(move |gesture, _, _, _| {
                gesture.set_state(gtk4::EventSequenceState::Denied);
                if let Some(this) = weak_left.upgrade() {
                    if this.split.active.get() && this.split.focused.get() {
                        this.set_split_pane_focused(false);
                    }
                }
            });
            tv.add_controller(click_left);
        }

        // Initialize MPRIS media playback controller
        let weak_mpris = Rc::downgrade(&inner);
        MPRIS_ACTIVE_WINDOW.with(|w| {
            *w.borrow_mut() = Some(weak_mpris);
        });

        {
            let weak_focus = Rc::downgrade(&inner);
            inner.window.connect_is_active_notify(move |win| {
                if win.is_active() {
                    let weak = weak_focus.clone();
                    MPRIS_ACTIVE_WINDOW.with(|w| {
                        *w.borrow_mut() = Some(weak);
                    });
                }
            });
        }

        let mpris_controller = Arc::new(crate::browser::mpris::MprisController::new(move |cmd| {
            glib::idle_add_once(move || {
                MPRIS_ACTIVE_WINDOW.with(|w| {
                    if let Some(ref weak) = *w.borrow() {
                        if let Some(this) = weak.upgrade() {
                            this.dispatch_media_command(cmd);
                        }
                    }
                });
            });
        }));
        *inner.mpris_controller.borrow_mut() = Some(mpris_controller);

        LIVE_WINDOWS.with(|windows| {
            windows.borrow_mut().push(Rc::clone(&inner));
        });
        {
            let weak_destroy = Rc::downgrade(&inner);
            inner.window.connect_destroy(move |_| {
                let Some(destroyed) = weak_destroy.upgrade() else {
                    return;
                };
                if let Some(id) = destroyed.reorder_refresh_source.borrow_mut().take() {
                    id.remove();
                }
                if let Some(id) = destroyed.reclaim_source.borrow_mut().take() {
                    id.remove();
                }
                if let Some(id) = destroyed.translator.idle_source.borrow_mut().take() {
                    id.remove();
                }
                let next_active = LIVE_WINDOWS.with(|windows| {
                    let mut list = windows.borrow_mut();
                    list.retain(|w| !Rc::ptr_eq(w, &destroyed));
                    list.last().map(Rc::downgrade)
                });
                MPRIS_ACTIVE_WINDOW.with(|slot| {
                    let replace = slot
                        .borrow()
                        .as_ref()
                        .and_then(|w| w.upgrade())
                        .is_none_or(|cur| Rc::ptr_eq(&cur, &destroyed));
                    if replace {
                        *slot.borrow_mut() = next_active;
                    }
                });
            });
        }

        // Connect Reader Mode header button
        {
            let weak_reader = Rc::downgrade(&inner);
            inner.header.reader_button.connect_clicked(move |_| {
                if let Some(this) = weak_reader.upgrade() {
                    this.toggle_reader_mode();
                }
            });
        }

        // Connect Shield Popover actions
        listeners::setup_window_listeners(&inner, &tab_bar, app);
        if !is_empty {
            let test_url = std::env::var("TAKEWEB_TEST_URL").ok();
            let target = start_urls.first().cloned().or(test_url.clone());
            let startup_action = inner
                .db
                .get_setting("startup_action")
                .unwrap_or(None)
                .unwrap_or_else(|| "startpage".to_string());

            if start_private {
                inner.session_guard.set_has_prompted(true);
                let private_urls: Vec<String> = if !start_urls.is_empty() {
                    start_urls
                        .iter()
                        .map(|u| inner.engine.borrow().resolve_url_for(u))
                        .collect()
                } else if let Some(ref url) = test_url {
                    vec![inner.engine.borrow().resolve_url_for(url)]
                } else {
                    Vec::new()
                };
                inner.enter_private_browsing_with_urls(private_urls);
            } else {
                let initial_url = match (target.as_deref(), is_test_suite) {
                    (Some(url), _) => inner.engine.borrow().resolve_url_for(url),
                    (None, true) => "take://test-suite".to_string(),
                    (None, false) => match startup_action.as_str() {
                        "blank" => "about:blank".to_string(),
                        _ => inner.effective_start_url(),
                    },
                };
                inner.open_tab(&initial_url, None, true);

                if start_urls.len() > 1 {
                    for extra_url in &start_urls[1..] {
                        let resolved = inner.engine.borrow().resolve_url_for(extra_url);
                        inner.open_tab(&resolved, None, false);
                    }
                }
            }

            inner.refresh_library();
            inner.refresh_tabs_and_groups();

            if std::env::var("TAKEWEB_TEST_CYCLE_TABS").is_ok() {
                let cycle_ms: u64 = std::env::var("TAKEWEB_TEST_CYCLE_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .filter(|&ms| ms >= 100)
                    .unwrap_or(1200);
                let inner_cycle = Rc::clone(&inner);
                glib::timeout_add_seconds_local(2, move || {
                    let idx = Rc::new(std::cell::Cell::new(0u32));
                    let inner_step = Rc::clone(&inner_cycle);
                    glib::timeout_add_local(
                        std::time::Duration::from_millis(cycle_ms),
                        move || {
                            let view = inner_step.tab_view();
                            let n = view.n_pages() as u32;
                            let current = idx.get();
                            if current >= n {
                                return glib::ControlFlow::Break;
                            }
                            let page = view.nth_page(current as i32);
                            view.set_selected_page(&page);
                            idx.set(current + 1);
                            if current + 1 >= n {
                                glib::ControlFlow::Break
                            } else {
                                glib::ControlFlow::Continue
                            }
                        },
                    );
                    glib::ControlFlow::Break
                });
            }

            if !start_private && target.is_none() && !is_test_suite && startup_action == "restore" {
                let session_path = SessionManager::default_session_path();
                if let Ok(Some(session)) = SessionManager::load_session(&session_path) {
                    inner.restore_session(&session);
                }
            } else if !start_private && had_crash && target.is_none() && !is_test_suite {
                inner.banners.restore.set_visible_revealed(true);
            }

            if !start_private {
                inner.save_current_session(false);
            }
        } else {
            if start_private {
                inner.session_guard.set_has_prompted(true);
                inner.enter_private_browsing();
            }
            inner.refresh_library();
            inner.refresh_tabs_and_groups();
        }

        // Pre-warm thumbnail rendering on first launch so the very first
        // transition to Tab Overview doesn't freeze the compositor.
        {
            let weak_warm = Rc::downgrade(&inner);
            glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
                if let Some(this) = weak_warm.upgrade() {
                    if let Some(page) = this.tab_view().selected_page() {
                        page.invalidate_thumbnail();
                    }
                }
            });
        }

        // Background AdBlock filter list auto-update (non-blocking, 20s after startup, max once per 48h).
        if !is_test_suite && adblock_auto_update {
            let weak_adblock = Rc::downgrade(&inner);
            glib::timeout_add_seconds_local_once(20, move || {
                if let Some(this) = weak_adblock.upgrade() {
                    let cache_root = crate::browser::adblock_updater::adblock_cache_root();
                    if crate::browser::adblock_updater::should_auto_update(&cache_root, true) {
                        this.trigger_adblock_list_update(false);
                    }
                }
            });
        }

        Self { inner }
    }

    fn open_database(is_test_suite: bool) -> (BrowserDatabase, Option<std::path::PathBuf>) {
        let persistent = if is_test_suite {
            None
        } else {
            let dir = glib::user_data_dir().join("takeweb");
            match std::fs::create_dir_all(&dir) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ =
                            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
                    }
                    let path = dir.join("browser.db");
                    match BrowserDatabase::open(&path) {
                        Ok(db) => Some((db, path)),
                        Err(err) => {
                            log::warn!("browser.db unavailable, using a temporary store: {err}");
                            None
                        }
                    }
                }
                Err(err) => {
                    log::warn!("cannot create {}: {err}", dir.display());
                    None
                }
            }
        };

        let (db, path) = match persistent {
            Some((db, path)) => (db, Some(path)),
            None => (
                BrowserDatabase::in_memory().unwrap_or_else(|err| {
                    log::error!("cannot initialise SQLite: {err}");
                    std::process::exit(1);
                }),
                None,
            ),
        };

        if let Err(err) = db.seed_defaults_once() {
            log::warn!("cannot seed default favorites: {err}");
        }
        (db, path)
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
    }

    pub(super) fn toast(&self, text: &str) {
        self.toast_overlay.add_toast(adw::Toast::new(text));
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
        for tab in self.tabs.borrow().iter() {
            if tab.logical_url().starts_with(SETTINGS_URL) {
                if let Some(view) = tab.view() {
                    self.push_settings_page_data(&view);
                }
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            if crate::browser::BrowserEngine::logical_url(&uri).starts_with(SETTINGS_URL) {
                self.push_settings_page_data(view);
            }
        }
    }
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
}
