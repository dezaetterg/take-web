use gtk4::gio::{self, ActionEntry};
use gtk4::prelude::*;
use libadwaita as adw;
use std::rc::Rc;
use webkit6::prelude::*;

use super::{set_sidebar_visible, BrowserWindow, Inner, TRACKERS_URL};
use crate::browser::session_manager::SessionManager;
use crate::ui::app_menu::AppMenuAction;
use crate::ui::sidebar::{ActionHandler, SidebarAction};

mod library;
mod page_dispatch;
pub(crate) mod privacy_presets;
mod privacy_stats;
mod pwa;
mod reader_media;
mod settings_sync;
mod split_view;
mod theme;
mod wallpaper;

impl Inner {
    pub(crate) fn handle_app_menu_action(self: &Rc<Self>, action: AppMenuAction) {
        match action {
            AppMenuAction::NewTab => {
                self.open_user_tab();
            }
            AppMenuAction::NewWindow => {
                log::info!("AppMenu: NewWindow requested");
                if let Some(app) = self.window.application().and_downcast::<adw::Application>() {
                    let win = BrowserWindow::new(
                        &app,
                        self.is_test_suite,
                        &[],
                        self.is_private_mode.get(),
                    );
                    win.present();
                }
            }
            AppMenuAction::RestoreSession => {
                if self.is_private_mode.get() {
                    self.exit_private_browsing();
                }
                let to_restore = self.session.last_crashed.borrow().clone().or_else(|| {
                    self.session
                        .path
                        .as_ref()
                        .and_then(|p| SessionManager::load_session(p).ok().flatten())
                });

                if let Some(session) = to_restore {
                    if !session.tabs.is_empty() {
                        self.restore_session(&session);
                        self.toast(crate::i18n::tr("app.session_restored"));
                        self.banners.restore.set_visible_revealed(false);
                        let _ = self.session.last_crashed.borrow_mut().take();
                    } else {
                        self.toast(crate::i18n::tr("app.session_empty"));
                    }
                } else {
                    self.toast(crate::i18n::tr("app.session_not_found"));
                }
            }
            AppMenuAction::OpenBookmarks => {
                set_sidebar_visible(&self.split_view, true);
                self.toast(crate::i18n::tr("sidebar.bookmarks_opened"));
            }
            AppMenuAction::OpenHistory => {
                let h_opt = self.history_popover.borrow().clone();
                glib::idle_add_local_once(move || {
                    if let Some(popover) = h_opt {
                        popover.popup();
                    }
                });
            }
            AppMenuAction::OpenDownloads => {
                self.header.downloads_button.set_visible(true);
                let dl = self.downloads_popover.clone();
                glib::idle_add_local_once(move || {
                    dl.popup();
                });
            }
            AppMenuAction::OpenReadingList => {
                set_sidebar_visible(&self.split_view, true);
                self.toast(crate::i18n::tr("sidebar.reading_list_opened"));
            }
            AppMenuAction::ZoomIn => {
                self.zoom_in();
            }
            AppMenuAction::ZoomOut => {
                self.zoom_out();
            }
            AppMenuAction::ZoomReset => {
                self.zoom_reset();
            }
            AppMenuAction::Print => {
                self.print_current_tab();
            }
            AppMenuAction::ToggleFullscreen => {
                self.toggle_fullscreen();
            }
            AppMenuAction::FindInPage => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        self.find_bar.show_for_view(&view);
                    }
                }
            }
            AppMenuAction::TranslatePage => {
                if let Some(tab) = self.current_tab() {
                    let detected = tab.detected_lang.borrow().clone();
                    self.translator
                        .popover
                        .set_detected_language(detected.as_deref());
                }
                self.translator.popover.popup();
            }
            AppMenuAction::ToggleReaderMode => {
                self.toggle_reader_mode();
            }
            AppMenuAction::ToggleSplitView => {
                self.toggle_split_view();
            }
            AppMenuAction::InstallPwa => {
                self.install_current_page_as_pwa();
            }
            AppMenuAction::ToggleTheme => {
                self.toggle_theme();
            }
            AppMenuAction::OpenSettings => {
                self.open_settings_page();
            }
            AppMenuAction::OpenPrivacyReport => {
                self.open_tab(TRACKERS_URL, None, true);
            }
            AppMenuAction::OpenAbout => {
                self.open_settings_section(Some(
                    crate::ui::settings_window::state::SettingsSection::About,
                ));
            }
        }
    }

    pub(crate) fn connect_sidebar(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let handler: ActionHandler = Rc::new(move |action| {
            if let Some(this) = weak.upgrade() {
                this.handle_sidebar_action(action);
            }
        });
        self.sidebar.set_handler(handler);
    }

    pub(crate) fn register_tab_actions(self: &Rc<Self>) {
        let group = gio::SimpleActionGroup::new();

        let make = |name: &str, run: fn(&Rc<Inner>, &adw::TabPage)| {
            let weak = Rc::downgrade(self);
            ActionEntry::builder(name)
                .activate(move |_: &gio::SimpleActionGroup, _, _| {
                    let Some(this) = weak.upgrade() else {
                        return;
                    };
                    let page = this.context_page.borrow().clone();
                    if let Some(page) = page {
                        run(&this, &page);
                    }
                })
                .build()
        };

        group.add_action_entries([
            make("close", |this, page| this.tab_view().close_page(page)),
            make("close-others", |this, page| {
                this.tab_view().close_other_pages(page)
            }),
            make("close-right", |this, page| {
                this.tab_view().close_pages_after(page)
            }),
            make("pin", |this, page| {
                this.tab_view().set_page_pinned(page, !page.is_pinned())
            }),
            make("duplicate", |this, page| {
                if let Some(tab) = this.tab_for_page(page) {
                    let url = tab.logical_url();
                    this.open_tab(&url, Some(page), true);
                }
            }),
            make("mute", |this, page| {
                if let Some(tab) = this.tab_for_page(page) {
                    this.memory_manager.on_user_muted_toggle(tab.id);
                    tab.toggle_mute();
                }
            }),
            make("copy-url", |this, page| {
                if let Some(tab) = this.tab_for_page(page) {
                    this.window.clipboard().set_text(&tab.logical_url());
                    this.toast(crate::i18n::tr("app.link_copied"));
                }
            }),
        ]);

        self.window.insert_action_group("tab", Some(&group));
    }

    pub(crate) fn register_window_actions(self: &Rc<Self>, app: &adw::Application) {
        let make = |name: &str, run: fn(&Rc<Inner>)| {
            let weak = Rc::downgrade(self);
            ActionEntry::builder(name)
                .activate(move |_: &adw::ApplicationWindow, _, _| {
                    if let Some(this) = weak.upgrade() {
                        run(&this);
                    }
                })
                .build()
        };

        let weak = Rc::downgrade(self);
        let goto_tab = ActionEntry::builder("goto-tab")
            .parameter_type(Some(glib::VariantTy::INT32))
            .activate(move |_: &adw::ApplicationWindow, _, param| {
                if let (Some(this), Some(number)) =
                    (weak.upgrade(), param.and_then(|p| p.get::<i32>()))
                {
                    this.select_number(number);
                }
            })
            .build();

        self.window.add_action_entries([
            make("new-tab", |this| this.open_user_tab()),
            make("close-tab", |this| {
                if let Some(page) = this.tab_view().selected_page() {
                    this.tab_view().close_page(&page);
                }
            }),
            make("reopen-tab", |this| this.reopen_closed_tab()),
            make("next-tab", |this| this.select_relative(1)),
            make("prev-tab", |this| this.select_relative(-1)),
            make("focus-address", |this| this.header.focus_address()),
            make("reload", |this| {
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        view.reload();
                    }
                }
            }),
            make("go-back", |this| {
                if this.split.active.get() && this.split.focused.get() {
                    if let Some(ref view) = *this.split.web_view.borrow() {
                        view.go_back();
                        this.schedule_sync_chrome();
                        return;
                    }
                }
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        view.go_back();
                        this.schedule_sync_chrome();
                    }
                }
            }),
            make("go-forward", |this| {
                if this.split.active.get() && this.split.focused.get() {
                    if let Some(ref view) = *this.split.web_view.borrow() {
                        view.go_forward();
                        this.schedule_sync_chrome();
                        return;
                    }
                }
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        view.go_forward();
                        this.schedule_sync_chrome();
                    }
                }
            }),
            make("toggle-sidebar", |this| {
                set_sidebar_visible(&this.split_view, !this.split_view.shows_sidebar());
            }),
            make("bookmark", |this| this.show_bookmark_dialog()),
            make("reading-list", |this| this.add_current_to_reading_list()),
            make("find", |this| {
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        this.find_bar.show_for_view(&view);
                    }
                }
            }),
            make("translate-page", |this| {
                if let Some(tab) = this.current_tab() {
                    let detected = tab.detected_lang.borrow().clone();
                    this.translator
                        .popover
                        .set_detected_language(detected.as_deref());
                }
                this.translator.popover.popup();
            }),
            make("toggle-fullscreen", |this| {
                if this.window.is_fullscreen() {
                    this.leave_fullscreen();
                } else {
                    this.enter_fullscreen();
                }
            }),
            make("history", |this| {
                if let Some(hist) = this.history_popover.borrow().as_ref() {
                    hist.popup();
                }
            }),
            make("downloads", |this| {
                this.header.downloads_button.set_visible(true);
                this.downloads_popover.popup();
            }),
            make("settings", |this| {
                this.open_settings_page();
            }),
            make("toggle-tab-overview", |this| {
                this.toggle_tab_overview();
            }),
            make("print", |this| {
                this.print_current_tab();
            }),
            make("new-window", |this| {
                if let Some(app) = this.window.application().and_downcast::<adw::Application>() {
                    let win = BrowserWindow::new(
                        &app,
                        this.is_test_suite,
                        &[],
                        this.is_private_mode.get(),
                    );
                    win.present();
                }
            }),
            make("toggle-private-mode", |this| {
                if this.is_private_mode.get() {
                    this.exit_private_browsing();
                } else {
                    this.enter_private_browsing();
                }
            }),
            make("lock-private-session", |this| {
                if this.session_guard.has_password() {
                    this.session_guard.set_locked(true);
                }
                if this.is_private_mode.get() {
                    this.exit_private_browsing();
                }
            }),
            make("zoom-in", |this| {
                this.zoom_in();
            }),
            make("zoom-out", |this| {
                this.zoom_out();
            }),
            make("zoom-reset", |this| {
                this.zoom_reset();
            }),
            make("toggle-split-view", |this| this.toggle_split_view()),
            make("toggle-reader-mode", |this| this.toggle_reader_mode()),
            make("toggle-devtools", |this| this.toggle_devtools()),
            make("install-pwa", |this| this.install_current_page_as_pwa()),
            goto_tab,
        ]);

        let accels: [(&str, &[&str]); 31] = [
            ("win.new-tab", &["<Primary>t"]),
            ("win.new-window", &["<Primary>n"]),
            ("win.close-tab", &["<Primary>w"]),
            ("win.reopen-tab", &["<Primary><Shift>t"]),
            ("win.next-tab", &["<Primary>Tab", "<Primary>Page_Down"]),
            ("win.prev-tab", &["<Primary><Shift>Tab", "<Primary>Page_Up"]),
            ("win.focus-address", &["<Primary>l", "<Alt>d"]),
            ("win.reload", &["<Primary>r", "F5"]),
            ("win.go-back", &["<Alt>Left"]),
            ("win.go-forward", &["<Alt>Right"]),
            ("win.toggle-sidebar", &["<Primary><Shift>s"]),
            ("win.toggle-split-view", &["F3", "<Primary>backslash"]),
            ("win.toggle-reader-mode", &["F9", "<Primary><Alt>r"]),
            ("win.bookmark", &["<Primary>d"]),
            ("win.reading-list", &["<Primary><Shift>d"]),
            ("win.find", &["<Primary>f"]),
            ("win.translate-page", &["<Alt><Shift>t"]),
            ("win.toggle-fullscreen", &["F11"]),
            ("win.history", &["<Primary>h"]),
            ("win.downloads", &["<Primary>j"]),
            ("win.settings", &["<Primary>comma"]),
            (
                "win.toggle-tab-overview",
                &["<Primary><Shift>o", "<Primary><Shift>e", "F10"],
            ),
            ("win.toggle-devtools", &["F12", "<Primary><Shift>i"]),
            ("win.toggle-private-mode", &["<Primary><Shift>p"]),
            ("win.lock-private-session", &["<Primary><Shift>l"]),
            ("win.print", &["<Primary>p"]),
            (
                "win.zoom-in",
                &["<Primary>plus", "<Primary>equal", "<Primary>KP_Add"],
            ),
            ("win.zoom-out", &["<Primary>minus", "<Primary>KP_Subtract"]),
            ("win.zoom-reset", &["<Primary>0", "<Primary>KP_0"]),
            ("win.goto-tab(9)", &["<Primary>9"]),
            ("win.goto-tab(1)", &["<Primary>1"]),
        ];
        for (action, keys) in accels {
            app.set_accels_for_action(action, keys);
        }
        for number in 2..=8 {
            app.set_accels_for_action(
                &format!("win.goto-tab({number})"),
                &[&format!("<Primary>{number}")],
            );
        }
    }

    pub(crate) fn handle_sidebar_action(self: &Rc<Self>, action: SidebarAction) {
        match action {
            SidebarAction::ClosePrivateSession => self.wipe_private_session(),
            SidebarAction::NewTab => self.open_user_tab(),
            SidebarAction::NewGroup => {
                if self.is_private_mode.get() {
                    self.toast(crate::i18n::tr("app.groups_disabled_in_private"));
                } else {
                    self.prompt_group_name(None);
                }
            }
            SidebarAction::AddBookmark => {
                if self.is_private_mode.get() {
                    self.toast(crate::i18n::tr("app.bookmarks_disabled_in_private"));
                } else {
                    self.show_bookmark_dialog();
                }
            }
            SidebarAction::SelectTab(page) => {
                if self.tab_view().page_position(&page) >= 0 {
                    self.tab_view().set_selected_page(&page);
                }
            }
            SidebarAction::CloseTab(page) => {
                if self.tab_view().page_position(&page) >= 0 {
                    self.tab_view().close_page(&page);
                }
            }
            SidebarAction::CycleTabGroup(pages) => {
                let selected = self.tab_view().selected_page();
                let next_page = if let Some(curr) = selected {
                    if let Some(pos) = pages.iter().position(|p| p == &curr) {
                        pages[(pos + 1) % pages.len()].clone()
                    } else {
                        pages.first().cloned().unwrap_or(curr)
                    }
                } else if let Some(first) = pages.first().cloned() {
                    first
                } else {
                    return;
                };
                if self.tab_view().page_position(&next_page) >= 0 {
                    self.tab_view().set_selected_page(&next_page);
                }
            }
            SidebarAction::CloseDuplicateTab(pages) => {
                let selected = self.tab_view().selected_page();
                let to_close = if let Some(curr) = selected {
                    if pages.iter().any(|p| p == &curr) {
                        curr
                    } else {
                        pages.last().cloned().unwrap_or(curr)
                    }
                } else if let Some(last) = pages.last().cloned() {
                    last
                } else {
                    return;
                };
                if self.tab_view().page_position(&to_close) >= 0 {
                    self.tab_view().close_page(&to_close);
                }
            }
            SidebarAction::TabContextMenu(page, rect) => self.popup_tab_menu(&page, &rect),
            SidebarAction::ReorderTabs {
                pages,
                target,
                insert_after,
            } => {
                let tv = self.tab_view().clone();
                if tv.page_position(&target) >= 0 {
                    let ordered: Vec<_> = if insert_after {
                        pages.into_iter().rev().collect()
                    } else {
                        pages
                    };
                    let mut changed = false;
                    for page in ordered {
                        let source_pos = tv.page_position(&page);
                        let target_pos = tv.page_position(&target);
                        if source_pos < 0 || target_pos < 0 {
                            continue;
                        }
                        if let Some(dest) = compute_tab_reorder_target(
                            source_pos,
                            target_pos,
                            insert_after,
                            page.is_pinned(),
                            tv.n_pinned_pages(),
                            tv.n_pages(),
                        ) {
                            tv.reorder_page(&page, dest);
                            changed = true;
                        }
                    }
                    if changed {
                        self.refresh_tabs_and_groups();
                    }
                }
            }
            SidebarAction::SelectGroup(id) => self.switch_group(id),
            SidebarAction::RenameGroup(id) => self.prompt_group_name(Some(id)),
            SidebarAction::DeleteGroup(id) => self.delete_group(&id),
            SidebarAction::CloseGroupTabs(id) => self.close_group_tabs(&id),
            SidebarAction::ReorderGroups {
                source_id,
                target_id,
                insert_after,
            } => {
                if !self.is_private_mode.get() {
                    if let Ok(groups) = self.db.get_tab_groups() {
                        let ids: Vec<String> = groups.into_iter().map(|g| g.id).collect();
                        if let Some(ordered) =
                            reorder_ids(&ids, &source_id, &target_id, insert_after)
                        {
                            if let Err(err) = self.db.reorder_tab_groups(&ordered) {
                                log::warn!("failed to reorder tab groups: {err}");
                            } else {
                                self.invalidate_tab_group_cache();
                                self.refresh_tabs_and_groups();
                            }
                        }
                    }
                }
            }
            SidebarAction::OpenUrl(url) => self.open_in_current_tab(&url),
            SidebarAction::OpenUrlInNewTab(url) => {
                self.open_tab(&url, None, false);
            }
            SidebarAction::OpenReadingItem {
                id,
                url,
                offline_path,
            } => {
                if let Some(canonical) = offline_path
                    .as_deref()
                    .and_then(|p| library::validate_offline_reading_path(std::path::Path::new(p)))
                {
                    let uri = gio::File::for_path(&canonical).uri();
                    self.open_in_current_tab(uri.as_str());
                    self.toast(crate::i18n::tr("app.offline_copy_opened"));
                } else {
                    self.open_in_current_tab(&url);
                    self.toast(crate::i18n::tr("app.offline_copy_not_found"));
                }
                if let Err(err) = self.db.mark_reading_item_read(id, true) {
                    log::warn!("cannot mark reading item {id} as read: {err}");
                }
                self.library_changed();
            }
            SidebarAction::ToggleRead { id, read } => {
                if let Err(err) = self.db.mark_reading_item_read(id, read) {
                    log::warn!("cannot update reading item {id}: {err}");
                } else if read {
                    self.toast(crate::i18n::tr("app.marked_as_read"));
                } else {
                    self.toast(crate::i18n::tr("app.marked_as_unread"));
                }
                self.library_changed();
            }
            SidebarAction::DeleteReadingItem(id) => {
                let snapshot = self.db.get_reading_item_by_id(id).ok().flatten();
                match self.db.delete_reading_item(id) {
                    Ok(offline_path) => {
                        let canonical_archive = offline_path.as_deref().and_then(|p| {
                            library::validate_offline_reading_path(std::path::Path::new(p))
                        });
                        if let Some(ref canonical) = canonical_archive {
                            self.pending_archive_deletes
                                .borrow_mut()
                                .push(canonical.clone());
                        }
                        let weak_restore = Rc::downgrade(self);
                        let weak_dismiss = Rc::downgrade(self);
                        let archive_for_undo = canonical_archive.clone();
                        let archive_for_dismiss = canonical_archive;
                        self.toast_with_undo(
                            crate::i18n::tr("app.removed_from_reading_list"),
                            move || {
                                if let (Some(this), Some(ref item)) =
                                    (weak_restore.upgrade(), &snapshot)
                                {
                                    if !this.is_private_mode.get() {
                                        if let Some(ref canonical) = archive_for_undo {
                                            this.pending_archive_deletes
                                                .borrow_mut()
                                                .retain(|p| p != canonical);
                                        }
                                        if restore_deleted_reading_item(&this.db, item).is_ok() {
                                            this.library_changed();
                                        }
                                    }
                                }
                            },
                            move || {
                                if let Some(ref canonical) = archive_for_dismiss {
                                    if let Some(this) = weak_dismiss.upgrade() {
                                        this.pending_archive_deletes
                                            .borrow_mut()
                                            .retain(|p| p != canonical);
                                    }
                                    if let Err(err) = std::fs::remove_file(canonical) {
                                        if err.kind() != std::io::ErrorKind::NotFound {
                                            log::warn!("cannot remove offline archive file: {err}");
                                        }
                                    } else {
                                        log::info!("Removed offline archive file");
                                    }
                                }
                            },
                        );
                    }
                    Err(err) => {
                        log::warn!("cannot delete reading item {id}: {err}");
                        self.toast(crate::i18n::tr("app.delete_page_failed"));
                    }
                }
                self.library_changed();
            }
            SidebarAction::ReorderReadingItems {
                source_id,
                target_id,
                insert_after,
            } => {
                if !self.is_private_mode.get() {
                    if let Ok(items) = self.db.get_reading_list(false) {
                        let ids: Vec<i64> = items.into_iter().map(|i| i.id).collect();
                        if let Some(ordered) =
                            reorder_ids(&ids, &source_id, &target_id, insert_after)
                        {
                            if let Err(err) = self.db.reorder_reading_list(&ordered) {
                                log::warn!("failed to reorder reading list: {err}");
                            } else {
                                self.library_changed();
                            }
                        }
                    }
                }
            }
            SidebarAction::DeleteBookmark(id) => {
                let snapshot = self.db.get_bookmark_by_id(id).ok().flatten();
                match self.db.delete_bookmark(id) {
                    Ok(()) => {
                        let weak_restore = Rc::downgrade(self);
                        self.toast_with_undo(
                            crate::i18n::tr("app.bookmark_deleted"),
                            move || {
                                if let (Some(this), Some(ref bm)) =
                                    (weak_restore.upgrade(), &snapshot)
                                {
                                    if !this.is_private_mode.get()
                                        && restore_deleted_bookmark(&this.db, bm).is_ok()
                                    {
                                        this.library_changed();
                                    }
                                }
                            },
                            || {},
                        );
                    }
                    Err(err) => {
                        log::warn!("cannot delete bookmark {id}: {err}");
                        self.toast(crate::i18n::tr("app.bookmark_delete_failed"));
                    }
                }
                self.library_changed();
            }
            SidebarAction::ReorderBookmarks {
                source_id,
                target_id,
                folder,
                insert_after,
            } => {
                if !self.is_private_mode.get() {
                    let scoped_ids: Option<Vec<i64>> = match folder.as_deref() {
                        Some(f) if !f.is_empty() => self
                            .db
                            .get_bookmarks(Some(f))
                            .ok()
                            .map(|bms| bms.into_iter().map(|b| b.id).collect()),
                        _ => self.db.get_bookmarks(None).ok().map(|bms| {
                            bms.into_iter()
                                .filter(|b| b.folder.as_deref().unwrap_or("").is_empty())
                                .map(|b| b.id)
                                .collect()
                        }),
                    };
                    if let Some(ids) = scoped_ids {
                        if let Some(ordered) =
                            reorder_ids(&ids, &source_id, &target_id, insert_after)
                        {
                            if let Err(err) = self.db.reorder_bookmarks(&ordered) {
                                log::warn!("failed to reorder bookmarks: {err}");
                            } else {
                                self.library_changed();
                            }
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn toggle_devtools(&self) {
        let is_private_mode = self.is_private_mode.get();
        let session_locked = self.session_guard.is_locked();
        if is_private_mode && session_locked {
            return;
        }
        let target_view = if self.split.active.get() && self.split.focused.get() {
            self.split.web_view.borrow().clone()
        } else {
            self.current_tab().and_then(|t| t.view())
        };
        let Some(view) = target_view else {
            return;
        };
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        if !can_toggle_devtools(
            is_private_mode,
            session_locked,
            &uri,
            self.is_test_suite,
            cfg!(debug_assertions),
        ) {
            return;
        }
        if let Some(inspector) = view.inspector() {
            if inspector.is_attached() || inspector.web_view().is_some() {
                inspector.close();
            } else {
                if let Some(settings) = webkit6::prelude::WebViewExt::settings(&view) {
                    settings.set_enable_developer_extras(true);
                }
                inspector.show();
            }
        }
    }
}

fn compute_tab_reorder_target(
    source_pos: i32,
    target_pos: i32,
    insert_after: bool,
    is_pinned: bool,
    n_pinned: i32,
    n_pages: i32,
) -> Option<i32> {
    if n_pages <= 1
        || source_pos < 0
        || target_pos < 0
        || source_pos >= n_pages
        || target_pos >= n_pages
        || source_pos == target_pos
    {
        return None;
    }
    let raw = if source_pos < target_pos {
        if insert_after {
            target_pos
        } else {
            target_pos - 1
        }
    } else if insert_after {
        target_pos + 1
    } else {
        target_pos
    };
    let (min_pos, max_pos) = if is_pinned {
        (0, (n_pinned - 1).clamp(0, n_pages - 1))
    } else {
        (n_pinned.clamp(0, n_pages - 1), n_pages - 1)
    };
    let clamped = raw.clamp(min_pos, max_pos);
    (clamped != source_pos).then_some(clamped)
}

fn reorder_ids<T: PartialEq + Clone>(
    items: &[T],
    source: &T,
    target: &T,
    insert_after: bool,
) -> Option<Vec<T>> {
    if source == target {
        return None;
    }
    let src_idx = items.iter().position(|x| x == source)?;
    let _ = items.iter().position(|x| x == target)?;
    let moved = items[src_idx].clone();
    let mut next: Vec<T> = items
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != src_idx)
        .map(|(_, v)| v.clone())
        .collect();
    let tgt_idx = next.iter().position(|x| x == target)?;
    let insert_idx = if insert_after { tgt_idx + 1 } else { tgt_idx };
    next.insert(insert_idx, moved);
    if next.as_slice() == items {
        None
    } else {
        Some(next)
    }
}

fn can_toggle_devtools(
    is_private_mode: bool,
    session_locked: bool,
    uri: &str,
    is_test_suite: bool,
    debug_assertions: bool,
) -> bool {
    if is_private_mode && session_locked {
        return false;
    }
    if crate::browser::engine::BrowserEngine::is_internal_uri(uri)
        && !is_test_suite
        && !debug_assertions
    {
        return false;
    }
    true
}

pub(crate) fn restore_deleted_bookmark(
    db: &crate::storage::BrowserDatabase,
    bm: &crate::storage::models::Bookmark,
) -> rusqlite::Result<i64> {
    db.add_bookmark(&bm.title, &bm.url, bm.folder.as_deref())
}

pub(crate) fn restore_deleted_reading_item(
    db: &crate::storage::BrowserDatabase,
    item: &crate::storage::models::ReadingItem,
) -> rusqlite::Result<i64> {
    let new_id = db.add_reading_item(
        &item.title,
        &item.url,
        &item.domain,
        item.preview_text.as_deref(),
    )?;
    if item.is_read {
        let _ = db.mark_reading_item_read(new_id, true);
    }
    if let Some(ref p) = item.offline_path {
        let _ = db.set_reading_item_offline_path(new_id, Some(p));
    }
    Ok(new_id)
}

#[cfg(test)]
mod tests {
    use super::{
        can_toggle_devtools, compute_tab_reorder_target, reorder_ids, restore_deleted_bookmark,
        restore_deleted_reading_item,
    };

    #[test]
    fn test_compute_tab_reorder_target() {
        // [A, B, C, D]: move A(0) before C(2) -> 1; move A(0) after C(2) -> 2
        assert_eq!(
            compute_tab_reorder_target(0, 2, false, false, 0, 4),
            Some(1)
        );
        assert_eq!(compute_tab_reorder_target(0, 2, true, false, 0, 4), Some(2));
        // Move C(2) before A(0) -> 0; move C(2) after A(0) -> 1
        assert_eq!(
            compute_tab_reorder_target(2, 0, false, false, 0, 4),
            Some(0)
        );
        assert_eq!(compute_tab_reorder_target(2, 0, true, false, 0, 4), Some(1));
        // Adjacent no-ops return None
        assert_eq!(compute_tab_reorder_target(0, 1, false, false, 0, 4), None);
        assert_eq!(compute_tab_reorder_target(1, 0, true, false, 0, 4), None);
        // Pinned bounds are respected
        assert_eq!(compute_tab_reorder_target(2, 0, false, false, 2, 4), None);
        assert_eq!(
            compute_tab_reorder_target(3, 0, false, false, 2, 4),
            Some(2)
        );
        assert_eq!(compute_tab_reorder_target(0, 3, true, true, 2, 4), Some(1));
    }

    #[test]
    fn test_reorder_ids() {
        let items = vec![10, 20, 30, 40];
        assert_eq!(
            reorder_ids(&items, &10, &30, true),
            Some(vec![20, 30, 10, 40])
        );
        assert_eq!(
            reorder_ids(&items, &10, &30, false),
            Some(vec![20, 10, 30, 40])
        );
        assert_eq!(
            reorder_ids(&items, &40, &20, false),
            Some(vec![10, 40, 20, 30])
        );
        assert_eq!(
            reorder_ids(&items, &40, &20, true),
            Some(vec![10, 20, 40, 30])
        );
        assert_eq!(reorder_ids(&items, &10, &20, false), None);
        assert_eq!(reorder_ids(&items, &20, &10, true), None);
    }

    #[test]
    fn test_can_toggle_devtools() {
        // Locked private guard must still allow DevTools on normal tabs
        assert!(can_toggle_devtools(
            false,
            true,
            "https://example.com",
            false,
            false
        ));
        // Locked private guard must block DevTools on private tabs
        assert!(!can_toggle_devtools(
            true,
            true,
            "https://example.com",
            false,
            false
        ));
        // Internal pages are blocked in release mode, allowed in test-suite or debug builds
        assert!(!can_toggle_devtools(
            false,
            false,
            "take://settings/",
            false,
            false
        ));
        assert!(can_toggle_devtools(
            false,
            false,
            "take://settings/",
            true,
            false
        ));
        assert!(can_toggle_devtools(
            false,
            false,
            "take://settings/",
            false,
            true
        ));
    }

    #[test]
    fn undo_toast_restores_deleted_bookmark_and_reading_item_and_defers_archive_delete() {
        use gtk4::glib::object::ObjectExt;
        use std::rc::Rc;

        crate::ui::gtk_test::run_on_gtk_thread(|| {
            if gtk4::gdk::Display::default().is_none() {
                eprintln!("Skipping undo toast test: missing GDK display");
                return;
            }

            let db = Rc::new(crate::storage::BrowserDatabase::in_memory().expect("in-memory db"));
            let bm_id = db
                .add_bookmark("Rust", "https://www.rust-lang.org", Some("Favorites"))
                .expect("add bookmark");
            let bm_snap = db
                .get_bookmark_by_id(bm_id)
                .expect("read bookmark")
                .expect("bookmark exists");
            db.delete_bookmark(bm_id).expect("delete bookmark");
            assert!(db.get_bookmarks(Some("Favorites")).unwrap().is_empty());

            let db_bm = Rc::clone(&db);
            let bm_toast = crate::ui::window::build_undo_toast(
                "Bookmark deleted",
                move || {
                    let _ = restore_deleted_bookmark(&db_bm, &bm_snap);
                },
                || {},
            );
            bm_toast.emit_by_name::<()>("button-clicked", &[]);
            bm_toast.emit_by_name::<()>("dismissed", &[]);
            let restored_bms = db.get_bookmarks(Some("Favorites")).unwrap();
            assert_eq!(restored_bms.len(), 1);
            assert_eq!(restored_bms[0].url, "https://www.rust-lang.org");
            assert_eq!(restored_bms[0].title, "Rust");
            assert_eq!(restored_bms[0].folder.as_deref(), Some("Favorites"));

            let archive_undo =
                std::env::temp_dir().join(format!("takeweb_undo_keep_{}.mht", std::process::id()));
            std::fs::write(&archive_undo, b"offline-content").expect("write archive");
            let r1_id = db
                .add_reading_item("Article 1", "https://example.org/a1", "example.org", None)
                .expect("add reading item 1");
            db.mark_reading_item_read(r1_id, true).expect("mark read");
            db.set_reading_item_offline_path(r1_id, archive_undo.to_str())
                .expect("set offline path");
            let r1_snap = db
                .get_reading_item_by_id(r1_id)
                .expect("read item")
                .expect("item exists");
            db.delete_reading_item(r1_id).expect("delete reading item");

            let db_r1 = Rc::clone(&db);
            let arch1_rm = archive_undo.clone();
            let r1_toast = crate::ui::window::build_undo_toast(
                "Removed",
                move || {
                    let _ = restore_deleted_reading_item(&db_r1, &r1_snap);
                },
                move || {
                    let _ = std::fs::remove_file(&arch1_rm);
                },
            );
            r1_toast.emit_by_name::<()>("button-clicked", &[]);
            r1_toast.emit_by_name::<()>("dismissed", &[]);
            let items = db.get_reading_list(false).unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].url, "https://example.org/a1");
            assert!(items[0].is_read);
            assert_eq!(items[0].offline_path.as_deref(), archive_undo.to_str());
            assert!(archive_undo.exists());
            let _ = std::fs::remove_file(&archive_undo);

            let archive_drop =
                std::env::temp_dir().join(format!("takeweb_undo_drop_{}.mht", std::process::id()));
            std::fs::write(&archive_drop, b"offline-content").expect("write archive");
            let r2_id = db
                .add_reading_item("Article 2", "https://example.org/a2", "example.org", None)
                .expect("add reading item 2");
            db.set_reading_item_offline_path(r2_id, archive_drop.to_str())
                .expect("set offline path");
            let r2_snap = db
                .get_reading_item_by_id(r2_id)
                .expect("read item")
                .expect("item exists");
            db.delete_reading_item(r2_id).expect("delete reading item");

            let db_r2 = Rc::clone(&db);
            let arch2_rm = archive_drop.clone();
            let r2_toast = crate::ui::window::build_undo_toast(
                "Removed",
                move || {
                    let _ = restore_deleted_reading_item(&db_r2, &r2_snap);
                },
                move || {
                    let _ = std::fs::remove_file(&arch2_rm);
                },
            );
            r2_toast.emit_by_name::<()>("dismissed", &[]);
            assert!(!db
                .get_reading_list(false)
                .unwrap()
                .iter()
                .any(|i| i.url == "https://example.org/a2"));
            assert!(!archive_drop.exists());
        });
    }
}
