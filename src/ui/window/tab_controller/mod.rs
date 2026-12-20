use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{EventControllerScroll, EventControllerScrollFlags, PopoverMenu};
use libadwaita as adw;
use webkit6::prelude::*;

use super::{tab_menu, BrowserWindow, Inner, START_URL, WELCOME_URL};
use crate::ui::sidebar::{GroupEntry, TabEntry};
use crate::ui::tab::BrowserTab;
use crate::ui::window::session::{ClosedTab, MAX_CLOSED_TABS};

thread_local! {
    pub(crate) static DETACHED_TABS: RefCell<Vec<(usize, Rc<BrowserTab>)>> = const { RefCell::new(Vec::new()) };
}

mod groups;
mod lifecycle;
mod policy;
mod signals;

impl Inner {
    pub(crate) fn open_tab(
        self: &Rc<Self>,
        url: &str,
        parent: Option<&adw::TabPage>,
        select: bool,
    ) -> Rc<BrowserTab> {
        let is_priv = self.is_private_mode.get();
        let target_view = self.tab_view();
        let active_tab = self.current_tab();
        let effective_parent = match parent {
            Some(p) => Some(p),
            None if self.prefs.open_tabs_related.get() => active_tab.as_ref().map(|t| &t.page),
            None => None,
        };
        if !select {
            self.is_creating_tab.set(true);
            let tab = Rc::new(BrowserTab::new_lazy(
                url,
                target_view,
                effective_parent,
                is_priv,
            ));
            self.is_creating_tab.set(false);
            self.register_tab(&tab);
            return tab;
        }

        self.is_creating_tab.set(true);
        let tab = Rc::new(if is_priv {
            BrowserTab::new_private(&self.engine.borrow(), target_view, effective_parent)
        } else {
            BrowserTab::new(&self.engine.borrow(), target_view, effective_parent)
        });
        self.is_creating_tab.set(false);
        self.register_tab(&tab);
        let https_only = {
            let engine = self.engine.borrow();
            if let Some(view) = tab.view() {
                engine.apply_settings_for_uri(&view, url);
            }
            engine.is_https_only()
        };
        self.sync_letterboxing_for_tab(&tab, Some(url));
        tab.load_url(url, https_only);
        target_view.set_selected_page(&tab.page);
        self.enforce_max_live_tabs();
        tab
    }

    pub(crate) fn effective_start_url(&self) -> String {
        if let Ok(Some(custom)) = self.db.get_setting("custom_start_page_url") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() && trimmed != "take://start" {
                return self.engine.borrow().resolve_url_for(trimmed);
            }
        }
        START_URL.to_string()
    }

    pub(crate) fn open_user_tab(self: &Rc<Self>) {
        let start = self.effective_start_url();
        self.open_tab(&start, None, true);
        self.header.focus_address();
    }

    pub(crate) fn toggle_tab_overview(self: &Rc<Self>) {
        let overview = self.overview.overview.borrow().clone();
        overview.set_open(!overview.is_open());
    }

    pub(crate) fn wire_tab_overview_signals(self: &Rc<Self>, overview: &adw::TabOverview) {
        let weak_dock = Rc::downgrade(self);
        overview.connect_open_notify(move |ov| {
            let open = ov.is_open();
            if let Some(this) = weak_dock.upgrade() {
                if *this.overview.overview.borrow() == *ov {
                    this.overview.dock.set_visible(open);
                }
            }
        });
    }

    pub(crate) fn detach_tab_overview_for_view_switch(&self) -> bool {
        self.overview.detach_for_view_switch()
    }

    pub(crate) fn mount_tab_overview(self: &Rc<Self>, target_view: &adw::TabView) {
        let new_overview = self.overview.mount(&self.toolbar_view, target_view);
        self.wire_tab_overview_signals(&new_overview);
    }

    pub(crate) fn finish_tab_overview_switch(&self, target_view: &adw::TabView, was_open: bool) {
        self.overview.finish_view_switch(target_view, was_open);
    }

    pub(crate) fn register_tab(self: &Rc<Self>, tab: &Rc<BrowserTab>) {
        if self.tabs.borrow().iter().any(|t| t.page == tab.page) {
            return;
        }
        let is_selected = self.tab_view().selected_page().as_ref() == Some(&tab.page);
        if let Some(view) = tab.view() {
            self.memory_manager.register_tab(tab.id, &view, is_selected);
            self.attach_tab_signals(tab, &view);
        }
        self.tabs.borrow_mut().push(Rc::clone(tab));

        let weak = Rc::downgrade(self);
        tab.page.connect_notify_local(None, move |_, _| {
            if let Some(this) = weak.upgrade() {
                this.schedule_refresh();
            }
        });
        self.schedule_refresh();
    }

    pub(crate) fn handle_close_page(self: &Rc<Self>, page: &adw::TabPage) {
        let switching = self.switching_group.get();
        let is_private = self
            .tab_for_page(page)
            .map(|t| t.is_private)
            .unwrap_or(false)
            || (0..self.private_tab_view.n_pages())
                .any(|i| self.private_tab_view.nth_page(i) == *page);

        if !is_private && !switching {
            if let Some(tab) = self.tab_for_page(page) {
                if tab.logical_url() == WELCOME_URL {
                    let _ = self.db.set_setting("onboarding_completed", "true");
                }
            }
        }

        if is_private && !switching && self.private_tab_view.n_pages() <= 1 {
            let maybe_view = if let Some(tab) = self.tab_for_page(page) {
                self.memory_manager.unregister_tab(tab.id);
                let taken_view = tab.web_view.borrow_mut().take();
                if let Some(view) = taken_view {
                    tab.container.remove(&view);
                    Some(view)
                } else {
                    None
                }
            } else {
                None
            };
            self.tabs.borrow_mut().retain(|tab| tab.page != *page);
            self.engine.borrow().wipe_ephemeral_network();
            self.maybe_clear_private_custom_wallpaper();
            self.purge_private_translator_state();
            self.download_manager.clear_private_downloads();

            if self.is_private_mode.get() {
                // Smoothly exit private mode FIRST so overview and tab bar reparent to normal_tab_view
                self.exit_private_browsing();
                self.reset_mpris_playback();
                self.toast(crate::i18n::tr("app.all_private_tabs_closed"));
            }
            self.sync_downloads_ui_for_mode();
            self.private_tab_view.close_page_finish(page, true);
            if let Some(view) = maybe_view {
                self.schedule_view_process_cleanup(view, true);
            }
            return;
        }

        // Closing the last tab closes the window, like Safari and Epiphany do, unless disabled in settings.
        if !is_private
            && !switching
            && self.normal_tab_view.n_pages() <= 1
            && !self.is_private_mode.get()
        {
            if self.prefs.close_window_with_last_tab.get() {
                self.normal_tab_view.close_page_finish(page, false);
                self.window.close();
                return;
            } else {
                if let Some(tab) = self.tab_for_page(page) {
                    tab.load_url(START_URL, false);
                    self.header.focus_address();
                }
                self.normal_tab_view.close_page_finish(page, false);
                self.schedule_post_close_webprocess_reclaim();
                return;
            }
        }

        if !switching && !is_private {
            if let Some(tab) = self.tab_for_page(page) {
                let url = tab.logical_url();
                if !url.is_empty() {
                    let mut closed = self.closed_tabs.borrow_mut();
                    closed.push(ClosedTab {
                        title: page.title().to_string(),
                        url,
                        pinned: page.is_pinned(),
                    });
                    if closed.len() > MAX_CLOSED_TABS {
                        closed.remove(0);
                    }
                }
            }
        }

        let maybe_view = if let Some(tab) = self.tab_for_page(page) {
            self.memory_manager.unregister_tab(tab.id);
            let closing_id = tab.id;
            let closing_group = tab.web_process_group.get();
            let taken_view = tab.web_view.borrow_mut().take();
            if let Some(view) = taken_view {
                tab.container.remove(&view);
                Some((closing_id, closing_group, view))
            } else {
                None
            }
        } else {
            None
        };
        let closed_tab_id = maybe_view.as_ref().map(|(id, _, _)| *id).or_else(|| {
            self.tabs
                .borrow()
                .iter()
                .find(|t| t.page == *page)
                .map(|t| t.id)
        });
        self.tabs.borrow_mut().retain(|tab| tab.page != *page);
        if let Some(tid) = closed_tab_id {
            self.translator
                .inflight_requests
                .borrow_mut()
                .retain(|_, req| req.tab_id != tid);
            self.translator.tab_rate_limits.borrow_mut().remove(&tid);
        }
        self.translator
            .nonces
            .borrow_mut()
            .retain(|_, weak| weak.strong_count() > 0);
        if is_private {
            self.private_tab_view.close_page_finish(page, true);
        } else {
            self.normal_tab_view.close_page_finish(page, true);
        }
        if let Some((closing_id, closing_group, view)) = maybe_view {
            let terminate_process = !self.has_live_process_group_peer(closing_group, closing_id);
            self.schedule_view_process_cleanup(view, terminate_process);
        }
    }

    pub(crate) fn select_relative(&self, step: i32) {
        let count = self.tab_view().n_pages();
        if count < 2 {
            return;
        }
        if let Some(selected) = self.tab_view().selected_page() {
            let current = self.tab_view().page_position(&selected);
            let next = (current + step).rem_euclid(count);
            self.tab_view()
                .set_selected_page(&self.tab_view().nth_page(next));
        }
    }

    pub(crate) fn select_number(&self, number: i32) {
        let count = self.tab_view().n_pages();
        let index = if number >= 9 { count - 1 } else { number - 1 };
        if index >= 0 && index < count {
            self.tab_view()
                .set_selected_page(&self.tab_view().nth_page(index));
        }
    }

    pub(crate) fn connect_tab_view_signals(self: &Rc<Self>, tab_view: &adw::TabView) {
        let weak = Rc::downgrade(self);
        tab_view.connect_close_page(move |_, page| {
            if let Some(this) = weak.upgrade() {
                this.handle_close_page(page);
                this.schedule_refresh();
            }
            glib::Propagation::Stop
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_page_detached(move |view, page, _| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            let is_priv = view == &this.private_tab_view;
            let src_win_ptr = Rc::as_ptr(&this) as usize;
            let was_tracked =
                if let Some(pos) = this.tabs.borrow().iter().position(|t| t.page == *page) {
                    let tab = this.tabs.borrow_mut().remove(pos);
                    this.memory_manager.unregister_tab(tab.id);
                    DETACHED_TABS.with(|dt| dt.borrow_mut().push((src_win_ptr, tab)));
                    true
                } else {
                    false
                };

            if was_tracked {
                if !is_priv && this.normal_tab_view.n_pages() == 0 && !this.is_private_mode.get() {
                    if this.prefs.close_window_with_last_tab.get() {
                        this.window.close();
                    } else {
                        this.open_tab(START_URL, None, true);
                    }
                } else if is_priv && this.private_tab_view.n_pages() == 0 {
                    this.engine.borrow().wipe_ephemeral_network();
                    this.maybe_clear_private_custom_wallpaper();
                    this.purge_private_translator_state();
                    this.download_manager.clear_private_downloads();
                    if this.is_private_mode.get() {
                        this.exit_private_browsing();
                    }
                    this.sync_downloads_ui_for_mode();
                }
                this.schedule_refresh();
            }
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_page_attached(move |view, page, _| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            if this.is_creating_tab.get() {
                return;
            }
            let is_priv = view == &this.private_tab_view;
            let dst_win_ptr = Rc::as_ptr(&this) as usize;
            let stashed = DETACHED_TABS.with(|dt| {
                let mut list = dt.borrow_mut();
                list.iter()
                    .position(|(_, t)| t.page == *page)
                    .map(|pos| list.remove(pos))
            });
            let stashed_is_private = stashed.as_ref().map(|(_, t)| t.is_private);
            let page_webview_ephemeral = || {
                let mut child = page.child().first_child();
                while let Some(w) = child {
                    if let Ok(wv) = w.clone().downcast::<webkit6::WebView>() {
                        return wv.network_session().map(|s| s.is_ephemeral());
                    }
                    child = w.next_sibling();
                }
                None
            };
            let view_is_ephemeral = stashed
                .as_ref()
                .and_then(|(_, t)| t.view())
                .and_then(|v| v.network_session())
                .map(|s| s.is_ephemeral())
                .or_else(page_webview_ephemeral)
                .unwrap_or_else(|| stashed_is_private.unwrap_or(is_priv));

            if !is_valid_tab_attachment(is_priv, stashed_is_private, view_is_ephemeral) {
                let view_c = view.clone();
                let page_c = page.clone();
                glib::idle_add_local_once(move || {
                    view_c.close_page(&page_c);
                });
                this.schedule_refresh();
                return;
            }

            if let Some((src_win_ptr, tab)) = stashed {
                if src_win_ptr != dst_win_ptr {
                    let target_url = tab.logical_url();
                    drop(tab);
                    let view_c = view.clone();
                    let page_c = page.clone();
                    glib::idle_add_local_once(move || {
                        view_c.close_page(&page_c);
                    });
                    if !target_url.is_empty() && this.is_private_mode.get() == is_priv {
                        this.open_tab(&target_url, None, true);
                    }
                    this.schedule_refresh();
                    return;
                }
                this.register_tab(&tab);
            } else if this.tab_for_page(page).is_none() {
                if let Ok(container) = page.child().downcast::<gtk4::Box>() {
                    let tab = Rc::new(BrowserTab::from_transferred(
                        container,
                        page.clone(),
                        is_priv,
                    ));
                    this.register_tab(&tab);
                }
            }
            this.schedule_refresh();
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_create_window(move |view| {
            let this = weak.upgrade()?;
            let is_priv = view == &this.private_tab_view;
            let app = this
                .window
                .application()
                .and_downcast::<adw::Application>()?;
            let new_win = BrowserWindow::new_empty(&app, this.is_test_suite, is_priv);
            new_win.present();
            Some(new_win.tab_view().clone())
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_selected_page_notify(move |_| {
            if let Some(this) = weak.upgrade() {
                if let Some(tab) = this.current_tab() {
                    tab.last_active.set(std::time::Instant::now());
                    if tab.is_discarded() {
                        this.restore_tab(&tab);
                    }
                    this.enforce_max_live_tabs();
                    this.update_crash_banner(tab.crashed_reason());
                    this.update_compat_banner();
                    this.update_tls_banner();
                    this.memory_manager.switch_to_tab(tab.id);
                    if let Some(view) = tab.view() {
                        view.queue_draw();
                    }
                    if let Some(menu) = this.app_menu.borrow().as_ref() {
                        let zoom = tab.view().map(|v| v.zoom_level()).unwrap_or(1.0);
                        menu.set_zoom_text(&format!("{}%", (zoom * 100.0).round() as i32));
                    }
                    if this.find_bar.is_visible() {
                        this.find_bar.update_view(tab.view().as_ref());
                    }
                } else {
                    this.update_crash_banner(None);
                    this.update_compat_banner();
                    this.update_tls_banner();
                    if this.find_bar.is_visible() {
                        this.find_bar.update_view(None);
                    }
                }
                this.permission_bar.dismiss_all();
                this.sync_chrome();
                this.schedule_refresh();
            }
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_page_reordered(move |_, _, _| {
            if let Some(this) = weak.upgrade() {
                if let Some(id) = this.reorder_refresh_source.borrow_mut().take() {
                    id.remove();
                }
                let weak_inner = Rc::downgrade(&this);
                let id = glib::timeout_add_local_once(
                    std::time::Duration::from_millis(180),
                    move || {
                        if let Some(inner) = weak_inner.upgrade() {
                            inner.reorder_refresh_source.borrow_mut().take();
                            inner.schedule_refresh();
                        }
                    },
                );
                *this.reorder_refresh_source.borrow_mut() = Some(id);
            }
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_indicator_activated(move |_, page| {
            if let Some(this) = weak.upgrade() {
                if let Some(tab) = this.tab_for_page(page) {
                    this.memory_manager.on_user_muted_toggle(tab.id);
                    tab.toggle_mute();
                }
            }
        });

        let weak = Rc::downgrade(self);
        tab_view.connect_setup_menu(move |view, page| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            *this.context_page.borrow_mut() = page.cloned();
            if let Some(page) = page {
                let muted = this
                    .tab_for_page(page)
                    .and_then(|tab| tab.view())
                    .map(|v| v.is_muted())
                    .unwrap_or(false);
                view.set_menu_model(Some(&tab_menu(page.is_pinned(), muted)));
            }
        });
    }

    pub(crate) fn connect_tab_view(self: &Rc<Self>, tab_bar: &adw::TabBar) {
        self.connect_tab_view_signals(&self.normal_tab_view);
        self.connect_tab_view_signals(&self.private_tab_view);

        let scroll = EventControllerScroll::new(EventControllerScrollFlags::BOTH_AXES);
        let weak = Rc::downgrade(self);
        scroll.connect_scroll(move |_, dx, dy| {
            let Some(this) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let step = if dy > 0.0 || dx > 0.0 {
                1
            } else if dy < 0.0 || dx < 0.0 {
                -1
            } else {
                0
            };
            if step != 0 {
                this.select_relative(step);
            }
            glib::Propagation::Stop
        });
        tab_bar.add_controller(scroll);

        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(this) = weak.upgrade() {
                if let Some(id) = this.reorder_refresh_source.borrow_mut().take() {
                    id.remove();
                }
                let has_private =
                    this.is_private_mode.get() || this.tabs.borrow().iter().any(|t| t.is_private);
                if has_private {
                    this.purge_private_translator_state();
                    this.download_manager.clear_private_downloads();
                    this.engine.borrow().wipe_ephemeral_network();
                    this.maybe_clear_private_custom_wallpaper();
                }
                for canonical in this.pending_archive_deletes.borrow_mut().drain(..) {
                    if let Err(err) = std::fs::remove_file(&canonical) {
                        if err.kind() != std::io::ErrorKind::NotFound {
                            log::warn!("cannot flush offline archive delete on close: {err}");
                        }
                    }
                }
                this.persist_active_group();
                this.save_current_session(true);
            }
            glib::Propagation::Proceed
        });
    }

    pub(crate) fn schedule_refresh(self: &Rc<Self>) {
        if self.refresh_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh_pending.set(false);
                this.refresh_tabs_and_groups();
                this.persist_active_group();
                this.save_current_session(false);
            }
        });
    }

    pub(crate) fn refresh_tabs_and_groups(&self) {
        let selected = self.tab_view().selected_page();
        let entries: Vec<TabEntry> = self
            .pages()
            .into_iter()
            .map(|page| {
                let url = self
                    .tab_for_page(&page)
                    .map(|t| t.logical_url())
                    .unwrap_or_default();
                TabEntry {
                    selected: selected.as_ref() == Some(&page),
                    page,
                    url,
                }
            })
            .collect();
        self.sidebar.render_tabs(&entries);

        if self.is_private_mode.get() {
            self.sidebar.render_groups(&[], None);
            self.sidebar.render_reading_list(&[]);
            self.sidebar.render_bookmarks(&[]);
            return;
        }

        let active = self.active_group.borrow().clone();
        let group_entries: Vec<GroupEntry> = self
            .library
            .cached_group_counts
            .borrow()
            .iter()
            .map(|(id, name, cached_count)| {
                let tab_count = if active.as_deref() == Some(id.as_str()) {
                    self.normal_tab_view.n_pages() as usize
                } else {
                    *cached_count
                };
                GroupEntry {
                    id: id.clone(),
                    name: name.clone(),
                    tab_count,
                }
            })
            .collect();
        self.sidebar
            .render_groups(&group_entries, active.as_deref());
    }

    // ---- tab groups ------------------------------------------------------------

    pub(crate) fn popup_tab_menu(&self, page: &adw::TabPage, rect: &gtk4::gdk::Rectangle) {
        *self.context_page.borrow_mut() = Some(page.clone());
        let muted = self
            .tab_for_page(page)
            .and_then(|tab| tab.view())
            .map(|v| v.is_muted())
            .unwrap_or(false);

        let popover = PopoverMenu::from_model(Some(&tab_menu(page.is_pinned(), muted)));
        popover.set_autohide(true);
        popover.set_has_arrow(false);
        popover.set_pointing_to(Some(rect));
        popover.set_parent(&self.sidebar.container);

        let key_ctrl = gtk4::EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let pop_weak = popover.downgrade();
        key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
            if keyval == gtk4::gdk::Key::Alt_L
                || keyval == gtk4::gdk::Key::Alt_R
                || keyval == gtk4::gdk::Key::Super_L
                || keyval == gtk4::gdk::Key::Super_R
                || (keyval == gtk4::gdk::Key::Tab
                    && modifiers.contains(gtk4::gdk::ModifierType::ALT_MASK))
            {
                if let Some(p) = pop_weak.upgrade() {
                    p.popdown();
                }
            }
            glib::Propagation::Proceed
        });
        popover.add_controller(key_ctrl);
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || {
                if popover.parent().is_some() {
                    popover.unparent();
                }
            });
        });
        popover.popup();
    }
}

pub(crate) fn is_valid_tab_attachment(
    target_is_private: bool,
    stashed_is_private: Option<bool>,
    view_is_ephemeral: bool,
) -> bool {
    match stashed_is_private {
        Some(src_priv) => src_priv == target_is_private && view_is_ephemeral == target_is_private,
        None => view_is_ephemeral == target_is_private,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gtk4::prelude::*;
    use libadwaita as adw;

    use crate::ui::tab_overview_dock::TabOverviewDock;
    use crate::ui::window::OverviewState;

    #[test]
    fn test_tab_overview_view_switch_during_open_and_close_animations() {
        crate::ui::gtk_test::run_on_gtk_thread(|| {
            if gtk4::gdk::Display::default().is_none() {
                eprintln!("Skipping TabOverview smoke test: missing GDK display");
                return;
            }

            let normal_view = adw::TabView::new();
            normal_view.append(&gtk4::Label::new(Some("Normal 1")));
            normal_view.append(&gtk4::Label::new(Some("Normal 2")));

            let private_view = adw::TabView::new();
            private_view.append(&gtk4::Label::new(Some("Private 1")));

            let paned = gtk4::Paned::new(gtk4::Orientation::Horizontal);
            paned.set_start_child(Some(&normal_view));

            let toolbar_view = adw::ToolbarView::new();
            toolbar_view.set_content(Some(&paned));

            let initial_overview = adw::TabOverview::new();
            initial_overview.set_view(Some(&normal_view));
            initial_overview.set_enable_search(true);
            initial_overview.set_enable_new_tab(false);
            initial_overview.set_child(Some(&toolbar_view));
            initial_overview.add_css_class("take-tab-overview");

            let dock = Rc::new(TabOverviewDock::new());
            let overlay = gtk4::Overlay::new();
            overlay.set_child(Some(&initial_overview));
            overlay.add_overlay(&dock.container);
            overlay.add_overlay(&dock.new_tab_button);

            let overview_cell = Rc::new(RefCell::new(initial_overview.clone()));
            let state = OverviewState {
                overview: RefCell::new(initial_overview),
                overlay,
                dock,
            };

            let wire_signals = |st: &OverviewState, ov: &adw::TabOverview| {
                *overview_cell.borrow_mut() = ov.clone();
                let cell = Rc::clone(&overview_cell);
                let dock = Rc::clone(&st.dock);
                ov.connect_open_notify(move |active| {
                    if *cell.borrow() == *active {
                        dock.set_visible(active.is_open());
                    }
                });
            };
            wire_signals(&state, &state.overview.borrow().clone());

            let window = adw::Window::builder()
                .default_width(600)
                .default_height(400)
                .content(&state.overlay)
                .build();
            window.present();
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(80));

            let switch_to = |target: &adw::TabView| {
                let was_open = state.detach_for_view_switch();
                paned.set_start_child(Some(target));
                let mounted = state.mount(&toolbar_view, target);
                wire_signals(&state, &mounted);
                state.finish_view_switch(target, was_open);
            };

            // 1. Open overview and switch mid-open-animation (50ms): normal -> private -> normal -> private
            state.overview.borrow().set_open(true);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(50));
            assert!(state.overview.borrow().is_open());
            assert!(state.dock.container.is_visible());
            assert!(state.dock.new_tab_button.is_visible());

            switch_to(&private_view);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(50));
            assert!(state.overview.borrow().is_open());
            assert!(state.dock.container.is_visible());
            assert!(state.dock.new_tab_button.is_visible());

            switch_to(&normal_view);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(50));
            assert!(state.overview.borrow().is_open());
            assert!(state.dock.container.is_visible());
            assert!(state.dock.new_tab_button.is_visible());

            // 2. Let overview settle open, switch steady-state -> private
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(300));
            switch_to(&private_view);
            assert!(state.overview.borrow().is_open());
            assert!(state.dock.container.is_visible());
            assert!(state.dock.new_tab_button.is_visible());

            // 3. Start closing and switch mid-close-animation (50ms) -> normal
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(300));
            state.overview.borrow().set_open(false);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(50));
            switch_to(&normal_view);
            assert!(!state.overview.borrow().is_open());
            assert!(!state.dock.container.is_visible());
            assert!(!state.dock.new_tab_button.is_visible());

            // 4. Reopen and close cleanly
            state.overview.borrow().set_open(true);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(300));
            assert!(state.overview.borrow().is_open());
            assert!(state.dock.container.is_visible());
            assert!(state.dock.new_tab_button.is_visible());

            state.overview.borrow().set_open(false);
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(350));
            assert!(!state.overview.borrow().is_open());
            assert!(!state.dock.container.is_visible());
            assert!(!state.dock.new_tab_button.is_visible());

            window.close();
            crate::ui::gtk_test::pump_main_context(Duration::from_millis(40));
        });
    }

    #[test]
    fn tab_attachment_rejects_cross_mode_and_ephemeral_mismatches() {
        use super::is_valid_tab_attachment;

        assert!(is_valid_tab_attachment(false, Some(false), false));
        assert!(is_valid_tab_attachment(true, Some(true), true));
        assert!(!is_valid_tab_attachment(true, Some(false), false));
        assert!(!is_valid_tab_attachment(false, Some(true), true));
        assert!(!is_valid_tab_attachment(true, Some(true), false));
        assert!(!is_valid_tab_attachment(false, Some(false), true));
        assert!(is_valid_tab_attachment(false, None, false));
        assert!(!is_valid_tab_attachment(true, None, false));
    }
}
