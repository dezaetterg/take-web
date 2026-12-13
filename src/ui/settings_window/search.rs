#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Box as GtkBox;
use libadwaita as adw;

use super::state::SettingsSection;

pub(crate) type VisibilityGuard = Rc<dyn Fn() -> bool>;

struct SearchEntry {
    section: SettingsSection,
    group: gtk4::Widget,
    row: gtk4::Widget,
    haystack: String,
    conditional_visible: Option<VisibilityGuard>,
}

struct SectionMount {
    root: GtkBox,
    search_header: gtk4::Widget,
}

#[derive(Default)]
pub(crate) struct SearchIndex {
    sections: RefCell<HashMap<SettingsSection, SectionMount>>,
    groups: RefCell<Vec<gtk4::Widget>>,
    entries: RefCell<Vec<SearchEntry>>,
}

impl SearchIndex {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn register_section(
        &self,
        section: SettingsSection,
        root: &GtkBox,
        search_header: &gtk4::Widget,
    ) {
        self.sections.borrow_mut().insert(
            section,
            SectionMount {
                root: root.clone(),
                search_header: search_header.clone(),
            },
        );
    }

    pub(crate) fn register_group(&self, group: &gtk4::Widget) {
        let mut groups = self.groups.borrow_mut();
        if !groups.contains(group) {
            groups.push(group.clone());
        }
    }

    pub(crate) fn register_row(
        &self,
        section: SettingsSection,
        group: &impl IsA<gtk4::Widget>,
        row: &impl IsA<gtk4::Widget>,
        searchable_texts: &[&str],
        conditional_visible: Option<VisibilityGuard>,
    ) {
        let group_w = group.upcast_ref::<gtk4::Widget>().clone();
        self.register_group(&group_w);
        let haystack = searchable_texts
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        self.entries.borrow_mut().push(SearchEntry {
            section,
            group: group_w,
            row: row.upcast_ref::<gtk4::Widget>().clone(),
            haystack,
            conditional_visible,
        });
    }

    pub(crate) fn apply_filter(
        &self,
        query: &str,
        active_section: SettingsSection,
        empty_status: &adw::StatusPage,
    ) {
        let trimmed = query.trim();
        let sections = self.sections.borrow();
        let entries = self.entries.borrow();
        let groups = self.groups.borrow();

        if trimmed.is_empty() {
            for (&sec, mount) in sections.iter() {
                mount.root.set_visible(sec == active_section);
                mount.search_header.set_visible(false);
            }
            for grp in groups.iter() {
                grp.set_visible(true);
            }
            for entry in entries.iter() {
                let vis = entry
                    .conditional_visible
                    .as_ref()
                    .map(|f| f())
                    .unwrap_or(true);
                entry.row.set_visible(vis);
            }
            empty_status.set_visible(false);
            return;
        }

        let mut visible_groups: Vec<gtk4::Widget> = Vec::new();
        let mut visible_sections: Vec<SettingsSection> = Vec::new();
        let mut match_count = 0usize;

        for entry in entries.iter() {
            let cond_ok = entry
                .conditional_visible
                .as_ref()
                .map(|f| f())
                .unwrap_or(true);
            let matched = cond_ok && matches_query(&entry.haystack, trimmed);
            entry.row.set_visible(matched);
            if matched {
                match_count += 1;
                if !visible_groups.contains(&entry.group) {
                    visible_groups.push(entry.group.clone());
                }
                if !visible_sections.contains(&entry.section) {
                    visible_sections.push(entry.section);
                }
            }
        }

        for grp in groups.iter() {
            grp.set_visible(visible_groups.contains(grp));
        }

        for (&sec, mount) in sections.iter() {
            let has_matches = visible_sections.contains(&sec);
            mount.root.set_visible(has_matches);
            mount.search_header.set_visible(has_matches);
        }

        empty_status.set_visible(match_count == 0);
    }
}

pub(crate) fn matches_query(haystack: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let hay_lower = haystack.to_lowercase();
    q.split_whitespace().all(|token| hay_lower.contains(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_token_search_matches_latin_and_cyrillic() {
        let hay = "Protection Level Take Shield Уровень защиты приватность";
        assert!(matches_query(hay, ""));
        assert!(matches_query(hay, "shield"));
        assert!(matches_query(hay, "take уровень"));
        assert!(matches_query(hay, "ПРИВАТНОСТЬ защиты"));
        assert!(!matches_query(hay, "webrtc"));
        assert!(!matches_query(hay, "shield nonexistent"));
    }
}
