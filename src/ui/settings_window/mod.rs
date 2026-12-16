pub(crate) mod about;
pub(crate) mod appearance;
pub(crate) mod controls;
pub(crate) mod downloads;
pub(crate) mod general;
pub(crate) mod privacy;
pub(crate) mod state;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use libadwaita as adw;
use libadwaita::prelude::*;

use crate::ui::window::Inner;
pub(crate) use state::SettingsSection;
use state::SettingsSnapshot;

type SectionHydrateFn = Box<dyn Fn(&SettingsSnapshot)>;

pub(super) struct SectionBuildContext<'a> {
    pub(super) inner: &'a Rc<Inner>,
    pub(super) win_weak: &'a Weak<SettingsWindow>,
    pub(super) hydrators: &'a mut Vec<SectionHydrateFn>,
}

pub(crate) struct SettingsWindow {
    dialog: adw::PreferencesDialog,
    parent_window: adw::ApplicationWindow,
    about_subpage: RefCell<Option<adw::NavigationPage>>,
    active_section: Cell<SettingsSection>,
    hydrators: RefCell<Vec<SectionHydrateFn>>,
}

impl SettingsWindow {
    pub(crate) fn new(
        inner: &Rc<Inner>,
        initial_section: SettingsSection,
        on_close: impl FnOnce() + 'static,
    ) -> Rc<Self> {
        let dialog = adw::PreferencesDialog::new();
        dialog.set_title(crate::i18n::tr("settings.header"));
        dialog.set_content_width(640);
        dialog.set_content_height(560);
        dialog.set_search_enabled(true);
        dialog.add_css_class("take-settings-dialog");

        let this = Rc::new(Self {
            dialog: dialog.clone(),
            parent_window: inner.window.clone(),
            about_subpage: RefCell::new(None),
            active_section: Cell::new(initial_section),
            hydrators: RefCell::new(Vec::new()),
        });

        let win_weak = Rc::downgrade(&this);
        let mut hydrators = Vec::new();
        let mut ctx = SectionBuildContext {
            inner,
            win_weak: &win_weak,
            hydrators: &mut hydrators,
        };

        let (general_page, about_subpage) = general::build_page(&mut ctx);
        let privacy_page = privacy::build_page(&mut ctx);
        let appearance_page = appearance::build_page(&mut ctx);

        dialog.add(&general_page);
        dialog.add(&privacy_page);
        dialog.add(&appearance_page);

        *this.about_subpage.borrow_mut() = Some(about_subpage);
        *this.hydrators.borrow_mut() = hydrators;

        Self::wire_events(&this, inner, on_close);
        let snap = SettingsSnapshot::capture(inner);
        this.hydrate(&snap);
        this.select_section(initial_section);
        this
    }

    fn wire_events(this: &Rc<Self>, inner: &Rc<Inner>, on_close: impl FnOnce() + 'static) {
        let weak_self: Weak<Self> = Rc::downgrade(this);
        let weak_inner: Weak<Inner> = Rc::downgrade(inner);
        this.dialog.connect_visible_page_name_notify(move |dlg| {
            let Some(name) = dlg.visible_page_name() else {
                return;
            };
            let Some(sec) = SettingsSection::from_str_id(name.as_str()) else {
                return;
            };
            if let Some(win) = weak_self.upgrade() {
                win.active_section.set(sec);
            }
            if let Some(inner_rc) = weak_inner.upgrade() {
                inner_rc.last_settings_section.set(sec);
            }
        });

        let close_cb = RefCell::new(Some(Box::new(on_close) as Box<dyn FnOnce()>));
        this.dialog.connect_closed(move |_| {
            let cb = close_cb.borrow_mut().take();
            if let Some(cb) = cb {
                cb();
            }
        });
    }

    pub(crate) fn select_section(&self, section: SettingsSection) {
        self.active_section.set(section);
        while self.dialog.pop_subpage() {}
        match section {
            SettingsSection::About => {
                self.dialog
                    .set_visible_page_name(SettingsSection::General.id());
                if let Some(ref subpage) = *self.about_subpage.borrow() {
                    self.dialog.push_subpage(subpage);
                }
            }
            other => {
                self.dialog.set_visible_page_name(other.id());
            }
        }
    }

    pub(crate) fn push_subpage(&self, page: &adw::NavigationPage) {
        while self.dialog.pop_subpage() {}
        self.dialog.push_subpage(page);
    }

    pub(crate) fn hydrate(&self, snapshot: &SettingsSnapshot) {
        for hydrator in self.hydrators.borrow().iter() {
            hydrator(snapshot);
        }
    }

    pub(crate) fn refresh_from_inner(&self, inner: &Inner) {
        let snap = SettingsSnapshot::capture(inner);
        self.hydrate(&snap);
    }

    pub(crate) fn show_toast(&self, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_timeout(2);
        self.dialog.add_toast(toast);
    }

    pub(crate) fn present(&self) {
        self.dialog.present(Some(&self.parent_window));
    }

    pub(crate) fn close(&self) {
        self.dialog.close();
    }

    pub(crate) fn dialog(&self) -> &adw::PreferencesDialog {
        &self.dialog
    }
}
