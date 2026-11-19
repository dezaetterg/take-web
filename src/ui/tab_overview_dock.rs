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
}

impl Default for TabOverviewDock {
    fn default() -> Self {
        Self::new()
    }
}

impl TabOverviewDock {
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

        Self {
            container,
            normal_tabs_button,
            private_tabs_button,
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
    }
}

#[cfg(test)]
mod tests {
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
