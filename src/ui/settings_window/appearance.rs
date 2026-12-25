use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::StringList;
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{make_group, set_group_description};
use super::state::SettingsSnapshot;
use super::SectionBuildContext;
use crate::i18n::tr;

const THEME_VALUES: [&str; 3] = ["system", "light", "dark"];
const GTK_THEME_VALUES: [&str; 2] = ["takeweb", "system"];
const ADAPTIVE_COLOR_VALUES: [&str; 3] = ["full", "tinted", "off"];
const TAB_BAR_VALUES: [&str; 3] = ["auto", "always", "never"];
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

pub(super) fn build_page(ctx: &mut SectionBuildContext<'_>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.set_name(Some("appearance"));
    page.set_title(tr("settings.nav_appearance"));
    page.set_icon_name(Some("applications-graphics-symbolic"));

    let is_hydrating = Rc::new(Cell::new(false));

    // Interface group
    let ui_group = make_group(tr("settings.appearance_card_title"));

    let theme_row = adw::ComboRow::new();
    theme_row.set_use_markup(false);
    theme_row.set_title(tr("settings.theme_title"));
    theme_row.set_subtitle(tr("settings.theme_desc"));
    theme_row.set_model(Some(&StringList::new(&[
        tr("settings.theme_system"),
        tr("settings.theme_light"),
        tr("settings.theme_dark"),
    ])));
    ui_group.add(&theme_row);

    let gtk_row = adw::ComboRow::new();
    gtk_row.set_use_markup(false);
    gtk_row.set_title(tr("settings.gtk_theme_mode_title"));
    gtk_row.set_subtitle(tr("settings.gtk_theme_mode_desc"));
    gtk_row.set_model(Some(&StringList::new(&[
        "TakeWeb",
        tr("settings.gtk_theme_mode_system"),
    ])));
    ui_group.add(&gtk_row);

    let adaptive_color_row = adw::ComboRow::new();
    adaptive_color_row.set_use_markup(false);
    adaptive_color_row.set_title(tr("settings.adaptive_chrome_title"));
    adaptive_color_row.set_subtitle(tr("settings.adaptive_chrome_desc"));
    adaptive_color_row.set_model(Some(&StringList::new(&[
        tr("settings.adaptive_chrome_full"),
        tr("settings.adaptive_chrome_tinted"),
        tr("settings.adaptive_chrome_off"),
    ])));
    ui_group.add(&adaptive_color_row);

    let sidebar_row = adw::SwitchRow::new();
    sidebar_row.set_use_markup(false);
    sidebar_row.set_title(tr("settings.sidebar_default_title"));
    sidebar_row.set_subtitle(tr("settings.sidebar_default_desc"));
    ui_group.add(&sidebar_row);

    let tab_bar_row = adw::ComboRow::new();
    tab_bar_row.set_use_markup(false);
    tab_bar_row.set_title(tr("settings.tab_bar_mode_title"));
    tab_bar_row.set_subtitle(tr("settings.tab_bar_mode_desc"));
    tab_bar_row.set_model(Some(&StringList::new(&[
        tr("settings.tab_bar_mode_auto"),
        tr("settings.tab_bar_mode_always"),
        tr("settings.tab_bar_mode_never"),
    ])));
    ui_group.add(&tab_bar_row);

    let zoom_row = adw::ComboRow::new();
    zoom_row.set_use_markup(false);
    zoom_row.set_title(tr("settings.zoom_title"));
    zoom_row.set_subtitle(tr("settings.zoom_desc"));
    let zoom_labels: Vec<&str> = ZOOM_PRESETS.iter().map(|(_, lbl)| *lbl).collect();
    zoom_row.set_model(Some(&StringList::new(&zoom_labels)));
    zoom_row.add_css_class("take-tabular");
    ui_group.add(&zoom_row);
    page.add(&ui_group);

    // Engine & rendering group
    let engine_group = make_group(tr("settings.graphics_backend_title"));
    set_group_description(&engine_group, tr("settings.graphics_backend_restart_hint"));

    let hw_row = adw::SwitchRow::new();
    hw_row.set_use_markup(false);
    hw_row.set_title(tr("settings.hardware_accel_title"));
    hw_row.set_subtitle(tr("settings.hardware_accel_desc"));
    engine_group.add(&hw_row);

    let smooth_row = adw::SwitchRow::new();
    smooth_row.set_use_markup(false);
    smooth_row.set_title(tr("settings.smooth_scrolling_title"));
    smooth_row.set_subtitle(tr("settings.smooth_scrolling_desc"));
    engine_group.add(&smooth_row);

    let backend_row = adw::ComboRow::new();
    backend_row.set_use_markup(false);
    backend_row.set_title(tr("settings.graphics_backend_title"));
    backend_row.set_subtitle(tr("settings.graphics_backend_desc"));
    backend_row.set_model(Some(&StringList::new(&[
        tr("settings.graphics_backend_auto"),
        tr("settings.graphics_backend_wayland"),
        tr("settings.graphics_backend_x11"),
    ])));
    engine_group.add(&backend_row);
    page.add(&engine_group);

    // Events
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        theme_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = THEME_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("theme", val);
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        gtk_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = GTK_THEME_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("gtk_theme_mode", val);
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        adaptive_color_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = ADAPTIVE_COLOR_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("adaptive_chrome_color", val);
                }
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
        let hyd = Rc::clone(&is_hydrating);
        tab_bar_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = TAB_BAR_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("tab_bar_mode", val);
                }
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
        backend_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = GRAPHICS_BACKENDS.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("graphics_backend", val);
                }
                if let Some(win) = win_w.upgrade() {
                    win.show_toast(tr("settings.graphics_backend_restart_required"));
                }
            }
        });
    }

    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        let theme_idx = THEME_VALUES
            .iter()
            .position(|&v| v == snap.str_or("theme", "system"))
            .unwrap_or(0) as u32;
        theme_row.set_selected(theme_idx);

        let gtk_idx = GTK_THEME_VALUES
            .iter()
            .position(|&v| v == snap.str_or("gtk_theme_mode", "takeweb"))
            .unwrap_or(0) as u32;
        gtk_row.set_selected(gtk_idx);

        let adaptive_idx = ADAPTIVE_COLOR_VALUES
            .iter()
            .position(|&v| v == snap.str_or("adaptive_chrome_color", "full"))
            .unwrap_or(0) as u32;
        adaptive_color_row.set_selected(adaptive_idx);
        adaptive_color_row.set_sensitive(gtk_idx == 0);

        sidebar_row.set_active(snap.bool_or("sidebar_default_visible", true));

        let tb_idx = TAB_BAR_VALUES
            .iter()
            .position(|&v| v == snap.str_or("tab_bar_mode", "auto"))
            .unwrap_or(0) as u32;
        tab_bar_row.set_selected(tb_idx);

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

    page
}
