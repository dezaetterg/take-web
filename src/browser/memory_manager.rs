use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use webkit6::prelude::*;
use webkit6::WebView;

/// Default duration of background inactivity before a tab is hibernated (15 minutes).
pub const HIBERNATION_TIMEOUT: Duration = Duration::from_secs(900);
/// Accelerated hibernation timeout cap under low memory or with many background tabs (5 minutes).
pub const FAST_HIBERNATION_TIMEOUT: Duration = Duration::from_secs(300);
/// Periodic interval for checking tab activity and host memory.
pub const POLL_INTERVAL_SECONDS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabSuspensionState {
    Active,
    Hibernated { saved_url: String },
}

struct TrackedTab {
    view: glib::WeakRef<WebView>,
    last_active: Instant,
    discard_cooldown_until: Option<Instant>,
    is_background: bool,
    state: TabSuspensionState,
    was_muted_by_manager: bool,
}

impl TrackedTab {
    #[allow(dead_code)]
    pub fn is_hibernated(&self) -> bool {
        matches!(self.state, TabSuspensionState::Hibernated { .. })
    }
}

pub type LowMemoryCallback = Rc<dyn Fn(bool)>;
pub type DiscardTabCallback = Rc<dyn Fn(u64) -> bool>;
pub type TickCallback = Rc<dyn Fn()>;

pub struct MemoryManager {
    tabs: Rc<RefCell<HashMap<u64, TrackedTab>>>,
    active_tab: Rc<RefCell<Option<u64>>>,
    timer_source: RefCell<Option<glib::SourceId>>,
    low_memory_mode: Cell<bool>,
    sleep_enabled: Cell<bool>,
    sleep_timeout_secs: Cell<u64>,
    proc_poll_inflight: Cell<bool>,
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
            low_memory_mode: Cell::new(false),
            sleep_enabled: Cell::new(true),
            sleep_timeout_secs: Cell::new(HIBERNATION_TIMEOUT.as_secs()),
            proc_poll_inflight: Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        });

        mgr.start_timer();
        mgr
    }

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

    pub fn register_tab(&self, id: u64, view: &WebView, is_active: bool) {
        let now = Instant::now();
        let mut tabs = self.tabs.borrow_mut();
        tabs.insert(
            id,
            TrackedTab {
                view: view.downgrade(),
                last_active: now,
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

    pub fn unregister_tab(&self, id: u64) {
        let mut tabs = self.tabs.borrow_mut();
        tabs.remove(&id);
        let mut active = self.active_tab.borrow_mut();
        if *active == Some(id) {
            *active = None;
        }
        log::debug!("MemoryManager: Unregistered tab id={}", id);
    }

    pub fn switch_to_tab(&self, id: u64) {
        let now = Instant::now();

        let to_resume = {
            let mut tabs = self.tabs.borrow_mut();
            Self::transition_previous_active_to_background(&mut tabs, &self.active_tab, id, now);

            if let Some(current_tab) = tabs.get_mut(&id) {
                current_tab.is_background = false;
                current_tab.last_active = now;
                current_tab.discard_cooldown_until = None;

                let was_muted = std::mem::take(&mut current_tab.was_muted_by_manager);
                if current_tab.is_hibernated() || was_muted {
                    let view = current_tab.view.upgrade();
                    let prev_state =
                        std::mem::replace(&mut current_tab.state, TabSuspensionState::Active);
                    Some((view, prev_state, was_muted))
                } else {
                    None
                }
            } else {
                None
            }
        };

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

    pub fn set_sleep_enabled(&self, enabled: bool) {
        self.sleep_enabled.set(enabled);
    }

    pub fn is_sleep_enabled(&self) -> bool {
        self.sleep_enabled.get()
    }

    pub fn set_sleep_timeout_secs(&self, secs: u64) {
        self.sleep_timeout_secs.set(secs.clamp(60, 86_400));
    }

    #[allow(dead_code)]
    pub fn sleep_timeout_secs(&self) -> u64 {
        self.sleep_timeout_secs.get()
    }

    pub fn effective_hibernation_timeout(&self, bg_count: usize) -> Duration {
        if let Ok(s) = std::env::var("TAKEWEB_HIBERNATE_TIMEOUT_SECS") {
            if let Ok(secs) = s.parse::<u64>() {
                return Duration::from_secs(secs);
            }
        }
        let base = Duration::from_secs(self.sleep_timeout_secs.get().max(60));
        if self.low_memory_mode.get() || bg_count > 6 {
            base.min(FAST_HIBERNATION_TIMEOUT)
        } else {
            base
        }
    }

    /// Polls host memory pressure off-thread and hibernates inactive background tabs
    /// directly via tab discarding.
    pub fn check_inactive_tabs(self: &Rc<Self>) {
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

        if self.sleep_enabled.get() {
            let mut to_deep_discard: Vec<u64> = Vec::new();
            {
                let mut tabs = self.tabs.borrow_mut();
                let now = Instant::now();
                tabs.retain(|_, tab| tab.view.upgrade().is_some());

                let bg_count = tabs.values().filter(|t| t.is_background).count();
                let hibernate_timeout = self.effective_hibernation_timeout(bg_count);

                for (id, tab) in tabs.iter() {
                    if !tab.is_background || tab.state != TabSuspensionState::Active {
                        continue;
                    }
                    let cooldown_ok = tab.discard_cooldown_until.is_none_or(|until| now >= until);
                    if cooldown_ok && now.duration_since(tab.last_active) >= hibernate_timeout {
                        to_deep_discard.push(*id);
                    }
                }
            }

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
                            tab.state = TabSuspensionState::Hibernated { saved_url: uri_str };
                        } else {
                            tab.discard_cooldown_until =
                                Some(Instant::now() + Duration::from_secs(60));
                        }
                    }
                }
            }
        }

        if let Some(ref cb) = *self.tick_callback.borrow() {
            cb();
        }
    }

    fn apply_background_mute_policy(
        tab: &mut TrackedTab,
        mute_audio: bool,
        already_muted: bool,
    ) -> bool {
        let should_mute = mute_audio && !already_muted;
        if should_mute {
            tab.was_muted_by_manager = true;
        }
        should_mute
    }

    /// Marks specific tabs as background (preserving original timestamps if already in the
    /// background) and optionally mutes audio when switching away from private mode.
    pub fn mark_tabs_background(&self, ids: &[u64], mute_audio: bool) {
        let mut to_mute_views = Vec::new();
        {
            let now = Instant::now();
            let mut tabs = self.tabs.borrow_mut();
            for &id in ids {
                if let Some(tab) = tabs.get_mut(&id) {
                    if !tab.is_background {
                        tab.is_background = true;
                        tab.last_active = now;
                    }
                    if mute_audio {
                        if let Some(view) = tab.view.upgrade() {
                            if Self::apply_background_mute_policy(tab, true, view.is_muted()) {
                                to_mute_views.push(view);
                            }
                        }
                    }
                }
            }
        }

        for view in to_mute_views {
            view.set_is_muted(true);
        }
    }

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
            log::debug!("MemoryManager: Tab id={id} -> Hibernated (Tab Discarded)");
        }
        ok
    }

    fn apply_resume(view: &WebView, id: u64, prev_state: TabSuspensionState, was_muted: bool) {
        view.set_visible(true);
        view.queue_draw();

        if was_muted {
            view.set_is_muted(false);
        }

        if let TabSuspensionState::Hibernated { saved_url } = prev_state {
            log::debug!("MemoryManager: Restoring hibernated tab id={id}");
            view.load_uri(&saved_url);
        }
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

    fn test_manager() -> MemoryManager {
        MemoryManager {
            tabs: Rc::new(RefCell::new(HashMap::new())),
            active_tab: Rc::new(RefCell::new(None)),
            timer_source: RefCell::new(None),
            low_memory_mode: Cell::new(false),
            sleep_enabled: Cell::new(true),
            sleep_timeout_secs: Cell::new(HIBERNATION_TIMEOUT.as_secs()),
            proc_poll_inflight: Cell::new(false),
            low_mem_callback: RefCell::new(None),
            discard_callback: RefCell::new(None),
            tick_callback: RefCell::new(None),
        }
    }

    #[test]
    fn test_inactivity_duration_constants() {
        assert_eq!(HIBERNATION_TIMEOUT, Duration::from_secs(900));
        assert_eq!(FAST_HIBERNATION_TIMEOUT, Duration::from_secs(300));
    }

    #[test]
    fn test_sleep_settings_and_effective_hibernation_timeout() {
        let mgr = test_manager();
        assert!(mgr.is_sleep_enabled());
        assert_eq!(mgr.sleep_timeout_secs(), 900);

        assert_eq!(
            mgr.effective_hibernation_timeout(2),
            Duration::from_secs(900)
        );
        assert_eq!(
            mgr.effective_hibernation_timeout(6),
            Duration::from_secs(900)
        );
        assert_eq!(
            mgr.effective_hibernation_timeout(7),
            Duration::from_secs(300)
        );

        mgr.set_sleep_timeout_secs(3600);
        assert_eq!(mgr.sleep_timeout_secs(), 3600);
        assert_eq!(
            mgr.effective_hibernation_timeout(2),
            Duration::from_secs(3600)
        );

        // Low memory or >6 background tabs still cap at FAST_HIBERNATION_TIMEOUT.
        assert_eq!(
            mgr.effective_hibernation_timeout(7),
            Duration::from_secs(300)
        );
        mgr.set_low_memory_mode(true);
        assert_eq!(
            mgr.effective_hibernation_timeout(1),
            Duration::from_secs(300)
        );

        // Clamping lower and upper bounds.
        mgr.set_sleep_timeout_secs(5);
        assert_eq!(mgr.sleep_timeout_secs(), 60);
        mgr.set_sleep_timeout_secs(100_000);
        assert_eq!(mgr.sleep_timeout_secs(), 86_400);

        mgr.set_sleep_enabled(false);
        assert!(!mgr.is_sleep_enabled());
    }

    #[test]
    fn test_tab_suspension_state_predicates() {
        let tab_active = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            is_background: false,
            state: TabSuspensionState::Active,
            was_muted_by_manager: false,
            discard_cooldown_until: None,
        };
        assert!(!tab_active.is_hibernated());

        let tab_hibernated = TrackedTab {
            view: glib::WeakRef::new(),
            last_active: Instant::now(),
            is_background: true,
            state: TabSuspensionState::Hibernated {
                saved_url: "https://example.com".into(),
            },
            was_muted_by_manager: true,
            discard_cooldown_until: None,
        };
        assert!(tab_hibernated.is_hibernated());
    }

    #[test]
    fn test_mark_tabs_background() {
        let earlier = Instant::now() - Duration::from_secs(120);
        let mgr = test_manager();
        *mgr.active_tab.borrow_mut() = Some(1);
        mgr.tabs.borrow_mut().insert(
            1,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );
        mgr.tabs.borrow_mut().insert(
            2,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: Instant::now(),
                is_background: false,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );
        mgr.tabs.borrow_mut().insert(
            3,
            TrackedTab {
                view: glib::WeakRef::new(),
                last_active: earlier,
                is_background: true,
                state: TabSuspensionState::Active,
                was_muted_by_manager: false,
                discard_cooldown_until: None,
            },
        );

        mgr.mark_tabs_background(&[2, 3], false);

        let locked = mgr.tabs.borrow();
        assert!(!locked.get(&1).unwrap().is_background);
        assert!(locked.get(&2).unwrap().is_background);
        assert_eq!(locked.get(&3).unwrap().last_active, earlier);
        assert!(!locked.get(&2).unwrap().was_muted_by_manager);
    }

    #[test]
    fn test_apply_background_mute_policy() {
        let now = Instant::now();
        let make_tab = || TrackedTab {
            view: glib::WeakRef::new(),
            last_active: now,
            is_background: true,
            state: TabSuspensionState::Active,
            was_muted_by_manager: false,
            discard_cooldown_until: None,
        };

        let mut tab_no_mute = make_tab();
        assert!(!MemoryManager::apply_background_mute_policy(
            &mut tab_no_mute,
            false,
            false,
        ));
        assert!(!tab_no_mute.was_muted_by_manager);

        let mut tab_mute = make_tab();
        assert!(MemoryManager::apply_background_mute_policy(
            &mut tab_mute,
            true,
            false,
        ));
        assert!(tab_mute.was_muted_by_manager);

        let mut tab_already_muted = make_tab();
        assert!(!MemoryManager::apply_background_mute_policy(
            &mut tab_already_muted,
            true,
            true,
        ));
        assert!(!tab_already_muted.was_muted_by_manager);
    }

    #[test]
    fn test_discard_tab_callback_contract() {
        let mgr = test_manager();
        *mgr.active_tab.borrow_mut() = Some(1);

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
