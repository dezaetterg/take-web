use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, Entry, Orientation};
use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{Inner, PRIVACY_URL, START_URL, TRACKERS_URL, WELCOME_URL};
use crate::ui::tab::BrowserTab;

pub(crate) fn split_navigation_url(url: &str, is_private: bool, https_only: bool) -> String {
    if is_private && crate::browser::BrowserEngine::logical_url(url) == START_URL {
        return "take://start/?private=1".to_string();
    }
    if https_only {
        crate::browser::NetworkManager::enforce_https_upgrade(url)
            .unwrap_or_else(|| url.to_string())
    } else {
        url.to_string()
    }
}

impl Inner {
    pub(crate) fn sync_letterboxing_for_split_view(&self, target_url: Option<&str>) {
        let Some(ref view) = *self.split.web_view.borrow() else {
            return;
        };
        let split_is_private =
            self.is_private_mode.get() || view.network_session().is_some_and(|s| s.is_ephemeral());
        let raw_url = target_url
            .map(str::to_string)
            .or_else(|| {
                view.uri()
                    .map(|u| crate::browser::BrowserEngine::logical_url(&u))
            })
            .unwrap_or_else(|| self.split.requested_url.borrow().clone());
        let enabled = self.prefs.letterboxing_enabled.get();
        let fp_disabled = self
            .engine
            .borrow()
            .is_fingerprint_disabled_for_url_with_privacy(&raw_url, split_is_private);
        let active = BrowserTab::should_apply_letterboxing(enabled, fp_disabled, &raw_url);
        let container_ref = self.split.container.borrow();
        let cw = container_ref.as_ref().map(|c| c.width()).unwrap_or(0);
        let ch = container_ref.as_ref().map(|c| c.height()).unwrap_or(0);
        let avail_w = if cw > 0 {
            cw
        } else {
            self.split.paned.width() / 2
        };
        let avail_h = if ch > 0 {
            ch
        } else {
            self.split.paned.height()
        };
        let (ms, me, mt, mb) = if active {
            BrowserTab::compute_letterbox_margins(avail_w, avail_h)
        } else {
            (0, 0, 0, 0)
        };
        if view.margin_start() != ms {
            view.set_margin_start(ms);
        }
        if view.margin_end() != me {
            view.set_margin_end(me);
        }
        if view.margin_top() != mt {
            view.set_margin_top(mt);
        }
        if view.margin_bottom() != mb {
            view.set_margin_bottom(mb);
        }
        if let Some(ref split_box) = *container_ref {
            let wants_class = active && (ms > 0 || me > 0 || mt > 0 || mb > 0);
            let has_class = split_box.has_css_class("take-letterbox-container");
            if wants_class && !has_class {
                split_box.add_css_class("take-letterbox-container");
            } else if !wants_class && has_class {
                split_box.remove_css_class("take-letterbox-container");
            }
        }
    }

    pub(crate) fn navigate_split_view(self: &Rc<Self>, view: &webkit6::WebView, url: &str) {
        if let Some(section) = crate::ui::settings_window::state::parse_settings_target(url) {
            self.open_settings_section(section);
            return;
        }
        let split_is_private =
            self.is_private_mode.get() || view.network_session().is_some_and(|s| s.is_ephemeral());
        let effective_url = {
            let engine = self.engine.borrow();
            engine.apply_settings_for_uri(view, url);
            split_navigation_url(url, split_is_private, engine.is_https_only())
        };
        *self.split.requested_url.borrow_mut() = effective_url.clone();
        self.sync_letterboxing_for_split_view(Some(&effective_url));
        view.load_uri(&effective_url);
    }
    pub(crate) fn set_split_pane_focused(&self, right_focused: bool) {
        self.split.focused.set(right_focused);
        if let Some(ref split_box) = *self.split.container.borrow() {
            if right_focused {
                split_box.add_css_class("take-split-active-pane");
            } else {
                split_box.remove_css_class("take-split-active-pane");
            }
        }
        if let Some(start_widget) = self.split.paned.start_child() {
            if !right_focused && self.split.active.get() {
                start_widget.add_css_class("take-split-active-pane");
            } else {
                start_widget.remove_css_class("take-split-active-pane");
            }
        }
        self.update_tls_banner();
        self.sync_chrome();
    }

    pub(crate) fn toggle_split_view(self: &Rc<Self>) {
        if self.split.active.get() {
            self.close_split_view();
        } else {
            self.open_split_view(None);
        }
    }

    pub(crate) fn close_split_view(self: &Rc<Self>) {
        self.permission_bar.dismiss_all();
        self.split.active.set(false);
        self.split.focused.set(false);
        self.split.picker_open.set(false);
        if let Some(start_widget) = self.split.paned.start_child() {
            start_widget.remove_css_class("take-split-active-pane");
            start_widget.remove_css_class("take-split-left-pane");
        }
        self.split.paned.set_end_child(None::<&gtk4::Widget>);
        *self.split.container.borrow_mut() = None;
        self.split.requested_url.borrow_mut().clear();
        let old_view = self.split.web_view.borrow_mut().take();
        if let Some(old_view) = old_view {
            self.clear_pending_tls_error(&old_view);
            self.schedule_view_process_cleanup(old_view, true);
        }
        self.update_tls_banner();
        self.sync_letterboxing_for_all_tabs();
        let weak_close = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(this) = weak_close.upgrade() {
                this.sync_letterboxing_for_all_tabs();
            }
        });
        self.sync_chrome();
    }

    pub(crate) fn open_split_view(self: &Rc<Self>, url_opt: Option<&str>) {
        let split_box = GtkBox::new(Orientation::Vertical, 0);
        split_box.set_hexpand(true);
        split_box.set_vexpand(true);
        split_box.add_css_class("take-split-box");
        split_box.add_css_class("take-split-active-pane");

        if let Some(start_widget) = self.split.paned.start_child() {
            start_widget.add_css_class("take-split-left-pane");
            start_widget.remove_css_class("take-split-active-pane");
        }

        // Track focus when clicking anywhere inside the right split pane
        {
            let click_right = gtk4::GestureClick::new();
            click_right.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click_right.set_button(0);
            let weak_right = Rc::downgrade(self);
            click_right.connect_pressed(move |gesture, _, _, _| {
                gesture.set_state(gtk4::EventSequenceState::Denied);
                if let Some(this) = weak_right.upgrade() {
                    if this.split.active.get() && !this.split.focused.get() {
                        this.set_split_pane_focused(true);
                    }
                }
            });
            split_box.add_controller(click_right);
        }

        let split_overlay = gtk4::Overlay::new();
        split_overlay.set_hexpand(true);
        split_overlay.set_vexpand(true);

        let split_stack = gtk4::Stack::new();
        split_stack.set_hexpand(true);
        split_stack.set_vexpand(true);
        split_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
        split_stack.set_transition_duration(140);

        let split_is_private = self.is_private_mode.get();
        let web_view = if split_is_private {
            self.engine.borrow().create_private_web_view()
        } else {
            self.engine.borrow().create_web_view()
        };
        web_view.set_hexpand(true);
        web_view.set_vexpand(true);
        let bg = if self.is_dark() {
            gtk4::gdk::RGBA::new(0.055, 0.063, 0.078, 1.0)
        } else {
            gtk4::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)
        };
        web_view.set_background_color(&bg);
        BrowserTab::attach_ctrl_scroll_zoom(&web_view);
        self.attach_split_view_security_signals(&web_view, split_is_private);
        self.attach_context_menu_handler(&web_view, split_is_private);

        // Floating mini-controls centered at the top edge so they don't cover page top-right actions
        let floating_bar = GtkBox::new(Orientation::Horizontal, 4);
        floating_bar.add_css_class("take-split-floating-bar");
        floating_bar.set_halign(gtk4::Align::Center);
        floating_bar.set_valign(gtk4::Align::Start);
        floating_bar.set_margin_top(6);

        let switch_tab_btn = Button::builder()
            .icon_name("view-list-symbolic")
            .tooltip_text(crate::i18n::tr("split_view_change_tab_tooltip"))
            .css_classes(["flat", "circular", "take-split-float-btn"])
            .visible(url_opt.is_some())
            .build();

        let close_btn = Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(crate::i18n::tr("split_view_close_tooltip"))
            .css_classes(["flat", "circular", "take-split-close-btn"])
            .build();

        floating_bar.append(&switch_tab_btn);
        floating_bar.append(&close_btn);

        // Tab picker page
        let picker_root = GtkBox::new(Orientation::Vertical, 0);
        picker_root.set_hexpand(true);
        picker_root.set_vexpand(true);
        picker_root.add_css_class("take-split-picker");

        let picker_center = GtkBox::new(Orientation::Vertical, 14);
        picker_center.set_halign(gtk4::Align::Center);
        picker_center.set_valign(gtk4::Align::Center);
        picker_center.set_vexpand(true);
        picker_center.set_margin_start(24);
        picker_center.set_margin_end(24);

        let picker_title = gtk4::Label::builder()
            .label(crate::i18n::tr("split_view_picker_title"))
            .css_classes(["take-split-picker-title"])
            .halign(gtk4::Align::Center)
            .justify(gtk4::Justification::Center)
            .wrap(true)
            .build();

        let search_entry = Entry::builder()
            .placeholder_text(crate::i18n::tr("split_view_search_tabs"))
            .primary_icon_name("system-search-symbolic")
            .width_request(330)
            .halign(gtk4::Align::Center)
            .css_classes(["take-split-search-entry"])
            .build();

        let card_box = GtkBox::new(Orientation::Vertical, 2);
        card_box.add_css_class("take-split-tabs-card");
        card_box.set_width_request(330);
        card_box.set_halign(gtk4::Align::Center);

        let tabs_list_box = GtkBox::new(Orientation::Vertical, 2);

        // Collect open tabs in the same browsing mode (never leak private tabs into normal mode or vice versa)
        let current_tab_id = self.current_tab().map(|t| t.id);
        let mut picker_items: Vec<(String, String, Option<gtk4::gdk::Texture>)> = Vec::new();
        {
            let tabs = self.tabs.borrow();
            // Put other open tabs first, then current tab
            for tab in tabs
                .iter()
                .filter(|t| t.is_private == split_is_private && Some(t.id) != current_tab_id)
            {
                let url = tab.logical_url();
                let (title, fav) = if let Some(view) = tab.view() {
                    let t = view
                        .title()
                        .map(|s| s.to_string())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| url.clone());
                    (t, view.favicon())
                } else {
                    let state = tab.discarded_state.borrow();
                    let t = state
                        .as_ref()
                        .map(|s| s.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| url.clone());
                    (t, None)
                };
                picker_items.push((title, url, fav));
            }
            for tab in tabs
                .iter()
                .filter(|t| t.is_private == split_is_private && Some(t.id) == current_tab_id)
            {
                let url = tab.logical_url();
                let (title, fav) = if let Some(view) = tab.view() {
                    let t = view
                        .title()
                        .map(|s| s.to_string())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| url.clone());
                    (t, view.favicon())
                } else {
                    let state = tab.discarded_state.borrow();
                    let t = state
                        .as_ref()
                        .map(|s| s.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| url.clone());
                    (t, None)
                };
                picker_items.push((title, url, fav));
            }
        }
        // Always include Start Page at the bottom if not already in the list
        if !picker_items.iter().any(|(_, u, _)| u == START_URL) {
            picker_items.push((
                crate::i18n::tr("split_view_new_startpage").to_string(),
                START_URL.to_string(),
                None,
            ));
        }

        let mut row_entries: Vec<(Button, String, String)> = Vec::new();
        for (title, target_url, fav_tex) in picker_items {
            let row_btn = Button::builder()
                .css_classes(["flat", "take-split-tab-item"])
                .hexpand(true)
                .build();

            let row_box = GtkBox::new(Orientation::Horizontal, 10);
            row_box.set_valign(gtk4::Align::Center);

            let icon = if let Some(ref tex) = fav_tex {
                gtk4::Image::from_paintable(Some(tex))
            } else {
                gtk4::Image::from_icon_name("applications-internet-symbolic")
            };
            icon.set_pixel_size(16);
            icon.add_css_class("take-split-tab-icon");

            let lbl = gtk4::Label::builder()
                .label(&title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .max_width_chars(38)
                .css_classes(["take-split-tab-label"])
                .build();

            row_box.append(&icon);
            row_box.append(&lbl);
            row_btn.set_child(Some(&row_box));

            let view_clone = web_view.clone();
            let stack_clone = split_stack.clone();
            let sw_btn_clone = switch_tab_btn.clone();
            let url_for_click = target_url.clone();
            let weak_self = Rc::downgrade(self);
            row_btn.connect_clicked(move |_| {
                if let Some(this) = weak_self.upgrade() {
                    this.split.picker_open.set(false);
                    this.navigate_split_view(&view_clone, &url_for_click);
                    stack_clone.set_visible_child_name("webview");
                    sw_btn_clone.set_visible(true);
                    this.set_split_pane_focused(true);
                    this.update_tls_banner();
                }
            });

            tabs_list_box.append(&row_btn);
            row_entries.push((row_btn, title.to_lowercase(), target_url.to_lowercase()));
        }

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(260)
            .child(&tabs_list_box)
            .build();
        card_box.append(&scrolled);

        picker_center.append(&picker_title);
        picker_center.append(&search_entry);
        picker_center.append(&card_box);
        picker_root.append(&picker_center);

        // Live filter tabs on search entry change
        let rows_for_filter = Rc::new(row_entries);
        {
            let rows = Rc::clone(&rows_for_filter);
            search_entry.connect_changed(move |entry| {
                let q = entry.text().trim().to_lowercase();
                for (btn, title_lc, url_lc) in rows.iter() {
                    let visible = q.is_empty() || title_lc.contains(&q) || url_lc.contains(&q);
                    btn.set_visible(visible);
                }
            });
        }

        // Pressing Enter in search entry opens matching tab or navigates to typed URL/query
        {
            let rows = Rc::clone(&rows_for_filter);
            let view_clone = web_view.clone();
            let stack_clone = split_stack.clone();
            let sw_btn_clone = switch_tab_btn.clone();
            let weak_self = Rc::downgrade(self);
            search_entry.connect_activate(move |entry| {
                let text = entry.text().trim().to_string();
                if text.is_empty() {
                    return;
                }
                let q = text.to_lowercase();
                if !text.contains("://") && !text.contains('.') {
                    if let Some((btn, _, _)) = rows
                        .iter()
                        .find(|(b, t, u)| b.is_visible() && (t.contains(&q) || u.contains(&q)))
                    {
                        btn.emit_clicked();
                        return;
                    }
                }
                if let Some(this) = weak_self.upgrade() {
                    this.split.picker_open.set(false);
                    let search_engine = this.current_search_engine();
                    let target = this
                        .engine
                        .borrow()
                        .resolve_url_with_engine_for(&text, &search_engine);
                    this.navigate_split_view(&view_clone, &target);
                    stack_clone.set_visible_child_name("webview");
                    sw_btn_clone.set_visible(true);
                    this.set_split_pane_focused(true);
                    this.update_tls_banner();
                }
            });
        }

        split_stack.add_named(&picker_root, Some("picker"));
        split_stack.add_named(&web_view, Some("webview"));

        if let Some(initial_url) = url_opt {
            self.split.picker_open.set(false);
            self.navigate_split_view(&web_view, initial_url);
            split_stack.set_visible_child_name("webview");
        } else {
            self.split.picker_open.set(true);
            split_stack.set_visible_child_name("picker");
        }

        // Switch back to picker when clicking switch_tab_btn
        {
            let stack_clone = split_stack.clone();
            let sw_btn_clone = switch_tab_btn.clone();
            let search_clone = search_entry.clone();
            let weak_self = Rc::downgrade(self);
            switch_tab_btn.connect_clicked(move |_| {
                if let Some(this) = weak_self.upgrade() {
                    this.split.picker_open.set(true);
                    this.permission_bar.dismiss_all();
                    this.update_tls_banner();
                }
                stack_clone.set_visible_child_name("picker");
                sw_btn_clone.set_visible(false);
                search_clone.set_text("");
                search_clone.grab_focus();
            });
        }

        // Sync top omnibox, internal page data, theme, and per-URI settings for split web view
        {
            let weak_self = Rc::downgrade(self);
            web_view.connect_load_changed(move |view, event| {
                let Some(this) = weak_self.upgrade() else {
                    return;
                };
                if this.split.active.get() && this.split.focused.get() {
                    this.sync_chrome();
                }
                if event == webkit6::LoadEvent::Started {
                    this.permission_bar.dismiss_all();
                }
                if matches!(
                    event,
                    webkit6::LoadEvent::Started
                        | webkit6::LoadEvent::Committed
                        | webkit6::LoadEvent::Redirected
                ) {
                    if let Some(uri) = view.uri() {
                        this.engine.borrow().apply_settings_for_uri(view, &uri);
                    }
                }
                if matches!(
                    event,
                    webkit6::LoadEvent::Committed | webkit6::LoadEvent::Finished
                ) {
                    if let Some(uri) = view.uri() {
                        let logical = crate::browser::BrowserEngine::logical_url(&uri);
                        if !logical.is_empty() && logical != "about:blank" {
                            *this.split.requested_url.borrow_mut() = logical;
                        }
                    }
                    this.sync_letterboxing_for_split_view(None);
                }
                if matches!(
                    event,
                    webkit6::LoadEvent::Committed | webkit6::LoadEvent::Finished
                ) && view
                    .uri()
                    .as_deref()
                    .is_some_and(|u| u.starts_with("take:") || u.starts_with("about:"))
                {
                    let js = if split_is_private {
                        format!(
                            "{} if (document.documentElement) {{ document.documentElement.setAttribute('data-private', 'true'); }} if (document.body) document.body.classList.add('private-session');",
                            this.current_data_theme_js()
                        )
                    } else {
                        this.current_data_theme_js()
                    };
                    view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
                }
                if event == webkit6::LoadEvent::Finished {
                    if let Some(raw_uri) = view.uri() {
                        let logical = crate::browser::BrowserEngine::logical_url(&raw_uri);
                        if logical == START_URL {
                            this.push_start_page_data(view);
                        } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                            this.push_trackers_page_data(view);
                        } else if logical == WELCOME_URL || logical.starts_with("take://welcome") {
                            this.push_settings_page_data(view);
                        } else if !raw_uri.starts_with("take:") && !raw_uri.starts_with("about:") {
                            crate::ui::tab::BrowserTab::apply_raw_document_theme(
                                view,
                                this.is_dark(),
                            );
                            if logical.starts_with("http://") || logical.starts_with("https://") {
                                this.schedule_excess_webprocess_reclaim();
                            }
                        }
                    }
                }
            });
        }
        {
            let weak_self = Rc::downgrade(self);
            web_view.connect_uri_notify(move |_| {
                if let Some(this) = weak_self.upgrade() {
                    if this.split.active.get() && this.split.focused.get() {
                        this.sync_chrome();
                    }
                }
            });
        }
        if let Some(bf_list) = web_view.back_forward_list() {
            let weak_self = Rc::downgrade(self);
            bf_list.connect_local("changed", false, move |_| {
                if let Some(this) = weak_self.upgrade() {
                    if this.split.active.get() && this.split.focused.get() {
                        this.schedule_sync_chrome();
                    }
                }
                None
            });
        }

        {
            let weak_self = Rc::downgrade(self);
            close_btn.connect_clicked(move |_| {
                if let Some(this) = weak_self.upgrade() {
                    this.close_split_view();
                }
            });
        }

        split_overlay.set_child(Some(&split_stack));
        split_overlay.add_overlay(&floating_bar);
        split_box.append(&split_overlay);

        self.split.paned.set_end_child(Some(&split_box));

        // Strictly divide 50/50 using split.paned's actual width (accounting for 2px separator)
        let paned_w = self.split.paned.width();
        let half = if paned_w > 100 {
            (paned_w - 2).max(0) / 2
        } else {
            ((self.window.width() - 2) / 2).max(400)
        };
        self.split.paned.set_position(half);

        let paned_idle = self.split.paned.clone();
        glib::idle_add_local_once(move || {
            let w = paned_idle.width();
            if w > 100 {
                paned_idle.set_position((w - 2).max(0) / 2);
            }
        });
        let paned_delayed = self.split.paned.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
            let w = paned_delayed.width();
            if w > 100 {
                paned_delayed.set_position((w - 2).max(0) / 2);
            }
        });

        *self.split.container.borrow_mut() = Some(split_box);
        *self.split.web_view.borrow_mut() = Some(web_view);
        self.split.active.set(true);
        self.split.focused.set(true);
        self.sync_letterboxing_for_all_tabs();
        let weak_open = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(this) = weak_open.upgrade() {
                this.sync_letterboxing_for_all_tabs();
            }
        });
    }

    fn attach_split_view_security_signals(
        self: &Rc<Self>,
        view: &webkit6::WebView,
        split_is_private: bool,
    ) {
        view.connect_create(move |opener, nav_action| {
            let opener_uri = opener.uri().map(|u| u.to_string()).unwrap_or_default();
            let target_uri = nav_action
                .request()
                .and_then(|r| r.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            let starts_with_scheme = |uri: &str, scheme: &str| {
                uri.get(..scheme.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
            };
            if (starts_with_scheme(&target_uri, "take://")
                && !starts_with_scheme(&opener_uri, "take://"))
                || (starts_with_scheme(&target_uri, "file://")
                    && !starts_with_scheme(&opener_uri, "file://"))
            {
                if split_is_private {
                    log::warn!("Blocked untrusted window.open in private split view");
                } else {
                    log::warn!(
                        "Blocked untrusted window.open in split view from {}",
                        crate::browser::network::sanitize_url_for_log(&opener_uri),
                    );
                }
            }
            None
        });

        view.connect_load_failed(move |v, _event, failing_uri, error| {
            if error.matches(webkit6::NetworkError::Cancelled)
                || error.matches(webkit6::PolicyError::FrameLoadInterruptedByPolicyChange)
            {
                return false;
            }
            let html = crate::browser::error_page::render_error_page(failing_uri, error);
            v.load_alternate_html(&html, failing_uri, None);
            true
        });

        self.attach_shared_security_signals(view, None, split_is_private);
    }
}

#[cfg(test)]
mod tests {
    use super::split_navigation_url;

    #[test]
    fn split_navigation_marks_private_startpage_and_upgrades_http() {
        assert_eq!(
            split_navigation_url("take://start", true, true),
            "take://start/?private=1"
        );
        assert_eq!(
            split_navigation_url("take://start/", false, true),
            "take://start/"
        );
        assert_eq!(
            split_navigation_url("http://example.com/path", true, true),
            "https://example.com/path"
        );
        assert_eq!(
            split_navigation_url("http://example.com/path", false, false),
            "http://example.com/path"
        );
    }
}
