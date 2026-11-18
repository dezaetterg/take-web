use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::prelude::*;
use gtk4::Entry;
use libadwaita as adw;
use libadwaita::prelude::*;

use super::super::{Inner, START_URL};
use crate::ui::window::session::TabRecord;

impl Inner {
    pub(crate) fn snapshot_open_tabs(&self) -> Vec<TabRecord> {
        (0..self.normal_tab_view.n_pages())
            .map(|i| self.normal_tab_view.nth_page(i))
            .filter_map(|page| {
                let tab = self.tab_for_page(&page)?;
                if tab.is_private {
                    return None;
                }
                let url = tab.logical_url();
                let url = if url.is_empty() {
                    START_URL.to_string()
                } else {
                    url
                };
                Some((page.title().to_string(), url, page.is_pinned()))
            })
            .collect()
    }

    pub(crate) fn persist_active_group(&self) {
        if self.switching_group.get() {
            return;
        }
        let active = self.active_group.borrow().clone();
        if let Some(group_id) = active {
            if let Err(err) = self
                .db
                .save_group_tabs(&group_id, &self.snapshot_open_tabs())
            {
                log::warn!("cannot save tabs of group {group_id}: {err}");
            }
        }
    }

    pub(crate) fn switch_group(self: &Rc<Self>, target: Option<String>) {
        if *self.active_group.borrow() == target {
            return;
        }

        let snapshot = self.snapshot_open_tabs();
        let current = self.active_group.borrow().clone();
        match &current {
            Some(group_id) => {
                if let Err(err) = self.db.save_group_tabs(group_id, &snapshot) {
                    log::warn!("cannot save tabs of group {group_id}: {err}");
                }
                self.invalidate_tab_group_cache();
            }
            None => *self.ungrouped_snapshot.borrow_mut() = snapshot,
        }

        let incoming: Vec<TabRecord> = match &target {
            Some(group_id) => match self.db.get_group_tabs(group_id) {
                Ok(entries) => entries
                    .into_iter()
                    .map(|e| (e.title, e.url, e.is_pinned))
                    .collect(),
                Err(err) => {
                    log::warn!("cannot load tabs of group {group_id}: {err}");
                    Vec::new()
                }
            },
            None => self.ungrouped_snapshot.borrow().clone(),
        };

        // New pages open before the old ones close, so the strip is never empty.
        self.switching_group.set(true);
        let outgoing: Vec<_> = (0..self.normal_tab_view.n_pages())
            .map(|i| self.normal_tab_view.nth_page(i))
            .collect();
        let mut first_new: Option<adw::TabPage> = None;
        for (title, url, pinned) in &incoming {
            let tab = self.open_tab(url, None, false);
            tab.page.set_title(title);
            if *pinned {
                self.normal_tab_view.set_page_pinned(&tab.page, true);
            }
            first_new.get_or_insert_with(|| tab.page.clone());
        }
        let first_new =
            first_new.unwrap_or_else(|| self.open_tab(START_URL, None, false).page.clone());
        self.normal_tab_view.set_selected_page(&first_new);
        for page in &outgoing {
            self.normal_tab_view.close_page(page);
        }
        self.switching_group.set(false);

        *self.active_group.borrow_mut() = target;
        self.sync_chrome();
        self.refresh_tabs_and_groups();
    }

    pub(crate) fn new_group_id() -> String {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("grp-{millis:x}")
    }

    pub(crate) fn prompt_group_name(self: &Rc<Self>, rename: Option<String>) {
        let current_name = rename.as_ref().and_then(|id| {
            self.db
                .get_tab_groups()
                .ok()
                .and_then(|groups| groups.into_iter().find(|g| &g.id == id))
                .map(|g| g.name)
        });

        let entry = Entry::builder()
            .placeholder_text(crate::i18n::tr("tab_groups.group_name_placeholder"))
            .text(current_name.as_deref().unwrap_or(""))
            .activates_default(true)
            .build();

        let (heading, confirm) = if rename.is_some() {
            (
                crate::i18n::tr("tab_groups.rename_group"),
                crate::i18n::tr("tab_groups.rename"),
            )
        } else {
            (
                crate::i18n::tr("tab_groups.new_group"),
                crate::i18n::tr("tab_groups.create"),
            )
        };
        let dialog = adw::AlertDialog::new(Some(heading), None);
        dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
        dialog.add_response("confirm", confirm);
        dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("confirm"));
        dialog.set_close_response("cancel");
        dialog.set_extra_child(Some(&entry));

        let weak = Rc::downgrade(self);
        let name_entry = entry.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "confirm" {
                return;
            }
            let name = name_entry.text().trim().to_string();
            let Some(this) = weak.upgrade() else {
                return;
            };
            if name.is_empty() {
                return;
            }
            match &rename {
                Some(id) => {
                    if let Err(err) = this.db.rename_tab_group(id, &name) {
                        log::warn!("cannot rename group {id}: {err}");
                    }
                    this.invalidate_tab_group_cache();
                    this.refresh_tabs_and_groups();
                }
                None => {
                    let id = Self::new_group_id();
                    match this.db.create_tab_group(&id, &name, None, None) {
                        Ok(()) => {
                            this.invalidate_tab_group_cache();
                            this.switch_group(Some(id));
                        }
                        Err(err) => {
                            log::warn!("cannot create group {name}: {err}");
                            this.toast(crate::i18n::tr("tab_groups.create_failed"));
                        }
                    }
                }
            }
        });
        dialog.present(Some(&self.window));
        entry.grab_focus();
    }

    pub(crate) fn delete_group(self: &Rc<Self>, id: &str) {
        // Open tabs are kept: deleting the active group just makes them ungrouped.
        if self.active_group.borrow().as_deref() == Some(id) {
            *self.active_group.borrow_mut() = None;
        }
        if let Err(err) = self.db.delete_tab_group(id) {
            log::warn!("cannot delete group {id}: {err}");
            self.toast(crate::i18n::tr("tab_groups.delete_failed"));
        }
        self.invalidate_tab_group_cache();
        self.refresh_tabs_and_groups();
    }

    pub(crate) fn close_group_tabs(self: &Rc<Self>, id: &str) {
        if self.active_group.borrow().as_deref() == Some(id) {
            self.switching_group.set(true);
            let outgoing = self.pages();
            let fresh = self.open_tab(START_URL, None, true);
            for page in outgoing.iter().filter(|page| **page != fresh.page) {
                self.normal_tab_view.close_page(page);
            }
            self.switching_group.set(false);
        } else if let Err(err) = self.db.save_group_tabs(id, &[]) {
            log::warn!("cannot clear tabs of group {id}: {err}");
        }
        self.invalidate_tab_group_cache();
        self.refresh_tabs_and_groups();
    }

}
