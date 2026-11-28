use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, Entry, Orientation};
use std::rc::Rc;
use webkit6::prelude::*;
use webkit6::{NavigationPolicyDecision, PolicyDecisionType, ResponsePolicyDecision};

use super::super::{Inner, START_URL};
use crate::browser::permissions::{self, PermissionType};
use crate::browser::NetworkManager;
use crate::privacy::url_cleaner::UrlCleaner;
use crate::ui::tab::BrowserTab;

impl Inner {
    pub(crate) fn set_split_pane_focused(&self, right_focused: bool) {
        self.is_split_focused.set(right_focused);
        if let Some(ref split_box) = *self.split_container.borrow() {
            if right_focused {
                split_box.add_css_class("take-split-active-pane");
            } else {
                split_box.remove_css_class("take-split-active-pane");
            }
        }
        if let Some(start_widget) = self.view_paned.start_child() {
            if !right_focused && self.is_split_view.get() {
                start_widget.add_css_class("take-split-active-pane");
            } else {
                start_widget.remove_css_class("take-split-active-pane");
            }
        }
        self.sync_chrome();
    }

    pub(crate) fn toggle_split_view(self: &Rc<Self>) {
        if self.is_split_view.get() {
            self.close_split_view();
        } else {
            self.open_split_view(None);
        }
    }

    pub(crate) fn close_split_view(self: &Rc<Self>) {
        self.is_split_view.set(false);
        self.is_split_focused.set(false);
        if let Some(start_widget) = self.view_paned.start_child() {
            start_widget.remove_css_class("take-split-active-pane");
            start_widget.remove_css_class("take-split-left-pane");
        }
        self.view_paned.set_end_child(None::<&gtk4::Widget>);
        *self.split_container.borrow_mut() = None;
        if let Some(old_view) = self.split_web_view.borrow_mut().take() {
            self.schedule_view_process_cleanup(old_view, true);
        }
        self.sync_chrome();
    }

    pub(crate) fn open_split_view(self: &Rc<Self>, url_opt: Option<&str>) {
        let split_box = GtkBox::new(Orientation::Vertical, 0);
        split_box.set_hexpand(true);
        split_box.set_vexpand(true);
        split_box.add_css_class("take-split-box");
        split_box.add_css_class("take-split-active-pane");

        if let Some(start_widget) = self.view_paned.start_child() {
            start_widget.add_css_class("take-split-left-pane");
            start_widget.remove_css_class("take-split-active-pane");
        }

        // Track focus when clicking anywhere inside the right split pane
        {
            let click_right = gtk4::GestureClick::new();
            click_right.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click_right.set_button(0);
            let weak_right = Rc::downgrade(self);
            click_right.connect_pressed(move |_, _, _, _| {
                if let Some(this) = weak_right.upgrade() {
                    if this.is_split_view.get() && !this.is_split_focused.get() {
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
        BrowserTab::attach_ctrl_scroll_zoom(&web_view);
        self.attach_split_view_security_signals(&web_view, split_is_private);

        // Floating mini-controls in top-right corner of the right pane
        let floating_bar = GtkBox::new(Orientation::Horizontal, 4);
        floating_bar.add_css_class("take-split-floating-bar");
        floating_bar.set_halign(gtk4::Align::End);
        floating_bar.set_valign(gtk4::Align::Start);
        floating_bar.set_margin_top(8);
        floating_bar.set_margin_end(10);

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

        // --- Page 1: Firefox-style Tab Picker ---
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
                    this.engine
                        .borrow()
                        .apply_settings_for_uri(&view_clone, &url_for_click);
                    view_clone.load_uri(&url_for_click);
                    stack_clone.set_visible_child_name("webview");
                    sw_btn_clone.set_visible(true);
                    this.set_split_pane_focused(true);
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
                    let engine = this.current_search_engine();
                    let target =
                        crate::browser::BrowserEngine::resolve_url_with_engine(&text, &engine);
                    this.engine
                        .borrow()
                        .apply_settings_for_uri(&view_clone, &target);
                    view_clone.load_uri(&target);
                    stack_clone.set_visible_child_name("webview");
                    sw_btn_clone.set_visible(true);
                    this.set_split_pane_focused(true);
                }
            });
        }

        split_stack.add_named(&picker_root, Some("picker"));
        split_stack.add_named(&web_view, Some("webview"));

        if let Some(initial_url) = url_opt {
            self.engine
                .borrow()
                .apply_settings_for_uri(&web_view, initial_url);
            web_view.load_uri(initial_url);
            split_stack.set_visible_child_name("webview");
        } else {
            split_stack.set_visible_child_name("picker");
        }

        // Switch back to picker when clicking switch_tab_btn
        {
            let stack_clone = split_stack.clone();
            let sw_btn_clone = switch_tab_btn.clone();
            let search_clone = search_entry.clone();
            switch_tab_btn.connect_clicked(move |_| {
                stack_clone.set_visible_child_name("picker");
                sw_btn_clone.set_visible(false);
                search_clone.set_text("");
                search_clone.grab_focus();
            });
        }

        // Sync top omnibox when split_web_view loads or changes URI
        {
            let weak_self = Rc::downgrade(self);
            web_view.connect_load_changed(move |_, _| {
                if let Some(this) = weak_self.upgrade() {
                    if this.is_split_view.get() && this.is_split_focused.get() {
                        this.sync_chrome();
                    }
                }
            });
        }
        {
            let weak_self = Rc::downgrade(self);
            web_view.connect_uri_notify(move |_| {
                if let Some(this) = weak_self.upgrade() {
                    if this.is_split_view.get() && this.is_split_focused.get() {
                        this.sync_chrome();
                    }
                }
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

        self.view_paned.set_end_child(Some(&split_box));

        // Strictly divide 50/50 using view_paned's actual width (excluding sidebar)
        let paned_w = self.view_paned.width();
        let half = if paned_w > 100 {
            paned_w / 2
        } else {
            (self.window.width() / 2).max(400)
        };
        self.view_paned.set_position(half);

        let paned_idle = self.view_paned.clone();
        glib::idle_add_local_once(move || {
            let w = paned_idle.width();
            if w > 100 {
                paned_idle.set_position(w / 2);
            }
        });
        let paned_delayed = self.view_paned.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
            let w = paned_delayed.width();
            if w > 100 {
                paned_delayed.set_position(w / 2);
            }
        });

        *self.split_container.borrow_mut() = Some(split_box);
        *self.split_web_view.borrow_mut() = Some(web_view);
        self.is_split_view.set(true);
        self.is_split_focused.set(true);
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
            if (target_uri.starts_with("take://") && !opener_uri.starts_with("take://"))
                || (target_uri.starts_with("file://") && !opener_uri.starts_with("file://"))
            {
                if split_is_private {
                    log::warn!("SECURITY ALERT: Blocked untrusted window.open in private split view");
                } else {
                    log::warn!(
                        "SECURITY ALERT: Blocked untrusted window.open in split view from {opener_uri}"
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

        let weak_policy = Rc::downgrade(self);
        view.connect_decide_policy(move |view, decision, decision_type| {
            match decision_type {
                PolicyDecisionType::Response => {
                    if let Some(resp_decision) = decision.downcast_ref::<ResponsePolicyDecision>() {
                        if !resp_decision.is_mime_type_supported() {
                            decision.download();
                            return true;
                        }
                    }
                    false
                }
                PolicyDecisionType::NavigationAction => {
                    if let Some(nav_decision) = decision.downcast_ref::<NavigationPolicyDecision>()
                    {
                        let nav_action = nav_decision.navigation_action();
                        let is_redirect = nav_action
                            .as_ref()
                            .map(|a| a.is_redirect())
                            .unwrap_or(false);
                        let frame_target_top = nav_action
                            .as_ref()
                            .and_then(|a| a.frame_name())
                            .map(|f| f.is_empty() || f == "_self" || f == "_top" || f == "_main")
                            .unwrap_or(true);
                        if let Some(req) = nav_action.as_ref().and_then(|a| a.request()) {
                            if let Some(uri) = req.uri() {
                                let current_view_uri =
                                    view.uri().map(|u| u.to_string()).unwrap_or_default();
                                let is_from_internal_page = current_view_uri.starts_with("take://");
                                let nav_type = nav_action.as_ref().map(|a| a.navigation_type());
                                let is_user_gesture = nav_action
                                    .as_ref()
                                    .map(|a| a.is_user_gesture())
                                    .unwrap_or(false);
                                let is_main_frame = frame_target_top
                                    && (current_view_uri.is_empty()
                                        || current_view_uri == "about:blank"
                                        || is_from_internal_page
                                        || is_user_gesture
                                        || nav_type == Some(webkit6::NavigationType::LinkClicked)
                                        || nav_type == Some(webkit6::NavigationType::BackForward)
                                        || nav_type == Some(webkit6::NavigationType::Reload));
                                let is_get_method = req
                                    .http_method()
                                    .as_deref()
                                    .map(|m| m.eq_ignore_ascii_case("GET"))
                                    .unwrap_or(true);

                                if uri.starts_with("file://")
                                    && !current_view_uri.is_empty()
                                    && !current_view_uri.starts_with("file://")
                                {
                                    if split_is_private {
                                        log::warn!("SECURITY ALERT: Blocked private split-view navigation to file://");
                                    } else {
                                        log::warn!("SECURITY ALERT: Blocked split-view navigation to file:// from {current_view_uri}");
                                    }
                                    decision.ignore();
                                    return true;
                                }

                                if uri.starts_with("take://") {
                                    let is_allowed_internal = is_from_internal_page
                                        || current_view_uri.is_empty()
                                        || nav_type == Some(webkit6::NavigationType::BackForward)
                                        || nav_type == Some(webkit6::NavigationType::Reload);
                                    if !is_allowed_internal {
                                        if split_is_private {
                                            log::warn!("SECURITY ALERT: Blocked private split-view navigation to internal URI");
                                        } else {
                                            log::warn!("SECURITY ALERT: Blocked split-view navigation to internal URI from {current_view_uri}");
                                        }
                                        decision.ignore();
                                        return true;
                                    }
                                }

                                let https_only = weak_policy
                                    .upgrade()
                                    .is_none_or(|this| this.engine.borrow().is_https_only());
                                let effective_uri = if https_only
                                    && (is_main_frame || is_from_internal_page)
                                    && is_get_method
                                {
                                    NetworkManager::enforce_https_upgrade(&uri)
                                        .unwrap_or_else(|| uri.to_string())
                                } else {
                                    uri.to_string()
                                };

                                let is_oauth_or_auth =
                                    UrlCleaner::is_auth_or_oauth_url(uri.as_str())
                                        || UrlCleaner::is_auth_or_oauth_url(&effective_uri);
                                let can_rewrite_navigation = !is_redirect
                                    && !is_oauth_or_auth
                                    && (nav_type == Some(webkit6::NavigationType::LinkClicked)
                                        || is_from_internal_page);

                                if let Some(this) = weak_policy.upgrade() {
                                    let is_priv = split_is_private || this.is_private_mode.get();
                                    let current_page_adblock_off = !current_view_uri.is_empty()
                                        && this
                                            .engine
                                            .borrow()
                                            .is_adblock_disabled_for_url_with_privacy(
                                                &current_view_uri,
                                                is_priv,
                                            );
                                    let is_hardened = this
                                        .engine
                                        .borrow()
                                        .current_profile()
                                        .enables_url_tracking_protection()
                                        && !this
                                            .engine
                                            .borrow()
                                            .is_adblock_disabled_for_url_with_privacy(
                                                &effective_uri,
                                                is_priv,
                                            )
                                        && !current_page_adblock_off;
                                    let cleaned_uri = if is_hardened
                                        && !is_oauth_or_auth
                                        && can_rewrite_navigation
                                        && is_get_method
                                    {
                                        UrlCleaner::clean_url(&effective_uri)
                                    } else {
                                        None
                                    };
                                    let final_target = cleaned_uri.unwrap_or(effective_uri);
                                    if is_main_frame || is_from_internal_page {
                                        this.engine
                                            .borrow()
                                            .apply_settings_for_uri(view, &final_target);
                                    }
                                    if can_rewrite_navigation
                                        && (is_main_frame || is_from_internal_page)
                                        && is_get_method
                                        && final_target != uri.as_str()
                                        && !UrlCleaner::is_auth_or_oauth_url(&final_target)
                                    {
                                        decision.ignore();
                                        view.load_uri(&final_target);
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    false
                }
                _ => false,
            }
        });

        let weak_perm = Rc::downgrade(self);
        view.connect_permission_request(move |view, request| {
            let Some(this) = weak_perm.upgrade() else {
                request.deny();
                return true;
            };
            let (perm_type, extra_details) = permissions::inspect_request(request);
            if perm_type == PermissionType::Unknown {
                request.deny();
                return true;
            }
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let origin = permissions::extract_origin_from_uri(&uri);
            let perm_key = perm_type.as_str();

            if !split_is_private && !this.is_private_mode.get() {
                if let Ok(Some(saved_state)) = this.db.get_site_permission(&origin, perm_key) {
                    if saved_state == "allow" {
                        request.allow();
                        return true;
                    } else if saved_state == "deny" {
                        request.deny();
                        return true;
                    }
                }
            }

            let req_clone = request.clone();
            let weak_inner = Rc::downgrade(&this);
            let origin_clone = origin.clone();
            let info = permissions::PermissionRequestInfo {
                origin,
                permission_type: perm_type,
                description: perm_type.description().to_string(),
                icon_name: perm_type.icon_name(),
                extra_details,
            };
            this.permission_bar.prompt(info, move |allowed, remember| {
                if allowed {
                    req_clone.allow();
                } else {
                    req_clone.deny();
                }
                if remember && !split_is_private {
                    if let Some(inner) = weak_inner.upgrade() {
                        if !inner.is_private_mode.get() {
                            let state = if allowed { "allow" } else { "deny" };
                            let _ = inner.db.set_site_permission(&origin_clone, perm_key, state);
                            if inner.async_db.is_enabled() {
                                inner
                                    .async_db
                                    .set_site_permission(&origin_clone, perm_key, state);
                            }
                        }
                    }
                }
            });
            true
        });
    }
}
