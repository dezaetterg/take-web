mod library;
mod tabs;

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk::Rectangle;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, GestureClick, Image, Label, Orientation, ScrolledWindow, Spinner,
};
use libadwaita as adw;

#[derive(Clone)]
pub enum SidebarAction {
    NewTab,
    NewGroup,
    AddBookmark,
    SelectTab(adw::TabPage),
    CloseTab(adw::TabPage),
    TabContextMenu(adw::TabPage, Rectangle),
    CycleTabGroup(Vec<adw::TabPage>),
    CloseDuplicateTab(Vec<adw::TabPage>),
    SelectGroup(Option<String>),
    RenameGroup(String),
    DeleteGroup(String),
    CloseGroupTabs(String),
    OpenUrl(String),
    OpenUrlInNewTab(String),
    OpenReadingItem {
        id: i64,
        url: String,
        offline_path: Option<String>,
    },
    ToggleRead {
        id: i64,
        read: bool,
    },
    DeleteReadingItem(i64),
    DeleteBookmark(i64),
    ClosePrivateSession,
}

pub type ActionHandler = Rc<dyn Fn(SidebarAction)>;

pub struct TabEntry {
    pub page: adw::TabPage,
    pub selected: bool,
    pub url: String,
}

pub struct GroupEntry {
    pub id: String,
    pub name: String,
    pub tab_count: usize,
}

pub(super) struct TabRowState {
    pub(super) url: String,
    pub(super) title: String,
    pub(super) has_selected: bool,
    pub(super) is_loading: bool,
    pub(super) is_pinned: bool,
    pub(super) duplicate_count: usize,
    pub(super) icon: Option<gtk4::gio::Icon>,
}

pub(super) struct TabRowHandle {
    pub(super) row: GtkBox,
    pub(super) spinner: Spinner,
    pub(super) icon_image: Image,
    pub(super) title_label: Label,
    pub(super) duplicate_badge: Label,
    pub(super) pin_icon: Image,
    pub(super) close_button: Button,
    pub(super) pages: Rc<RefCell<Vec<adw::TabPage>>>,
    pub(super) state: RefCell<TabRowState>,
}

#[derive(Clone)]
pub struct BrowserSidebar {
    pub container: ScrolledWindow,
    pub(super) tabs_box: GtkBox,
    pub(super) tab_rows: Rc<RefCell<Vec<TabRowHandle>>>,
    tabs_label: Label,
    private_box: GtkBox,
    groups_section: GtkBox,
    reading_section: GtkBox,
    bookmarks_section: GtkBox,
    pub(super) groups_box: GtkBox,
    pub(super) reading_box: GtkBox,
    pub(super) bookmarks_box: GtkBox,
    pub(super) handler: Rc<RefCell<Option<ActionHandler>>>,
}

impl BrowserSidebar {
    pub fn new() -> Self {
        let handler: Rc<RefCell<Option<ActionHandler>>> = Rc::new(RefCell::new(None));

        let root = GtkBox::new(Orientation::Vertical, 4);
        root.add_css_class("take-sidebar");

        let (_tabs_section, tabs_box, tabs_label) = Self::section(
            &root,
            crate::i18n::tr("sidebar.open_tabs"),
            Some((
                "tab-new-symbolic",
                crate::i18n::tr("tab.new_tab_title"),
                SidebarAction::NewTab,
            )),
            &handler,
        );

        let private_box = GtkBox::new(Orientation::Vertical, 6);
        private_box.add_css_class("take-sidebar-private-box");
        private_box.set_visible(false);

        let close_session_btn = Button::builder()
            .icon_name("window-close-symbolic")
            .label(crate::i18n::tr("sidebar.end_session"))
            .halign(gtk4::Align::Center)
            .css_classes(["flat", "take-sidebar-close-btn"])
            .tooltip_text(crate::i18n::tr("sidebar.end_session_tooltip"))
            .build();
        let h_close = handler.clone();
        close_session_btn.connect_clicked(move |_| {
            Self::dispatch(&h_close, SidebarAction::ClosePrivateSession);
        });
        private_box.append(&close_session_btn);
        root.append(&private_box);

        let (groups_section, groups_box, _) = Self::section(
            &root,
            crate::i18n::tr("sidebar.tab_groups"),
            Some((
                "list-add-symbolic",
                crate::i18n::tr("tab_groups.new_group"),
                SidebarAction::NewGroup,
            )),
            &handler,
        );
        let (reading_section, reading_box, _) = Self::section(
            &root,
            crate::i18n::tr("sidebar.reading_list"),
            None,
            &handler,
        );
        let (bookmarks_section, bookmarks_box, _) = Self::section(
            &root,
            crate::i18n::tr("sidebar.bookmarks"),
            Some((
                "bookmark-new-symbolic",
                crate::i18n::tr("sidebar.add_bookmark"),
                SidebarAction::AddBookmark,
            )),
            &handler,
        );

        let container = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .child(&root)
            .min_content_width(220)
            .css_classes(["take-sidebar-container"])
            .build();

        Self {
            container,
            tabs_box,
            tab_rows: Rc::new(RefCell::new(Vec::new())),
            tabs_label,
            private_box,
            groups_section,
            reading_section,
            bookmarks_section,
            groups_box,
            reading_box,
            bookmarks_box,
            handler,
        }
    }

    pub fn set_anonymous_mode(&self, anonymous: bool) {
        self.groups_section.set_visible(!anonymous);
        self.reading_section.set_visible(!anonymous);
        self.bookmarks_section.set_visible(!anonymous);
        self.private_box.set_visible(anonymous);
        if anonymous {
            self.tabs_label
                .set_text(crate::i18n::tr("tab_overview.private_tabs"));
        } else {
            self.tabs_label
                .set_text(crate::i18n::tr("sidebar.open_tabs"));
        }
    }

    pub fn set_handler(&self, handler: ActionHandler) {
        *self.handler.borrow_mut() = Some(handler);
    }

    pub(super) fn dispatch(handler: &Rc<RefCell<Option<ActionHandler>>>, action: SidebarAction) {
        let callback = handler.borrow().clone();
        if let Some(callback) = callback {
            callback(action);
        }
    }

    fn section(
        root: &GtkBox,
        title: &str,
        action: Option<(&str, &str, SidebarAction)>,
        handler: &Rc<RefCell<Option<ActionHandler>>>,
    ) -> (GtkBox, GtkBox, Label) {
        let section_box = GtkBox::new(Orientation::Vertical, 2);

        let header = GtkBox::new(Orientation::Horizontal, 4);
        header.add_css_class("take-sidebar-section-header");

        let label = Label::new(Some(title));
        label.add_css_class("take-sidebar-section-title");
        label.set_xalign(0.0);
        label.set_hexpand(true);
        header.append(&label);

        if let Some((icon, tooltip, action)) = action {
            let button = Button::builder()
                .icon_name(icon)
                .tooltip_text(tooltip)
                .css_classes(["flat", "take-section-action"])
                .build();
            let handler = handler.clone();
            button.connect_clicked(move |_| Self::dispatch(&handler, action.clone()));
            header.append(&button);
        }

        let items = GtkBox::new(Orientation::Vertical, 2);
        items.add_css_class("take-sidebar-items");

        section_box.append(&header);
        section_box.append(&items);
        root.append(&section_box);

        (section_box, items, label)
    }

    pub(super) fn clear(list: &GtkBox) {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
    }

    pub(super) fn empty_state(list: &GtkBox, text: &str) {
        let label = Label::new(Some(text));
        label.add_css_class("take-sidebar-empty");
        label.set_xalign(0.0);
        label.set_wrap(true);
        list.append(&label);
    }

    pub(super) fn row_action_button(icon: &str, tooltip: &str) -> Button {
        Button::builder()
            .icon_name(icon)
            .tooltip_text(tooltip)
            .valign(Align::Center)
            .css_classes(["flat", "circular", "take-row-action"])
            .build()
    }

    pub(super) fn connect_row_click(
        &self,
        row: &GtkBox,
        primary: SidebarAction,
        menu_group: Option<String>,
    ) {
        let click = GestureClick::new();
        click.set_button(0);
        let handler = self.handler.clone();
        let parent = self.container.clone();
        let row_for_menu = row.clone();
        click.connect_pressed(move |gesture, _, _, _| match gesture.current_button() {
            1 => Self::dispatch(&handler, primary.clone()),
            3 => {
                if let Some(group_id) = &menu_group {
                    Self::popup_group_menu(&parent, &row_for_menu, group_id, &handler);
                }
            }
            _ => {}
        });
        row.add_controller(click);
    }

    pub(super) fn anchor_rect(row: &GtkBox, parent: &ScrolledWindow) -> Option<Rectangle> {
        row.compute_bounds(parent).map(|bounds| {
            Rectangle::new(
                bounds.x() as i32,
                bounds.y() as i32,
                bounds.width() as i32,
                bounds.height() as i32,
            )
        })
    }
}
