use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use webkit6::prelude::*;
use webkit6::WebView;

/// Duration of inactivity before a background tab enters Light/Warm Suspend (3 minutes).
pub const INACTIVE_TIMEOUT: Duration = Duration::from_secs(180);
/// Duration after entering Suspend before a background tab enters Deep Hibernation / Discard (15 minutes).
pub const HIBERNATION_TIMEOUT: Duration = Duration::from_secs(900);
/// Accelerated hibernation timeout under low memory or with many background tabs (5 minutes).
pub const FAST_HIBERNATION_TIMEOUT: Duration = Duration::from_secs(300);
/// Periodic interval for checking tab activity and host memory.
pub const POLL_INTERVAL_SECONDS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabSuspensionState {
    Active,
    LightSuspended,
    ParkedInPageCache {
        saved_url: String,
    },
    Hibernated {
        saved_url: String,
        scroll_x: i64,
        scroll_y: i64,
    },
}

struct TrackedTab {
    view: glib::WeakRef<WebView>,
    last_active: Instant,
    last_suspended: Option<Instant>,
    discard_cooldown_until: Option<Instant>,
    is_background: bool,
    state: TabSuspensionState,
    was_muted_by_manager: bool,
}

impl TrackedTab {
    pub fn is_suspended(&self) -> bool {
        matches!(
            self.state,
            TabSuspensionState::LightSuspended
                | TabSuspensionState::ParkedInPageCache { .. }
                | TabSuspensionState::Hibernated { .. }
        )
    }

    #[allow(dead_code)]
    pub fn is_hibernated(&self) -> bool {
        matches!(
            self.state,
            TabSuspensionState::ParkedInPageCache { .. } | TabSuspensionState::Hibernated { .. }
        )
    }
}

pub type LowMemoryCallback = Rc<dyn Fn(bool)>;
pub type DiscardTabCallback = Rc<dyn Fn(u64) -> bool>;
pub type TickCallback = Rc<dyn Fn()>;

pub struct MemoryManager {
    tabs: Rc<RefCell<HashMap<u64, TrackedTab>>>,
    active_tab: Rc<RefCell<Option<u64>>>,
    timer_source: RefCell<Option<glib::SourceId>>,
    low_memory_mode: std::cell::Cell<bool>,
    proc_poll_inflight: std::cell::Cell<bool>,
    low_mem_callback: RefCell<Option<LowMemoryCallback>>,
    discard_callback: RefCell<Option<DiscardTabCallback>>,
    tick_callback: RefCell<Option<TickCallback>>,
}

impl MemoryManager {
    /// Creates and initializes the MemoryManager with an automatic background polling loop.
    pub fn new() -> Rc<Self> {
        let tabs = Rc::new(RefCell::new(HashMap::new()));
        let active_tab = Rc::new(RefCell::new(None));

        let mgr = Rc::new(Self {
            tabs,
            active_tab,
            timer_source: RefCell::new(None),
            low_memory_mode: std::cell::Cell::new(false),
            proc_poll_inflight: std::cell::Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        });

        mgr.start_timer();
        mgr
    }

    /// Starts the GLib periodic timer on the main loop.
    fn start_timer(self: &Rc<Self>) {
        let weak_mgr = Rc::downgrade(self);
        let source_id = glib::timeout_add_seconds_local(POLL_INTERVAL_SECONDS, move || {
            if let Some(mgr) = weak_mgr.upgrade() {
                mgr.check_inactive_tabs();
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
        *self.timer_source.borrow_mut() = Some(source_id);
    }

    /// Marks the previous active tab as background if it differs from `new_active_id`,
    /// keeping `active_tab` synchronized across both registration and tab switches.
    fn transition_previous_active_to_background(
        tabs: &mut HashMap<u64, TrackedTab>,
        active_tab: &RefCell<Option<u64>>,
        new_active_id: u64,
        now: Instant,
    ) {
        let mut active = active_tab.borrow_mut();
        if let Some(prev_id) = *active {
            if prev_id != new_active_id {
                if let Some(prev_tab) = tabs.get_mut(&prev_id) {
                    prev_tab.is_background = true;
                    prev_tab.last_active = now;
                }
            }
        }
        *active = Some(new_active_id);
    }

    /// Registers a newly opened tab.
    pub fn register_tab(&self, id: u64, view: &WebView, is_active: bool) {
        let now = Instant::now();
        let mut tabs = self.tabs.borrow_mut();
        tabs.insert(
            id,
            TrackedTab {
                view: view.downgrade(),
                last_active: now,
                last_suspended: None,
                is_background: !is_active,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );

        if is_active {
            Self::transition_previous_active_to_background(&mut tabs, &self.active_tab, id, now);
        }

        log::debug!(
            "MemoryManager: Registered tab id={} (active={})",
            id,
            is_active
        );
    }

    /// Unregisters a closed tab.
    pub fn unregister_tab(&self, id: u64) {
        let mut tabs = self.tabs.borrow_mut();
        tabs.remove(&id);
        let mut active = self.active_tab.borrow_mut();
        if *active == Some(id) {
            *active = None;
        }
        log::debug!("MemoryManager: Unregistered tab id={}", id);
    }

    /// Called when the user switches to tab `id`.
    pub fn switch_to_tab(&self, id: u64) {
        let now = Instant::now();

        // 1. Mark previous active tab as background and extract resume state if needed
        let to_resume = {
            let mut tabs = self.tabs.borrow_mut();
            Self::transition_previous_active_to_background(&mut tabs, &self.active_tab, id, now);

            // 2. Wake up new active tab
            if let Some(current_tab) = tabs.get_mut(&id) {
                current_tab.is_background = false;
                current_tab.last_active = now;
                current_tab.discard_cooldown_until = None;

                if current_tab.is_suspended() {
                    let view = current_tab.view.upgrade();
                    let prev_state =
                        std::mem::replace(&mut current_tab.state, TabSuspensionState::Active);
                    let was_muted = std::mem::take(&mut current_tab.was_muted_by_manager);
                    current_tab.last_suspended = None;
                    Some((view, prev_state, was_muted))
                } else {
                    None
                }
            } else {
                None
            }
        };

        // Perform GTK and WebKit operations strictly outside self.tabs.borrow_mut().
        if let Some((Some(view), prev_state, was_muted)) = to_resume {
            Self::apply_resume(&view, id, prev_state, was_muted);
        }
    }

    pub fn set_low_memory_mode(&self, low: bool) {
        self.low_memory_mode.set(low);
        if let Some(cb) = self.low_mem_callback.borrow().as_ref() {
            cb(low);
        }
        log::info!("MemoryManager: low_memory_mode set to {low}");
    }

    pub fn set_on_low_memory_mode_changed<F: Fn(bool) + 'static>(&self, f: F) {
        *self.low_mem_callback.borrow_mut() = Some(Rc::new(f));
    }

    pub fn set_on_discard_tab<F: Fn(u64) -> bool + 'static>(&self, f: F) {
        *self.discard_callback.borrow_mut() = Some(Rc::new(f));
    }

    pub fn set_on_tick<F: Fn() + 'static>(&self, f: F) {
        *self.tick_callback.borrow_mut() = Some(Rc::new(f));
    }

    pub fn is_low_memory_mode(&self) -> bool {
        self.low_memory_mode.get()
    }

    pub fn effective_timeout(&self, bg_count: usize) -> Duration {
        if let Ok(s) = std::env::var("TAKEWEB_SUSPEND_TIMEOUT_SECS") {
            if let Ok(secs) = s.parse::<u64>() {
                return Duration::from_secs(secs);
            }
        }
        if self.low_memory_mode.get() || bg_count > 6 {
            Duration::from_secs(60)
        } else {
            INACTIVE_TIMEOUT
        }
    }

    pub fn effective_hibernation_timeout(&self, bg_count: usize) -> Duration {
        if let Ok(s) = std::env::var("TAKEWEB_HIBERNATE_TIMEOUT_SECS") {
            if let Ok(secs) = s.parse::<u64>() {
                return Duration::from_secs(secs);
            }
        }
        if self.low_memory_mode.get() || bg_count > 6 {
            FAST_HIBERNATION_TIMEOUT
        } else {
            HIBERNATION_TIMEOUT
        }
    }

    /// Checks all background tabs and advances them through the lifecycle:
    /// Active -> Light Suspended -> Deep Hibernation (Tab Discarded).
    pub fn check_inactive_tabs(self: &Rc<Self>) {
        // Offload /proc tree & meminfo scanning off the GTK main thread.
        if !self.proc_poll_inflight.replace(true) {
            let live_tabs = self
                .tabs
                .borrow()
                .values()
                .filter(|t| t.view.upgrade().is_some() && !t.is_hibernated())
                .count();
            let weak = Rc::downgrade(self);
            gtk4::glib::spawn_future_local(async move {
                let res = gtk4::gio::spawn_blocking(move || {
                    let (wp_count, wp_rss_mb) =
                        crate::browser::performance::measure_child_web_process_stats();
                    let mem_ratio = crate::browser::performance::detect_meminfo_ratio();
                    (wp_count, wp_rss_mb, mem_ratio)
                })
                .await;

                if let Some(mgr) = weak.upgrade() {
                    mgr.proc_poll_inflight.set(false);
                    if let Ok((wp_count, wp_rss_mb, mem_ratio)) = res {
                        let is_low = crate::browser::performance::evaluate_memory_pressure(
                            mgr.low_memory_mode.get(),
                            mem_ratio,
                            wp_count,
                            wp_rss_mb,
                            live_tabs,
                        );
                        if mgr.low_memory_mode.get() != is_low {
                            mgr.set_low_memory_mode(is_low);
                            log::info!(
                                "MemoryManager: Dynamic memory pressure update: low_memory={is_low} (ratio={:.2}, wp_count={wp_count}, wp_rss_mb={wp_rss_mb}, live_tabs={live_tabs})",
                                mem_ratio.unwrap_or(1.0)
                            );
                        }
                    }
                }
            });
        }

        let mut to_suspend: Vec<u64> = Vec::new();
        let mut to_park: Vec<u64> = Vec::new();
        let mut to_deep_discard: Vec<u64> = Vec::new();

        {
            let mut tabs = self.tabs.borrow_mut();
            let now = Instant::now();

            // Remove dead weak refs if any
            tabs.retain(|_, tab| tab.view.upgrade().is_some());

            let bg_count = tabs.values().filter(|t| t.is_background).count();
            let light_timeout = self.effective_timeout(bg_count);
            let hibernate_timeout = self.effective_hibernation_timeout(bg_count);

            for (id, tab) in tabs.iter_mut() {
                if !tab.is_background {
                    continue;
                }

                match tab.state {
                    TabSuspensionState::Active => {
                        if now.duration_since(tab.last_active) >= light_timeout {
                            to_suspend.push(*id);
                        }
                    }
                    TabSuspensionState::LightSuspended => {
                        let cooldown_ok =
                            tab.discard_cooldown_until.is_none_or(|until| now >= until);
                        let suspended_time = tab.last_suspended.unwrap_or(tab.last_active);
                        if self.low_memory_mode.get() {
                            if cooldown_ok
                                && now.duration_since(suspended_time) >= hibernate_timeout
                            {
                                to_deep_discard.push(*id);
                            }
                        } else {
                            let park_delay = (hibernate_timeout / 3).max(Duration::from_secs(1));
                            if now.duration_since(suspended_time) >= park_delay {
                                to_park.push(*id);
                            }
                        }
                    }
                    TabSuspensionState::ParkedInPageCache { .. } => {
                        let cooldown_ok =
                            tab.discard_cooldown_until.is_none_or(|until| now >= until);
                        if !cooldown_ok {
                            continue;
                        }
                        if self.low_memory_mode.get() {
                            to_deep_discard.push(*id);
                        } else {
                            let parked_time = tab.last_suspended.unwrap_or(tab.last_active);
                            let park_delay = (hibernate_timeout / 3).max(Duration::from_secs(1));
                            let discard_delay = hibernate_timeout
                                .saturating_sub(park_delay)
                                .max(Duration::from_secs(1));
                            if now.duration_since(parked_time) >= discard_delay {
                                to_deep_discard.push(*id);
                            }
                        }
                    }
                    TabSuspensionState::Hibernated { .. } => {}
                }
            }
        }

        // Process suspensions (LightSuspended)
        let mut suspend_actions = Vec::new();
        {
            let mut tabs = self.tabs.borrow_mut();
            for id in to_suspend {
                if let Some(tab) = tabs.get_mut(&id) {
                    if let Some(view) = tab.view.upgrade() {
                        if !view.is_playing_audio() {
                            let mute = if !view.is_muted() {
                                tab.was_muted_by_manager = true;
                                true
                            } else {
                                false
                            };
                            tab.state = TabSuspensionState::LightSuspended;
                            tab.last_suspended = Some(Instant::now());
                            suspend_actions.push((id, view, mute));
                        }
                    }
                }
            }
        }
        for (id, view, mute) in suspend_actions {
            if mute {
                view.set_is_muted(true);
            }
            let script = "try{document.querySelectorAll('video,audio').forEach(e=>{if(!e.paused){e.dataset.__mem_paused='1';e.pause();}})}catch(e){};";
            view.evaluate_javascript(script, None, None, None::<&gtk4::gio::Cancellable>, |_| {});
            crate::browser::performance::trim_process_memory();
            log::info!("MemoryManager: Tab id={id} inactive -> Light Suspended");
        }

        // Process warm hibernation into WebKit PageCache
        let mut park_actions = Vec::new();
        for id in to_park {
            let view_and_uri = {
                let tabs = self.tabs.borrow();
                tabs.get(&id).and_then(|t| {
                    let view = t.view.upgrade()?;
                    let uri = view.uri()?.to_string();
                    if uri.starts_with("take://")
                        || uri == "about:blank"
                        || uri.is_empty()
                        || view.is_playing_audio()
                    {
                        None
                    } else {
                        Some((view, uri))
                    }
                })
            };

            if let Some((view, uri_str)) = view_and_uri {
                {
                    let mut tabs = self.tabs.borrow_mut();
                    if let Some(tab) = tabs.get_mut(&id) {
                        tab.state = TabSuspensionState::ParkedInPageCache {
                            saved_url: uri_str.clone(),
                        };
                        tab.last_suspended = Some(Instant::now());
                    }
                }
                park_actions.push((id, view, uri_str));
            }
        }
        for (id, view, _uri_str) in park_actions {
            let script = "try{document.querySelectorAll('video,audio').forEach(e=>{if(!e.paused){e.dataset.__mem_paused='1';e.pause();}})}catch(e){};";
            view.evaluate_javascript(script, None, None, None::<&gtk4::gio::Cancellable>, |_| {});
            crate::browser::performance::trim_process_memory();
            log::debug!("MemoryManager: Tab id={id} staged for deep hibernation");
        }

        // Process deep discards under memory pressure
        for id in to_deep_discard {
            let view_and_uri = {
                let tabs = self.tabs.borrow();
                tabs.get(&id).and_then(|t| {
                    let view = t.view.upgrade()?;
                    let uri = view.uri()?.to_string();
                    if uri.starts_with("take://")
                        || uri == "about:blank"
                        || uri.is_empty()
                        || view.is_playing_audio()
                    {
                        None
                    } else {
                        Some((view, uri))
                    }
                })
            };

            if let Some((view, uri_str)) = view_and_uri {
                let discarded =
                    Self::hibernate_tab_internal(id, &view, &uri_str, &self.discard_callback);
                let mut tabs = self.tabs.borrow_mut();
                if let Some(tab) = tabs.get_mut(&id) {
                    if discarded {
                        tab.discard_cooldown_until = None;
                        tab.state = TabSuspensionState::Hibernated {
                            saved_url: uri_str.clone(),
                            scroll_x: 0,
                            scroll_y: 0,
                        };
                    } else {
                        tab.discard_cooldown_until = Some(Instant::now() + Duration::from_secs(60));
                    }
                }
            }
        }

        if let Some(ref cb) = *self.tick_callback.borrow() {
            cb();
        }
    }

    /// Suspends a list of specific tab IDs (e.g. when switching between private and normal browsing modes).
    /// Marks them as background tabs and applies Warm Sleep (LightSuspended) immediately,
    /// pausing media, muting, and reclaiming heap memory.
    pub fn suspend_tabs_by_ids(&self, ids: &[u64]) {
        let mut to_suspend_views = Vec::new();
        {
            let mut tabs = self.tabs.borrow_mut();
            for &id in ids {
                if let Some(tab) = tabs.get_mut(&id) {
                    tab.is_background = true;
                    if tab.state == TabSuspensionState::Active {
                        if let Some(view) = tab.view.upgrade() {
                            let mute = if !view.is_muted() {
                                tab.was_muted_by_manager = true;
                                true
                            } else {
                                false
                            };
                            tab.state = TabSuspensionState::LightSuspended;
                            tab.last_suspended = Some(Instant::now());
                            to_suspend_views.push((id, view, mute));
                        }
                    }
                }
            }
        }

        for (id, view, mute) in to_suspend_views {
            if mute {
                view.set_is_muted(true);
            }
            let script = "try{document.querySelectorAll('video,audio').forEach(e=>{if(!e.paused){e.dataset.__mem_paused='1';e.pause();}})}catch(e){};";
            view.evaluate_javascript(script, None, None, None::<&gtk4::gio::Cancellable>, |_| {});
            log::info!("MemoryManager: Tab id={id} inactive -> Light Suspended");
        }

        // Defer memory trimming so it doesn't block UI animations
        glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
            crate::browser::performance::trim_process_memory();
        });
    }

    /// Deep Hibernation: triggers complete Tab Discarding (unparenting and dropping the WebView).
    /// This causes the corresponding WebKitWebProcess child process to terminate, reducing RAM to 0 MB.
    /// Immediately calls glibc malloc_trim to return free memory arenas back to Linux.
    fn hibernate_tab_internal(
        id: u64,
        view: &WebView,
        _uri_str: &str,
        discard_cb: &RefCell<Option<DiscardTabCallback>>,
    ) -> bool {
        let cb = discard_cb.borrow().clone();
        let ok = match cb {
            Some(cb) => cb(id),
            None => {
                view.load_uri("about:blank");
                true
            }
        };
        if ok {
            crate::browser::performance::trim_process_memory();
            log::debug!("MemoryManager: Tab id={id} -> Deep Hibernation (Tab Discarded)");
        }
        ok
    }

    /// Resumes rendering and restores hibernated content or unfreezes light-suspended state.
    /// Runs strictly outside self.tabs.borrow_mut() to prevent reentrancy panics.
    fn apply_resume(view: &WebView, id: u64, prev_state: TabSuspensionState, was_muted: bool) {
        view.set_visible(true);
        view.queue_draw();

        if was_muted {
            view.set_is_muted(false);
        }

        match prev_state {
            TabSuspensionState::ParkedInPageCache { .. } => {
                log::debug!(
                    "MemoryManager: Instantly resuming tab id={id} from sleep without reload"
                );
                let script = "try{document.querySelectorAll('video,audio').forEach(e=>{if(e.dataset.__mem_paused==='1'){delete e.dataset.__mem_paused;e.play().catch(()=>{});}});window.dispatchEvent(new Event('resize'));}catch(e){}";
                view.evaluate_javascript(
                    script,
                    None,
                    None,
                    None::<&gtk4::gio::Cancellable>,
                    |_| {},
                );
            }
            TabSuspensionState::Hibernated {
                saved_url,
                scroll_x,
                scroll_y,
            } => {
                log::debug!("MemoryManager: Restoring hibernated tab id={id}");
                view.load_uri(&saved_url);
                if scroll_x > 0 || scroll_y > 0 {
                    let js = format!("window.scrollTo({scroll_x}, {scroll_y});");
                    let sig_id: Rc<std::cell::Cell<Option<glib::SignalHandlerId>>> =
                        Rc::new(std::cell::Cell::new(None));
                    let sig_id_cb = sig_id.clone();
                    let handler = view.connect_load_changed(move |v, event| {
                        if event == webkit6::LoadEvent::Finished {
                            v.evaluate_javascript(
                                &js,
                                None,
                                None,
                                None::<&gtk4::gio::Cancellable>,
                                |_| {},
                            );
                            if let Some(id) = sig_id_cb.take() {
                                v.disconnect(id);
                            }
                        }
                    });
                    sig_id.set(Some(handler));
                }
            }
            TabSuspensionState::LightSuspended => {
                let script = "try{document.querySelectorAll('video,audio').forEach(e=>{if(e.dataset.__mem_paused==='1'){delete e.dataset.__mem_paused;e.play().catch(()=>{});}});window.dispatchEvent(new Event('resize'));}catch(e){}";
                view.evaluate_javascript(
                    script,
                    None,
                    None,
                    None::<&gtk4::gio::Cancellable>,
                    |_| {},
                );
                log::debug!("MemoryManager: Tab id={id} resumed from Light Suspend");
            }
            TabSuspensionState::Active => {}
        }
    }

    /// Suspends all background tabs immediately.
    #[allow(dead_code)]
    pub fn suspend_all_background(&self) {
        let bg_ids: Vec<u64> = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .filter(|(_, t)| t.is_background && t.state == TabSuspensionState::Active)
                .map(|(&id, _)| id)
                .collect()
        };
        self.suspend_tabs_by_ids(&bg_ids);
    }

    /// Resumes all suspended and hibernated tabs.
    #[allow(dead_code)]
    pub fn resume_all(&self) {
        let to_resume: Vec<(u64, glib::WeakRef<WebView>, TabSuspensionState, bool)> = {
            let mut tabs = self.tabs.borrow_mut();
            tabs.iter_mut()
                .filter(|(_, tab)| tab.is_suspended())
                .map(|(&id, tab)| {
                    let view = tab.view.clone();
                    let prev_state = std::mem::replace(&mut tab.state, TabSuspensionState::Active);
                    let was_muted = std::mem::take(&mut tab.was_muted_by_manager);
                    tab.last_suspended = None;
                    (id, view, prev_state, was_muted)
                })
                .collect()
        };

        for (id, view_weak, prev_state, was_muted) in to_resume {
            if let Some(view) = view_weak.upgrade() {
                Self::apply_resume(&view, id, prev_state, was_muted);
            }
        }
    }

    /// Returns list of tab IDs that are currently suspended or hibernated.
    #[allow(dead_code)]
    pub fn suspended_tab_ids(&self) -> Vec<u64> {
        self.tabs
            .borrow()
            .iter()
            .filter(|(_, tab)| tab.is_suspended())
            .map(|(id, _)| *id)
            .collect()
    }

    #[allow(dead_code)]
    pub fn is_tab_suspended(&self, id: u64) -> bool {
        self.tabs
            .borrow()
            .get(&id)
            .map(|t| t.is_suspended())
            .unwrap_or(false)
    }

    #[allow(dead_code)]
    pub fn is_tab_hibernated(&self, id: u64) -> bool {
        self.tabs
            .borrow()
            .get(&id)
            .map(|t| t.is_hibernated())
            .unwrap_or(false)
    }

    #[allow(dead_code)]
    pub fn tab_count(&self) -> usize {
        self.tabs.borrow().len()
    }

    #[allow(dead_code)]
    pub fn suspended_count(&self) -> usize {
        self.tabs
            .borrow()
            .values()
            .filter(|t| t.is_suspended())
            .count()
    }

    #[allow(dead_code)]
    pub fn hibernated_count(&self) -> usize {
        self.tabs
            .borrow()
            .values()
            .filter(|t| t.is_hibernated())
            .count()
    }

    #[allow(dead_code)]
    pub fn active_tab_id(&self) -> Option<u64> {
        *self.active_tab.borrow()
    }

    /// Reset auto-mute state if user explicitly mutes/unmutes tab.
    pub fn on_user_muted_toggle(&self, id: u64) {
        let mut tabs = self.tabs.borrow_mut();
        if let Some(tab) = tabs.get_mut(&id) {
            tab.was_muted_by_manager = false;
        }
    }
}

impl Drop for MemoryManager {
    fn drop(&mut self) {
        if let Some(source_id) = self.timer_source.borrow_mut().take() {
            source_id.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inactivity_duration_constants() {
        assert_eq!(INACTIVE_TIMEOUT, Duration::from_secs(180));
        assert_eq!(HIBERNATION_TIMEOUT, Duration::from_secs(900));
        assert_eq!(FAST_HIBERNATION_TIMEOUT, Duration::from_secs(300));
    }

    #[test]
    fn test_effective_timeout() {
        let tabs = Rc::new(RefCell::new(HashMap::new()));
        let active_tab = Rc::new(RefCell::new(None));
        let mgr = MemoryManager {
            tabs,
            active_tab,
            timer_source: RefCell::new(None),
            low_memory_mode: std::cell::Cell::new(false),
            proc_poll_inflight: std::cell::Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        };

        // Normal mode with <= 6 tabs: 180s
        assert_eq!(mgr.effective_timeout(2), Duration::from_secs(180));
        assert_eq!(mgr.effective_timeout(6), Duration::from_secs(180));

        // Normal mode with > 6 tabs: 60s
        assert_eq!(mgr.effective_timeout(7), Duration::from_secs(60));

        // Low memory mode: always 60s
        mgr.set_low_memory_mode(true);
        assert!(mgr.is_low_memory_mode());
        assert_eq!(mgr.effective_timeout(1), Duration::from_secs(60));
        assert_eq!(mgr.effective_timeout(6), Duration::from_secs(60));
    }

    #[test]
    fn test_effective_hibernation_timeout() {
        let tabs = Rc::new(RefCell::new(HashMap::new()));
        let active_tab = Rc::new(RefCell::new(None));
        let mgr = MemoryManager {
            tabs,
            active_tab,
            timer_source: RefCell::new(None),
            low_memory_mode: std::cell::Cell::new(false),
            proc_poll_inflight: std::cell::Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        };

        // Normal mode with <= 6 tabs: 900s
        assert_eq!(
            mgr.effective_hibernation_timeout(2),
            Duration::from_secs(900)
        );
        assert_eq!(
            mgr.effective_hibernation_timeout(6),
            Duration::from_secs(900)
        );

        // Normal mode with > 6 tabs: 300s
        assert_eq!(
            mgr.effective_hibernation_timeout(7),
            Duration::from_secs(300)
        );

        // Low memory mode: always 300s
        mgr.set_low_memory_mode(true);
        assert_eq!(
            mgr.effective_hibernation_timeout(1),
            Duration::from_secs(300)
        );
        assert_eq!(
            mgr.effective_hibernation_timeout(6),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn test_tab_suspension_state_predicates() {
        let tab_active = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            last_suspended: None,
            is_background: false,
            state: TabSuspensionState::Active,
            was_muted_by_manager: false,
            discard_cooldown_until: None,
        };
        assert!(!tab_active.is_suspended());
        assert!(!tab_active.is_hibernated());

        let tab_light = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            last_suspended: Some(Instant::now()),
            is_background: true,
            state: TabSuspensionState::LightSuspended,
            was_muted_by_manager: true,
            discard_cooldown_until: None,
        };
        assert!(tab_light.is_suspended());
        assert!(!tab_light.is_hibernated());

        let tab_parked = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            last_suspended: Some(Instant::now()),
            is_background: true,
            state: TabSuspensionState::ParkedInPageCache {
                saved_url: "https://example.com".into(),
            },
            was_muted_by_manager: true,
            discard_cooldown_until: None,
        };
        assert!(tab_parked.is_suspended());
        assert!(tab_parked.is_hibernated());

        let tab_hibernated = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            last_suspended: Some(Instant::now()),
            is_background: true,
            state: TabSuspensionState::Hibernated {
                saved_url: "https://example.com".into(),
                scroll_x: 0,
                scroll_y: 100,
            },
            was_muted_by_manager: true,
            discard_cooldown_until: None,
        };
        assert!(tab_hibernated.is_suspended());
        assert!(tab_hibernated.is_hibernated());
    }

    #[test]
    fn test_suspend_tabs_by_ids() {
        let tabs = Rc::new(RefCell::new(HashMap::new()));
        tabs.borrow_mut().insert(
            1,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                last_suspended: None,
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );
        tabs.borrow_mut().insert(
            2,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                last_suspended: None,
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );

        let mgr = MemoryManager {
            tabs: Rc::clone(&tabs),
            active_tab: Rc::new(RefCell::new(Some(1))),
            timer_source: RefCell::new(None),
            low_memory_mode: std::cell::Cell::new(false),
            proc_poll_inflight: std::cell::Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        };

        // Suspend tab 2 by ID
        mgr.suspend_tabs_by_ids(&[2]);

        let locked = tabs.borrow();
        assert!(!locked.get(&1).unwrap().is_background);
        assert!(locked.get(&2).unwrap().is_background);
    }

    #[test]
    fn test_discard_tab_callback_contract() {
        let tabs = Rc::new(RefCell::new(HashMap::new()));
        let mgr = MemoryManager {
            tabs,
            active_tab: Rc::new(RefCell::new(Some(1))),
            timer_source: RefCell::new(None),
            low_memory_mode: std::cell::Cell::new(false),
            proc_poll_inflight: std::cell::Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        };

        let called_ids = Rc::new(RefCell::new(Vec::new()));
        let called_ids_clone = Rc::clone(&called_ids);
        mgr.set_on_discard_tab(move |id| {
            called_ids_clone.borrow_mut().push(id);
            id == 42
        });

        let cb = mgr.discard_callback.borrow().clone().unwrap();
        assert!(cb(42));
        assert!(!cb(99));
        assert_eq!(*called_ids.borrow(), vec![42, 99]);
    }

    #[test]
    fn test_transition_previous_active_to_background() {
        let mut tabs = HashMap::new();
        tabs.insert(
            1,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                last_suspended: None,
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );
        tabs.insert(
            2,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                last_suspended: None,
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );

        let active_tab = RefCell::new(Some(1));
        MemoryManager::transition_previous_active_to_background(
            &mut tabs,
            &active_tab,
            2,
            Instant::now(),
        );

        assert!(tabs.get(&1).unwrap().is_background);
        assert!(!tabs.get(&2).unwrap().is_background);
        assert_eq!(*active_tab.borrow(), Some(2));
    }
}
