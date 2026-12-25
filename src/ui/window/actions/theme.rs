use gtk4::prelude::*;
use libadwaita as adw;
use std::rc::Rc;
use webkit6::prelude::*;
use webkit6::PrintOperation;

use super::super::{set_sidebar_visible, Inner};
use crate::ui::tab::BrowserTab;

impl Inner {
    pub(crate) fn print_current_tab(self: &Rc<Self>) {
        if let Some(tab) = self.current_tab() {
            let Some(view) = tab.view() else {
                return;
            };
            let print_op = PrintOperation::new(&view);
            let weak = Rc::downgrade(self);
            print_op.connect_failed(move |_, err| {
                if let Some(this) = weak.upgrade() {
                    log::warn!("Print failed: {}", err.message());
                    this.toast(crate::i18n::tr("app.print_failed"));
                }
            });
            print_op.run_dialog(Some(&self.window));
        }
    }

    pub(crate) fn notify_active_webview_resized(&self) {
        self.sync_letterboxing_for_all_tabs();
        if let Some(tab) = self.current_tab() {
            if let Some(view) = tab.view() {
                view.queue_draw();
                let view_weak = view.downgrade();
                glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
                    if let Some(v) = view_weak.upgrade() {
                        v.queue_draw();
                        v.evaluate_javascript(
                            "try{window.dispatchEvent(new Event('resize'));document.documentElement.dispatchEvent(new Event('resize'));}catch(_){}",
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                });
            }
        }
    }

    pub(crate) fn sync_tab_bar_visibility(&self) {
        let visible = self.prefs.tab_bar_mode.get().is_visible(
            self.is_app_mode.get(),
            self.toolbar_view.reveals_top_bars(),
            self.split_view.shows_sidebar(),
        );
        self.tab_bar.set_visible(visible);
    }

    pub(crate) fn enter_fullscreen(&self) {
        self.fullscreen_prev_sidebar
            .set(self.split_view.shows_sidebar());
        self.toolbar_view.set_reveal_top_bars(false);
        self.header.container.set_visible(false);
        self.tab_bar.set_visible(false);
        set_sidebar_visible(&self.split_view, false);
        self.window.fullscreen();
    }

    pub(crate) fn leave_fullscreen(&self) {
        self.window.unfullscreen();
        self.header.container.set_visible(true);
        self.toolbar_view.set_reveal_top_bars(true);
        set_sidebar_visible(&self.split_view, self.fullscreen_prev_sidebar.get());
        self.sync_tab_bar_visibility();
    }

    pub(crate) fn toggle_fullscreen(&self) {
        if self.window.is_fullscreen() {
            self.leave_fullscreen();
        } else {
            self.enter_fullscreen();
        }
    }

    /// Last theme applied to the UI (no database or StyleManager round-trip).
    pub(crate) fn is_dark(&self) -> bool {
        self.prefs.theme_dark.get()
    }

    pub(crate) fn apply_theme_setting(&self, theme: &str) {
        self.apply_theme_setting_with_persist(theme, true);
    }

    pub(crate) fn apply_theme_setting_with_persist(&self, theme: &str, persist: bool) {
        let style_mgr = adw::StyleManager::default();
        let is_dark = match theme {
            "light" => {
                style_mgr.set_color_scheme(adw::ColorScheme::ForceLight);
                false
            }
            "dark" => {
                style_mgr.set_color_scheme(adw::ColorScheme::ForceDark);
                true
            }
            _ => {
                style_mgr.set_color_scheme(adw::ColorScheme::Default);
                style_mgr.is_dark()
            }
        };
        if persist {
            let _ = self.db.set_setting("theme", theme);
        }
        self.sync_theme_classes(is_dark);
    }

    pub(crate) fn current_data_theme_js(&self) -> String {
        let theme_str = if self.is_dark() { "dark" } else { "light" };
        format!(
            "if (document.documentElement && (location.protocol === 'take:' || location.protocol === 'about:' || document.documentElement.hasAttribute('data-take-error'))) document.documentElement.setAttribute('data-theme', '{theme_str}');"
        )
    }

    pub(crate) fn sync_theme_classes(&self, is_dark: bool) {
        self.prefs.theme_dark.set(is_dark);
        crate::ui::styles::apply_style(&self.prefs.gtk_theme_mode.borrow(), is_dark);

        let set_widget_theme = |w: &gtk4::Widget| {
            if is_dark {
                w.remove_css_class("light-mode");
                w.add_css_class("dark-mode");
            } else {
                w.remove_css_class("dark-mode");
                w.add_css_class("light-mode");
            }
        };

        set_widget_theme(self.window.upcast_ref());
        set_widget_theme(self.split_view.upcast_ref());
        set_widget_theme(self.sidebar.container.upcast_ref());

        let set_popover_theme = |p: &gtk4::Popover| {
            if is_dark {
                p.remove_css_class("light-mode");
            } else {
                p.add_css_class("light-mode");
            }
        };

        set_popover_theme(self.downloads_popover.popover());
        if let Some(h) = self.history_popover.borrow().as_ref() {
            set_popover_theme(h.popover());
        }
        if let Some(m) = self.app_menu.borrow().as_ref() {
            set_popover_theme(&m.popover);
        }
        set_popover_theme(self.omnibox_popup.popover());
        set_popover_theme(self.shield_popover.popover());
        set_popover_theme(self.search_engine_popover.popover());
        set_popover_theme(self.translator.popover.popover());

        let js = self.current_data_theme_js();
        let bg = if is_dark {
            gtk4::gdk::RGBA::new(0.055, 0.063, 0.078, 1.0)
        } else {
            gtk4::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)
        };
        for tab in self.tabs.borrow().iter() {
            if let Some(view) = tab.view() {
                view.set_background_color(&bg);
                view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
                BrowserTab::apply_raw_document_theme(&view, is_dark);
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            view.set_background_color(&bg);
            view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
            BrowserTab::apply_raw_document_theme(view, is_dark);
        }
        self.sync_adaptive_chrome_color();
    }

    pub(crate) fn sync_adaptive_chrome_color(&self) {
        let mode = self.prefs.adaptive_chrome_color.get();
        let gtk_mode = self.prefs.gtk_theme_mode.borrow();
        let is_dark = self.prefs.theme_dark.get();
        let color = self.current_tab().and_then(|tab| {
            if tab.is_discarded() || tab.is_error_page.get() {
                return None;
            }
            let url = tab.logical_url();
            if url.starts_with("http://") || url.starts_with("https://") {
                tab.theme_color.get()
            } else {
                None
            }
        });
        crate::ui::styles::apply_adaptive_color(color, mode, is_dark, &gtk_mode);
    }

    pub(crate) fn toggle_theme(self: &Rc<Self>) {
        let is_currently_dark = self.is_dark();
        let next_theme = if is_currently_dark { "light" } else { "dark" };
        self.apply_theme_setting(next_theme);
        if next_theme == "light" {
            self.toast(crate::i18n::tr("app.light_theme_enabled"));
        } else {
            self.toast(crate::i18n::tr("app.dark_theme_enabled"));
        }
    }

    pub(crate) fn close_all_popovers(&self) {
        self.shield_popover.popdown();
        self.search_engine_popover.popdown();
        self.translator.popover.popdown();
        self.downloads_popover.popdown();
        if let Some(h) = self.history_popover.borrow().as_ref() {
            h.popdown();
        }
        if let Some(m) = self.app_menu.borrow().as_ref() {
            m.popover.popdown();
        }
        self.omnibox_popup.close();
        if let Some(p) = self.header.security_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.translate_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.burger_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.downloads_button.popover() {
            p.popdown();
        }

        fn dismiss_child_popovers(root: &gtk4::Widget) {
            let mut child = root.first_child();
            while let Some(w) = child {
                if let Ok(pop) = w.clone().downcast::<gtk4::Popover>() {
                    pop.popdown();
                }
                dismiss_child_popovers(&w);
                child = w.next_sibling();
            }
        }

        dismiss_child_popovers(self.window.upcast_ref());
    }
}
