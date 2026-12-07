use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{Inner, PRIVACY_URL, START_URL, TRACKERS_URL};

impl Inner {
    pub(crate) fn refresh_shield_popover(&self) {
        if !self.shield_popover.popover().is_visible() {
            return;
        }
        let (url, adblock_active, fingerprint_active, tracker_list) =
            if let Some(tab) = self.current_tab() {
                let u = tab.logical_url();
                let (disable_adblock, disable_fp) = self
                    .engine
                    .borrow()
                    .site_exception_flags(&u, tab.is_private);
                (
                    u,
                    !disable_adblock,
                    !disable_fp,
                    tab.blocked_trackers.borrow().clone(),
                )
            } else {
                (String::new(), true, true, Vec::new())
            };
        let tracker_count = tracker_list.len();
        self.shield_popover.update_granular_state(
            &url,
            adblock_active,
            fingerprint_active,
            tracker_count,
            &tracker_list,
        );
    }

    fn resolve_tracker_tab_id(
        tabs: impl IntoIterator<Item = (u64, Option<u64>, bool)>,
        page_id: Option<u64>,
        current_tab_id: Option<u64>,
        window_private_mode: bool,
        event_is_private: bool,
    ) -> Option<u64> {
        if let Some(pid) = page_id {
            return tabs
                .into_iter()
                .find(|(_, tab_pid, tab_priv)| {
                    *tab_pid == Some(pid) && *tab_priv == event_is_private
                })
                .map(|(tab_id, _, _)| tab_id);
        }
        if window_private_mode == event_is_private {
            current_tab_id
        } else {
            None
        }
    }

    fn record_unique_domain(
        list_cell: &std::cell::RefCell<Vec<String>>,
        set_cell: &std::cell::RefCell<std::collections::HashSet<String>>,
        domain: &str,
    ) {
        let mut list = list_cell.borrow_mut();
        if list.len() < 512 && set_cell.borrow_mut().insert(domain.to_string()) {
            list.push(domain.to_string());
        }
    }

    pub(crate) fn record_tracker_blocked(
        &self,
        domain: &str,
        rule: &str,
        is_private: bool,
        page_id: Option<u64>,
    ) {
        let current = self.current_tab();
        let current_id = current.as_ref().map(|t| t.id);
        let target_tab = {
            let tabs = self.tabs.borrow();
            let target_id = Self::resolve_tracker_tab_id(
                tabs.iter()
                    .map(|t| (t.id, t.view().map(|v| v.page_id()), t.is_private)),
                page_id,
                current_id,
                self.is_private_mode.get(),
                is_private,
            );
            target_id.and_then(|tid| tabs.iter().find(|t| t.id == tid).cloned())
        };

        if let Some(tab) = target_tab {
            Self::record_unique_domain(&tab.blocked_trackers, &tab.blocked_tracker_set, domain);
            if current_id == Some(tab.id) && self.shield_popover.popover().is_visible() {
                self.refresh_shield_popover();
            }
        }
        if is_private || self.is_private_mode.get() {
            return;
        }
        if self.async_db.is_enabled() {
            self.async_db.record_tracker_blocked(domain, rule);
        } else if let Err(err) = self.db.record_tracker_blocked(domain, rule) {
            log::warn!("Failed to record blocked tracker {domain}: {err}");
        }
    }

    pub(crate) fn record_fingerprint_defended(&self, vector: &str, count: u64, is_private: bool) {
        if is_private || self.is_private_mode.get() {
            return;
        }
        if self.async_db.is_enabled() {
            self.async_db.record_fingerprint_defended(vector, count);
        } else if let Err(err) = self.db.record_fingerprint_defended_n(vector, count) {
            log::warn!("Failed to record fingerprint defense {vector}: {err}");
        }
    }

    pub(crate) fn clear_tracker_stats(&self) {
        if self.async_db.is_enabled() {
            self.async_db.clear_tracker_stats();
        } else if let Err(err) = self.db.clear_tracker_stats() {
            log::warn!("Failed to clear tracker stats: {err}");
        }
    }

    /// Pushes fresh numbers into every open start/privacy page right now.
    pub(crate) fn refresh_privacy_pages(&self) {
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            if let Some(view) = tab.view() {
                if logical == START_URL {
                    self.push_start_page_data(&view);
                } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                    self.push_trackers_page_data(&view);
                }
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let logical = crate::browser::BrowserEngine::logical_url(&uri);
            if logical == START_URL {
                self.push_start_page_data(view);
            } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                self.push_trackers_page_data(view);
            }
        }
    }

    /// Called for every blocked request; coalesces the page refreshes so a page with
    /// hundreds of trackers triggers one update instead of hundreds.
    pub(crate) fn privacy_stats_changed(self: &Rc<Self>) {
        if self.stats_refresh_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(2000), move || {
            if let Some(this) = weak.upgrade() {
                this.stats_refresh_pending.set(false);
                this.refresh_privacy_pages();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Inner;

    #[test]
    fn test_resolve_tracker_tab_id_attributes_by_page_id() {
        let tabs = [
            (10, Some(100), false),
            (11, Some(101), false),
            (12, Some(200), true),
        ];

        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(101), Some(10), false, false),
            Some(11)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(999), Some(10), false, false),
            None
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(200), Some(10), false, false),
            None
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(200), Some(10), false, true),
            Some(12)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, None, Some(10), false, false),
            Some(10)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, None, Some(10), false, true),
            None
        );
    }

    #[test]
    fn test_record_unique_domain_releases_borrow_for_immediate_reads() {
        let list = std::cell::RefCell::new(Vec::new());
        let set = std::cell::RefCell::new(std::collections::HashSet::new());
        let simulate_refresh = |l: &std::cell::RefCell<Vec<String>>| l.borrow().clone();

        Inner::record_unique_domain(&list, &set, "tracker.example");
        assert_eq!(simulate_refresh(&list), vec!["tracker.example"]);

        Inner::record_unique_domain(&list, &set, "tracker.example");
        assert_eq!(simulate_refresh(&list), vec!["tracker.example"]);

        Inner::record_unique_domain(&list, &set, "ads.example");
        assert_eq!(
            simulate_refresh(&list),
            vec!["tracker.example", "ads.example"]
        );
    }
}
