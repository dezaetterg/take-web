pub(crate) mod about;
pub(crate) mod appearance;
pub(crate) mod controls;
pub(crate) mod downloads;
pub(crate) mod general;
pub(crate) mod privacy;
pub(crate) mod search;
pub(crate) mod state;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{
    Box as GtkBox, EventControllerKey, Label, ListBox, ListBoxRow, Orientation, PolicyType,
    ScrolledWindow, SearchEntry, SelectionMode,
};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::ui::window::Inner;
use search::SearchIndex;
pub(crate) use state::SettingsSection;
use state::SettingsSnapshot;

type SectionHydrateFn = Box<dyn Fn(&SettingsSnapshot)>;

pub(super) struct SectionBuildContext<'a> {
    pub(super) inner: &'a Rc<Inner>,
    pub(super) win_weak: &'a Weak<SettingsWindow>,
    pub(super) search: &'a SearchIndex,
    pub(super) hydrators: &'a mut Vec<SectionHydrateFn>,
}

pub(crate) struct SettingsWindow {
    window: adw::Window,
    toast_overlay: adw::ToastOverlay,
    content_header_title: adw::WindowTitle,
    nav_list: ListBox,
    nav_rows: Vec<(SettingsSection, ListBoxRow)>,
    search_entry: SearchEntry,
    empty_status: adw::StatusPage,
    search_index: Rc<SearchIndex>,
    active_section: Cell<SettingsSection>,
    hydrators: RefCell<Vec<SectionHydrateFn>>,
}

impl SettingsWindow {
    pub(crate) fn new(
        inner: &Rc<Inner>,
        initial_section: SettingsSection,
        on_close: impl FnOnce() + 'static,
    ) -> Rc<Self> {
        let window = adw::Window::new();
        window.set_title(Some(crate::i18n::tr("settings.header")));
        window.set_default_size(860, 640);
        window.set_size_request(620, 480);
        window.set_transient_for(Some(&inner.window));
        window.add_css_class("take-settings-window");

        let toast_overlay = adw::ToastOverlay::new();
        let split_view = adw::NavigationSplitView::new();
        split_view.set_sidebar_width_fraction(0.28);
        split_view.set_min_sidebar_width(210.0);
        split_view.set_max_sidebar_width(265.0);

        // Left pane: title, search entry, 5 section navigation rows.
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_css_class("take-settings-sidebar-pane");
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.set_show_end_title_buttons(false);
        let sidebar_title = adw::WindowTitle::new(crate::i18n::tr("settings.header"), "");
        sidebar_header.set_title_widget(Some(&sidebar_title));
        sidebar_toolbar.add_top_bar(&sidebar_header);

        let sidebar_box = GtkBox::new(Orientation::Vertical, 4);
        let search_entry = SearchEntry::new();
        search_entry.set_placeholder_text(Some(crate::i18n::tr("settings.search_placeholder")));
        search_entry.add_css_class("take-settings-search");

        let nav_list = ListBox::new();
        nav_list.set_selection_mode(SelectionMode::Single);
        nav_list.add_css_class("navigation-sidebar");
        nav_list.add_css_class("take-settings-nav");

        let mut nav_rows = Vec::with_capacity(SettingsSection::ALL.len());
        for section in SettingsSection::ALL {
            let row = ListBoxRow::new();
            let row_box = GtkBox::new(Orientation::Horizontal, 10);
            let icon = gtk4::Image::from_icon_name(section.icon_name());
            icon.set_pixel_size(16);
            let label = Label::new(Some(section.nav_title()));
            label.set_xalign(0.0);
            label.set_hexpand(true);
            row_box.append(&icon);
            row_box.append(&label);
            row.set_child(Some(&row_box));
            nav_list.append(&row);
            nav_rows.push((section, row));
        }

        let nav_scroll = ScrolledWindow::new();
        nav_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        nav_scroll.set_vexpand(true);
        nav_scroll.set_child(Some(&nav_list));

        sidebar_box.append(&search_entry);
        sidebar_box.append(&nav_scroll);
        sidebar_toolbar.set_content(Some(&sidebar_box));

        let sidebar_page =
            adw::NavigationPage::new(&sidebar_toolbar, crate::i18n::tr("settings.header"));
        split_view.set_sidebar(Some(&sidebar_page));

        // Right pane: headerbar + scrolled clamp containing all section containers.
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_css_class("take-settings-content-pane");
        let content_header = adw::HeaderBar::new();
        let content_header_title = adw::WindowTitle::new(initial_section.page_title(), "");
        content_header.set_title_widget(Some(&content_header_title));
        content_toolbar.add_top_bar(&content_header);

        let content_scroll = ScrolledWindow::new();
        content_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        content_scroll.set_vexpand(true);

        let clamp = adw::Clamp::new();
        clamp.set_maximum_size(700);
        clamp.set_tightening_threshold(560);
        clamp.set_margin_top(18);
        clamp.set_margin_bottom(28);
        clamp.set_margin_start(20);
        clamp.set_margin_end(20);

        let sections_root = GtkBox::new(Orientation::Vertical, 18);
        let search_index = Rc::new(SearchIndex::new());

        let empty_status = adw::StatusPage::new();
        empty_status.set_icon_name(Some("edit-find-symbolic"));
        empty_status.set_title(crate::i18n::tr("settings.search_empty_title"));
        empty_status.set_description(Some(crate::i18n::tr("settings.search_empty_desc")));
        empty_status.set_visible(false);
        sections_root.append(&empty_status);

        clamp.set_child(Some(&sections_root));
        content_scroll.set_child(Some(&clamp));
        content_toolbar.set_content(Some(&content_scroll));

        let content_page = adw::NavigationPage::new(&content_toolbar, initial_section.page_title());
        split_view.set_content(Some(&content_page));

        toast_overlay.set_child(Some(&split_view));
        window.set_content(Some(&toast_overlay));

        let this = Rc::new(Self {
            window: window.clone(),
            toast_overlay,
            content_header_title,
            nav_list: nav_list.clone(),
            nav_rows,
            search_entry: search_entry.clone(),
            empty_status,
            search_index,
            active_section: Cell::new(initial_section),
            hydrators: RefCell::new(Vec::new()),
        });

        Self::build_sections(&this, inner, &sections_root);
        this.select_section(initial_section);

        let snap = SettingsSnapshot::capture(inner);
        this.hydrate(&snap);

        Self::wire_events(&this, inner, on_close);
        this
    }

    fn build_sections(this: &Rc<Self>, inner: &Rc<Inner>, sections_root: &GtkBox) {
        let win_weak = Rc::downgrade(this);
        let mut hydrators = Vec::new();
        let mut ctx = SectionBuildContext {
            inner,
            win_weak: &win_weak,
            search: &this.search_index,
            hydrators: &mut hydrators,
        };

        for section in SettingsSection::ALL {
            let sec_box = GtkBox::new(Orientation::Vertical, 16);
            let search_header = Label::new(Some(section.page_title()));
            search_header.set_xalign(0.0);
            search_header.add_css_class("take-settings-search-header");
            search_header.set_visible(false);
            sec_box.append(&search_header);

            this.search_index.register_section(
                section,
                &sec_box,
                search_header.upcast_ref::<gtk4::Widget>(),
            );

            match section {
                SettingsSection::General => general::build(&sec_box, &mut ctx),
                SettingsSection::Privacy => privacy::build(&sec_box, &mut ctx),
                SettingsSection::Appearance => appearance::build(&sec_box, &mut ctx),
                SettingsSection::Downloads => downloads::build(&sec_box, &mut ctx),
                SettingsSection::About => about::build(&sec_box, &mut ctx),
            }

            sections_root.append(&sec_box);
        }

        *this.hydrators.borrow_mut() = hydrators;
    }

    fn wire_events(this: &Rc<Self>, inner: &Rc<Inner>, on_close: impl FnOnce() + 'static) {
        let weak_self: Weak<Self> = Rc::downgrade(this);
        let weak_inner: Weak<Inner> = Rc::downgrade(inner);
        this.nav_list.connect_row_selected(move |_, maybe_row| {
            let Some(row) = maybe_row else {
                return;
            };
            let Some(win) = weak_self.upgrade() else {
                return;
            };
            if let Some((sec, _)) = win.nav_rows.iter().find(|(_, r)| r == row) {
                let sec = *sec;
                win.active_section.set(sec);
                win.content_header_title.set_title(sec.page_title());
                if !win.search_entry.text().is_empty() {
                    win.search_entry.set_text("");
                }
                win.apply_search_filter();
                if let Some(inner_rc) = weak_inner.upgrade() {
                    inner_rc.last_settings_section.set(sec);
                }
            }
        });

        let weak_self_search = Rc::downgrade(this);
        this.search_entry.connect_search_changed(move |_| {
            if let Some(win) = weak_self_search.upgrade() {
                win.apply_search_filter();
            }
        });

        let key_ctrl = EventControllerKey::new();
        let weak_self_key = Rc::downgrade(this);
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            let Some(win) = weak_self_key.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if key == gtk4::gdk::Key::Escape {
                if !win.search_entry.text().is_empty() {
                    win.search_entry.set_text("");
                    return glib::Propagation::Stop;
                }
                win.window.close();
                return glib::Propagation::Stop;
            }
            if mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                && (key == gtk4::gdk::Key::f || key == gtk4::gdk::Key::F)
            {
                win.search_entry.grab_focus();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        this.window.add_controller(key_ctrl);

        let close_cb = RefCell::new(Some(Box::new(on_close) as Box<dyn FnOnce()>));
        this.window.connect_close_request(move |_| {
            if let Some(cb) = close_cb.borrow_mut().take() {
                cb();
            }
            glib::Propagation::Proceed
        });
    }

    fn apply_search_filter(&self) {
        let query = self.search_entry.text();
        let trimmed = query.trim();
        if trimmed.is_empty() {
            self.content_header_title
                .set_title(self.active_section.get().page_title());
        } else {
            self.content_header_title
                .set_title(crate::i18n::tr("settings.header"));
        }
        self.search_index
            .apply_filter(trimmed, self.active_section.get(), &self.empty_status);
    }

    pub(crate) fn select_section(&self, section: SettingsSection) {
        self.active_section.set(section);
        self.content_header_title.set_title(section.page_title());
        if let Some((_, row)) = self.nav_rows.iter().find(|(s, _)| *s == section) {
            self.nav_list.select_row(Some(row));
        }
        self.apply_search_filter();
    }

    pub(crate) fn hydrate(&self, snapshot: &SettingsSnapshot) {
        for hydrator in self.hydrators.borrow().iter() {
            hydrator(snapshot);
        }
        self.apply_search_filter();
    }

    pub(crate) fn refresh_from_inner(&self, inner: &Inner) {
        let snap = SettingsSnapshot::capture(inner);
        self.hydrate(&snap);
    }

    pub(crate) fn show_toast(&self, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_timeout(2);
        self.toast_overlay.add_toast(toast);
    }

    pub(crate) fn present(&self) {
        self.window.present();
    }

    pub(crate) fn gtk_window(&self) -> &adw::Window {
        &self.window
    }

    #[allow(dead_code)]
    pub(crate) fn active_section(&self) -> SettingsSection {
        self.active_section.get()
    }
}
