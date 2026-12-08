use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, Image, Label, Orientation};

pub fn normal_tabs_label() -> &'static str {
    crate::i18n::tr("tab_overview.normal_tabs")
}

pub fn private_tabs_label() -> &'static str {
    crate::i18n::tr("tab_overview.private_tabs")
}

pub struct TabOverviewDock {
    pub container: GtkBox,
    pub normal_tabs_button: Button,
    pub private_tabs_button: Button,
    pub new_tab_button: Button,
}

impl Default for TabOverviewDock {
    fn default() -> Self {
        Self::new()
    }
}

impl TabOverviewDock {
    pub fn new_tab_margin_end(decoration_layout: Option<&str>) -> i32 {
        let right_buttons = match decoration_layout {
            Some(layout) => layout
                .split_once(':')
                .map(|(_, right)| {
                    right
                        .split(',')
                        .map(str::trim)
                        .filter(|item| !item.is_empty() && !matches!(*item, "icon" | "spacer"))
                        .count()
                })
                .unwrap_or(0),
            None => 1,
        };
        12 + (right_buttons as i32) * 36
    }

    pub fn new() -> Self {
        let container = GtkBox::new(Orientation::Horizontal, 0);
        container.add_css_class("linked");
        container.add_css_class("take-overview-dock");
        container.set_halign(gtk4::Align::Center);
        container.set_valign(gtk4::Align::End);
        container.set_margin_bottom(24);
        container.set_visible(false);

        let make_dock_button =
            |icon: &str, label_text: &str, extra_classes: &[&str], tooltip: &str| {
                let hbox = GtkBox::new(Orientation::Horizontal, 6);
                hbox.set_halign(gtk4::Align::Center);
                let image = Image::from_icon_name(icon);
                let label = Label::new(Some(label_text));
                hbox.append(&image);
                hbox.append(&label);

                let button = Button::builder().child(&hbox).tooltip_text(tooltip).build();
                button.add_css_class("flat");
                button.add_css_class("take-dock-btn");
                for cls in extra_classes {
                    button.add_css_class(cls);
                }
                button
            };

        let normal_tabs_button = make_dock_button(
            "web-browser-symbolic",
            normal_tabs_label(),
            &["take-dock-normal", "take-dock-active"],
            crate::i18n::tr("tab_overview.switch_to_normal"),
        );

        let private_tabs_button = make_dock_button(
            "view-conceal-symbolic",
            private_tabs_label(),
            &["take-dock-private"],
            crate::i18n::tr("tab_overview.switch_to_private"),
        );

        container.append(&normal_tabs_button);
        container.append(&private_tabs_button);

        let new_tab_button = Button::builder()
            .icon_name("tab-new-symbolic")
            .tooltip_text(crate::i18n::tr("header.new_tab_tooltip"))
            .halign(gtk4::Align::End)
            .valign(gtk4::Align::Start)
            .margin_top(7)
            .visible(false)
            .build();
        new_tab_button.add_css_class("circular");
        new_tab_button.add_css_class("take-overview-new-tab-btn");
        let initial_layout = gtk4::Settings::default()
            .and_then(|s| s.gtk_decoration_layout())
            .map(|s| s.to_string());
        new_tab_button.set_margin_end(Self::new_tab_margin_end(initial_layout.as_deref()));
        if let Some(settings) = gtk4::Settings::default() {
            let btn_weak = new_tab_button.downgrade();
            settings.connect_gtk_decoration_layout_notify(move |s| {
                if let Some(btn) = btn_weak.upgrade() {
                    let layout = s.gtk_decoration_layout();
                    btn.set_margin_end(Self::new_tab_margin_end(layout.as_deref()));
                }
            });
        }

        Self {
            container,
            normal_tabs_button,
            private_tabs_button,
            new_tab_button,
        }
    }

    pub fn set_private_mode(&self, is_private: bool) {
        if is_private {
            self.normal_tabs_button.remove_css_class("take-dock-active");
            self.private_tabs_button.add_css_class("take-dock-active");
        } else {
            self.normal_tabs_button.add_css_class("take-dock-active");
            self.private_tabs_button
                .remove_css_class("take-dock-active");
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.container.set_visible(visible);
        self.new_tab_button.set_visible(visible);
    }
}

#[cfg(test)]
mod tests {
    use super::TabOverviewDock;

    #[test]
    fn test_new_tab_margin_end_respects_decoration_layout() {
        assert_eq!(
            TabOverviewDock::new_tab_margin_end(Some("close,minimize,maximize:")),
            12
        );
        assert_eq!(TabOverviewDock::new_tab_margin_end(Some(":close")), 48);
        assert_eq!(
            TabOverviewDock::new_tab_margin_end(Some(":minimize,maximize,close")),
            120
        );
        assert_eq!(TabOverviewDock::new_tab_margin_end(None), 48);
    }

    #[test]
    fn test_dock_constants() {
        assert_eq!(
            crate::i18n::tr_lang("tab_overview.normal_tabs", crate::i18n::UiLanguage::Ru),
            "Обычные вкладки"
        );
        assert_eq!(
            crate::i18n::tr_lang("tab_overview.private_tabs", crate::i18n::UiLanguage::Ru),
            "Приватные вкладки"
        );
        assert_eq!(
            crate::i18n::tr_lang("tab_overview.normal_tabs", crate::i18n::UiLanguage::En),
            "Normal Tabs"
        );
        assert_eq!(
            crate::i18n::tr_lang("tab_overview.private_tabs", crate::i18n::UiLanguage::En),
            "Private Tabs"
        );
    }
}
