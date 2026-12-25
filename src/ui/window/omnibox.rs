use std::rc::Rc;

use gtk4::gdk::Key;
use gtk4::prelude::*;
use gtk4::{Entry, EventControllerFocus, EventControllerKey};
use webkit6::prelude::*;

use super::{Inner, PRIVACY_URL, START_URL, TRACKERS_URL, WELCOME_URL};
use crate::browser::favicon::FaviconManager;
use crate::browser::BrowserEngine;
use crate::ui::tab::BrowserTab;

impl Inner {
    pub(super) fn connect_header(self: &Rc<Self>) {
        let header = &self.header;

        // Omnibox popup click-to-navigate
        let weak = Rc::downgrade(self);
        self.omnibox_popup.set_on_select(move |url| {
            if let Some(this) = weak.upgrade() {
                this.suppress_omnibox_search.set(true);
                this.header.address_entry.set_text(&url);
                this.suppress_omnibox_search.set(false);
                this.open_in_current_tab(&url);
                if let Some(tab) = this.current_tab() {
                    if let Some(view) = tab.view() {
                        view.grab_focus();
                    }
                }
            }
        });

        // Search Omnibox FTS on typing in address entry
        let weak = Rc::downgrade(self);
        header.address_entry.connect_changed(move |entry| {
            if let Some(this) = weak.upgrade() {
                if this.suppress_omnibox_search.get() {
                    return;
                }
                if !this.prefs.omnibox_suggestions.get() {
                    this.omnibox_popup.close();
                    return;
                }
                if this.is_private_mode.get() {
                    this.omnibox_popup.close();
                    return;
                }
                if !this.header.is_editing() {
                    return;
                }
                let text = entry.text();
                let query = text.trim();
                let effective_query = if query == START_URL { "" } else { query };
                if effective_query.is_empty() {
                    this.omnibox_popup.close();
                    return;
                }
                match this.db.search_omnibox(effective_query, 5) {
                    Ok(results) => {
                        this.omnibox_popup.show_results(results);
                    }
                    Err(err) => {
                        log::warn!("Omnibox search error: {err}");
                        this.omnibox_popup.close();
                    }
                }
            }
        });

        // Close Omnibox popup when focus leaves address entry
        let focus_ctrl = EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus_ctrl.connect_leave(move |_| {
            if let Some(this) = weak.upgrade() {
                let weak_popup = Rc::downgrade(&this.omnibox_popup);
                glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                    if let Some(popup) = weak_popup.upgrade() {
                        popup.close();
                    }
                });
            }
        });
        header.address_entry.add_controller(focus_ctrl);

        // Keyboard navigation: Down/Up to move focus in popup, Enter to load, Escape to close
        let key_ctrl = EventControllerKey::new();
        let weak = Rc::downgrade(self);
        key_ctrl.connect_key_pressed(move |_ctrl, keyval, _keycode, _state| {
            let Some(this) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match keyval {
                Key::Down if this.omnibox_popup.is_visible() => {
                    this.omnibox_popup.select_next();
                    glib::Propagation::Stop
                }
                Key::Up if this.omnibox_popup.is_visible() => {
                    this.omnibox_popup.select_prev();
                    glib::Propagation::Stop
                }
                Key::Escape if this.omnibox_popup.is_visible() => {
                    this.omnibox_popup.close();
                    glib::Propagation::Stop
                }
                Key::Return | Key::KP_Enter if this.omnibox_popup.is_visible() => {
                    if let Some(url) = this.omnibox_popup.selected_url() {
                        this.omnibox_popup.close();
                        this.suppress_omnibox_search.set(true);
                        this.header.address_entry.set_text(&url);
                        this.suppress_omnibox_search.set(false);
                        this.open_in_current_tab(&url);
                        if let Some(tab) = this.current_tab() {
                            if let Some(view) = tab.view() {
                                view.grab_focus();
                            }
                        }
                        glib::Propagation::Stop
                    } else {
                        this.omnibox_popup.close();
                        glib::Propagation::Proceed
                    }
                }
                _ => glib::Propagation::Proceed,
            }
        });
        header.address_entry.add_controller(key_ctrl);

        let weak = Rc::downgrade(self);
        header.address_entry.connect_activate(move |entry| {
            if let Some(this) = weak.upgrade() {
                this.navigate_from_entry(entry);
            }
        });

        let weak = Rc::downgrade(self);
        header.new_tab_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.open_user_tab();
            }
        });

        let weak = Rc::downgrade(self);
        header.back_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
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
            }
        });

        let weak = Rc::downgrade(self);
        header.forward_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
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
            }
        });

        let weak = Rc::downgrade(self);
        header.reload_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.toggle_reload();
            }
        });

        let weak = Rc::downgrade(self);
        header.bookmark_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.show_bookmark_dialog();
            }
        });

        let weak = Rc::downgrade(self);
        header.reading_list_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.add_current_to_reading_list();
            }
        });

        let weak = Rc::downgrade(self);
        header.tab_overview_button.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.toggle_tab_overview();
            }
        });
    }

    fn sync_page_action_buttons(&self, url: &str) {
        let is_web = url.starts_with("http://") || url.starts_with("https://");
        self.header.reader_button.set_visible(is_web);
        self.header.translate_button.set_visible(is_web);
        self.header.bookmark_button.set_visible(is_web);
        self.header.reading_list_button.set_visible(is_web);
    }

    pub(super) fn sync_chrome(&self) {
        if self.split.active.get() && self.split.focused.get() {
            if let Some(ref split_view) = *self.split.web_view.borrow() {
                if let Some(uri) = split_view.uri() {
                    if !uri.is_empty() && uri != "about:blank" {
                        let url = uri.to_string();
                        self.omnibox_popup.close();
                        self.suppress_omnibox_search.set(true);
                        self.header.set_address(&url);
                        self.update_security_popover(&url);
                        self.suppress_omnibox_search.set(false);
                        self.sync_page_action_buttons(&url);
                        self.header
                            .back_button
                            .set_sensitive(split_view.can_go_back());
                        self.header
                            .forward_button
                            .set_sensitive(split_view.can_go_forward());
                        self.header.set_loading(split_view.is_loading());
                        self.header
                            .set_progress(split_view.estimated_load_progress());
                        self.header.set_bookmarked(self.is_bookmarked(&url));
                        if let Some(menu) = self.app_menu.borrow().as_ref() {
                            menu.set_zoom_text(&format!(
                                "{}%",
                                (split_view.zoom_level() * 100.0).round() as i32
                            ));
                        }
                        return;
                    }
                }
            }
        }

        let Some(tab) = self.current_tab() else {
            return;
        };
        let maybe_view = tab.view();
        let url = tab.logical_url();

        self.omnibox_popup.close();
        self.suppress_omnibox_search.set(true);
        self.header.set_address(&url);
        self.update_security_popover(&url);
        self.suppress_omnibox_search.set(false);
        self.sync_page_action_buttons(&url);
        self.header.back_button.set_sensitive(
            maybe_view
                .as_ref()
                .map(|v| v.can_go_back())
                .unwrap_or(false),
        );
        self.header.forward_button.set_sensitive(
            maybe_view
                .as_ref()
                .map(|v| v.can_go_forward())
                .unwrap_or(false),
        );
        self.header
            .set_loading(maybe_view.as_ref().map(|v| v.is_loading()).unwrap_or(false));
        self.header.set_progress(
            maybe_view
                .as_ref()
                .map(|v| v.estimated_load_progress())
                .unwrap_or(1.0),
        );
        self.header.set_bookmarked(self.is_bookmarked(&url));

        let title = if url == START_URL {
            "TakeWeb".to_string()
        } else if url == "take://test-suite" {
            "Take Test Suite".to_string()
        } else if url == TRACKERS_URL || url == PRIVACY_URL {
            format!("{} — TakeWeb", crate::i18n::tr("tab.trackers_title"))
        } else if url == WELCOME_URL || url.starts_with("take://welcome") {
            format!("{} — TakeWeb", crate::i18n::tr("tab.welcome_title"))
        } else {
            match maybe_view
                .as_ref()
                .and_then(|v| v.title())
                .filter(|t| !t.is_empty())
            {
                Some(title) => {
                    if self.is_app_mode.get() {
                        title.to_string()
                    } else {
                        format!("{title} — TakeWeb")
                    }
                }
                None => {
                    if let Some(ref state) = *tab.discarded_state.borrow() {
                        if !state.title.is_empty() {
                            format!("{} — TakeWeb", state.title)
                        } else {
                            "TakeWeb".to_string()
                        }
                    } else {
                        "TakeWeb".to_string()
                    }
                }
            }
        };
        self.window.set_title(Some(&title));
        if self.is_app_mode.get() {
            self.header.app_title_label.set_label(&title);
        }

        if self.shield_popover.popover().is_visible() {
            self.refresh_shield_popover();
        }
        self.update_compat_banner();
        self.sync_adaptive_chrome_color();
    }

    pub(super) fn update_security_popover(&self, url: &str) {
        let is_search = !url.starts_with("http://") && !url.starts_with("https://");
        let is_dark = self.is_dark();
        if is_search {
            let default_eng = self.current_search_engine();
            self.search_engine_popover.set_default_engine(&default_eng);
            if is_dark {
                self.search_engine_popover
                    .popover()
                    .remove_css_class("light-mode");
            } else {
                self.search_engine_popover
                    .popover()
                    .add_css_class("light-mode");
            }
            self.header
                .security_button
                .set_popover(Some(self.search_engine_popover.popover()));
            self.header
                .security_button
                .set_tooltip_text(Some(crate::i18n::tr("header.search_engine_picker_tooltip")));
        } else {
            if is_dark {
                self.shield_popover.popover().remove_css_class("light-mode");
            } else {
                self.shield_popover.popover().add_css_class("light-mode");
            }
            self.header
                .security_button
                .set_popover(Some(self.shield_popover.popover()));
            self.header
                .security_button
                .set_tooltip_text(Some(crate::i18n::tr("header.shield_tooltip")));
        }
    }

    pub(crate) fn handle_one_off_engine_selected(&self, engine: &str) {
        self.search_engine_popover.popdown();
        let text = self.header.address_entry.text().to_string();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let (target, https_only) = {
                let engine_ref = self.engine.borrow();
                (
                    engine_ref.resolve_url_with_engine_for(trimmed, engine),
                    engine_ref.is_https_only(),
                )
            };
            if let Some(tab) = self.current_tab() {
                if let Some(view) = tab.view() {
                    self.engine.borrow().apply_settings_for_uri(&view, &target);
                }
                self.sync_letterboxing_for_tab(&tab, Some(&target));
                tab.load_url(&target, https_only);
                if let Some(view) = tab.view() {
                    view.grab_focus();
                }
            }
        } else {
            *self.one_off_search_engine.borrow_mut() = Some(engine.to_string());
            let display_name = crate::browser::search_engines::display_name(engine);
            let placeholder = match crate::i18n::current_language() {
                crate::i18n::UiLanguage::Ru => format!("Поиск в {}...", display_name),
                crate::i18n::UiLanguage::En => format!("Search with {}...", display_name),
            };
            self.header
                .address_entry
                .set_placeholder_text(Some(&placeholder));
            self.header.focus_address();
        }
    }

    pub(super) fn current_search_engine(&self) -> String {
        let engine = self
            .db
            .get_setting("default_search_engine")
            .ok()
            .flatten()
            .unwrap_or_else(|| "duckduckgo".to_string());
        if engine == "custom" {
            if let Ok(Some(custom_url)) = self.db.get_setting("custom_search_engine_url") {
                let trimmed = custom_url.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        } else if !crate::browser::search_engines::is_builtin_id(&engine) {
            return "duckduckgo".to_string();
        }
        engine
    }

    pub(super) fn navigate_from_entry(self: &Rc<Self>, entry: &Entry) {
        self.omnibox_popup.close();
        let engine = if let Some(one_off) = self.one_off_search_engine.borrow_mut().take() {
            self.header
                .address_entry
                .set_placeholder_text(Some(crate::i18n::tr("header.address_placeholder")));
            one_off
        } else {
            self.current_search_engine()
        };
        let (target, https_only) = {
            let engine_ref = self.engine.borrow();
            (
                engine_ref.resolve_url_with_engine_for(&entry.text(), &engine),
                engine_ref.is_https_only(),
            )
        };
        if let Some(section) = crate::ui::settings_window::state::parse_settings_target(&target) {
            self.sync_chrome();
            self.open_settings_section(section);
            return;
        }
        if self.split.active.get() && self.split.focused.get() {
            if let Some(ref view) = *self.split.web_view.borrow() {
                self.navigate_split_view(view, &target);
                view.grab_focus();
                return;
            }
        }
        if let Some(tab) = self.current_tab() {
            if let Some(view) = tab.view() {
                self.engine.borrow().apply_settings_for_uri(&view, &target);
            }
            self.sync_letterboxing_for_tab(&tab, Some(&target));
            tab.load_url(&target, https_only);
            if let Some(view) = tab.view() {
                view.grab_focus();
            }
        }
    }

    pub(super) fn toggle_reload(&self) {
        if self.split.active.get() && self.split.focused.get() {
            if let Some(ref view) = *self.split.web_view.borrow() {
                if view.is_loading() {
                    view.stop_loading();
                } else {
                    view.reload();
                }
                return;
            }
        }
        if let Some(tab) = self.current_tab() {
            if let Some(view) = tab.view() {
                if view.is_loading() {
                    view.stop_loading();
                } else {
                    view.reload();
                }
            }
        }
    }

    pub(super) fn open_in_current_tab(self: &Rc<Self>, url: &str) {
        if let Some(section) = crate::ui::settings_window::state::parse_settings_target(url) {
            self.sync_chrome();
            self.open_settings_section(section);
            return;
        }
        if self.split.active.get() && self.split.focused.get() {
            if let Some(ref view) = *self.split.web_view.borrow() {
                self.navigate_split_view(view, url);
                return;
            }
        }
        match self.current_tab() {
            Some(tab) => {
                let https_only = {
                    let engine_ref = self.engine.borrow();
                    if let Some(view) = tab.view() {
                        engine_ref.apply_settings_for_uri(&view, url);
                    }
                    engine_ref.is_https_only()
                };
                self.sync_letterboxing_for_tab(&tab, Some(url));
                tab.load_url(url, https_only);
            }
            None => {
                self.open_tab(url, None, true);
            }
        }
    }

    fn active_zoom_view(&self) -> Option<(webkit6::WebView, Option<Rc<BrowserTab>>)> {
        if self.split.active.get() && self.split.focused.get() {
            if let Some(ref view) = *self.split.web_view.borrow() {
                return Some((view.clone(), None));
            }
        }
        let tab = self.current_tab()?;
        let view = tab.view()?;
        Some((view, Some(tab)))
    }

    fn apply_zoom_to_active(&self, zoom: f64) {
        let Some((view, tab_opt)) = self.active_zoom_view() else {
            return;
        };
        let clamped = (zoom.clamp(0.3, 3.0) * 100.0).round() / 100.0;
        view.set_zoom_level(clamped);
        if let Some(menu) = self.app_menu.borrow().as_ref() {
            menu.set_zoom_text(&format!("{}%", (clamped * 100.0).round() as i32));
        }
        let url = tab_opt
            .as_ref()
            .map(|t| t.logical_url())
            .or_else(|| view.uri().map(|u| BrowserEngine::logical_url(&u)))
            .unwrap_or_default();
        let is_priv = tab_opt.as_ref().is_some_and(|t| t.is_private) || self.is_private_mode.get();
        let domain = FaviconManager::extract_domain(&url);
        if !domain.is_empty() && !BrowserEngine::is_internal_uri(&url) && !is_priv {
            self.persist_domain_zoom(&domain, clamped);
        }
    }

    pub(crate) fn apply_expected_zoom_for_url(
        &self,
        tab_id: u64,
        view: &webkit6::WebView,
        logical_url: &str,
    ) {
        let is_priv = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == tab_id)
            .is_some_and(|t| t.is_private)
            || self.is_private_mode.get();
        let target = if BrowserEngine::is_internal_uri(logical_url)
            || logical_url.is_empty()
            || logical_url == "about:blank"
        {
            1.0
        } else if is_priv {
            self.prefs.default_zoom.get()
        } else {
            let domain = FaviconManager::extract_domain(logical_url).to_ascii_lowercase();
            self.library
                .domain_zooms
                .borrow()
                .get(&domain)
                .copied()
                .unwrap_or_else(|| self.prefs.default_zoom.get())
        };

        if (view.zoom_level() - target).abs() > 0.005 {
            self.suppress_zoom_persist.set(true);
            view.set_zoom_level(target);
            self.suppress_zoom_persist.set(false);
        }
        if let Some(curr) = self.current_tab() {
            if curr.id == tab_id {
                if let Some(menu) = self.app_menu.borrow().as_ref() {
                    menu.set_zoom_text(&format!("{}%", (target * 100.0).round() as i32));
                }
            }
        }
    }

    pub(super) fn zoom_in(self: &Rc<Self>) {
        if let Some((view, _)) = self.active_zoom_view() {
            let current = view.zoom_level();
            let next = ((current + 0.1).min(3.0) * 100.0).round() / 100.0;
            self.apply_zoom_to_active(next);
        }
    }

    pub(super) fn zoom_out(self: &Rc<Self>) {
        if let Some((view, _)) = self.active_zoom_view() {
            let current = view.zoom_level();
            let next = ((current - 0.1).max(0.3) * 100.0).round() / 100.0;
            self.apply_zoom_to_active(next);
        }
    }

    pub(super) fn zoom_reset(self: &Rc<Self>) {
        if let Some((view, tab_opt)) = self.active_zoom_view() {
            let url = tab_opt
                .as_ref()
                .map(|t| t.logical_url())
                .or_else(|| view.uri().map(|u| BrowserEngine::logical_url(&u)))
                .unwrap_or_default();
            let target = if BrowserEngine::is_internal_uri(&url) || url.is_empty() {
                1.0
            } else {
                self.prefs.default_zoom.get()
            };
            self.apply_zoom_to_active(target);
        }
    }

    pub(super) fn load_history_for_popover(
        &self,
        query: &str,
    ) -> Vec<crate::storage::models::HistoryEntry> {
        match self.db.search_history(query, 50) {
            Ok(entries) => entries,
            Err(err) => {
                log::warn!("failed to search history: {err}");
                Vec::new()
            }
        }
    }

    pub(super) fn clear_history_from_popover(&self) {
        if let Err(err) = self.perform_clear_history() {
            log::warn!("failed to clear history: {err}");
        } else {
            self.toast(crate::i18n::tr("app.history_cleared"));
        }
    }
}
