use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Label, StringList};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{make_group, SegmentedControl};
use super::search::VisibilityGuard;
use super::state::{SettingsSection, SettingsSnapshot};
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

pub(super) fn build(sec_box: &GtkBox, ctx: &mut SectionBuildContext<'_>) {
    let sec = SettingsSection::General;
    let is_hydrating = Rc::new(Cell::new(false));
    let is_custom_engine = Rc::new(Cell::new(false));

    // Language group
    let lang_group = make_group(tr("settings.language_title"));
    let lang_row = adw::ComboRow::new();
    lang_row.set_title(tr("settings.language_title"));
    lang_row.set_subtitle(tr("settings.language_desc"));
    let lang_model = StringList::new(&[
        tr("settings.language_auto"),
        tr("settings.language_en"),
        tr("settings.language_ru"),
    ]);
    lang_row.set_model(Some(&lang_model));
    lang_group.add(&lang_row);

    let restart_hint = Label::new(Some(tr("settings.language_restart_hint")));
    restart_hint.set_xalign(0.0);
    restart_hint.set_wrap(true);
    restart_hint.set_margin_top(8);
    restart_hint.add_css_class("take-settings-hint");
    restart_hint.set_visible(false);

    sec_box.append(&lang_group);
    sec_box.append(&restart_hint);
    ctx.search.register_row(
        sec,
        &lang_group,
        &lang_row,
        &[
            tr("settings.language_title"),
            tr("settings.language_desc"),
            tr("settings.language_auto"),
            tr("settings.language_en"),
            tr("settings.language_ru"),
        ],
        None,
    );

    // Search & omnibox group
    let search_group = make_group(tr("settings.search_engine_title"));
    let engine_row = adw::ComboRow::new();
    engine_row.set_title(tr("settings.search_engine_title"));
    engine_row.set_subtitle(tr("settings.search_engine_desc"));
    let engine_model = StringList::new(&[
        "DuckDuckGo",
        "Google",
        tr("settings.search_engine_yandex"),
        "Brave Search",
        "Startpage",
        "Microsoft Bing",
        "Ecosia",
        "Qwant",
        tr("settings.search_engine_custom"),
    ]);
    engine_row.set_model(Some(&engine_model));
    search_group.add(&engine_row);

    let custom_search_row = adw::EntryRow::new();
    custom_search_row.set_title(tr("settings.custom_search_url_title"));
    custom_search_row.set_tooltip_text(Some(tr("settings.custom_search_url_desc")));
    custom_search_row.set_show_apply_button(true);
    custom_search_row.set_visible(false);
    search_group.add(&custom_search_row);

    let omnibox_row = adw::SwitchRow::new();
    omnibox_row.set_title(tr("settings.omnibox_suggestions_title"));
    omnibox_row.set_subtitle(tr("settings.omnibox_suggestions_desc"));
    search_group.add(&omnibox_row);

    sec_box.append(&search_group);
    ctx.search.register_row(
        sec,
        &search_group,
        &engine_row,
        &[
            tr("settings.search_engine_title"),
            tr("settings.search_engine_desc"),
            "DuckDuckGo",
            "Google",
            tr("settings.search_engine_yandex"),
            "Brave",
            "Startpage",
            tr("settings.search_engine_custom"),
        ],
        None,
    );
    let custom_engine_c = Rc::clone(&is_custom_engine);
    let custom_guard: VisibilityGuard = Rc::new(move || custom_engine_c.get());
    ctx.search.register_row(
        sec,
        &search_group,
        &custom_search_row,
        &[
            tr("settings.custom_search_url_title"),
            tr("settings.custom_search_url_desc"),
        ],
        Some(custom_guard),
    );
    ctx.search.register_row(
        sec,
        &search_group,
        &omnibox_row,
        &[
            tr("settings.omnibox_suggestions_title"),
            tr("settings.omnibox_suggestions_desc"),
        ],
        None,
    );

    // Startup & tabs group
    let startup_group = make_group(tr("settings.startup_card_title"));
    let startup_row = adw::ActionRow::new();
    startup_row.set_title(tr("settings.startup_title"));
    startup_row.set_subtitle(tr("settings.startup_desc"));
    let startup_seg = Rc::new(SegmentedControl::new(&[
        ("startpage", tr("settings.startup_new_tab")),
        ("restore", tr("settings.startup_restore")),
        ("blank", tr("settings.startup_blank")),
    ]));
    startup_row.add_suffix(startup_seg.widget());
    startup_group.add(&startup_row);

    let custom_start_row = adw::EntryRow::new();
    custom_start_row.set_title(tr("settings.custom_start_page_title"));
    custom_start_row.set_tooltip_text(Some(tr("settings.custom_start_page_desc")));
    custom_start_row.set_show_apply_button(true);
    startup_group.add(&custom_start_row);

    let related_tabs_row = adw::SwitchRow::new();
    related_tabs_row.set_title(tr("settings.tabs_related_title"));
    related_tabs_row.set_subtitle(tr("settings.tabs_related_desc"));
    startup_group.add(&related_tabs_row);

    let close_last_row = adw::SwitchRow::new();
    close_last_row.set_title(tr("settings.close_last_tab_title"));
    close_last_row.set_subtitle(tr("settings.close_last_tab_desc"));
    startup_group.add(&close_last_row);

    sec_box.append(&startup_group);
    for (row, texts) in [
        (
            startup_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.startup_title"),
                tr("settings.startup_desc"),
                tr("settings.startup_new_tab"),
                tr("settings.startup_restore"),
                tr("settings.startup_blank"),
            ],
        ),
        (
            custom_start_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.custom_start_page_title"),
                tr("settings.custom_start_page_desc"),
            ],
        ),
        (
            related_tabs_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.tabs_related_title"),
                tr("settings.tabs_related_desc"),
            ],
        ),
        (
            close_last_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.close_last_tab_title"),
                tr("settings.close_last_tab_desc"),
            ],
        ),
    ] {
        ctx.search
            .register_row(sec, &startup_group, row, &texts, None);
    }

    // Event wiring
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        let hint_c = restart_hint.clone();
        lang_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(val) = LANG_VALUES.get(row.selected() as usize) {
                hint_c.set_visible(true);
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
        let custom_flag = Rc::clone(&is_custom_engine);
        let custom_row_c = custom_search_row.clone();
        engine_row.connect_selected_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(&val) = ENGINE_VALUES.get(row.selected() as usize) {
                let is_custom = val == "custom";
                custom_flag.set(is_custom);
                custom_row_c.set_visible(is_custom);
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

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        startup_seg.connect_changed(move |val| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("startup_action", val);
            }
            if let Some(win) = win_w.upgrade() {
                win.show_toast(tr("settings.toast_saved"));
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

    // Hydrator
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

        let custom_eng = engine_val == "custom";
        is_custom_engine.set(custom_eng);
        custom_search_row.set_visible(custom_eng);
        custom_search_row.remove_css_class("error");
        custom_search_row.set_text(snap.raw_str("custom_search_engine_url"));

        omnibox_row.set_active(snap.bool_or("omnibox_suggestions", true));
        startup_seg.set_active_value(snap.str_or("startup_action", "startpage"));
        custom_start_row.remove_css_class("error");
        custom_start_row.set_text(snap.raw_str("custom_start_page_url"));
        related_tabs_row.set_active(snap.bool_or("open_tabs_related", true));
        close_last_row.set_active(snap.bool_or("close_window_with_last_tab", true));

        is_hydrating.set(false);
    }));
}
