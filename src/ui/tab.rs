use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use glib::clone;
use gtk4::gio::ThemedIcon;
use gtk4::prelude::*;
use libadwaita as adw;
use webkit6::prelude::*;
use webkit6::{WebProcessTerminationReason, WebView, WebViewSessionState};

use crate::browser::BrowserEngine;

static TAB_COUNTER: AtomicU64 = AtomicU64::new(1);

const START_URL: &str = "take://start";
const SETTINGS_URL: &str = "take://settings";
const TRACKERS_URL: &str = "take://trackers";
const PRIVACY_URL: &str = "take://privacy";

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
    crash_retry: RefCell<Option<(String, Instant)>>,
    pub web_process_group: Cell<u64>,
    pub is_error_page: Rc<Cell<bool>>,
    error_load_pending: Rc<Cell<bool>>,
    pub translator_injected: Cell<bool>,
    pub opened_by_web: Cell<bool>,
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
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page,
            error_load_pending,
            translator_injected: Cell::new(false),
            opened_by_web: Cell::new(false),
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
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page: Rc::new(Cell::new(false)),
            error_load_pending: Rc::new(Cell::new(false)),
            translator_injected: Cell::new(false),
            opened_by_web: Cell::new(false),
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

    pub fn display_title_for_url(url: &str) -> String {
        let logical = BrowserEngine::logical_url(url);
        match logical.as_str() {
            START_URL => crate::i18n::tr("tab.startpage_title").to_string(),
            SETTINGS_URL => crate::i18n::tr("tab.settings_title").to_string(),
            TRACKERS_URL | PRIVACY_URL => crate::i18n::tr("tab.trackers_title").to_string(),
            "about:blank" => crate::i18n::tr("tab.new_tab_title").to_string(),
            _ => {
                if let Ok(uri) = glib::Uri::parse(url, glib::UriFlags::NONE) {
                    if let Some(host) = uri.host() {
                        if !host.is_empty() {
                            return host.to_string();
                        }
                    }
                }
                url.to_string()
            }
        }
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
            crash_retry: RefCell::new(None),
            web_process_group: Cell::new(Self::next_web_process_group()),
            is_error_page,
            error_load_pending,
            translator_injected: Cell::new(false),
            opened_by_web: Cell::new(false),
        }
    }

    pub fn compute_next_zoom(current: f64, dy: f64) -> Option<f64> {
        if dy < 0.0 {
            Some(((current + 0.1).min(3.0) * 100.0).round() / 100.0)
        } else if dy > 0.0 {
            Some(((current - 0.1).max(0.3) * 100.0).round() / 100.0)
        } else {
            None
        }
    }

    /// Accumulates fine-grained touchpad scroll deltas while letting discrete wheel ticks
    /// (`|dy| >= 1.0`) step immediately once per gesture notch.
    pub fn accumulate_ctrl_scroll_step(accum: f64, dy: f64) -> (f64, i32) {
        if dy == 0.0 {
            return (accum, 0);
        }
        const STEP_THRESHOLD: f64 = 0.8;
        let base = if accum != 0.0 && accum.signum() != dy.signum() {
            0.0
        } else {
            accum
        };
        let next = base + dy;
        if next <= -STEP_THRESHOLD {
            (0.0, -1)
        } else if next >= STEP_THRESHOLD {
            (0.0, 1)
        } else {
            (next, 0)
        }
    }

    pub fn attach_ctrl_scroll_zoom(web_view: &WebView) {
        if web_view.has_css_class("take-ctrl-zoom-ready") {
            return;
        }
        web_view.add_css_class("take-ctrl-zoom-ready");

        let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
        scroll.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let view_weak = web_view.downgrade();
        let accum = Rc::new(Cell::new(0.0_f64));
        let accum_scroll = Rc::clone(&accum);
        scroll.connect_scroll(move |ctrl, _dx, dy| {
            if !ctrl
                .current_event_state()
                .contains(gtk4::gdk::ModifierType::CONTROL_MASK)
            {
                return glib::Propagation::Proceed;
            }
            let (next_accum, step) = Self::accumulate_ctrl_scroll_step(accum_scroll.get(), dy);
            accum_scroll.set(next_accum);
            if step != 0 {
                if let Some(view) = view_weak.upgrade() {
                    if let Some(next_zoom) = Self::compute_next_zoom(view.zoom_level(), step as f64)
                    {
                        view.set_zoom_level(next_zoom);
                    }
                }
            }
            glib::Propagation::Stop
        });
        scroll.connect_scroll_end(move |_| {
            accum.set(0.0);
        });
        web_view.add_controller(scroll);
    }

    fn connect_view_signals(
        page: &adw::TabPage,
        web_view: &WebView,
        is_private: bool,
        requested_url: &Rc<RefCell<String>>,
        is_crashed: &Rc<Cell<Option<WebProcessTerminationReason>>>,
        is_error_page: &Rc<Cell<bool>>,
        error_load_pending: &Rc<Cell<bool>>,
    ) {
        Self::attach_ctrl_scroll_zoom(web_view);

        let err_state_start = Rc::clone(is_error_page);
        let err_pend_start = Rc::clone(error_load_pending);
        web_view.connect_load_changed(move |_, event| {
            if event == webkit6::LoadEvent::Started {
                err_state_start.set(err_pend_start.replace(false));
            }
        });

        web_view.connect_title_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_title(&page, view)
        ));

        let err_state_load = Rc::clone(is_error_page);
        web_view.connect_is_loading_notify(clone!(
            #[weak]
            page,
            move |view| {
                let is_blank = view.uri().as_deref() == Some("about:blank");
                let loading = if Self::is_start_page(view)
                    || Self::is_settings_page(view)
                    || Self::is_trackers_page(view)
                    || is_blank
                {
                    false
                } else {
                    view.is_loading()
                };
                page.set_loading(loading);
                Self::sync_icon(&page, view, is_private);
                if !loading {
                    page.invalidate_thumbnail();
                    let is_internal = view
                        .uri()
                        .as_deref()
                        .is_some_and(|u| u.starts_with("take:") || u.starts_with("about:"));
                    let is_dark = libadwaita::StyleManager::default().is_dark();
                    if err_state_load.get() || is_internal {
                        let theme_str = if is_dark { "dark" } else { "light" };
                        let internal_guard = "document.documentElement && (location.protocol === 'take:' || location.protocol === 'about:' || document.documentElement.hasAttribute('data-take-error'))";
                        let js = if is_private {
                            format!("if ({internal_guard}) {{ document.documentElement.setAttribute('data-theme', '{theme_str}'); document.documentElement.setAttribute('data-private', 'true'); if (document.body) document.body.classList.add('private-session'); }}")
                        } else {
                            format!("if ({internal_guard}) document.documentElement.setAttribute('data-theme', '{theme_str}');")
                        };
                        view.evaluate_javascript(
                            &js,
                            None,
                            None,
                            None::<&gtk4::gio::Cancellable>,
                            |_| {},
                        );
                    } else {
                        Self::apply_raw_document_theme(view, is_dark);
                    }
                }
            }
        ));

        web_view.connect_favicon_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_icon(&page, view, is_private)
        ));

        let req_url = requested_url.clone();
        web_view.connect_uri_notify(clone!(
            #[weak]
            page,
            move |view| {
                if let Some(uri) = view.uri() {
                    let logical = BrowserEngine::logical_url(&uri);
                    if !logical.is_empty() && logical != "about:blank" {
                        let current_req = req_url.borrow().clone();
                        if !(logical == START_URL
                            && !current_req.is_empty()
                            && current_req.trim_end_matches('/') != START_URL)
                        {
                            *req_url.borrow_mut() = logical;
                        }
                    }
                }
                Self::sync_title(&page, view);
                Self::sync_icon(&page, view, is_private);
            }
        ));

        web_view.connect_is_playing_audio_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_audio_indicator(&page, view)
        ));

        web_view.connect_is_muted_notify(clone!(
            #[weak]
            page,
            move |view| Self::sync_audio_indicator(&page, view)
        ));

        let load_retry: Rc<RefCell<Option<(String, Instant)>>> = Rc::new(RefCell::new(None));
        let crashed_flag = Rc::clone(is_crashed);
        let err_pend_fail = Rc::clone(error_load_pending);
        web_view.connect_load_failed(clone!(
            #[weak]
            page,
            #[upgrade_or]
            false,
            move |view, _event, failing_uri, error| {
                // If the WebProcess just terminated (e.g., OOM ExceededMemoryLimit),
                // keep the crash banner visible and do not auto-retry into an OOM loop.
                if crashed_flag.get().is_some() {
                    page.set_loading(false);
                    return false;
                }
                let domain = error.domain().as_str();
                let code = error.code();
                let msg_lower = error.message().to_lowercase();
                // Don't show error page for user cancellations or download handoffs
                if (domain == "WebKitNetworkError" && code == 302)
                    || (domain == "g-io-error-quark" && code == 19)
                    || (domain == "WebKitPolicyError" && code == 102)
                    || (domain == "WebKitPluginError" && code == 204)
                    || msg_lower.contains("cancelled")
                {
                    return false;
                }

                let is_tls_cert_error =
                    (domain == "g-tls-error-quark" && code == 2) || msg_lower.contains("certificate");
                let is_http =
                    failing_uri.starts_with("http://") || failing_uri.starts_with("https://");

                if is_http && !is_tls_cert_error {
                    let now = Instant::now();
                    let should_retry = {
                        let mut guard = load_retry.borrow_mut();
                        match *guard {
                            Some((ref prev_uri, prev_time))
                                if prev_uri == failing_uri
                                    && now.duration_since(prev_time).as_secs() < 8 =>
                            {
                                *guard = None;
                                false
                            }
                            _ => {
                                *guard = Some((failing_uri.to_string(), now));
                                true
                            }
                        }
                    };
                    if should_retry {
                        if !is_private {
                            log::info!(
                                "Auto-retrying transient load failure for '{failing_uri}': {error} ({domain}:{code})"
                            );
                        }
                        let view_retry = view.clone();
                        let uri_retry = failing_uri.to_string();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(60),
                            move || {
                                view_retry.load_uri(&uri_retry);
                            },
                        );
                        return true;
                    }
                }

                if is_private {
                    log::warn!("Load failed in private tab: {error} ({domain}:{code})");
                } else {
                    log::warn!("Load failed for '{failing_uri}': {error} ({domain}:{code})");
                }
                page.set_loading(false);
                let html = crate::browser::error_page::render_error_page(failing_uri, error);
                err_pend_fail.set(true);
                view.load_alternate_html(&html, failing_uri, None);
                true
            }
        ));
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

    fn is_start_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| BrowserEngine::logical_url(&uri) == START_URL)
            .unwrap_or(false)
    }

    fn is_settings_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| BrowserEngine::logical_url(&uri) == SETTINGS_URL)
            .unwrap_or(false)
    }

    fn is_trackers_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| {
                let logical = BrowserEngine::logical_url(&uri);
                logical == TRACKERS_URL || logical == PRIVACY_URL
            })
            .unwrap_or(false)
    }

    fn resolve_web_title(title: Option<&str>, uri: Option<&str>) -> Option<String> {
        title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .or_else(|| {
                uri.map(Self::display_title_for_url)
                    .filter(|t| !t.is_empty())
            })
    }

    fn sync_title(page: &adw::TabPage, view: &WebView) {
        if Self::is_start_page(view) {
            page.set_title(crate::i18n::tr("tab.startpage_title"));
            return;
        }
        if Self::is_settings_page(view) {
            page.set_title(crate::i18n::tr("tab.settings_title"));
            return;
        }
        if Self::is_trackers_page(view) {
            page.set_title(crate::i18n::tr("tab.trackers_title"));
            return;
        }
        if view.uri().as_deref() == Some("about:blank") {
            return;
        }
        let title_str = view.title().map(|t| t.to_string());
        let uri_str = view.uri().map(|u| u.to_string());
        if let Some(title) = Self::resolve_web_title(title_str.as_deref(), uri_str.as_deref()) {
            page.set_title(&title);
        }
    }

    fn sync_icon(page: &adw::TabPage, view: &WebView, is_private: bool) {
        if view.uri().as_deref() == Some("about:blank") && page.icon().is_some() {
            return;
        }
        if let Some(texture) = view.favicon() {
            page.set_icon(Some(&texture));
            if !is_private {
                if let Some(uri) = view.uri() {
                    let domain = crate::browser::favicon::FaviconManager::extract_domain(&uri);
                    crate::browser::favicon::FaviconManager::global()
                        .save_texture(&domain, &texture);
                }
            }
        } else if Self::is_start_page(view) {
            page.set_icon(Some(&ThemedIcon::new("go-home-symbolic")));
        } else if Self::is_settings_page(view) {
            page.set_icon(Some(&ThemedIcon::new("preferences-system-symbolic")));
        } else if Self::is_trackers_page(view) {
            page.set_icon(Some(&ThemedIcon::new("security-high-symbolic")));
        } else {
            page.set_icon(Some(&ThemedIcon::new("web-browser-symbolic")));
        }
    }

    fn sync_audio_indicator(page: &adw::TabPage, view: &WebView) {
        // Internal take:// pages never produce sound
        if Self::is_start_page(view) || Self::is_settings_page(view) || Self::is_trackers_page(view)
        {
            page.set_indicator_icon(None::<&ThemedIcon>);
            page.set_indicator_activatable(false);
            return;
        }

        let is_playing = view.is_playing_audio();
        let is_muted = view.is_muted();

        let icon_name = if is_playing {
            if is_muted {
                Some("audio-volume-muted-symbolic")
            } else {
                Some("audio-volume-high-symbolic")
            }
        } else {
            None
        };

        match icon_name {
            Some(name) => {
                page.set_indicator_icon(Some(&ThemedIcon::new(name)));
                page.set_indicator_activatable(true);
            }
            None => {
                page.set_indicator_icon(None::<&ThemedIcon>);
                page.set_indicator_activatable(false);
            }
        }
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

    pub fn should_apply_letterboxing(
        letterboxing_enabled: bool,
        fp_disabled: bool,
        url: &str,
    ) -> bool {
        letterboxing_enabled && !fp_disabled && !BrowserEngine::is_internal_uri(url)
    }

    pub fn compute_letterbox_margins(avail_w: i32, avail_h: i32) -> (i32, i32, i32, i32) {
        if avail_w < 400 || avail_h < 300 {
            return (0, 0, 0, 0);
        }
        let target_w = (avail_w / 200) * 200;
        let target_h = (avail_h / 100) * 100;
        let dx = (avail_w - target_w).max(0);
        let dy = (avail_h - target_h).max(0);
        (dx / 2, dx - dx / 2, dy / 2, dy - dy / 2)
    }

    pub fn apply_letterboxing_for_url(&self, url: &str, enabled: bool, avail_w: i32, avail_h: i32) {
        let active = Self::should_apply_letterboxing(enabled, false, url);
        let (ms, me, mt, mb) = if active {
            Self::compute_letterbox_margins(avail_w, avail_h)
        } else {
            (0, 0, 0, 0)
        };
        if let Some(ref view) = *self.web_view.borrow() {
            if view.margin_start() != ms {
                view.set_margin_start(ms);
            }
            if view.margin_end() != me {
                view.set_margin_end(me);
            }
            if view.margin_top() != mt {
                view.set_margin_top(mt);
            }
            if view.margin_bottom() != mb {
                view.set_margin_bottom(mb);
            }
        }
        let wants_class = active && (ms > 0 || me > 0 || mt > 0 || mb > 0);
        let has_class = self.container.has_css_class("take-letterbox-container");
        if wants_class && !has_class {
            self.container.add_css_class("take-letterbox-container");
        } else if !wants_class && has_class {
            self.container.remove_css_class("take-letterbox-container");
        }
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
                SETTINGS_URL => {
                    self.page.set_title(crate::i18n::tr("tab.settings_title"));
                    self.page
                        .set_icon(Some(&ThemedIcon::new("preferences-system-symbolic")));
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
    pub(crate) fn is_raw_text_or_json_mime(mime: &str) -> bool {
        let base = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        base == "text/plain" || base == "application/json" || base.ends_with("+json")
    }

    pub(crate) fn apply_raw_document_theme(view: &WebView, is_dark: bool) {
        let mime = view
            .main_resource()
            .and_then(|r| r.response())
            .and_then(|resp| resp.mime_type());
        if !mime.as_deref().is_some_and(Self::is_raw_text_or_json_mime) {
            return;
        }
        let raw_js = if is_dark {
            "(() => { if (document.styleSheets && document.styleSheets.length > 0) return; document.documentElement.style.colorScheme = 'dark'; document.documentElement.style.color = '#e6edf3'; if (document.body) document.body.style.color = '#e6edf3'; })();"
        } else {
            "(() => { if (document.styleSheets && document.styleSheets.length > 0) return; document.documentElement.style.colorScheme = ''; document.documentElement.style.color = ''; if (document.body) document.body.style.color = ''; })();"
        };
        view.evaluate_javascript(
            raw_js,
            None,
            Some(crate::browser::engine::IPC_WORLD),
            None::<&gtk4::gio::Cancellable>,
            |_| {},
        );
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
            BrowserTab::display_title_for_url("take://settings"),
            crate::i18n::tr("tab.settings_title")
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
