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
        let parent = self.container.downgrade();
        let row_for_menu = row.downgrade();
        click.connect_pressed(move |gesture, _, _, _| match gesture.current_button() {
            1 => Self::dispatch(&handler, primary.clone()),
            3 => {
                if let (Some(group_id), Some(parent), Some(row)) =
                    (&menu_group, parent.upgrade(), row_for_menu.upgrade())
                {
                    Self::popup_group_menu(&parent, &row, group_id, &handler);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rebuilt_sidebar_releases_detached_rows() {
        crate::ui::gtk_test::run_on_gtk_thread(|| {
            let sidebar = BrowserSidebar::new();
            let view = adw::TabView::new();
            let page = view.append(&gtk4::Label::new(Some("Tab")));
            let mut old_rows = Vec::new();

            for generation in 0..100 {
                page.set_title(&format!("Title {generation}"));
                sidebar.render_tabs(&[TabEntry {
                    page: page.clone(),
                    selected: true,
                    url: format!("https://example.com/{generation}"),
                }]);
                sidebar.render_groups(
                    &[GroupEntry {
                        id: "group".to_string(),
                        name: "Group".to_string(),
                        tab_count: 1,
                    }],
                    None,
                );
                old_rows.extend(
                    [&sidebar.tabs_box, &sidebar.groups_box]
                        .into_iter()
                        .flat_map(|list| {
                            std::iter::successors(list.first_child(), |row| row.next_sibling())
                        })
                        .map(|row| row.downgrade()),
                );
            }
            sidebar.render_tabs(&[]);
            sidebar.render_groups(&[], None);

            let retained_rows = old_rows
                .iter()
                .filter(|row| row.upgrade().is_some())
                .count();
            assert_eq!(retained_rows, 0, "rows still alive after sidebar rebuilds");
        });
    }

    #[test]
    fn test_sidebar_title_change_updates_row_in_place() {
        crate::ui::gtk_test::run_on_gtk_thread(|| {
            let sidebar = BrowserSidebar::new();
            let view = adw::TabView::new();
            let page = view.append(&gtk4::Label::new(Some("Tab")));
            page.set_title("Inbox");

            sidebar.render_tabs(&[TabEntry {
                page: page.clone(),
                selected: true,
                url: "https://example.com/chat".to_string(),
            }]);
            let initial_row = sidebar.tabs_box.first_child().expect("initial tab row");

            page.set_title("(1) Inbox");
            sidebar.render_tabs(&[TabEntry {
                page: page.clone(),
                selected: true,
                url: "https://example.com/chat".to_string(),
            }]);

            assert_eq!(
                sidebar.tabs_box.first_child().as_ref(),
                Some(&initial_row),
                "title change should reuse existing row widget"
            );
            assert_eq!(sidebar.tab_rows.borrow()[0].title_label.text(), "(1) Inbox");
        });
    }

    #[test]
    fn test_sidebar_anonymous_mode_and_tab_dedup_smoke() {
        crate::ui::gtk_test::run_on_gtk_thread(|| {
            if gtk4::gdk::Display::default().is_none() {
                eprintln!("Skipping sidebar smoke test: missing GDK display");
                return;
            }

            let sidebar = BrowserSidebar::new();
            let view = adw::TabView::new();
            let p1 = view.append(&gtk4::Label::new(Some("Tab 1")));
            p1.set_title("Example");
            let p2 = view.append(&gtk4::Label::new(Some("Tab 2")));
            p2.set_title("Example");
            let p3 = view.append(&gtk4::Label::new(Some("Tab 3")));
            p3.set_title("Docs");

            let entries = vec![
                TabEntry {
                    page: p1,
                    selected: true,
                    url: "https://example.com".to_string(),
                },
                TabEntry {
                    page: p2,
                    selected: false,
                    url: "https://example.com".to_string(),
                },
                TabEntry {
                    page: p3,
                    selected: false,
                    url: "https://docs.example.com".to_string(),
                },
            ];

            sidebar.render_tabs(&entries);
            {
                let rows = sidebar.tab_rows.borrow();
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].state.borrow().duplicate_count, 2);
                assert_eq!(rows[0].duplicate_badge.text().as_str(), "2");
                assert!(rows[0].duplicate_badge.is_visible());
                assert!(rows[0].row.has_css_class("active"));
                assert_eq!(rows[1].state.borrow().duplicate_count, 1);
                assert!(!rows[1].duplicate_badge.is_visible());
            }

            let entries_updated = vec![
                TabEntry {
                    page: entries[0].page.clone(),
                    selected: false,
                    url: "https://example.com".to_string(),
                },
                TabEntry {
                    page: entries[1].page.clone(),
                    selected: false,
                    url: "https://example.com".to_string(),
                },
                TabEntry {
                    page: entries[2].page.clone(),
                    selected: true,
                    url: "https://docs.example.com".to_string(),
                },
            ];
            sidebar.render_tabs(&entries_updated);
            {
                let rows = sidebar.tab_rows.borrow();
                assert_eq!(rows.len(), 2);
                assert!(!rows[0].row.has_css_class("active"));
                assert!(rows[1].row.has_css_class("active"));
            }

            assert!(!sidebar.private_box.is_visible());
            assert!(sidebar.groups_section.is_visible());
            assert!(sidebar.reading_section.is_visible());
            assert!(sidebar.bookmarks_section.is_visible());

            sidebar.set_anonymous_mode(true);
            assert!(sidebar.private_box.is_visible());
            assert!(!sidebar.groups_section.is_visible());
            assert!(!sidebar.reading_section.is_visible());
            assert!(!sidebar.bookmarks_section.is_visible());

            sidebar.set_anonymous_mode(false);
            assert!(!sidebar.private_box.is_visible());
            assert!(sidebar.groups_section.is_visible());
            assert!(sidebar.reading_section.is_visible());
            assert!(sidebar.bookmarks_section.is_visible());
        });
    }
}
