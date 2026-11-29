use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Entry, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;
use webkit6::SaveMode;

use super::super::{host_of, is_web_url, Inner, PREVIEW_SCRIPT, START_URL};
use crate::storage::database::FAVORITES_FOLDER;

impl Inner {
    pub(crate) fn is_bookmarked(&self, url: &str) -> bool {
        is_web_url(url) && self.library.bookmark_urls.borrow().contains(url)
    }

    pub(crate) fn refresh_library(&self) {
        if self.is_private_mode.get() {
            self.sidebar.render_reading_list(&[]);
            self.sidebar.render_bookmarks(&[]);
            self.library.reading_list_domains.borrow_mut().clear();
            if let Ok(urls) = self.db.get_all_bookmark_urls() {
                *self.library.bookmark_urls.borrow_mut() = urls;
            }
            return;
        }
        match self.db.get_reading_list(false) {
            Ok(items) => {
                *self.library.reading_list_domains.borrow_mut() = items
                    .iter()
                    .map(|i| crate::browser::favicon::FaviconManager::extract_domain(&i.url))
                    .collect();
                self.sidebar.render_reading_list(&items);
            }
            Err(err) => log::warn!("cannot load reading list: {err}"),
        }
        match self.db.get_bookmarks(None) {
            Ok(bookmarks) => {
                *self.library.bookmark_urls.borrow_mut() =
                    bookmarks.iter().map(|b| b.url.clone()).collect();
                self.sidebar.render_bookmarks(&bookmarks);
            }
            Err(err) => log::warn!("cannot load bookmarks: {err}"),
        }
    }

    pub(crate) fn library_changed(&self) {
        self.refresh_library();
        self.sync_chrome();
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            let is_start = logical.trim_end_matches('/') == START_URL
                || tab
                    .view()
                    .and_then(|v| v.uri())
                    .map(|u| u.starts_with("take://start") || u.starts_with("about:start"))
                    .unwrap_or(false);
            if is_start {
                if let Some(view) = tab.view() {
                    self.push_start_page_data(&view);
                }
            }
        }
    }

    pub(crate) fn show_bookmark_dialog(self: &Rc<Self>) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        if self.is_private_mode.get() || tab.is_private {
            self.toast(crate::i18n::tr("app.bookmarks_disabled_in_private"));
            return;
        }
        let url = tab.logical_url();
        if !is_web_url(&url) {
            self.toast(crate::i18n::tr("app.cannot_bookmark_page"));
            return;
        }

        let existing = self
            .db
            .get_bookmarks(None)
            .ok()
            .and_then(|all| all.into_iter().find(|b| b.url == url));
        let title = existing
            .as_ref()
            .map(|b| b.title.clone())
            .or_else(|| {
                tab.view()
                    .and_then(|v| v.title())
                    .map(|t| t.to_string())
                    .filter(|t| !t.is_empty())
            })
            .or_else(|| host_of(&url))
            .unwrap_or_else(|| url.clone());
        let folder = existing
            .as_ref()
            .and_then(|b| b.folder.clone())
            .map(|f| {
                if crate::storage::database::is_favorites_folder(&f) {
                    crate::i18n::tr("app.bookmark_folder_favorites").to_string()
                } else {
                    f
                }
            })
            .unwrap_or_else(|| crate::i18n::tr("app.bookmark_folder_favorites").to_string());

        let title_entry = Entry::builder()
            .text(&title)
            .activates_default(true)
            .build();
        let folder_entry = Entry::builder()
            .text(&folder)
            .placeholder_text(crate::i18n::tr("app.folder_optional_placeholder"))
            .activates_default(true)
            .build();
        let form = GtkBox::new(Orientation::Vertical, 8);
        form.append(&title_entry);
        form.append(&folder_entry);

        let dialog = adw::AlertDialog::new(
            Some(if existing.is_some() {
                crate::i18n::tr("app.edit_bookmark_dialog")
            } else {
                crate::i18n::tr("app.new_bookmark_dialog")
            }),
            Some(&url),
        );
        dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
        if existing.is_some() {
            dialog.add_response("remove", crate::i18n::tr("app.delete"));
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        }
        dialog.add_response("save", crate::i18n::tr("app.save"));
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        dialog.set_extra_child(Some(&form));

        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            match response {
                "save" => {
                    let name = title_entry.text().trim().to_string();
                    let name = if name.is_empty() { url.clone() } else { name };
                    let folder_text = folder_entry.text().trim().to_string();
                    let folder = (!folder_text.is_empty()).then(|| {
                        if folder_text == crate::i18n::tr("app.bookmark_folder_favorites")
                            || crate::storage::database::is_favorites_folder(&folder_text)
                        {
                            FAVORITES_FOLDER.to_string()
                        } else {
                            folder_text
                        }
                    });
                    match this.db.add_bookmark(&name, &url, folder.as_deref()) {
                        Ok(_) => this.toast(crate::i18n::tr("app.bookmark_saved")),
                        Err(err) => {
                            log::warn!("cannot save bookmark {url}: {err}");
                            this.toast(crate::i18n::tr("app.bookmark_save_failed"));
                        }
                    }
                    this.library_changed();
                }
                "remove" => {
                    if let Err(err) = this.db.delete_bookmark_by_url(&url) {
                        log::warn!("cannot remove bookmark {url}: {err}");
                    }
                    this.library_changed();
                }
                _ => {}
            }
        });
        dialog.present(Some(&self.window));
    }

    pub(crate) fn add_current_to_reading_list(self: &Rc<Self>) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        if self.is_private_mode.get() || tab.is_private {
            self.toast(crate::i18n::tr("app.cannot_add_reading_list"));
            return;
        }
        let url = tab.logical_url();
        if !is_web_url(&url) {
            self.toast(crate::i18n::tr("app.cannot_add_reading_list"));
            return;
        }

        let domain = host_of(&url).unwrap_or_else(|| url.clone());
        let title = tab
            .view()
            .and_then(|v| v.title())
            .map(|t| t.to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| domain.clone());

        let Some(web_view) = tab.view() else {
            return;
        };
        let weak = Rc::downgrade(self);
        web_view.clone().evaluate_javascript(
            PREVIEW_SCRIPT,
            Some(crate::browser::engine::IPC_WORLD),
            None,
            None::<&gio::Cancellable>,
            move |result| {
                let preview = match result {
                    Ok(value) if value.is_string() => {
                        Some(value.to_str().to_string()).filter(|text| !text.is_empty())
                    }
                    Ok(_) => None,
                    Err(err) => {
                        log::warn!("cannot read page preview: {err}");
                        None
                    }
                };
                let Some(this) = weak.upgrade() else {
                    return;
                };
                match this
                    .db
                    .add_reading_item(&title, &url, &domain, preview.as_deref())
                {
                    Ok(id) => {
                        this.toast(crate::i18n::tr("app.added_to_reading_list"));
                        this.library_changed();

                        // Asynchronously save MHTML archive for offline reading
                        let mut offline_dir = glib::user_data_dir();
                        offline_dir.push("takeweb");
                        offline_dir.push("offline_reading");
                        if let Err(e) = std::fs::create_dir_all(&offline_dir) {
                            log::warn!("Failed to create offline reading directory: {e}");
                            return;
                        }
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let p700 = std::fs::Permissions::from_mode(0o700);
                            if let Some(parent) = offline_dir.parent() {
                                let _ = std::fs::set_permissions(parent, p700.clone());
                            }
                            let _ = std::fs::set_permissions(&offline_dir, p700);
                        }

                        let timestamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let file_path = offline_dir.join(format!("page_{id}_{timestamp}.mht"));
                        let file_path_str = file_path.to_string_lossy().to_string();
                        let gio_file = gio::File::for_path(&file_path);

                        let weak_offline = weak.clone();
                        let file_path_perm = file_path.clone();
                        web_view.save_to_file(
                            &gio_file,
                            SaveMode::Mhtml,
                            None::<&gio::Cancellable>,
                            move |save_res| match save_res {
                                Ok(()) => {
                                    #[cfg(unix)]
                                    {
                                        use std::os::unix::fs::PermissionsExt;
                                        let _ = std::fs::set_permissions(
                                            &file_path_perm,
                                            std::fs::Permissions::from_mode(0o600),
                                        );
                                    }
                                    log::info!("Saved offline MHTML archive to {file_path_str}");
                                    if let Some(this) = weak_offline.upgrade() {
                                        if let Err(e) = this
                                            .db
                                            .set_reading_item_offline_path(id, Some(&file_path_str))
                                        {
                                            log::warn!(
                                                "Failed to set offline path in database: {e}"
                                            );
                                        }
                                        this.toast(crate::i18n::tr("app.offline_saved"));
                                        this.library_changed();
                                    }
                                }
                                Err(err) => {
                                    log::warn!(
                                        "Failed to save MHTML archive {file_path_str}: {err}"
                                    );
                                    if let Some(this) = weak_offline.upgrade() {
                                        this.toast(crate::i18n::tr("app.offline_save_failed"));
                                    }
                                }
                            },
                        );
                    }
                    Err(err) => {
                        log::warn!("cannot add {url} to reading list: {err}");
                        this.toast(crate::i18n::tr("app.save_page_failed"));
                    }
                }
            },
        );
    }
}
