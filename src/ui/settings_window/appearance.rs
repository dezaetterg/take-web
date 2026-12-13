use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Label, StringList};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{make_group, SegmentedControl};
use super::state::{SettingsSection, SettingsSnapshot};
use super::SectionBuildContext;
use crate::i18n::tr;

const ZOOM_PRESETS: [(&str, &str); 9] = [
    ("50", "50%"),
    ("75", "75%"),
    ("90", "90%"),
    ("100", "100%"),
    ("110", "110%"),
    ("125", "125%"),
    ("150", "150%"),
    ("175", "175%"),
    ("200", "200%"),
];

const GRAPHICS_BACKENDS: [&str; 3] = ["auto", "wayland", "x11"];

pub(super) fn build(sec_box: &GtkBox, ctx: &mut SectionBuildContext<'_>) {
    let sec = SettingsSection::Appearance;
    let is_hydrating = Rc::new(Cell::new(false));

    // Interface group
    let ui_group = make_group(tr("settings.appearance_card_title"));

    let theme_row = adw::ActionRow::new();
    theme_row.set_title(tr("settings.theme_title"));
    theme_row.set_subtitle(tr("settings.theme_desc"));
    let theme_seg = Rc::new(SegmentedControl::new(&[
        ("system", tr("settings.theme_system")),
        ("light", tr("settings.theme_light")),
        ("dark", tr("settings.theme_dark")),
    ]));
    theme_row.add_suffix(theme_seg.widget());
    ui_group.add(&theme_row);

    let gtk_row = adw::ActionRow::new();
    gtk_row.set_title(tr("settings.gtk_theme_mode_title"));
    gtk_row.set_subtitle(tr("settings.gtk_theme_mode_desc"));
    let gtk_seg = Rc::new(SegmentedControl::new(&[
        ("takeweb", "TakeWeb"),
        ("system", tr("settings.gtk_theme_mode_system")),
    ]));
    gtk_row.add_suffix(gtk_seg.widget());
    ui_group.add(&gtk_row);

    let sidebar_row = adw::SwitchRow::new();
    sidebar_row.set_title(tr("settings.sidebar_default_title"));
    sidebar_row.set_subtitle(tr("settings.sidebar_default_desc"));
    ui_group.add(&sidebar_row);

    let tab_bar_row = adw::ActionRow::new();
    tab_bar_row.set_title(tr("settings.tab_bar_mode_title"));
    tab_bar_row.set_subtitle(tr("settings.tab_bar_mode_desc"));
    let tab_bar_seg = Rc::new(SegmentedControl::new(&[
        ("auto", tr("settings.tab_bar_mode_auto")),
        ("always", tr("settings.tab_bar_mode_always")),
        ("never", tr("settings.tab_bar_mode_never")),
    ]));
    tab_bar_row.add_suffix(tab_bar_seg.widget());
    ui_group.add(&tab_bar_row);

    let zoom_row = adw::ComboRow::new();
    zoom_row.set_title(tr("settings.zoom_title"));
    zoom_row.set_subtitle(tr("settings.zoom_desc"));
    let zoom_labels: Vec<&str> = ZOOM_PRESETS.iter().map(|(_, lbl)| *lbl).collect();
    zoom_row.set_model(Some(&StringList::new(&zoom_labels)));
    zoom_row.add_css_class("take-tabular");
    ui_group.add(&zoom_row);

    sec_box.append(&ui_group);

    // Engine & rendering group
    let engine_group = make_group(tr("settings.graphics_backend_title"));

    let hw_row = adw::SwitchRow::new();
    hw_row.set_title(tr("settings.hardware_accel_title"));
    hw_row.set_subtitle(tr("settings.hardware_accel_desc"));
    engine_group.add(&hw_row);

    let smooth_row = adw::SwitchRow::new();
    smooth_row.set_title(tr("settings.smooth_scrolling_title"));
    smooth_row.set_subtitle(tr("settings.smooth_scrolling_desc"));
    engine_group.add(&smooth_row);

    let backend_row = adw::ComboRow::new();
    backend_row.set_title(tr("settings.graphics_backend_title"));
    backend_row.set_subtitle(tr("settings.graphics_backend_desc"));
    backend_row.set_model(Some(&StringList::new(&[
        tr("settings.graphics_backend_auto"),
        tr("settings.graphics_backend_wayland"),
        tr("settings.graphics_backend_x11"),
    ])));
    engine_group.add(&backend_row);

    let backend_hint = Label::new(Some(tr("settings.graphics_backend_restart_hint")));
    backend_hint.set_xalign(0.0);
    backend_hint.set_wrap(true);
    backend_hint.add_css_class("take-settings-hint");
    backend_hint.set_visible(false);

    sec_box.append(&engine_group);
    sec_box.append(&backend_hint);

    // Register search entries
    for (grp, row, texts) in [
        (
            &ui_group,
            theme_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.theme_title"),
                tr("settings.theme_desc"),
                tr("settings.theme_system"),
                tr("settings.theme_light"),
                tr("settings.theme_dark"),
            ],
        ),
        (
            &ui_group,
            gtk_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.gtk_theme_mode_title"),
                tr("settings.gtk_theme_mode_desc"),
                tr("settings.gtk_theme_mode_system"),
            ],
        ),
        (
            &ui_group,
            sidebar_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.sidebar_default_title"),
                tr("settings.sidebar_default_desc"),
            ],
        ),
        (
            &ui_group,
            tab_bar_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.tab_bar_mode_title"),
                tr("settings.tab_bar_mode_desc"),
                tr("settings.tab_bar_mode_auto"),
                tr("settings.tab_bar_mode_always"),
                tr("settings.tab_bar_mode_never"),
            ],
        ),
        (
            &ui_group,
            zoom_row.upcast_ref::<gtk4::Widget>(),
            vec![tr("settings.zoom_title"), tr("settings.zoom_desc")],
        ),
        (
            &engine_group,
            hw_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.hardware_accel_title"),
                tr("settings.hardware_accel_desc"),
            ],
        ),
        (
            &engine_group,
            smooth_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.smooth_scrolling_title"),
                tr("settings.smooth_scrolling_desc"),
            ],
        ),
        (
            &engine_group,
            backend_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.graphics_backend_title"),
                tr("settings.graphics_backend_desc"),
                tr("settings.graphics_backend_auto"),
                tr("settings.graphics_backend_wayland"),
                tr("settings.graphics_backend_x11"),
            ],
        ),
    ] {
        ctx.search.register_row(sec, grp, row, &texts, None);
    }

    // Events
    {
        let inner_w = Rc::downgrade(ctx.inner);
        theme_seg.connect_changed(move |val| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("theme", val);
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        gtk_seg.connect_changed(move |val| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("gtk_theme_mode", val);
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        sidebar_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "sidebar_default_visible",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        tab_bar_seg.connect_changed(move |val| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("tab_bar_mode", val);
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        zoom_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some((val, _)) = ZOOM_PRESETS.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("default_zoom", val);
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        hw_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "hardware_acceleration",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        smooth_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "smooth_scrolling",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        let hint_c = backend_hint.clone();
        backend_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = GRAPHICS_BACKENDS.get(row.selected() as usize) {
                hint_c.set_visible(true);
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("graphics_backend", val);
                }
                if let Some(win) = win_w.upgrade() {
                    win.show_toast(tr("settings.graphics_backend_restart_required"));
                }
            }
        });
    }

    // Hydrator
    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        theme_seg.set_active_value(snap.str_or("theme", "system"));
        gtk_seg.set_active_value(snap.str_or("gtk_theme_mode", "takeweb"));
        sidebar_row.set_active(snap.bool_or("sidebar_default_visible", true));
        tab_bar_seg.set_active_value(snap.str_or("tab_bar_mode", "auto"));

        let zoom_val = snap.str_or("default_zoom", "100");
        let zoom_idx = ZOOM_PRESETS
            .iter()
            .position(|(v, _)| *v == zoom_val)
            .unwrap_or(3) as u32;
        zoom_row.set_selected(zoom_idx);

        hw_row.set_active(snap.bool_or("hardware_acceleration", true));
        smooth_row.set_active(snap.bool_or("smooth_scrolling", true));

        let backend_val = snap.str_or("graphics_backend", "auto");
        let backend_idx = GRAPHICS_BACKENDS
            .iter()
            .position(|&v| v == backend_val)
            .unwrap_or(0) as u32;
        backend_row.set_selected(backend_idx);

        is_hydrating.set(false);
    }));
}
