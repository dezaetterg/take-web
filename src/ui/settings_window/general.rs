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

    // Data import/export group
    let data_group = build_data_group(ctx);
    page.add(&data_group);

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

fn build_data_group(ctx: &mut SectionBuildContext<'_>) -> adw::PreferencesGroup {
    use gtk4::{Align, Button};

    let group = make_group(tr("settings.data_group_title"));

    let import_row = adw::ActionRow::new();
    import_row.set_use_markup(false);
    import_row.set_title(tr("settings.import_bookmarks_title"));
    import_row.set_subtitle(tr("settings.import_bookmarks_desc"));
    let import_btn = Button::with_label(tr("settings.import_btn"));
    import_btn.set_valign(Align::Center);
    import_row.add_suffix(&import_btn);
    group.add(&import_row);

    let export_bm_row = adw::ActionRow::new();
    export_bm_row.set_use_markup(false);
    export_bm_row.set_title(tr("settings.export_bookmarks_title"));
    export_bm_row.set_subtitle(tr("settings.export_bookmarks_desc"));
    let export_bm_btn = Button::with_label(tr("settings.export_btn"));
    export_bm_btn.set_valign(Align::Center);
    export_bm_row.add_suffix(&export_bm_btn);
    group.add(&export_bm_row);

    let export_json_row = adw::ActionRow::new();
    export_json_row.set_use_markup(false);
    export_json_row.set_title(tr("settings.export_library_title"));
    export_json_row.set_subtitle(tr("settings.export_library_desc"));
    let export_json_btn = Button::with_label(tr("settings.export_btn"));
    export_json_btn.set_valign(Align::Center);
    export_json_row.add_suffix(&export_json_btn);
    group.add(&export_json_row);

    let restore_row = adw::ActionRow::new();
    restore_row.set_use_markup(false);
    restore_row.set_title(tr("settings.restore_backup_title"));
    restore_row.set_subtitle(tr("settings.restore_backup_desc"));
    let restore_btn = Button::with_label(tr("settings.restore_backup_btn"));
    restore_btn.set_valign(Align::Center);
    restore_row.add_suffix(&restore_btn);
    group.add(&restore_row);

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        import_btn.connect_clicked(move |_| {
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            let dialog = gtk4::FileDialog::new();
            dialog.set_title(tr("settings.import_bookmarks_title"));
            let filter = gtk4::FileFilter::new();
            filter.set_name(Some("HTML / JSON"));
            filter.add_pattern("*.html");
            filter.add_pattern("*.htm");
            filter.add_pattern("*.json");
            let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            dialog.set_filters(Some(&filters));

            let inner_cb = inner_w.clone();
            let win_cb = win_w.clone();
            dialog.open(
                Some(&inner.window),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let Some(inner) = inner_cb.upgrade() else {
                        return;
                    };
                    let inner_async = Rc::downgrade(&inner);
                    let win_async = win_cb.clone();
                    gtk4::glib::spawn_future_local(async move {
                        enum ParsedImport {
                            Json(crate::storage::transfer::ExportBundle),
                            Html(Vec<crate::storage::transfer::TransferBookmark>),
                        }
                        let read_res =
                            gtk4::gio::spawn_blocking(move || -> Result<ParsedImport, String> {
                                use std::io::Read;
                                let limit = crate::storage::transfer::MAX_JSON_IMPORT_BYTES as u64;
                                let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
                                if !meta.file_type().is_file() {
                                    return Err("import path is not a regular file".into());
                                }
                                if meta.len() > limit {
                                    return Err("import file exceeds maximum allowed size".into());
                                }
                                let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
                                let mut buf = Vec::new();
                                file.take(limit + 1)
                                    .read_to_end(&mut buf)
                                    .map_err(|e| e.to_string())?;
                                if buf.len() as u64 > limit {
                                    return Err("import file exceeds maximum allowed size".into());
                                }
                                let raw = String::from_utf8(buf).map_err(|e| e.to_string())?;
                                let is_json = path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                                    || raw.trim_start().starts_with('{');
                                if is_json {
                                    crate::storage::transfer::parse_library_json(&raw)
                                        .map(ParsedImport::Json)
                                } else {
                                    crate::storage::transfer::parse_bookmarks_netscape_html(&raw)
                                        .map(ParsedImport::Html)
                                }
                            })
                            .await;
                        let parsed = match read_res {
                            Ok(Ok(p)) => p,
                            Ok(Err(err)) => {
                                log::warn!("library import failed: {err}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                                return;
                            }
                            Err(err) => {
                                log::warn!("library import task failed: {err:?}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                                return;
                            }
                        };
                        let Some(inner) = inner_async.upgrade() else {
                            return;
                        };
                        let res = match parsed {
                            ParsedImport::Json(bundle) => {
                                crate::storage::transfer::import_bundle_into_db(&inner.db, &bundle)
                            }
                            ParsedImport::Html(items) => {
                                crate::storage::transfer::import_bookmarks_into_db(
                                    &inner.db, &items,
                                )
                            }
                        };
                        match res {
                            Ok(stats) => {
                                inner.library_changed();
                                if let Some(win) = win_async.upgrade() {
                                    let msg = tr("settings.import_done")
                                        .replace(
                                            "{bookmarks}",
                                            &stats.imported_bookmarks.to_string(),
                                        )
                                        .replace("{history}", &stats.imported_history.to_string());
                                    win.show_toast(&msg);
                                }
                            }
                            Err(err) => {
                                log::warn!("library import db error: {err}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                            }
                        }
                    });
                },
            );
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        export_bm_btn.connect_clicked(move |_| {
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            let dialog = gtk4::FileDialog::new();
            dialog.set_title(tr("settings.export_bookmarks_title"));
            dialog.set_initial_name(Some("takeweb-bookmarks.html"));
            let inner_cb = inner_w.clone();
            let win_cb = win_w.clone();
            dialog.save(
                Some(&inner.window),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let Some(inner) = inner_cb.upgrade() else {
                        return;
                    };
                    let bookmarks = inner.db.get_bookmarks(None).unwrap_or_default();
                    let html = crate::storage::transfer::export_bookmarks_netscape_html(&bookmarks);
                    let win_async = win_cb.clone();
                    gtk4::glib::spawn_future_local(async move {
                        let write_res = gtk4::gio::spawn_blocking(move || {
                            crate::browser::fs_util::write_private_file_atomic(
                                &path,
                                html.as_bytes(),
                            )
                        })
                        .await;
                        match write_res {
                            Ok(Ok(())) => {
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.export_done"));
                                }
                            }
                            Ok(Err(err)) => {
                                log::warn!("bookmarks export failed: {err}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                            }
                            Err(err) => {
                                log::warn!("bookmarks export task failed: {err:?}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                            }
                        }
                    });
                },
            );
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        export_json_btn.connect_clicked(move |_| {
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            let dialog = gtk4::FileDialog::new();
            dialog.set_title(tr("settings.export_library_title"));
            dialog.set_initial_name(Some("takeweb-library.json"));
            let inner_cb = inner_w.clone();
            let win_cb = win_w.clone();
            dialog.save(
                Some(&inner.window),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let Some(path) = file.path() else {
                        return;
                    };
                    let Some(inner) = inner_cb.upgrade() else {
                        return;
                    };
                    let bookmarks = inner.db.get_bookmarks(None).unwrap_or_default();
                    let history = inner.db.get_recent_history(50_000).unwrap_or_default();
                    let json =
                        match crate::storage::transfer::export_library_json(&bookmarks, &history) {
                            Ok(j) => j,
                            Err(err) => {
                                log::warn!("library export failed: {err}");
                                if let Some(win) = win_cb.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                                return;
                            }
                        };
                    let win_async = win_cb.clone();
                    gtk4::glib::spawn_future_local(async move {
                        let write_res = gtk4::gio::spawn_blocking(move || {
                            crate::browser::fs_util::write_private_file_atomic(
                                &path,
                                json.as_bytes(),
                            )
                        })
                        .await;
                        match write_res {
                            Ok(Ok(())) => {
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.export_done"));
                                }
                            }
                            Ok(Err(err)) => {
                                log::warn!("library export failed: {err}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                            }
                            Err(err) => {
                                log::warn!("library export task failed: {err:?}");
                                if let Some(win) = win_async.upgrade() {
                                    win.show_toast(tr("settings.transfer_error"));
                                }
                            }
                        }
                    });
                },
            );
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        restore_btn.connect_clicked(move |_| {
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            let db_path = gtk4::glib::user_data_dir().join("takeweb/browser.db");
            let backups = crate::storage::BrowserDatabase::list_available_backups(&db_path);
            let backups_dir = backups
                .first()
                .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                .or_else(|| db_path.parent().map(|p| p.join("backups")))
                .filter(|d| d.is_dir());
            let dialog = gtk4::FileDialog::new();
            dialog.set_title(tr("settings.restore_backup_title"));
            if let Some(dir) = backups_dir {
                dialog.set_initial_folder(Some(&gtk4::gio::File::for_path(dir)));
            }
            let win_cb = win_w.clone();
            let inner_cb = inner_w.clone();
            dialog.open(
                Some(&inner.window),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let Some(backup_path) = file.path() else {
                        return;
                    };
                    let Some(inner) = inner_cb.upgrade() else {
                        return;
                    };
                    let alert = adw::AlertDialog::new(
                        Some(tr("settings.restore_backup_confirm_title")),
                        Some(tr("settings.restore_backup_confirm_body")),
                    );
                    alert.add_response("cancel", tr("private_lock.cancel"));
                    alert.add_response("restore", tr("settings.restore_backup_btn"));
                    alert.set_response_appearance("restore", adw::ResponseAppearance::Destructive);
                    alert.set_default_response(Some("cancel"));
                    alert.set_close_response("cancel");
                    let win_resp = win_cb.clone();
                    alert.connect_response(None, move |_, response| {
                        if response != "restore" {
                            return;
                        }
                        let target = gtk4::glib::user_data_dir().join("takeweb/browser.db");
                        let backup_owned = backup_path.clone();
                        let win_async = win_resp.clone();
                        gtk4::glib::spawn_future_local(async move {
                            let res = gtk4::gio::spawn_blocking(move || {
                                crate::storage::BrowserDatabase::stage_database_restore(
                                    &target,
                                    &backup_owned,
                                )
                            })
                            .await;
                            match res {
                                Ok(Ok(_)) => {
                                    if let Some(w) = win_async.upgrade() {
                                        w.show_toast(tr("settings.restore_backup_done"));
                                    }
                                }
                                Ok(Err(err)) => {
                                    log::warn!("backup restore failed: {err}");
                                    if let Some(w) = win_async.upgrade() {
                                        w.show_toast(tr("settings.restore_backup_failed"));
                                    }
                                }
                                Err(err) => {
                                    log::warn!("backup restore task failed: {err:?}");
                                    if let Some(w) = win_async.upgrade() {
                                        w.show_toast(tr("settings.restore_backup_failed"));
                                    }
                                }
                            }
                        });
                    });
                    alert.present(Some(&inner.window));
                },
            );
        });
    }

    group
}
