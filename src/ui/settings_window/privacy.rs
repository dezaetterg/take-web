use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, CheckButton, Orientation, StringList};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{
    confirm_destructive, make_group, make_nav_row, make_subpage, PrivacyLevelControl,
};
use super::state::{SettingsSnapshot, SiteExceptionItem};
use super::SectionBuildContext;
use crate::i18n::tr;
use crate::ui::window::actions::privacy_presets::PrivacyState;
use crate::ui::window::Inner;

const COOKIE_VALUES: [&str; 3] = ["no_third_party", "always", "never"];

pub(super) fn build_page(ctx: &mut SectionBuildContext<'_>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.set_name(Some("privacy"));
    page.set_title(tr("settings.nav_privacy"));
    page.set_icon_name(Some("security-high-symbolic"));

    let is_hydrating = Rc::new(Cell::new(false));

    // Take Shield & privacy level group
    let shield_group = make_group(tr("settings.privacy_card_title"));
    let hero_row = adw::PreferencesRow::new();
    hero_row.set_activatable(false);
    let hero = Rc::new(PrivacyLevelControl::new());
    hero_row.set_child(Some(hero.widget()));
    shield_group.add(&hero_row);

    let fine_tune_expander = adw::ExpanderRow::new();
    fine_tune_expander.set_use_markup(false);
    fine_tune_expander.set_title(tr("settings.fine_tune_title"));
    fine_tune_expander.set_subtitle(tr("settings.fine_tune_desc"));

    let sw_adblock = make_switch("settings.adblock_title", "settings.adblock_desc");
    let sw_https = make_switch("settings.https_only_title", "settings.https_only_desc");
    let sw_fp = make_switch(
        "settings.anti_fingerprint_title",
        "settings.anti_fingerprint_desc",
    );
    let sw_strict_fp = make_switch(
        "settings.strict_fingerprint_title",
        "settings.strict_fingerprint_desc",
    );
    let sw_letterbox = make_switch("settings.letterboxing_title", "settings.letterboxing_desc");
    let sw_std_lang = make_switch(
        "settings.standardize_language_title",
        "settings.standardize_language_desc",
    );
    let sw_itp = make_switch("settings.itp_title", "settings.itp_desc");

    let cookie_row = adw::ComboRow::new();
    cookie_row.set_use_markup(false);
    cookie_row.set_title(tr("settings.cookie_policy_title"));
    cookie_row.set_subtitle(tr("settings.cookie_policy_desc"));
    cookie_row.set_model(Some(&StringList::new(&[
        tr("welcome.cookie_no_third_party"),
        tr("welcome.cookie_always"),
        tr("welcome.cookie_never"),
    ])));

    let sw_autoplay = make_switch(
        "settings.block_autoplay_title",
        "settings.block_autoplay_desc",
    );
    let sw_webrtc = make_switch(
        "settings.webrtc_protection_title",
        "settings.webrtc_protection_desc",
    );
    let sw_js = make_switch("settings.javascript_title", "settings.javascript_desc");

    for row in [
        sw_adblock.upcast_ref::<gtk4::Widget>(),
        sw_https.upcast_ref(),
        sw_fp.upcast_ref(),
        sw_strict_fp.upcast_ref(),
        sw_letterbox.upcast_ref(),
        sw_std_lang.upcast_ref(),
        sw_itp.upcast_ref(),
        cookie_row.upcast_ref(),
        sw_autoplay.upcast_ref(),
        sw_webrtc.upcast_ref(),
        sw_js.upcast_ref(),
    ] {
        fine_tune_expander.add_row(row);
    }
    shield_group.add(&fine_tune_expander);
    page.add(&shield_group);

    // Filter lists & exceptions drill-down group
    let nav_group = make_group("");
    let (filters_nav_row, filters_count_label) = make_nav_row(
        tr("settings.filter_lists_title"),
        tr("settings.filter_lists_desc"),
    );
    let (exceptions_nav_row, exceptions_count_label) = make_nav_row(
        tr("settings.site_exceptions_title"),
        tr("settings.site_exceptions_desc"),
    );
    nav_group.add(&filters_nav_row);
    nav_group.add(&exceptions_nav_row);
    page.add(&nav_group);

    // Subpage 1: AdBlock filter lists
    let filters_pref = adw::PreferencesPage::new();
    let filters_group = make_group(tr("settings.filter_lists_title"));
    let filter_status_row = adw::ActionRow::new();
    filter_status_row.set_use_markup(false);
    filter_status_row.set_title(tr("settings.filter_lists_title"));
    filter_status_row.set_subtitle(tr("settings.filter_lists_desc"));
    filter_status_row.add_css_class("take-tabular");
    let update_lists_btn = Button::with_label(tr("settings.filter_lists_update_btn"));
    update_lists_btn.set_valign(Align::Center);
    filter_status_row.add_suffix(&update_lists_btn);
    filters_group.add(&filter_status_row);

    let list_specs: [(&str, &str, &str, &str); 5] = [
        (
            "easylist",
            "adblock_list_easylist",
            "settings.filter_lists_easylist_title",
            "settings.filter_lists_easylist_desc",
        ),
        (
            "easyprivacy",
            "adblock_list_easyprivacy",
            "settings.filter_lists_easyprivacy_title",
            "settings.filter_lists_easyprivacy_desc",
        ),
        (
            "peterlowe",
            "adblock_list_peterlowe",
            "settings.filter_lists_peterlowe_title",
            "settings.filter_lists_peterlowe_desc",
        ),
        (
            "ublock",
            "adblock_list_ublock",
            "settings.filter_lists_ublock_title",
            "settings.filter_lists_ublock_desc",
        ),
        (
            "ruadlist",
            "adblock_list_ruadlist",
            "settings.filter_lists_ruadlist_title",
            "settings.filter_lists_ruadlist_desc",
        ),
    ];

    let mut list_switches: Vec<(&'static str, &'static str, adw::SwitchRow)> =
        Vec::with_capacity(5);
    for (id, key, title_k, desc_k) in list_specs {
        let row = make_switch(title_k, desc_k);
        filters_group.add(&row);
        list_switches.push((id, key, row));
    }

    let sw_auto_update = make_switch(
        "settings.filter_lists_auto_update_title",
        "settings.filter_lists_auto_update_desc",
    );
    filters_group.add(&sw_auto_update);
    filters_pref.add(&filters_group);
    let filters_subpage = make_subpage(tr("settings.filter_lists_title"), &filters_pref);

    // Subpage 2: Site exceptions
    let exc_pref = adw::PreferencesPage::new();
    let exc_add_group = make_group(tr("settings.site_exceptions_title"));
    let exc_entry_row = adw::EntryRow::new();
    exc_entry_row.set_use_markup(false);
    exc_entry_row.set_title(tr("settings.site_exceptions_add_title"));
    exc_entry_row.set_tooltip_text(Some(tr("settings.site_exceptions_desc")));
    exc_entry_row.set_show_apply_button(true);
    exc_add_group.add(&exc_entry_row);
    exc_pref.add(&exc_add_group);

    let exc_items_group = make_group("");
    exc_pref.add(&exc_items_group);
    let exc_subpage = make_subpage(tr("settings.site_exceptions_title"), &exc_pref);

    // Clear browsing data group
    let clear_group = make_group(tr("settings.clear_data_title"));
    let (clear_history_row, clear_history_btn) = make_action_button_row(
        "settings.clear_history_title",
        "settings.clear_history_desc",
        "settings.clear_history_btn",
        true,
    );
    let (clear_site_data_row, clear_site_data_btn) = make_action_button_row(
        "settings.clear_site_data_title",
        "settings.clear_site_data_desc",
        "settings.clear_site_data_btn",
        true,
    );
    let (clear_cache_row, clear_cache_btn) = make_action_button_row(
        "settings.clear_cache_title",
        "settings.clear_cache_desc",
        "settings.clear_cache_btn",
        false,
    );
    let (clear_stats_row, clear_stats_btn) = make_action_button_row(
        "settings.clear_stats_title",
        "settings.clear_stats_desc",
        "settings.clear_stats_btn",
        false,
    );
    let (clear_perms_row, clear_perms_btn) = make_action_button_row(
        "settings.clear_permissions_title",
        "settings.clear_permissions_desc",
        "settings.clear_permissions_btn",
        false,
    );
    for row in [
        &clear_history_row,
        &clear_site_data_row,
        &clear_cache_row,
        &clear_stats_row,
        &clear_perms_row,
    ] {
        clear_group.add(row);
    }
    page.add(&clear_group);

    // Network & Hardening group (Proxy + optional no-JIT lockdown)
    const PROXY_MODES: [&str; 3] = ["default", "none", "custom"];
    let net_group = make_group(tr("settings.network_hardening_title"));
    let proxy_mode_row = adw::ComboRow::new();
    proxy_mode_row.set_use_markup(false);
    proxy_mode_row.set_title(tr("settings.proxy_mode_title"));
    proxy_mode_row.set_subtitle(tr("settings.proxy_mode_desc"));
    let proxy_labels = [
        tr("settings.proxy_mode_default"),
        tr("settings.proxy_mode_none"),
        tr("settings.proxy_mode_custom"),
    ];
    proxy_mode_row.set_model(Some(&gtk4::StringList::new(&proxy_labels)));
    net_group.add(&proxy_mode_row);

    let proxy_url_row = adw::EntryRow::new();
    proxy_url_row.set_use_markup(false);
    proxy_url_row.set_title(tr("settings.proxy_url_title"));
    proxy_url_row.set_show_apply_button(true);
    net_group.add(&proxy_url_row);

    let sw_disable_jit = make_switch("settings.disable_jit_title", "settings.disable_jit_desc");
    net_group.add(&sw_disable_jit);
    page.add(&net_group);

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        let url_row_c = proxy_url_row.clone();
        proxy_mode_row.connect_selected_notify(move |row| {
            let idx = row.selected() as usize;
            let mode = PROXY_MODES.get(idx).copied().unwrap_or("default");
            url_row_c.set_visible(mode == "custom");
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("proxy_mode", mode);
            }
        });
    }
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        proxy_url_row.connect_apply(move |row| {
            if hyd.get() {
                return;
            }
            let raw = row.text().to_string();
            if let Some(inner) = inner_w.upgrade() {
                if inner.apply_setting("proxy_url", &raw).is_err() {
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(tr("settings.proxy_url_invalid"));
                    }
                }
            }
        });
    }
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        sw_disable_jit.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "disable_jit",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    // Navigation wiring
    {
        let win_w = ctx.win_weak.clone();
        let sub_c = filters_subpage.clone();
        filters_nav_row.connect_activated(move |_| {
            if let Some(win) = win_w.upgrade() {
                win.push_subpage(&sub_c);
            }
        });
    }
    {
        let win_w = ctx.win_weak.clone();
        let sub_c = exc_subpage.clone();
        exceptions_nav_row.connect_activated(move |_| {
            if let Some(win) = win_w.upgrade() {
                win.push_subpage(&sub_c);
            }
        });
    }

    // Fine-tune manual edits -> recompute PrivacyState and sync hero slider
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);

        let sync_after_manual = {
            let sw_adblock = sw_adblock.clone();
            let sw_https = sw_https.clone();
            let sw_fp = sw_fp.clone();
            let sw_strict_fp = sw_strict_fp.clone();
            let sw_letterbox = sw_letterbox.clone();
            let sw_std_lang = sw_std_lang.clone();
            let sw_itp = sw_itp.clone();
            let sw_autoplay = sw_autoplay.clone();
            let sw_webrtc = sw_webrtc.clone();
            let sw_js = sw_js.clone();
            let cookie_row_r = cookie_row.clone();
            let inner_w = inner_w.clone();
            let hero_c = Rc::clone(&hero);
            Rc::new(move || {
                let cookie_val = COOKIE_VALUES
                    .get(cookie_row_r.selected() as usize)
                    .copied()
                    .unwrap_or("no_third_party")
                    .to_string();
                let state = PrivacyState {
                    shield_adblock: sw_adblock.is_active(),
                    shield_https_only: sw_https.is_active(),
                    shield_fingerprint: sw_fp.is_active(),
                    shield_strict_fingerprint: sw_strict_fp.is_active(),
                    shield_letterboxing: sw_letterbox.is_active(),
                    shield_standardize_language: sw_std_lang.is_active(),
                    shield_itp: sw_itp.is_active(),
                    cookie_policy: cookie_val,
                    block_autoplay: sw_autoplay.is_active(),
                    webrtc_protection: sw_webrtc.is_active(),
                    enable_javascript: sw_js.is_active(),
                };
                let level_str = state
                    .matched_preset()
                    .map(|l| l.as_str().to_string())
                    .unwrap_or_else(|| "custom".to_string());
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting("privacy_level", &level_str);
                }
                hero_c.sync(&state, Some(&level_str));
            })
        };

        let cookie_inner_w = Rc::downgrade(ctx.inner);
        let cookie_hyd = Rc::clone(&hyd);
        let cookie_sync = Rc::clone(&sync_after_manual);
        cookie_row.connect_selected_notify(move |row| {
            if cookie_hyd.get() {
                return;
            }
            if let Some(val) = COOKIE_VALUES.get(row.selected() as usize) {
                if let Some(inner) = cookie_inner_w.upgrade() {
                    let _ = inner.apply_setting("cookie_policy", val);
                }
                cookie_sync();
            }
        });

        for (key, row) in [
            ("shield_adblock", &sw_adblock),
            ("shield_https_only", &sw_https),
            ("shield_fingerprint", &sw_fp),
            ("shield_strict_fingerprint", &sw_strict_fp),
            ("shield_letterboxing", &sw_letterbox),
            ("shield_standardize_language", &sw_std_lang),
            ("shield_itp", &sw_itp),
            ("block_autoplay", &sw_autoplay),
            ("webrtc_protection", &sw_webrtc),
            ("enable_javascript", &sw_js),
        ] {
            let hyd_c = Rc::clone(&hyd);
            let inner_w = Rc::downgrade(ctx.inner);
            let sync_c = Rc::clone(&sync_after_manual);
            row.connect_active_notify(move |r| {
                if hyd_c.get() {
                    return;
                }
                if let Some(inner) = inner_w.upgrade() {
                    let _ = inner.apply_setting(key, if r.is_active() { "true" } else { "false" });
                }
                sync_c();
            });
        }
    }

    // Privacy slider selection -> apply preset atomically
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        let hyd = Rc::clone(&is_hydrating);
        let hero_c = Rc::clone(&hero);
        let sw_ad = sw_adblock.clone();
        let sw_ht = sw_https.clone();
        let sw_f = sw_fp.clone();
        let sw_sf = sw_strict_fp.clone();
        let sw_lb = sw_letterbox.clone();
        let sw_sl = sw_std_lang.clone();
        let sw_i = sw_itp.clone();
        let cookie_row_c = cookie_row.clone();
        let sw_au = sw_autoplay.clone();
        let sw_wr = sw_webrtc.clone();
        let sw_j = sw_js.clone();
        hero.connect_level_selected(move |level| {
            if hyd.get() {
                return;
            }
            let st = level.state();
            hyd.set(true);
            sw_ad.set_active(st.shield_adblock);
            sw_ht.set_active(st.shield_https_only);
            sw_f.set_active(st.shield_fingerprint);
            sw_sf.set_active(st.shield_strict_fingerprint);
            sw_lb.set_active(st.shield_letterboxing);
            sw_sl.set_active(st.shield_standardize_language);
            sw_i.set_active(st.shield_itp);
            let cookie_idx = COOKIE_VALUES
                .iter()
                .position(|&v| v == st.cookie_policy)
                .unwrap_or(0) as u32;
            cookie_row_c.set_selected(cookie_idx);
            sw_au.set_active(st.block_autoplay);
            sw_wr.set_active(st.webrtc_protection);
            sw_j.set_active(st.enable_javascript);
            hero_c.sync(&st, Some(level.as_str()));
            hyd.set(false);

            if let Some(inner) = inner_w.upgrade() {
                inner.apply_privacy_preset(level);
            }
            if let Some(win) = win_w.upgrade() {
                let msg =
                    tr("settings.privacy_level_toast").replace("{name}", tr(level.name_key()));
                win.show_toast(&msg);
            }
        });
    }

    // Filter list controls
    {
        let inner_w = Rc::downgrade(ctx.inner);
        update_lists_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            btn.set_label(tr("settings.filter_lists_updating_btn"));
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("update_adblock_lists", "true");
            }
        });
    }

    for (_, key, row) in &list_switches {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        let key_str = *key;
        row.connect_active_notify(move |r| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(key_str, if r.is_active() { "true" } else { "false" });
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        sw_auto_update.connect_active_notify(move |r| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "adblock_auto_update",
                    if r.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    // Add site exception
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        exc_entry_row.connect_apply(move |row| {
            let domain = row.text().trim().to_string();
            if domain.is_empty() {
                return;
            }
            let Some(inner) = inner_w.upgrade() else {
                return;
            };
            match inner.set_site_privacy_exception_direct(&domain, true, true) {
                Ok(()) => {
                    row.remove_css_class("error");
                    row.set_text("");
                    if let Some(win) = win_w.upgrade() {
                        let msg =
                            tr("settings.site_exception_added_toast").replace("{domain}", &domain);
                        win.show_toast(&msg);
                    }
                }
                Err(err) => {
                    row.add_css_class("error");
                    if let Some(win) = win_w.upgrade() {
                        win.show_toast(&err);
                    }
                }
            }
        });
    }

    // Clear data handlers
    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clear_history_btn.connect_clicked(move |_| {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let inner_w2 = inner_w.clone();
            let win_w2 = Rc::downgrade(&win);
            confirm_destructive(
                win.dialog(),
                tr("settings.clear_history_title"),
                tr("settings.confirm_clear_history"),
                tr("settings.clear_history_btn"),
                move || {
                    if let Some(inner) = inner_w2.upgrade() {
                        let _ = inner.apply_setting("clear_history", "true");
                    }
                    if let Some(win2) = win_w2.upgrade() {
                        win2.show_toast(tr("settings.toast_history_cleared"));
                    }
                },
            );
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clear_site_data_btn.connect_clicked(move |_| {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let inner_w2 = inner_w.clone();
            let win_w2 = Rc::downgrade(&win);
            confirm_destructive(
                win.dialog(),
                tr("settings.clear_site_data_title"),
                tr("settings.confirm_clear_site_data"),
                tr("settings.clear_site_data_btn"),
                move || {
                    if let Some(inner) = inner_w2.upgrade() {
                        let _ = inner.apply_setting("clear_site_data", "true");
                    }
                    if let Some(win2) = win_w2.upgrade() {
                        win2.show_toast(tr("settings.toast_site_data_cleared"));
                    }
                },
            );
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clear_cache_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("clear_cache", "true");
            }
            if let Some(win) = win_w.upgrade() {
                win.show_toast(tr("settings.toast_cache_cleared"));
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clear_stats_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("clear_tracker_stats", "true");
            }
            if let Some(win) = win_w.upgrade() {
                win.show_toast(tr("settings.toast_trackers_cleared"));
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clear_perms_btn.connect_clicked(move |_| {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let inner_w2 = inner_w.clone();
            let win_w2 = Rc::downgrade(&win);
            confirm_destructive(
                win.dialog(),
                tr("settings.clear_permissions_title"),
                tr("settings.confirm_clear_permissions"),
                tr("settings.clear_permissions_btn"),
                move || {
                    if let Some(inner) = inner_w2.upgrade() {
                        let _ = inner.apply_setting("clear_site_permissions", "true");
                    }
                    if let Some(win2) = win_w2.upgrade() {
                        win2.show_toast(tr("settings.toast_permissions_cleared"));
                    }
                },
            );
        });
    }

    let inner_w_exc = Rc::downgrade(ctx.inner);
    let exc_rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::new(RefCell::new(Vec::new()));
    let exc_rows_h = Rc::clone(&exc_rows);
    let last_exceptions: Rc<RefCell<Option<Vec<SiteExceptionItem>>>> = Rc::new(RefCell::new(None));
    let last_exceptions_h = Rc::clone(&last_exceptions);
    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        let p = snap.privacy_state();
        sw_adblock.set_active(p.shield_adblock);
        sw_https.set_active(p.shield_https_only);
        sw_fp.set_active(p.shield_fingerprint);
        sw_strict_fp.set_active(p.shield_strict_fingerprint);
        sw_letterbox.set_active(p.shield_letterboxing);
        sw_std_lang.set_active(p.shield_standardize_language);
        sw_itp.set_active(p.shield_itp);
        let cookie_idx = COOKIE_VALUES
            .iter()
            .position(|&v| v == p.cookie_policy)
            .unwrap_or(0) as u32;
        cookie_row.set_selected(cookie_idx);
        sw_autoplay.set_active(p.block_autoplay);
        sw_webrtc.set_active(p.webrtc_protection);
        sw_js.set_active(p.enable_javascript);
        hero.sync(&p, snap.settings.get("privacy_level").map(String::as_str));

        if snap.adblock.updating {
            filters_count_label.set_text(tr("settings.filter_lists_updating_btn"));
        } else if snap.adblock.rule_count > 0 {
            filters_count_label.set_text(&snap.adblock.rule_count.to_string());
        } else {
            filters_count_label.set_text("");
        }

        if snap.adblock.rule_count > 0 {
            let rules_msg = tr("settings.filter_lists_status_rules")
                .replace("{count}", &snap.adblock.rule_count.to_string());
            filter_status_row.set_subtitle(&rules_msg);
        } else {
            filter_status_row.set_subtitle(tr("settings.filter_lists_desc"));
        }
        update_lists_btn.set_sensitive(!snap.adblock.updating);
        update_lists_btn.set_label(if snap.adblock.updating {
            tr("settings.filter_lists_updating_btn")
        } else {
            tr("settings.filter_lists_update_btn")
        });

        for (id, key, row) in &list_switches {
            let enabled = snap
                .settings
                .get(*key)
                .map(|v| v != "false")
                .unwrap_or_else(|| snap.adblock.active_lists.iter().any(|a| a == id));
            row.set_active(enabled);
        }
        sw_auto_update.set_active(snap.bool_or("adblock_auto_update", false));

        let p_mode = snap
            .settings
            .get("proxy_mode")
            .map(String::as_str)
            .unwrap_or("default");
        let p_idx = PROXY_MODES.iter().position(|m| *m == p_mode).unwrap_or(0);
        proxy_mode_row.set_selected(p_idx as u32);
        proxy_url_row.set_visible(p_mode == "custom");
        let p_url = snap
            .settings
            .get("proxy_url")
            .map(String::as_str)
            .unwrap_or("");
        if proxy_url_row.text().as_str() != p_url {
            proxy_url_row.set_text(p_url);
        }
        sw_disable_jit.set_active(snap.bool_or("disable_jit", false));

        if snap.site_exceptions.is_empty() {
            exceptions_count_label.set_text("0");
        } else {
            exceptions_count_label.set_text(&snap.site_exceptions.len().to_string());
        }
        if last_exceptions_h.borrow().as_deref() != Some(snap.site_exceptions.as_slice()) {
            rebuild_site_exceptions(
                &exc_items_group,
                &exc_rows_h,
                &snap.site_exceptions,
                &inner_w_exc,
            );
            *last_exceptions_h.borrow_mut() = Some(snap.site_exceptions.clone());
        }

        is_hydrating.set(false);
    }));

    page
}

fn make_switch(title_key: &str, desc_key: &str) -> adw::SwitchRow {
    let row = adw::SwitchRow::new();
    row.set_use_markup(false);
    row.set_title(tr(title_key));
    row.set_subtitle(tr(desc_key));
    row
}

fn make_action_button_row(
    title_key: &str,
    desc_key: &str,
    btn_key: &str,
    destructive: bool,
) -> (adw::ActionRow, Button) {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(tr(title_key));
    row.set_subtitle(tr(desc_key));
    let btn = Button::with_label(tr(btn_key));
    btn.set_valign(Align::Center);
    if destructive {
        btn.add_css_class("destructive-action");
    }
    row.add_suffix(&btn);
    (row, btn)
}

fn rebuild_site_exceptions(
    group: &adw::PreferencesGroup,
    prev_rows: &RefCell<Vec<adw::ActionRow>>,
    exceptions: &[SiteExceptionItem],
    inner_w: &Weak<Inner>,
) {
    for old in prev_rows.borrow_mut().drain(..) {
        group.remove(&old);
    }

    if exceptions.is_empty() {
        let empty_row = adw::ActionRow::new();
        empty_row.set_use_markup(false);
        empty_row.set_subtitle(tr("settings.site_exceptions_empty"));
        group.add(&empty_row);
        prev_rows.borrow_mut().push(empty_row);
        return;
    }

    for item in exceptions {
        let row = adw::ActionRow::new();
        row.set_use_markup(false);
        row.set_title(&item.domain);

        let ctrl_box = GtkBox::new(Orientation::Horizontal, 8);
        ctrl_box.set_valign(Align::Center);

        let ad_cb = CheckButton::with_label("AdBlock");
        ad_cb.set_tooltip_text(Some(tr("settings.site_exceptions_adblock_label")));
        ad_cb.set_active(item.disable_adblock);

        let fp_cb = CheckButton::with_label("Fingerprint");
        fp_cb.set_tooltip_text(Some(tr("settings.site_exceptions_fp_label")));
        fp_cb.set_active(item.disable_fingerprint);

        let remove_btn = Button::from_icon_name("user-trash-symbolic");
        remove_btn.set_tooltip_text(Some(tr("settings.site_exceptions_remove_btn")));
        remove_btn.add_css_class("flat");

        {
            let dom = item.domain.clone();
            let fp_c = fp_cb.clone();
            let iw = inner_w.clone();
            ad_cb.connect_toggled(move |cb| {
                if let Some(inner) = iw.upgrade() {
                    let _ = inner.set_site_privacy_exception_direct(
                        &dom,
                        cb.is_active(),
                        fp_c.is_active(),
                    );
                }
            });
        }
        {
            let dom = item.domain.clone();
            let ad_c = ad_cb.clone();
            let iw = inner_w.clone();
            fp_cb.connect_toggled(move |cb| {
                if let Some(inner) = iw.upgrade() {
                    let _ = inner.set_site_privacy_exception_direct(
                        &dom,
                        ad_c.is_active(),
                        cb.is_active(),
                    );
                }
            });
        }
        {
            let dom = item.domain.clone();
            let iw = inner_w.clone();
            remove_btn.connect_clicked(move |_| {
                if let Some(inner) = iw.upgrade() {
                    let _ = inner.set_site_privacy_exception_direct(&dom, false, false);
                }
            });
        }

        ctrl_box.append(&ad_cb);
        ctrl_box.append(&fp_cb);
        ctrl_box.append(&remove_btn);
        row.add_suffix(&ctrl_box);
        group.add(&row);
        prev_rows.borrow_mut().push(row);
    }
}
