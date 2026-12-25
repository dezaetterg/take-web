mod presentation;
mod signals;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use gtk4::gio::ThemedIcon;
use gtk4::prelude::*;
use libadwaita as adw;
use webkit6::prelude::*;
use webkit6::{WebProcessTerminationReason, WebView, WebViewSessionState};

use crate::browser::BrowserEngine;

static TAB_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) const START_URL: &str = "take://start";
pub(super) const WELCOME_URL: &str = "take://welcome";
pub(super) const TRACKERS_URL: &str = "take://trackers";
pub(super) const PRIVACY_URL: &str = "take://privacy";

#[derive(Clone)]
pub struct DiscardedTabState {
    pub url: String,
    pub title: String,
    #[allow(dead_code)]
    pub scroll_x: i64,
    #[allow(dead_code)]
    pub scroll_y: i64,
    pub session_state: Option<WebViewSessionState>,
    pub media_progress_secs: Option<f64>,
    pub media_url: String,
}

pub struct BrowserTab {
    pub id: u64,
    pub container: gtk4::Box,
    pub web_view: RefCell<Option<WebView>>,
    pub page: adw::TabPage,
    pub discarded_state: RefCell<Option<DiscardedTabState>>,
    /// WebKit reports no URI until the provisional load starts, so remember what was asked for.
    requested_url: Rc<RefCell<String>>,
    pub is_crashed: Rc<Cell<Option<WebProcessTerminationReason>>>,
    pub is_private: bool,
    pub detected_lang: RefCell<Option<String>>,
    pub auto_translated_for_uri: RefCell<Option<String>>,
    pub blocked_trackers: Rc<RefCell<Vec<String>>>,
    pub blocked_tracker_set: Rc<RefCell<std::collections::HashSet<String>>>,
    pub last_active: Cell<Instant>,
    pub has_dirty_form: Cell<bool>,
    pub last_media_position: Cell<Option<f64>>,
    pub last_media_url: RefCell<String>,
    crash_retry: RefCell<Option<(String, Instant)>>,
    pub web_process_group: Cell<u64>,
    pub is_error_page: Rc<Cell<bool>>,
    error_load_pending: Rc<Cell<bool>>,
    pub translator_injected: Cell<bool>,
    pub translator_user_initiated: Cell<bool>,
    pub navigation_id: Cell<u64>,
    pub opened_by_web: Cell<bool>,
    pub theme_color: Cell<Option<crate::ui::adaptive_color::Rgb>>,
}

impl BrowserTab {
    pub fn is_discarded(&self) -> bool {
        self.discarded_state.borrow().is_some() || self.web_view.borrow().is_none()
    }

    pub fn view(&self) -> Option<WebView> {
        self.web_view.borrow().clone()
    }

    pub fn set_requested_url(&self, url: &str) {
        if !url.is_empty() && url != "about:blank" {
            *self.requested_url.borrow_mut() = url.to_string();
        }
    }

    pub fn requested_url(&self) -> String {
        self.requested_url.borrow().clone()
    }

    pub fn mark_error_load_pending(&self) {
        self.error_load_pending.set(true);
        self.page.set_loading(false);
    }

    pub fn connect_internal_signals(&self, web_view: &WebView) {
        Self::connect_view_signals(
            &self.page,
            web_view,
            self.is_private,
            &self.requested_url,
            &self.is_crashed,
            &self.is_error_page,
            &self.error_load_pending,
        );
    }

    /// Adds a tab at the end of the strip (or right after `parent`, which also makes
    /// the parent the page selected when this one is closed).
    pub fn new(
        engine: &BrowserEngine,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
    ) -> Self {
        Self::attach(engine.create_web_view(), tab_view, parent, false)
    }

    /// Creates an isolated private browsing tab bound to the ephemeral RAM session.
    pub fn new_private(
        engine: &BrowserEngine,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
    ) -> Self {
        Self::attach(engine.create_private_web_view(), tab_view, parent, true)
    }

    /// Wraps a view that WebKit asked us to create for `window.open()` or `target=_blank`.
    pub fn from_web_view(
        web_view: WebView,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
    ) -> Self {
        Self::attach(web_view, tab_view, parent, false)
    }

    /// Wraps a private view that WebKit asked us to create for `window.open()`.
    pub fn from_private_web_view(
        web_view: WebView,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
    ) -> Self {
        Self::attach(web_view, tab_view, parent, true)
    }

    /// Wraps an existing page and container when transferred between windows (drag & drop / tear-off).
    pub fn from_transferred(container: gtk4::Box, page: adw::TabPage, is_private: bool) -> Self {
        let id = TAB_COUNTER.fetch_add(1, Ordering::SeqCst);
        page.set_live_thumbnail(false);
        let web_view = container
            .first_child()
            .and_then(|w| w.downcast::<WebView>().ok());
        let initial_url = web_view
            .as_ref()
            .and_then(|v| v.uri())
            .map(|u| BrowserEngine::logical_url(&u))
            .unwrap_or_default();
        let requested_url = Rc::new(RefCell::new(initial_url));
        let is_crashed = Rc::new(Cell::new(None));
        let is_error_page = Rc::new(Cell::new(false));
        let error_load_pending = Rc::new(Cell::new(false));
        if let Some(ref view) = web_view {
            Self::connect_view_signals(
                &page,
                view,
                is_private,
                &requested_url,
                &is_crashed,
                &is_error_page,
                &error_load_pending,
            );
        }
        Self {
            id,
            container,
            web_view: RefCell::new(web_view),
            page,
            discarded_state: RefCell::new(None),
            requested_url,
            is_crashed,
            is_private,
            detected_lang: RefCell::new(None),
            auto_translated_for_uri: RefCell::new(None),
            blocked_trackers: Rc::new(RefCell::new(Vec::new())),
            blocked_tracker_set: Rc::new(RefCell::new(std::collections::HashSet::new())),
            last_active: Cell::new(Instant::now()),
            has_dirty_form: Cell::new(false),
            last_media_position: Cell::new(None),
            last_media_url: RefCell::new(String::new()),
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page,
            error_load_pending,
            translator_injected: Cell::new(false),
            translator_user_initiated: Cell::new(false),
            navigation_id: Cell::new(0),
            opened_by_web: Cell::new(false),
            theme_color: Cell::new(None),
        }
    }

    /// Creates a lazy tab stub without allocating a WebView.
    /// Memory is 0 bytes in child processes until the tab is actually activated.
    pub fn new_lazy(
        url: &str,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
        is_private: bool,
    ) -> Self {
        let id = TAB_COUNTER.fetch_add(1, Ordering::SeqCst);

        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);

        let page = tab_view.add_page(&container, parent);
        let title = Self::display_title_for_url(url);
        page.set_title(&title);

        let domain = crate::browser::favicon::FaviconManager::extract_domain(url);
        let cached_fav = if !is_private && !domain.is_empty() {
            crate::browser::favicon::FaviconManager::global().get_cached(&domain)
        } else {
            None
        };

        if let Some(ref tex) = cached_fav {
            page.set_icon(Some(tex));
        } else {
            page.set_icon(Some(&ThemedIcon::from_names(&[
                "weather-clear-night-symbolic",
                "weather-few-clouds-symbolic",
                "cloud-symbolic",
                "web-browser-symbolic",
            ])));
        }
        page.set_indicator_icon(Some(&ThemedIcon::new("weather-clear-night-symbolic")));
        page.set_indicator_tooltip(crate::i18n::tr("tab.sleeping_tab"));
        page.set_indicator_activatable(false);
        let sleeping_suffix = crate::i18n::tr("tab.sleeping_tab");
        page.set_tooltip(&format!("{title} ({sleeping_suffix})"));
        page.set_live_thumbnail(false);
        page.set_loading(false);

        let discarded_state = DiscardedTabState {
            url: url.to_string(),
            title: title.clone(),
            scroll_x: 0,
            scroll_y: 0,
            session_state: None,
            media_progress_secs: None,
            media_url: String::new(),
        };

        let requested_url = Rc::new(RefCell::new(url.to_string()));

        Self {
            id,
            container,
            web_view: RefCell::new(None),
            page,
            discarded_state: RefCell::new(Some(discarded_state)),
            requested_url,
            is_crashed: Rc::new(Cell::new(None)),
            is_private,
            detected_lang: RefCell::new(None),
            auto_translated_for_uri: RefCell::new(None),
            blocked_trackers: Rc::new(RefCell::new(Vec::new())),
            blocked_tracker_set: Rc::new(RefCell::new(std::collections::HashSet::new())),
            last_active: Cell::new(Instant::now()),
            has_dirty_form: Cell::new(false),
            last_media_position: Cell::new(None),
            last_media_url: RefCell::new(String::new()),
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page: Rc::new(Cell::new(false)),
            error_load_pending: Rc::new(Cell::new(false)),
            translator_injected: Cell::new(false),
            translator_user_initiated: Cell::new(false),
            navigation_id: Cell::new(0),
            opened_by_web: Cell::new(false),
            theme_color: Cell::new(None),
        }
    }

    pub fn next_web_process_group() -> u64 {
        static PROCESS_GROUP_COUNTER: AtomicU64 = AtomicU64::new(1);
        PROCESS_GROUP_COUNTER.fetch_add(1, Ordering::SeqCst)
    }

    /// Returns true if another live (non-discarded, live WebView) tab still shares `group_id`.
    /// Prevents `terminate_web_process()` on a closed/discarded popup from killing its opener tab.
    pub fn any_live_peer_in_process_group(
        group_id: u64,
        excluded_tab_id: u64,
        peers: impl IntoIterator<Item = (u64, u64, bool)>,
    ) -> bool {
        peers.into_iter().any(|(tab_id, peer_group, is_live)| {
            tab_id != excluded_tab_id && peer_group == group_id && is_live
        })
    }

    fn attach(
        web_view: WebView,
        tab_view: &adw::TabView,
        parent: Option<&adw::TabPage>,
        is_private: bool,
    ) -> Self {
        let id = TAB_COUNTER.fetch_add(1, Ordering::SeqCst);

        web_view.add_css_class("take-web-view");
        if is_private {
            web_view.add_css_class("take-private-web-view");
        }
        let bg = if libadwaita::StyleManager::default().is_dark() {
            gtk4::gdk::RGBA::new(0.055, 0.063, 0.078, 1.0)
        } else {
            gtk4::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)
        };
        web_view.set_background_color(&bg);
        web_view.set_hexpand(true);
        web_view.set_vexpand(true);

        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        container.append(&web_view);

        let page = tab_view.add_page(&container, parent);
        if is_private {
            page.set_title(crate::i18n::tr("tab.private_tab_title"));
            page.set_icon(Some(&ThemedIcon::new("view-conceal-symbolic")));
        } else {
            page.set_title(crate::i18n::tr("tab.new_tab_title"));
            page.set_icon(Some(&ThemedIcon::new("web-browser-symbolic")));
        }
        page.set_live_thumbnail(false);

        let initial_url = web_view
            .uri()
            .map(|u| BrowserEngine::logical_url(&u))
            .unwrap_or_default();
        let requested_url = Rc::new(RefCell::new(initial_url));
        let is_crashed = Rc::new(Cell::new(None));
        let is_error_page = Rc::new(Cell::new(false));
        let error_load_pending = Rc::new(Cell::new(false));
        Self::connect_view_signals(
            &page,
            &web_view,
            is_private,
            &requested_url,
            &is_crashed,
            &is_error_page,
            &error_load_pending,
        );

        Self {
            id,
            container,
            web_view: RefCell::new(Some(web_view)),
            page,
            discarded_state: RefCell::new(None),
            requested_url,
            is_crashed,
            is_private,
            detected_lang: RefCell::new(None),
            auto_translated_for_uri: RefCell::new(None),
            blocked_trackers: Rc::new(RefCell::new(Vec::new())),
            blocked_tracker_set: Rc::new(RefCell::new(std::collections::HashSet::new())),
            last_active: Cell::new(Instant::now()),
            has_dirty_form: Cell::new(false),
            last_media_position: Cell::new(None),
            last_media_url: RefCell::new(String::new()),
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page,
            error_load_pending,
            translator_injected: Cell::new(false),
            translator_user_initiated: Cell::new(false),
            navigation_id: Cell::new(0),
            opened_by_web: Cell::new(false),
            theme_color: Cell::new(None),
        }
    }

    pub fn should_auto_retry_crash(&self, url: &str) -> bool {
        if url.is_empty() || url == "about:blank" || url == START_URL {
            return false;
        }
        let now = Instant::now();
        let mut guard = self.crash_retry.borrow_mut();
        if let Some((ref prev_url, prev_time)) = *guard {
            if prev_url == url && now.duration_since(prev_time).as_secs() < 10 {
                *guard = None;
                return false;
            }
        }
        *guard = Some((url.to_string(), now));
        true
    }

    pub fn mark_crashed(&self, reason: WebProcessTerminationReason) {
        self.is_crashed.set(Some(reason));
    }

    pub fn clear_crashed(&self) {
        self.is_crashed.set(None);
    }

    pub fn crashed_reason(&self) -> Option<WebProcessTerminationReason> {
        self.is_crashed.get()
    }

    pub fn toggle_mute(&self) {
        if let Some(ref view) = *self.web_view.borrow() {
            view.set_is_muted(!view.is_muted());
        }
    }

    /// The address as the user knows it: bundled pages appear as take:// URLs.
    pub fn logical_url(&self) -> String {
        if let Some(ref state) = *self.discarded_state.borrow() {
            return state.url.clone();
        }
        let req = self.requested_url.borrow().clone();
        if let Some(ref view) = *self.web_view.borrow() {
            if let Some(uri) = view.uri() {
                let logical = BrowserEngine::logical_url(&uri);
                if !logical.is_empty() && logical != "about:blank" {
                    if logical == START_URL
                        && !req.is_empty()
                        && req != "about:blank"
                        && req.trim_end_matches('/') != START_URL
                    {
                        return req;
                    }
                    return logical;
                }
            }
        }
        req
    }

    pub fn load_url(&self, target_url: &str, https_only: bool) {
        *self.requested_url.borrow_mut() = target_url.to_string();

        // Internal pages are served by the in-memory `take://` scheme handler.
        let internal = crate::browser::scheme_handler::canonical_load_url(target_url);
        if internal.is_some() {
            let logical = BrowserEngine::logical_url(target_url);
            match logical.as_str() {
                START_URL => {
                    self.page.set_title(crate::i18n::tr("tab.startpage_title"));
                    self.page
                        .set_icon(Some(&ThemedIcon::new("go-home-symbolic")));
                    self.page.set_loading(false);
                }
                WELCOME_URL => {
                    self.page.set_title(crate::i18n::tr("tab.welcome_title"));
                    self.page
                        .set_icon(Some(&ThemedIcon::new("go-home-symbolic")));
                    self.page.set_loading(false);
                }
                TRACKERS_URL | PRIVACY_URL => {
                    self.page.set_title(crate::i18n::tr("tab.trackers_title"));
                    self.page
                        .set_icon(Some(&ThemedIcon::new("security-high-symbolic")));
                    self.page.set_loading(false);
                }
                _ => {}
            }
        }

        if let Some(ref view) = *self.web_view.borrow() {
            match internal {
                Some(mut url) => {
                    if self.is_private && (url == "take://start/" || url == "take://start") {
                        url = "take://start/?private=1".to_string();
                    }
                    view.load_uri(&url);
                }
                None => {
                    let effective_url = if https_only {
                        crate::browser::NetworkManager::enforce_https_upgrade(target_url)
                            .unwrap_or_else(|| target_url.to_string())
                    } else {
                        target_url.to_string()
                    };
                    view.load_uri(&effective_url);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_title_for_url() {
        assert_eq!(
            BrowserTab::display_title_for_url("take://start"),
            crate::i18n::tr("tab.startpage_title")
        );
        assert_eq!(
            BrowserTab::display_title_for_url("take://welcome"),
            crate::i18n::tr("tab.welcome_title")
        );
        assert_eq!(
            BrowserTab::display_title_for_url("https://github.com/rust-lang/rust"),
            "github.com"
        );
        assert_eq!(
            BrowserTab::display_title_for_url("http://example.org:8080/path"),
            "example.org"
        );
        assert_eq!(
            BrowserTab::resolve_web_title(Some(""), Some("https://httpbin.org/headers")).as_deref(),
            Some("httpbin.org")
        );
        assert_eq!(
            BrowserTab::resolve_web_title(
                Some("  Example Title  "),
                Some("https://httpbin.org/headers")
            )
            .as_deref(),
            Some("Example Title")
        );
    }

    #[test]
    fn test_discarded_tab_state_and_form_guard() {
        let state = DiscardedTabState {
            url: "https://example.com/form".to_string(),
            title: "Example Form".to_string(),
            scroll_x: 0,
            scroll_y: 150,
            session_state: None,
            media_progress_secs: Some(42.5),
            media_url: "https://example.com/form".to_string(),
        };
        let cloned = state.clone();
        assert_eq!(cloned.url, "https://example.com/form");
        assert_eq!(cloned.media_progress_secs, Some(42.5));
        assert_eq!(cloned.scroll_y, 150);
    }

    #[test]
    fn test_compute_next_zoom() {
        assert_eq!(BrowserTab::compute_next_zoom(1.0, -1.0), Some(1.1));
        assert_eq!(BrowserTab::compute_next_zoom(1.0, 1.0), Some(0.9));
        assert_eq!(BrowserTab::compute_next_zoom(3.0, -1.0), Some(3.0));
        assert_eq!(BrowserTab::compute_next_zoom(0.3, 1.0), Some(0.3));
        assert_eq!(BrowserTab::compute_next_zoom(1.0, 0.0), None);
    }

    #[test]
    fn test_accumulate_ctrl_scroll_step() {
        // Discrete wheel ticks cross 0.8 immediately
        assert_eq!(
            BrowserTab::accumulate_ctrl_scroll_step(0.0, -1.0),
            (0.0, -1)
        );
        assert_eq!(BrowserTab::accumulate_ctrl_scroll_step(0.0, 1.0), (0.0, 1));

        // High-precision touchpad deltas accumulate cleanly until 0.8
        let (a1, s1) = BrowserTab::accumulate_ctrl_scroll_step(0.0, -0.25);
        assert_eq!(s1, 0);
        let (a2, s2) = BrowserTab::accumulate_ctrl_scroll_step(a1, -0.35);
        assert_eq!(s2, 0);
        let (a3, s3) = BrowserTab::accumulate_ctrl_scroll_step(a2, -0.30);
        assert_eq!((a3, s3), (0.0, -1));

        // Reversing direction resets prior accumulator
        let (rev_a, rev_s) = BrowserTab::accumulate_ctrl_scroll_step(-0.5, 0.2);
        assert!(rev_a > 0.0);
        assert_eq!(rev_s, 0);
    }

    #[test]
    fn test_web_process_group_live_peer_guard() {
        let g1 = BrowserTab::next_web_process_group();
        let g2 = BrowserTab::next_web_process_group();
        assert_ne!(g1, g2);

        // Popup (tab 2) closing while opener (tab 1) in same process group g1 is live -> keep process!
        assert!(BrowserTab::any_live_peer_in_process_group(
            g1,
            2,
            [(1, g1, true), (3, g2, true)],
        ));
        // Closing opener (tab 1) after popup (tab 2) was already removed -> safe to terminate!
        assert!(!BrowserTab::any_live_peer_in_process_group(
            g1,
            1,
            [(3, g2, true)],
        ));
        // Peer sharing group is already discarded (is_live=false) -> safe to terminate!
        assert!(!BrowserTab::any_live_peer_in_process_group(
            g1,
            2,
            [(1, g1, false), (3, g2, true)],
        ));
    }

    #[test]
    fn test_compute_letterbox_margins() {
        assert_eq!(
            BrowserTab::compute_letterbox_margins(1280, 768),
            (40, 40, 34, 34)
        );
        assert_eq!(
            BrowserTab::compute_letterbox_margins(1366, 692),
            (83, 83, 46, 46)
        );
        assert_eq!(
            BrowserTab::compute_letterbox_margins(1200, 800),
            (0, 0, 0, 0)
        );
        assert_eq!(
            BrowserTab::compute_letterbox_margins(320, 240),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn test_should_apply_letterboxing() {
        assert!(!BrowserTab::should_apply_letterboxing(
            false,
            false,
            "https://example.com"
        ));
        assert!(BrowserTab::should_apply_letterboxing(
            true,
            false,
            "https://example.com"
        ));
        assert!(!BrowserTab::should_apply_letterboxing(
            true,
            false,
            "take://start"
        ));
        assert!(!BrowserTab::should_apply_letterboxing(
            true,
            true,
            "https://example.com"
        ));
    }

    #[test]
    fn test_is_raw_text_or_json_mime() {
        assert!(BrowserTab::is_raw_text_or_json_mime("text/plain"));
        assert!(BrowserTab::is_raw_text_or_json_mime(
            "text/plain; charset=utf-8"
        ));
        assert!(BrowserTab::is_raw_text_or_json_mime("TEXT/PLAIN"));
        assert!(BrowserTab::is_raw_text_or_json_mime("application/json"));
        assert!(BrowserTab::is_raw_text_or_json_mime(
            "application/problem+json; charset=utf-8"
        ));
        assert!(!BrowserTab::is_raw_text_or_json_mime("text/html"));
        assert!(!BrowserTab::is_raw_text_or_json_mime(
            "application/javascript"
        ));
        assert!(!BrowserTab::is_raw_text_or_json_mime("image/png"));
        assert!(!BrowserTab::is_raw_text_or_json_mime(""));
    }
}
