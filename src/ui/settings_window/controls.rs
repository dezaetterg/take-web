#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, DrawingArea, Label, Orientation, Scale, ToggleButton};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::ui::styles::is_active_theme_dark;
use crate::ui::window::actions::privacy_presets::{PrivacyPresetLevel, PrivacyState};

pub(crate) fn make_group(title: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    if !title.is_empty() {
        group.set_title(title);
    }
    group
}

type ValueChangedSlot = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;
type LevelSelectedSlot = Rc<RefCell<Option<Rc<dyn Fn(PrivacyPresetLevel)>>>>;

pub(crate) fn confirm_destructive(
    parent: &adw::Window,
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
            if let Some(cb) = callback.borrow_mut().take() {
                cb();
            }
        }
    });
    dialog.present(Some(parent));
}

pub(crate) struct SegmentedControl {
    container: GtkBox,
    buttons: Vec<(String, ToggleButton)>,
    suppress: Rc<Cell<bool>>,
    on_changed: ValueChangedSlot,
}

impl SegmentedControl {
    pub(crate) fn new(options: &[(&str, &str)]) -> Self {
        let container = GtkBox::new(Orientation::Horizontal, 2);
        container.add_css_class("take-segmented");
        container.set_valign(Align::Center);

        let suppress = Rc::new(Cell::new(false));
        let on_changed: ValueChangedSlot = Rc::new(RefCell::new(None));
        let mut buttons: Vec<(String, ToggleButton)> = Vec::with_capacity(options.len());
        let mut group_head: Option<ToggleButton> = None;

        for (value, label) in options {
            let btn = ToggleButton::with_label(label);
            btn.set_can_shrink(false);
            if let Some(ref head) = group_head {
                btn.set_group(Some(head));
            } else {
                btn.set_active(true);
                group_head = Some(btn.clone());
            }
            let val_owned = (*value).to_string();
            let suppress_c = Rc::clone(&suppress);
            let cb_c = Rc::clone(&on_changed);
            btn.connect_toggled(move |b| {
                if suppress_c.get() || !b.is_active() {
                    return;
                }
                if let Some(ref cb) = *cb_c.borrow() {
                    cb(&val_owned);
                }
            });
            container.append(&btn);
            buttons.push(((*value).to_string(), btn));
        }

        Self {
            container,
            buttons,
            suppress,
            on_changed,
        }
    }

    pub(crate) fn widget(&self) -> &GtkBox {
        &self.container
    }

    pub(crate) fn set_active_value(&self, value: &str) {
        self.suppress.set(true);
        for (item_val, btn) in &self.buttons {
            if item_val == value {
                btn.set_active(true);
                break;
            }
        }
        self.suppress.set(false);
    }

    pub(crate) fn active_value(&self) -> String {
        for (item_val, btn) in &self.buttons {
            if btn.is_active() {
                return item_val.clone();
            }
        }
        self.buttons
            .first()
            .map(|(v, _)| v.clone())
            .unwrap_or_default()
    }

    pub(crate) fn connect_changed(&self, handler: impl Fn(&str) + 'static) {
        *self.on_changed.borrow_mut() = Some(Rc::new(handler));
    }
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
        let container = GtkBox::new(Orientation::Vertical, 10);
        container.add_css_class("take-privacy-hero");

        let header = GtkBox::new(Orientation::Horizontal, 10);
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
        ruler.set_content_height(12);
        ruler.set_draw_func(|_, cr, width, height| {
            let dark = is_active_theme_dark();
            let pad = 10.0_f64;
            let usable = (width as f64 - pad * 2.0).max(1.0);
            let total_ticks = 18;
            for i in 0..=total_ticks {
                let x = pad + (usable * (i as f64) / (total_ticks as f64));
                let is_major = i % 6 == 0;
                let tick_h = if is_major {
                    (height as f64 - 2.0).max(6.0)
                } else {
                    (height as f64 * 0.45).max(3.5)
                };
                if is_major {
                    if dark {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.46);
                    } else {
                        cr.set_source_rgba(0.06, 0.09, 0.16, 0.40);
                    }
                    cr.set_line_width(1.5);
                } else {
                    if dark {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
                    } else {
                        cr.set_source_rgba(0.06, 0.09, 0.16, 0.18);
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
            (None, Some("custom")) | (None, None) | (None, Some(_)) => {
                (privacy_state.closest_slider_level(), true)
            }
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
