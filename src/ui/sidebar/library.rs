use std::collections::BTreeMap;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Expander, GestureClick, Image, Label, Orientation};

use super::{BrowserSidebar, DragTargetKey, SidebarAction};
use crate::storage::models::{Bookmark, ReadingItem};

pub(super) fn group_bookmarks_by_folder(
    bookmarks: &[Bookmark],
) -> (Vec<(String, Vec<&Bookmark>)>, Vec<&Bookmark>) {
    let mut by_folder: BTreeMap<String, Vec<&Bookmark>> = BTreeMap::new();
    let mut loose: Vec<&Bookmark> = Vec::new();
    for bookmark in bookmarks {
        match bookmark.folder.as_deref().filter(|f| !f.is_empty()) {
            Some(folder) => {
                let key = if crate::storage::database::is_favorites_folder(folder) {
                    crate::storage::database::FAVORITES_FOLDER.to_string()
                } else {
                    folder.to_string()
                };
                by_folder.entry(key).or_default().push(bookmark);
            }
            None => loose.push(bookmark),
        }
    }

    // Favorites feed the start page, so they stay on top regardless of alphabetical order.
    let mut folders: Vec<(String, Vec<&Bookmark>)> = by_folder.into_iter().collect();
    folders.sort_by_key(|(name, _)| *name != crate::storage::database::FAVORITES_FOLDER);
    (folders, loose)
}

impl BrowserSidebar {
    pub fn render_reading_list(&self, items: &[ReadingItem]) {
        Self::clear(&self.reading_box);

        if items.is_empty() {
            Self::empty_state(
                &self.reading_box,
                crate::i18n::tr("sidebar.reading_list_empty"),
            );
            return;
        }

        for item in items {
            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.add_css_class("take-reading-card");
            if item.is_read {
                row.add_css_class("read");
            }

            let content = GtkBox::new(Orientation::Horizontal, 8);
            content.set_hexpand(true);
            content.append(
                &crate::browser::favicon::FaviconManager::create_favicon_widget(
                    &item.url,
                    &item.title,
                ),
            );

            let text = GtkBox::new(Orientation::Vertical, 2);
            text.set_hexpand(true);

            let title = Label::new(Some(&item.title));
            title.add_css_class("take-reading-title");
            title.set_xalign(0.0);
            title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text.append(&title);

            let domain = Label::new(Some(&item.domain));
            domain.add_css_class("take-reading-domain");
            domain.set_xalign(0.0);
            domain.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text.append(&domain);

            if let Some(preview) = item.preview_text.as_deref().filter(|p| !p.is_empty()) {
                let preview_label = Label::new(Some(preview));
                preview_label.add_css_class("take-reading-preview");
                preview_label.set_xalign(0.0);
                preview_label.set_wrap(true);
                preview_label.set_lines(2);
                preview_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                preview_label.set_max_width_chars(28);
                text.append(&preview_label);
            }
            content.append(&text);

            let click = GestureClick::new();
            click.set_button(0);
            let handler = self.handler.clone();
            let content_release = content.downgrade();
            let url = item.url.clone();
            let offline_path = item.offline_path.clone();
            let id = item.id;
            click.connect_released(move |gesture, _, x, y| {
                let Some(w) = content_release.upgrade() else {
                    return;
                };
                if x < 0.0 || y < 0.0 || x > w.width() as f64 || y > w.height() as f64 {
                    return;
                }
                match gesture.current_button() {
                    1 => Self::dispatch(
                        &handler,
                        SidebarAction::OpenReadingItem {
                            id,
                            url: url.clone(),
                            offline_path: offline_path.clone(),
                        },
                    ),
                    2 => Self::dispatch(&handler, SidebarAction::OpenUrlInNewTab(url.clone())),
                    _ => {}
                }
            });
            content.add_controller(click);
            row.append(&content);
            self.attach_row_dnd(&row, DragTargetKey::ReadingItem(item.id));

            let actions = GtkBox::new(Orientation::Vertical, 0);
            actions.set_valign(Align::Start);
            let toggle = Self::row_action_button(
                "object-select-symbolic",
                if item.is_read {
                    crate::i18n::tr("sidebar.mark_unread")
                } else {
                    crate::i18n::tr("sidebar.mark_read")
                },
            );
            let handler = self.handler.clone();
            let (id, read) = (item.id, item.is_read);
            toggle.connect_clicked(move |_| {
                Self::dispatch(&handler, SidebarAction::ToggleRead { id, read: !read });
            });
            let remove = Self::row_action_button(
                "edit-delete-symbolic",
                crate::i18n::tr("sidebar.remove_from_list"),
            );
            let handler = self.handler.clone();
            remove.connect_clicked(move |_| {
                Self::dispatch(&handler, SidebarAction::DeleteReadingItem(id));
            });
            actions.append(&toggle);
            actions.append(&remove);
            row.append(&actions);

            self.reading_box.append(&row);
        }
    }

    pub fn render_bookmarks(&self, bookmarks: &[Bookmark]) {
        Self::clear(&self.bookmarks_box);

        if bookmarks.is_empty() {
            Self::empty_state(
                &self.bookmarks_box,
                crate::i18n::tr("sidebar.bookmarks_empty"),
            );
            return;
        }

        let (folders, loose) = group_bookmarks_by_folder(bookmarks);

        for (name, entries) in folders {
            let content = GtkBox::new(Orientation::Vertical, 2);
            content.add_css_class("take-folder-content");
            for bookmark in entries {
                content.append(&self.bookmark_row(bookmark, Some(name.clone())));
            }

            let is_favorites = crate::storage::database::is_favorites_folder(&name);
            let display_name = if is_favorites {
                crate::i18n::tr("app.bookmark_folder_favorites")
            } else {
                name.as_str()
            };

            let title = Label::new(Some(display_name));
            title.add_css_class("take-folder-title");
            let folder_icon = Image::from_icon_name("folder-symbolic");
            let label_box = GtkBox::new(Orientation::Horizontal, 6);
            label_box.append(&folder_icon);
            label_box.append(&title);

            let expander = Expander::new(None);
            expander.set_label_widget(Some(&label_box));
            expander.set_child(Some(&content));
            expander.set_expanded(is_favorites);
            expander.add_css_class("take-folder");
            self.bookmarks_box.append(&expander);
        }

        for bookmark in loose {
            self.bookmarks_box
                .append(&self.bookmark_row(bookmark, None));
        }
    }

    fn bookmark_row(&self, bookmark: &Bookmark, folder: Option<String>) -> GtkBox {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.add_css_class("take-sidebar-item");

        let content = GtkBox::new(Orientation::Horizontal, 8);
        content.set_hexpand(true);
        content.append(
            &crate::browser::favicon::FaviconManager::create_favicon_widget(
                &bookmark.url,
                &bookmark.title,
            ),
        );

        let title = Label::new(Some(&bookmark.title));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title.set_tooltip_text(Some(&bookmark.url));
        content.append(&title);

        let click = GestureClick::new();
        click.set_button(0);
        let handler = self.handler.clone();
        let content_release = content.downgrade();
        let url = bookmark.url.clone();
        click.connect_released(move |gesture, _, x, y| {
            let Some(w) = content_release.upgrade() else {
                return;
            };
            if x < 0.0 || y < 0.0 || x > w.width() as f64 || y > w.height() as f64 {
                return;
            }
            match gesture.current_button() {
                1 => Self::dispatch(&handler, SidebarAction::OpenUrl(url.clone())),
                2 => Self::dispatch(&handler, SidebarAction::OpenUrlInNewTab(url.clone())),
                _ => {}
            }
        });
        content.add_controller(click);
        row.append(&content);
        self.attach_row_dnd(
            &row,
            DragTargetKey::Bookmark {
                id: bookmark.id,
                folder,
            },
        );

        let remove = Self::row_action_button(
            "edit-delete-symbolic",
            crate::i18n::tr("sidebar.remove_bookmark"),
        );
        let handler = self.handler.clone();
        let id = bookmark.id;
        remove
            .connect_clicked(move |_| Self::dispatch(&handler, SidebarAction::DeleteBookmark(id)));
        row.append(&remove);

        row
    }
}

#[cfg(test)]
mod tests {
    use super::group_bookmarks_by_folder;
    use crate::storage::database::{FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER};
    use crate::storage::models::Bookmark;

    fn make_bookmark(id: i64, title: &str, folder: Option<&str>) -> Bookmark {
        Bookmark {
            id,
            title: title.to_string(),
            url: format!("https://example.com/{id}"),
            favicon_url: None,
            folder: folder.map(str::to_string),
            created_at: 0,
        }
    }

    #[test]
    fn test_group_bookmarks_places_favorites_first_and_separates_loose() {
        let items = [
            make_bookmark(1, "Work Item", Some("Work")),
            make_bookmark(2, "Loose None", None),
            make_bookmark(3, "Alpha Item", Some("Alpha")),
            make_bookmark(4, "Loose Empty", Some("")),
            make_bookmark(5, "Fav Item", Some(FAVORITES_FOLDER)),
        ];

        let (folders, loose) = group_bookmarks_by_folder(&items);
        let folder_names: Vec<&str> = folders.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(folder_names, vec![FAVORITES_FOLDER, "Alpha", "Work"]);
        assert_eq!(folders[0].1.len(), 1);
        assert_eq!(folders[0].1[0].id, 5);
        assert_eq!(loose.iter().map(|b| b.id).collect::<Vec<_>>(), vec![2, 4]);
    }

    #[test]
    fn test_group_bookmarks_merges_favorites_aliases() {
        let items = [
            make_bookmark(1, "Fav 1", Some("Favorites")),
            make_bookmark(2, "Fav 2", Some(FAVORITES_FOLDER)),
            make_bookmark(3, "Fav 3", Some(LEGACY_FAVORITES_FOLDER)),
        ];

        let (folders, loose) = group_bookmarks_by_folder(&items);
        assert!(loose.is_empty());
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].0, FAVORITES_FOLDER);
        assert_eq!(
            folders[0].1.iter().map(|b| b.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }
}
