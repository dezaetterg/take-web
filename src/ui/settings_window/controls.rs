use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Image, Label, Orientation, Scale};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::ui::styles::is_active_theme_dark;
use crate::ui::window::actions::privacy_presets::{PrivacyPresetLevel, PrivacyState};

type LevelSelectedSlot = Rc<RefCell<Option<Rc<dyn Fn(PrivacyPresetLevel)>>>>;

pub(crate) fn make_group(title: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    if !title.is_empty() {
        group.set_title(&glib::markup_escape_text(title));
    }
    group
}

pub(crate) fn set_group_description(group: &adw::PreferencesGroup, desc: &str) {
    if desc.is_empty() {
        group.set_description(None);
    } else {
        group.set_description(Some(&glib::markup_escape_text(desc)));
    }
}

pub(crate) fn make_nav_row(title: &str, subtitle: &str) -> (adw::ActionRow, Label) {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row.set_activatable(true);

    let value_label = Label::new(None);
    value_label.add_css_class("dim-label");
    value_label.add_css_class("take-tabular");
    value_label.set_valign(Align::Center);

    let chevron = Image::from_icon_name("go-next-symbolic");
    chevron.add_css_class("dim-label");

    row.add_suffix(&value_label);
    row.add_suffix(&chevron);
    (row, value_label)
}

pub(crate) fn make_subpage(title: &str, page: &adw::PreferencesPage) -> adw::NavigationPage {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(page));
    adw::NavigationPage::new(&toolbar, title)
}

pub(crate) fn confirm_destructive(
    parent: &impl IsA<gtk4::Widget>,
    heading: &str,
    body: &str,
    confirm_label: &str,
    on_confirm: impl FnOnce() + 'static,
) {
    let dialog = adw::AlertDialog::new(
        Some(heading),
        if body.is_empty() { None } else { Some(body) },
    );
    dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
    dialog.add_response("confirm", confirm_label);
    dialog.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    let callback = RefCell::new(Some(Box::new(on_confirm) as Box<dyn FnOnce()>));
    dialog.connect_response(None, move |_, response| {
        if response == "confirm" {
            let cb = callback.borrow_mut().take();
            if let Some(cb) = cb {
                cb();
            }
        }
    });
    dialog.present(Some(parent));
}

pub(crate) struct PrivacyLevelControl {
    container: GtkBox,
    badge_label: Label,
    desc_label: Label,
    scale: Scale,
    ruler: DrawingArea,
    stop_buttons: Vec<(PrivacyPresetLevel, Button)>,
    suppress: Rc<Cell<bool>>,
    last_snapped: Rc<Cell<u8>>,
    on_select: LevelSelectedSlot,
}

impl PrivacyLevelControl {
    pub(crate) fn new() -> Self {
        let container = GtkBox::new(Orientation::Vertical, 6);
        container.add_css_class("take-privacy-hero");

        let header = GtkBox::new(Orientation::Horizontal, 8);
        let title = Label::new(Some(crate::i18n::tr("settings.protection_level_title")));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.add_css_class("heading");

        let badge_label = Label::new(Some(crate::i18n::tr(
            "settings.privacy_preset_balanced_name",
        )));
        badge_label.add_css_class("take-privacy-pill");
        header.append(&title);
        header.append(&badge_label);

        let desc_label = Label::new(Some(crate::i18n::tr(
            "settings.privacy_preset_balanced_desc",
        )));
        desc_label.set_xalign(0.0);
        desc_label.set_wrap(true);
        desc_label.add_css_class("dim-label");
        desc_label.add_css_class("caption");

        let scale = Scale::with_range(Orientation::Horizontal, 1.0, 4.0, 1.0);
        scale.set_draw_value(false);
        scale.set_round_digits(0);
        scale.set_value(2.0);
        scale.add_css_class("take-privacy-scale");

        let ruler = DrawingArea::new();
        ruler.set_content_height(10);
        ruler.set_draw_func(|_, cr, width, height| {
            let dark = is_active_theme_dark();
            let pad = 9.0_f64;
            let usable = (width as f64 - pad * 2.0).max(1.0);
            let total_ticks = 18;
            for i in 0..=total_ticks {
                let x = pad + (usable * (i as f64) / (total_ticks as f64));
                let is_major = i % 6 == 0;
                let tick_h = if is_major {
                    (height as f64 - 2.0).max(5.0)
                } else {
                    (height as f64 * 0.45).max(3.0)
                };
                if is_major {
                    if dark {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.44);
                    } else {
                        cr.set_source_rgba(0.06, 0.09, 0.16, 0.38);
                    }
                    cr.set_line_width(1.4);
                } else {
                    if dark {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
                    } else {
                        cr.set_source_rgba(0.06, 0.09, 0.16, 0.16);
                    }
                    cr.set_line_width(1.0);
                }
                cr.move_to(x.round() + 0.5, 1.0);
                cr.line_to(x.round() + 0.5, 1.0 + tick_h);
                let _ = cr.stroke();
            }
        });

        let stops_box = GtkBox::new(Orientation::Horizontal, 4);
        stops_box.set_homogeneous(true);

        let suppress = Rc::new(Cell::new(false));
        let last_snapped = Rc::new(Cell::new(2u8));
        let on_select: LevelSelectedSlot = Rc::new(RefCell::new(None));

        let mut stop_buttons = Vec::with_capacity(4);
        for level in PrivacyPresetLevel::ALL {
            let btn = Button::with_label(crate::i18n::tr(level.name_key()));
            btn.add_css_class("flat");
            btn.add_css_class("take-privacy-stop");
            let cb_c = Rc::clone(&on_select);
            btn.connect_clicked(move |_| {
                if let Some(ref cb) = *cb_c.borrow() {
                    cb(level);
                }
            });
            stops_box.append(&btn);
            stop_buttons.push((level, btn));
        }

        let suppress_s = Rc::clone(&suppress);
        let last_s = Rc::clone(&last_snapped);
        let cb_s = Rc::clone(&on_select);
        scale.connect_value_changed(move |s| {
            if suppress_s.get() {
                return;
            }
            let snapped = (s.value().round() as i32).clamp(1, 4) as u8;
            if (s.value() - f64::from(snapped)).abs() > 0.01 {
                suppress_s.set(true);
                s.set_value(f64::from(snapped));
                suppress_s.set(false);
            }
            if snapped == last_s.get() {
                return;
            }
            last_s.set(snapped);
            if let Some(level) = PrivacyPresetLevel::from_u8(snapped) {
                if let Some(ref cb) = *cb_s.borrow() {
                    cb(level);
                }
            }
        });

        container.append(&header);
        container.append(&desc_label);
        container.append(&scale);
        container.append(&ruler);
        container.append(&stops_box);

        Self {
            container,
            badge_label,
            desc_label,
            scale,
            ruler,
            stop_buttons,
            suppress,
            last_snapped,
            on_select,
        }
    }

    pub(crate) fn widget(&self) -> &GtkBox {
        &self.container
    }

    pub(crate) fn connect_level_selected(&self, handler: impl Fn(PrivacyPresetLevel) + 'static) {
        *self.on_select.borrow_mut() = Some(Rc::new(handler));
    }

    pub(crate) fn sync(&self, privacy_state: &PrivacyState, saved_level: Option<&str>) {
        let matched = privacy_state.matched_preset();
        let (slider_level, is_custom) = match (matched, saved_level) {
            (Some(lvl), _) => (lvl, false),
            (None, _) => (privacy_state.closest_slider_level(), true),
        };

        self.suppress.set(true);
        let raw = slider_level.as_u8();
        self.last_snapped.set(raw);
        self.scale.set_value(f64::from(raw));
        self.suppress.set(false);

        self.container.remove_css_class("privacy-high");
        self.container.remove_css_class("privacy-custom");
        if is_custom {
            self.container.add_css_class("privacy-custom");
            self.badge_label
                .set_text(crate::i18n::tr("settings.privacy_level_custom_name"));
            self.desc_label
                .set_text(crate::i18n::tr("settings.privacy_level_custom_desc"));
        } else {
            if matches!(
                slider_level,
                PrivacyPresetLevel::Strict | PrivacyPresetLevel::Maximum
            ) {
                self.container.add_css_class("privacy-high");
            }
            self.badge_label
                .set_text(crate::i18n::tr(slider_level.name_key()));
            self.desc_label
                .set_text(crate::i18n::tr(slider_level.desc_key()));
        }

        for (lvl, btn) in &self.stop_buttons {
            if !is_custom && *lvl == slider_level {
                btn.add_css_class("active-stop");
            } else {
                btn.remove_css_class("active-stop");
            }
        }
        self.ruler.queue_draw();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn group_title_escapes_ampersand_for_pango_markup() {
        let escaped = glib::markup_escape_text("Take Shield & Privacy");
        assert_eq!(escaped.as_str(), "Take Shield &amp; Privacy");
    }
}
