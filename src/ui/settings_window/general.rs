use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{CheckButton, StringList};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::about;
use super::controls::make_group;
use super::downloads;
use super::state::SettingsSnapshot;
use super::SectionBuildContext;
use crate::i18n::tr;

const LANG_VALUES: [&str; 3] = ["auto", "en", "ru"];
const ENGINE_VALUES: [&str; 9] = [
    "duckduckgo",
    "google",
    "yandex",
    "brave",
    "startpage",
    "bing",
    "ecosia",
    "qwant",
    "custom",
];
const STARTUP_VALUES: [(&str, &str); 3] = [
    ("startpage", "settings.startup_new_tab"),
    ("restore", "settings.startup_restore"),
    ("blank", "settings.startup_blank"),
];
const TAB_SLEEP_TIMEOUT_VALUES: [&str; 4] = ["5", "15", "30", "60"];

pub(super) fn build_page(
    ctx: &mut SectionBuildContext<'_>,
) -> (adw::PreferencesPage, adw::NavigationPage) {
    let page = adw::PreferencesPage::new();
    page.set_name(Some("general"));
    page.set_title(tr("settings.nav_general"));
    page.set_icon_name(Some("preferences-system-symbolic"));

    let is_hydrating = Rc::new(Cell::new(false));

    // Language & search group
    let main_group = make_group("");

    let lang_row = adw::ComboRow::new();
    lang_row.set_use_markup(false);
    lang_row.set_title(tr("settings.language_title"));
    lang_row.set_subtitle(tr("settings.language_desc"));
    lang_row.set_model(Some(&StringList::new(&[
        tr("settings.language_auto"),
        tr("settings.language_en"),
        tr("settings.language_ru"),
    ])));
    main_group.add(&lang_row);

    let engine_row = adw::ComboRow::new();
    engine_row.set_use_markup(false);
    engine_row.set_title(tr("settings.search_engine_title"));
    engine_row.set_subtitle(tr("settings.search_engine_desc"));
    engine_row.set_model(Some(&StringList::new(&[
        "DuckDuckGo",
        "Google",
        tr("settings.search_engine_yandex"),
        "Brave Search",
        "Startpage",
        "Microsoft Bing",
        "Ecosia",
        "Qwant",
        tr("settings.search_engine_custom"),
    ])));
    main_group.add(&engine_row);

    let custom_search_row = adw::EntryRow::new();
    custom_search_row.set_use_markup(false);
    custom_search_row.set_title(tr("settings.custom_search_url_title"));
    custom_search_row.set_tooltip_text(Some(tr("settings.custom_search_url_desc")));
    custom_search_row.set_show_apply_button(true);
    custom_search_row.set_visible(false);
    main_group.add(&custom_search_row);

    let omnibox_row = adw::SwitchRow::new();
    omnibox_row.set_use_markup(false);
    omnibox_row.set_title(tr("settings.omnibox_suggestions_title"));
    omnibox_row.set_subtitle(tr("settings.omnibox_suggestions_desc"));
    main_group.add(&omnibox_row);
    page.add(&main_group);

    // Startup radio group (native Libadwaita radio rows)
    let startup_group = make_group(tr("settings.startup_card_title"));
    let mut startup_radios: Vec<(&'static str, CheckButton)> = Vec::with_capacity(3);
    let mut group_head: Option<CheckButton> = None;
    for (val, label_key) in STARTUP_VALUES {
        let row = adw::ActionRow::new();
        row.set_use_markup(false);
        row.set_title(tr(label_key));
        row.set_activatable(true);
        let radio = CheckButton::new();
        if let Some(ref head) = group_head {
            radio.set_group(Some(head));
        } else {
            radio.set_active(true);
            group_head = Some(radio.clone());
        }
        row.add_prefix(&radio);
        row.set_activatable_widget(Some(&radio));
        startup_group.add(&row);
        startup_radios.push((val, radio));
    }

    let custom_start_row = adw::EntryRow::new();
    custom_start_row.set_use_markup(false);
    custom_start_row.set_title(tr("settings.custom_start_page_title"));
    custom_start_row.set_tooltip_text(Some(tr("settings.custom_start_page_desc")));
    custom_start_row.set_show_apply_button(true);
    startup_group.add(&custom_start_row);

    let related_tabs_row = adw::SwitchRow::new();
    related_tabs_row.set_use_markup(false);
    related_tabs_row.set_title(tr("settings.tabs_related_title"));
    related_tabs_row.set_subtitle(tr("settings.tabs_related_desc"));
    startup_group.add(&related_tabs_row);

    let close_last_row = adw::SwitchRow::new();
    close_last_row.set_use_markup(false);
    close_last_row.set_title(tr("settings.close_last_tab_title"));
    close_last_row.set_subtitle(tr("settings.close_last_tab_desc"));
    startup_group.add(&close_last_row);
    page.add(&startup_group);

    // Performance & Memory group
    let perf_group = make_group(tr("settings.performance_card_title"));

    let sleep_enabled_row = adw::SwitchRow::new();
    sleep_enabled_row.set_use_markup(false);
    sleep_enabled_row.set_title(tr("settings.tab_sleep_enabled_title"));
    sleep_enabled_row.set_subtitle(tr("settings.tab_sleep_enabled_desc"));
    perf_group.add(&sleep_enabled_row);

    let sleep_timeout_row = adw::ComboRow::new();
    sleep_timeout_row.set_use_markup(false);
    sleep_timeout_row.set_title(tr("settings.tab_sleep_timeout_title"));
    sleep_timeout_row.set_subtitle(tr("settings.tab_sleep_timeout_desc"));
    sleep_timeout_row.set_model(Some(&StringList::new(&[
        tr("settings.tab_sleep_timeout_5m"),
        tr("settings.tab_sleep_timeout_15m"),
        tr("settings.tab_sleep_timeout_30m"),
        tr("settings.tab_sleep_timeout_60m"),
    ])));
    perf_group.add(&sleep_timeout_row);
    page.add(&perf_group);

    // Downloads & Bergamot group
    let dl_group = downloads::build_group(ctx);
    page.add(&dl_group);

    // About navigation group
    let (about_group, about_subpage) = about::build_group(ctx);
    page.add(&about_group);

    // Events
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        lang_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = LANG_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("ui_language", val);
                }
                if let Some(win) = win_w.upgrade() {
                    win.show_toast(tr("settings.restart_required"));
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        let custom_row_c = custom_search_row.clone();
        engine_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(&val) = ENGINE_VALUES.get(row.selected() as usize) {
                custom_row_c.set_visible(val == "custom");
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("default_search_engine", val);
                }
                if let Some(win) = win_w.upgrade() {
                    win.show_toast(tr("settings.toast_saved"));
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        custom_search_row.connect_apply(move |row| {
            let text = row.text().trim().to_string();
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            match inner.apply_setting("custom_search_engine_url", &text) {
                Ok(()) => {
                    row.remove_css_class("error");
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(tr("settings.toast_saved"));
                    }
                }
                Err(reason) => {
                    row.add_css_class("error");
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(
                            &tr("settings.invalid_url_toast").replace("{reason}", &reason),
                        );
                    }
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        omnibox_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "omnibox_suggestions",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    for &(val, ref radio) in &startup_radios {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        radio.connect_toggled(move |btn| {
            if hyd.get() || !btn.is_active() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("startup_action", val);
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        custom_start_row.connect_apply(move |row| {
            let text = row.text().trim().to_string();
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            match inner.apply_setting("custom_start_page_url", &text) {
                Ok(()) => {
                    row.remove_css_class("error");
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(tr("settings.toast_saved"));
                    }
                }
                Err(reason) => {
                    row.add_css_class("error");
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(
                            &tr("settings.invalid_url_toast").replace("{reason}", &reason),
                        );
                    }
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        related_tabs_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "open_tabs_related",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        close_last_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "close_window_with_last_tab",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        let timeout_row_c = sleep_timeout_row.clone();
        sleep_enabled_row.connect_active_notify(move |row| {
            let active = row.is_active();
            timeout_row_c.set_sensitive(active);
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ =
                    inner.apply_setting("tab_sleep_enabled", if active { "true" } else { "false" });
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        sleep_timeout_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = TAB_SLEEP_TIMEOUT_VALUES.get(row.selected() as usize) {
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("tab_sleep_timeout_mins", val);
                }
            }
        });
    }

    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        let lang_idx = LANG_VALUES
            .iter()
            .position(|&v| v == snap.str_or("ui_language", "auto"))
            .unwrap_or(0) as u32;
        lang_row.set_selected(lang_idx);

        let engine_val = snap.str_or("default_search_engine", "duckduckgo");
        let eng_idx = ENGINE_VALUES
            .iter()
            .position(|&v| v == engine_val)
            .unwrap_or(0) as u32;
        engine_row.set_selected(eng_idx);

        custom_search_row.set_visible(engine_val == "custom");
        custom_search_row.remove_css_class("error");
        custom_search_row.set_text(snap.raw_str("custom_search_engine_url"));

        omnibox_row.set_active(snap.bool_or("omnibox_suggestions", true));

        let startup_val = snap.str_or("startup_action", "startpage");
        for &(val, ref radio) in &startup_radios {
            if val == startup_val {
                radio.set_active(true);
                break;
            }
        }

        custom_start_row.remove_css_class("error");
        custom_start_row.set_text(snap.raw_str("custom_start_page_url"));
        related_tabs_row.set_active(snap.bool_or("open_tabs_related", true));
        close_last_row.set_active(snap.bool_or("close_window_with_last_tab", true));

        let sleep_enabled = snap.bool_or("tab_sleep_enabled", true);
        sleep_enabled_row.set_active(sleep_enabled);
        sleep_timeout_row.set_sensitive(sleep_enabled);
        let timeout_idx = TAB_SLEEP_TIMEOUT_VALUES
            .iter()
            .position(|&v| v == snap.str_or("tab_sleep_timeout_mins", "15"))
            .unwrap_or(1) as u32;
        sleep_timeout_row.set_selected(timeout_idx);

        is_hydrating.set(false);
    }));

    (page, about_subpage)
}
