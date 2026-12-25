use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, Button, GestureClick, Image, Label, Orientation, Popover, ScrolledWindow,
    Spinner,
};

use super::{
    ActionHandler, BrowserSidebar, DragTargetKey, GroupEntry, SidebarAction, TabEntry,
    TabRowHandle, TabRowState,
};

impl BrowserSidebar {
    fn icons_equal(a: Option<&gtk4::gio::Icon>, b: Option<&gtk4::gio::Icon>) -> bool {
        use gtk4::gio::prelude::IconExt;
        match (a, b) {
            (Some(ia), Some(ib)) => ia.equal(Some(ib)),
            (None, None) => true,
            _ => false,
        }
    }

    fn apply_tab_icon(image: &Image, icon: Option<&gtk4::gio::Icon>) {
        match icon {
            Some(gicon) => image.set_from_gicon(gicon),
            None => image.set_icon_name(Some("web-browser-symbolic")),
        }
    }

    pub fn render_tabs(&self, entries: &[TabEntry]) {
        struct GroupedTab {
            title: String,
            url: String,
            pages: Vec<libadwaita::TabPage>,
            has_selected: bool,
            is_loading: bool,
            is_pinned: bool,
            icon: Option<gtk4::gio::Icon>,
        }

        let mut groups: Vec<GroupedTab> = Vec::new();
        for entry in entries {
            let title = entry.page.title().to_string();
            let url = entry.url.clone();
            if let Some(existing) = groups.iter_mut().find(|g| g.url == url && g.title == title) {
                if entry.selected {
                    existing.has_selected = true;
                }
                if entry.page.is_loading() {
                    existing.is_loading = true;
                }
                if entry.page.is_pinned() {
                    existing.is_pinned = true;
                }
                existing.pages.push(entry.page.clone());
            } else {
                groups.push(GroupedTab {
                    title,
                    url,
                    has_selected: entry.selected,
                    is_loading: entry.page.is_loading(),
                    is_pinned: entry.page.is_pinned(),
                    icon: entry.page.icon(),
                    pages: vec![entry.page.clone()],
                });
            }
        }

        let mut rows = self.tab_rows.borrow_mut();
        let can_update_in_place = rows.len() == groups.len()
            && rows.iter().zip(groups.iter()).all(|(h, g)| {
                h.state.borrow().url == g.url && h.pages.borrow().first() == g.pages.first()
            });

        if can_update_in_place {
            for (handle, group) in rows.iter().zip(groups) {
                let duplicate_count = group.pages.len();
                let is_duplicate = duplicate_count > 1;
                *handle.pages.borrow_mut() = group.pages;

                let mut prev = handle.state.borrow_mut();
                if prev.has_selected != group.has_selected {
                    if group.has_selected {
                        handle.row.add_css_class("active");
                    } else {
                        handle.row.remove_css_class("active");
                    }
                    prev.has_selected = group.has_selected;
                }

                if prev.title != group.title {
                    handle.title_label.set_text(&group.title);
                    prev.title = group.title;
                }

                if prev.is_loading != group.is_loading {
                    handle.spinner.set_spinning(group.is_loading);
                    handle.spinner.set_visible(group.is_loading);
                    handle.icon_image.set_visible(!group.is_loading);
                    prev.is_loading = group.is_loading;
                }

                if !Self::icons_equal(prev.icon.as_ref(), group.icon.as_ref()) {
                    Self::apply_tab_icon(&handle.icon_image, group.icon.as_ref());
                    prev.icon = group.icon;
                }

                if prev.duplicate_count != duplicate_count {
                    handle.duplicate_badge.set_visible(is_duplicate);
                    if is_duplicate {
                        let count_str = duplicate_count.to_string();
                        handle.duplicate_badge.set_text(&count_str);
                        handle
                            .duplicate_badge
                            .set_tooltip_text(Some(&crate::i18n::tr_fmt(
                                "sidebar.duplicate_tabs_count",
                                &[("count", &count_str)],
                            )));
                    }
                    let close_tooltip = if is_duplicate {
                        crate::i18n::tr("sidebar.close_duplicate_tab")
                    } else {
                        crate::i18n::tr("tab.close")
                    };
                    handle.close_button.set_tooltip_text(Some(close_tooltip));
                    prev.duplicate_count = duplicate_count;
                }

                if prev.is_pinned != group.is_pinned {
                    handle.pin_icon.set_visible(group.is_pinned);
                    prev.is_pinned = group.is_pinned;
                }
            }
            return;
        }

        Self::clear(&self.tabs_box);
        rows.clear();

        for group in groups {
            let duplicate_count = group.pages.len();
            let is_duplicate = duplicate_count > 1;
            let pages_rc = Rc::new(RefCell::new(group.pages));

            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.add_css_class("take-sidebar-item");
            if group.has_selected {
                row.add_css_class("active");
            }

            let content = GtkBox::new(Orientation::Horizontal, 8);
            content.set_hexpand(true);

            let spinner = Spinner::new();
            spinner.add_css_class("take-row-icon");
            spinner.set_spinning(group.is_loading);
            spinner.set_visible(group.is_loading);
            content.append(&spinner);

            let icon_image = match &group.icon {
                Some(gicon) => Image::from_gicon(gicon),
                None => Image::from_icon_name("web-browser-symbolic"),
            };
            icon_image.add_css_class("take-row-icon");
            icon_image.set_visible(!group.is_loading);
            content.append(&icon_image);

            let title_label = Label::new(Some(&group.title));
            title_label.set_xalign(0.0);
            title_label.set_hexpand(true);
            title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            content.append(&title_label);

            let duplicate_badge = Label::new(None);
            duplicate_badge.add_css_class("take-duplicate-badge");
            if is_duplicate {
                let count_str = duplicate_count.to_string();
                duplicate_badge.set_text(&count_str);
                duplicate_badge.set_tooltip_text(Some(&crate::i18n::tr_fmt(
                    "sidebar.duplicate_tabs_count",
                    &[("count", &count_str)],
                )));
                duplicate_badge.set_visible(true);
            } else {
                duplicate_badge.set_visible(false);
            }
            content.append(&duplicate_badge);

            let pin_icon = Image::from_icon_name("view-pin-symbolic");
            pin_icon.add_css_class("take-pin-mark");
            pin_icon.set_visible(group.is_pinned);
            content.append(&pin_icon);

            let click = GestureClick::new();
            click.set_button(0);
            let handler_press = self.handler.clone();
            let parent = self.container.downgrade();
            let row_for_menu = row.downgrade();
            let pages_press = Rc::clone(&pages_rc);
            click.connect_pressed(move |gesture, _, _, _| {
                if gesture.current_button() == 3 {
                    let pages = pages_press.borrow().clone();
                    if pages.is_empty() {
                        return;
                    }
                    let (Some(row), Some(parent)) = (row_for_menu.upgrade(), parent.upgrade())
                    else {
                        return;
                    };
                    if let Some(rect) = Self::anchor_rect(&row, &parent) {
                        Self::dispatch(
                            &handler_press,
                            SidebarAction::TabContextMenu(pages[0].clone(), rect),
                        );
                    }
                }
            });

            let handler_release = self.handler.clone();
            let content_release = content.downgrade();
            let pages_release = Rc::clone(&pages_rc);
            click.connect_released(move |gesture, _, x, y| {
                let Some(w) = content_release.upgrade() else {
                    return;
                };
                if x < 0.0 || y < 0.0 || x > w.width() as f64 || y > w.height() as f64 {
                    return;
                }
                let pages = pages_release.borrow().clone();
                if pages.is_empty() {
                    return;
                }
                match gesture.current_button() {
                    1 => {
                        if pages.len() > 1 {
                            Self::dispatch(&handler_release, SidebarAction::CycleTabGroup(pages));
                        } else {
                            Self::dispatch(
                                &handler_release,
                                SidebarAction::SelectTab(pages[0].clone()),
                            );
                        }
                    }
                    2 => {
                        if pages.len() > 1 {
                            Self::dispatch(
                                &handler_release,
                                SidebarAction::CloseDuplicateTab(pages),
                            );
                        } else {
                            Self::dispatch(
                                &handler_release,
                                SidebarAction::CloseTab(pages[0].clone()),
                            );
                        }
                    }
                    _ => {}
                }
            });
            content.add_controller(click);
            row.append(&content);
            self.attach_row_dnd(&row, DragTargetKey::Tab(Rc::clone(&pages_rc)));

            let close_tooltip = if is_duplicate {
                crate::i18n::tr("sidebar.close_duplicate_tab")
            } else {
                crate::i18n::tr("tab.close")
            };
            let close_button = Self::row_action_button("window-close-symbolic", close_tooltip);
            let handler = self.handler.clone();
            let pages_close = Rc::clone(&pages_rc);
            close_button.connect_clicked(move |_| {
                let pages = pages_close.borrow().clone();
                if pages.len() > 1 {
                    Self::dispatch(&handler, SidebarAction::CloseDuplicateTab(pages));
                } else if let Some(first) = pages.into_iter().next() {
                    Self::dispatch(&handler, SidebarAction::CloseTab(first));
                }
            });
            row.append(&close_button);

            self.tabs_box.append(&row);
            rows.push(TabRowHandle {
                row,
                spinner,
                icon_image,
                title_label,
                duplicate_badge,
                pin_icon,
                close_button,
                pages: pages_rc,
                state: RefCell::new(TabRowState {
                    url: group.url,
                    title: group.title,
                    has_selected: group.has_selected,
                    is_loading: group.is_loading,
                    is_pinned: group.is_pinned,
                    duplicate_count,
                    icon: group.icon,
                }),
            });
        }
    }

    pub fn render_groups(&self, groups: &[GroupEntry], active: Option<&str>) {
        Self::clear(&self.groups_box);

        let ungrouped = GtkBox::new(Orientation::Horizontal, 8);
        ungrouped.add_css_class("take-sidebar-item");
        ungrouped.add_css_class("take-sidebar-group-item");
        if active.is_none() {
            ungrouped.add_css_class("active");
        }
        let all_icon = Image::from_icon_name("view-list-symbolic");
        all_icon.add_css_class("take-row-icon");
        ungrouped.append(&all_icon);
        let all_label = Label::new(Some(crate::i18n::tr("tab_groups.all_tabs_no_group")));
        all_label.set_xalign(0.0);
        all_label.set_hexpand(true);
        all_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        ungrouped.append(&all_label);
        self.connect_row_click(&ungrouped, SidebarAction::SelectGroup(None), None);
        self.groups_box.append(&ungrouped);

        for group in groups {
            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.add_css_class("take-sidebar-item");
            row.add_css_class("take-sidebar-group-item");
            if active == Some(group.id.as_str()) {
                row.add_css_class("active");
            }

            let content = GtkBox::new(Orientation::Horizontal, 8);
            content.set_hexpand(true);

            let icon = Image::from_icon_name("folder-symbolic");
            icon.add_css_class("take-row-icon");
            content.append(&icon);

            let name = Label::new(Some(&group.name));
            name.set_xalign(0.0);
            name.set_hexpand(true);
            name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            content.append(&name);

            let count = Label::new(Some(&group.tab_count.to_string()));
            count.add_css_class("take-count-badge");
            content.append(&count);

            self.connect_row_click(
                &content,
                SidebarAction::SelectGroup(Some(group.id.clone())),
                Some(group.id.clone()),
            );
            row.append(&content);

            let more = Self::row_action_button(
                "view-more-horizontal-symbolic",
                crate::i18n::tr("sidebar.group_actions"),
            );
            let handler = self.handler.clone();
            let parent = self.container.downgrade();
            let group_id = group.id.clone();
            let row_for_menu = row.downgrade();
            more.connect_clicked(move |_| {
                if let (Some(parent), Some(row)) = (parent.upgrade(), row_for_menu.upgrade()) {
                    Self::popup_group_menu(&parent, &row, &group_id, &handler);
                }
            });
            row.append(&more);
            self.attach_row_dnd(&row, DragTargetKey::Group(group.id.clone()));

            self.groups_box.append(&row);
        }
    }

    /// The popover hangs off the scrolled window, which outlives list rebuilds;
    /// parenting it to a row would leave it dangling when the list is re-rendered.
    pub(super) fn popup_group_menu(
        parent: &ScrolledWindow,
        row: &GtkBox,
        group_id: &str,
        handler: &Rc<RefCell<Option<ActionHandler>>>,
    ) {
        let Some(rect) = Self::anchor_rect(row, parent) else {
            return;
        };

        let entries = [
            (
                crate::i18n::tr("tab_groups.rename"),
                false,
                SidebarAction::RenameGroup(group_id.to_string()),
            ),
            (
                crate::i18n::tr("sidebar.close_all_group_tabs"),
                false,
                SidebarAction::CloseGroupTabs(group_id.to_string()),
            ),
            (
                crate::i18n::tr("sidebar.delete_group"),
                true,
                SidebarAction::DeleteGroup(group_id.to_string()),
            ),
        ];

        let menu = GtkBox::new(Orientation::Vertical, 2);
        menu.add_css_class("take-context-menu");

        let popover = Popover::new();
        popover.set_autohide(true);
        popover.set_has_arrow(false);
        popover.set_pointing_to(Some(&rect));
        popover.set_child(Some(&menu));
        popover.set_parent(parent);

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

        for (label, destructive, action) in entries {
            let text = Label::new(Some(label));
            text.set_xalign(0.0);
            let button = Button::builder()
                .child(&text)
                .css_classes(["flat", "take-menu-item"])
                .build();
            if destructive {
                button.add_css_class("destructive");
            }
            let handler = handler.clone();
            let popover_for_click = popover.downgrade();
            button.connect_clicked(move |_| {
                if let Some(popover) = popover_for_click.upgrade() {
                    popover.popdown();
                }
                Self::dispatch(&handler, action.clone());
            });
            menu.append(&button);
        }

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
