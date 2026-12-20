use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Inner, START_URL};
use crate::browser::session_manager::{SavedTab, SessionManager, SessionState};

pub(crate) const MAX_CLOSED_TABS: usize = 25;

/// `(title, url, is_pinned)`, the same shape the storage layer persists.
pub(crate) type TabRecord = (String, String, bool);

pub(crate) struct ClosedTab {
    pub(crate) title: String,
    pub(crate) url: String,
    pub(crate) pinned: bool,
}

pub(crate) fn should_persist_session(
    is_private_mode: bool,
    is_app_mode: bool,
    tab_count: usize,
    clean_shutdown: bool,
    other_normal_windows_open: bool,
) -> bool {
    if is_private_mode || is_app_mode {
        return false;
    }
    if tab_count == 0 && !clean_shutdown {
        return false;
    }
    if other_normal_windows_open && (clean_shutdown || tab_count == 0) {
        return false;
    }
    true
}

impl Inner {
    pub(super) fn save_current_session(self: &Rc<Self>, clean_shutdown: bool) {
        if super::is_safe_mode() {
            return;
        }
        let Some(path) = self.session.path.as_ref() else {
            return;
        };

        let tabs = self
            .snapshot_open_tabs()
            .into_iter()
            .map(|(title, url, pinned)| SavedTab { title, url, pinned })
            .collect::<Vec<_>>();

        let other_normal_windows_open = super::BrowserWindow::has_other_normal_window(self);
        if !should_persist_session(
            self.is_private_mode.get(),
            self.is_app_mode.get(),
            tabs.len(),
            clean_shutdown,
            other_normal_windows_open,
        ) {
            return;
        }

        let selected_page = self.normal_tab_view.selected_page();
        let selected_index = selected_page.as_ref().and_then(|sel| {
            (0..self.normal_tab_view.n_pages())
                .position(|i| &self.normal_tab_view.nth_page(i) == sel)
        });

        let active_group = self.active_group.borrow().clone();
        let saved_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let state = SessionState {
            tabs,
            selected_index,
            active_group,
            clean_shutdown,
            saved_at,
        };

        if clean_shutdown {
            *self.session.pending_save.borrow_mut() = None;
            if let Err(err) = SessionManager::save_session(path, &state) {
                log::warn!("cannot save session to {}: {err}", path.display());
            }
            return;
        }

        *self.session.pending_save.borrow_mut() = Some((path.clone(), state));
        self.flush_pending_session_async();
    }

    fn flush_pending_session_async(self: &Rc<Self>) {
        if self.session.save_inflight.get() {
            return;
        }
        let Some((path, state)) = self.session.pending_save.borrow_mut().take() else {
            return;
        };
        self.session.save_inflight.set(true);
        let weak = Rc::downgrade(self);
        gtk4::glib::spawn_future_local(async move {
            let log_path = path.clone();
            let res =
                gtk4::gio::spawn_blocking(move || SessionManager::save_session(&path, &state))
                    .await;
            match res {
                Ok(Err(err)) => {
                    log::warn!("cannot save session to {}: {err}", log_path.display());
                }
                Err(err) => {
                    log::warn!("session background save failed: {err:?}");
                }
                Ok(Ok(())) => {}
            }
            if let Some(this) = weak.upgrade() {
                this.session.save_inflight.set(false);
                if this.session.pending_save.borrow().is_some() {
                    this.flush_pending_session_async();
                }
            }
        });
    }

    pub(super) fn restore_session(self: &Rc<Self>, state: &SessionState) {
        if state.tabs.is_empty() {
            return;
        }
        if self.is_private_mode.get() {
            self.exit_private_browsing();
        }

        let outgoing: Vec<_> = (0..self.normal_tab_view.n_pages())
            .map(|i| self.normal_tab_view.nth_page(i))
            .collect();
        let mut opened_pages = Vec::new();

        self.switching_group.set(true);
        for saved in &state.tabs {
            let tab = self.open_tab(&saved.url, None, false);
            if !saved.title.is_empty() && saved.url != START_URL {
                tab.page.set_title(&saved.title);
            }
            if saved.pinned {
                self.normal_tab_view.set_page_pinned(&tab.page, true);
            }
            opened_pages.push(tab.page.clone());
        }

        let target_page = state
            .selected_index
            .and_then(|idx| opened_pages.get(idx))
            .or_else(|| opened_pages.first());

        if let Some(page) = target_page {
            self.normal_tab_view.set_selected_page(page);
        }

        for page in &outgoing {
            self.normal_tab_view.close_page(page);
        }
        self.switching_group.set(false);

        *self.active_group.borrow_mut() = state.active_group.clone();
        self.sync_chrome();
        self.refresh_tabs_and_groups();
        self.save_current_session(false);
    }

    pub(super) fn reopen_closed_tab(self: &Rc<Self>) {
        if self.is_private_mode.get() {
            return;
        }
        let closed = self.closed_tabs.borrow_mut().pop();
        match closed {
            Some(closed) => {
                let tab = self.open_tab(&closed.url, None, true);
                tab.page.set_title(&closed.title);
                if closed.pinned {
                    self.tab_view().set_page_pinned(&tab.page, true);
                }
            }
            None => self.toast(crate::i18n::tr("app.no_closed_tabs")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::should_persist_session;

    #[test]
    fn test_should_persist_session_guards_private_app_and_secondary_windows() {
        assert!(!should_persist_session(true, false, 3, false, false));
        assert!(!should_persist_session(false, true, 1, true, false));
        assert!(!should_persist_session(false, false, 0, false, false));
        assert!(!should_persist_session(false, false, 0, true, true));
        assert!(!should_persist_session(false, false, 2, true, true));
        assert!(should_persist_session(false, false, 2, false, true));
        assert!(should_persist_session(false, false, 2, true, false));
        assert!(should_persist_session(false, false, 0, true, false));
    }
}
