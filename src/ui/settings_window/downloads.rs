use std::cell::Cell;
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{Align, Button};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{confirm_destructive, make_group, make_nav_row, make_subpage};
use super::state::{BergamotModelItem, SettingsSnapshot};
use super::{SectionBuildContext, SettingsWindow};
use crate::i18n::tr;
use crate::ui::window::Inner;

pub(super) fn build_group(ctx: &mut SectionBuildContext<'_>) -> adw::PreferencesGroup {
    let is_hydrating = Rc::new(Cell::new(false));

    let dl_group = make_group(tr("settings.section_downloads"));

    let dir_row = adw::ActionRow::new();
    dir_row.set_use_markup(false);
    dir_row.set_title(tr("settings.download_dir_title"));
    dir_row.set_subtitle("~/Downloads");
    let choose_dir_btn = Button::with_label(tr("settings.choose_download_dir_btn"));
    choose_dir_btn.set_valign(Align::Center);
    dir_row.add_suffix(&choose_dir_btn);
    dl_group.add(&dir_row);

    let ask_row = adw::SwitchRow::new();
    ask_row.set_use_markup(false);
    ask_row.set_title(tr("settings.ask_download_title"));
    ask_row.set_subtitle(tr("settings.ask_download_desc"));
    dl_group.add(&ask_row);

    let (bergamot_nav_row, bergamot_size_label) =
        make_nav_row("Mozilla Bergamot", tr("settings.bergamot_card_title"));
    dl_group.add(&bergamot_nav_row);

    // Subpage: Bergamot offline translation packs
    let sub_pref_page = adw::PreferencesPage::new();
    let summary_group = make_group(tr("settings.bergamot_card_title"));
    let bergamot_summary_row = adw::ActionRow::new();
    bergamot_summary_row.set_use_markup(false);
    bergamot_summary_row.set_title("Mozilla Bergamot");
    bergamot_summary_row.add_css_class("take-tabular");
    let delete_all_btn = Button::with_label(tr("settings.bergamot_delete_all_btn"));
    delete_all_btn.set_valign(Align::Center);
    delete_all_btn.add_css_class("destructive-action");
    bergamot_summary_row.add_suffix(&delete_all_btn);
    summary_group.add(&bergamot_summary_row);
    sub_pref_page.add(&summary_group);

    let models_group = make_group("");
    sub_pref_page.add(&models_group);

    let subpage = make_subpage(tr("settings.bergamot_card_title"), &sub_pref_page);

    {
        let win_w = ctx.win_weak.clone();
        let sub_c = subpage.clone();
        bergamot_nav_row.connect_activated(move |_| {
            if let Some(win) = win_w.upgrade() {
                win.push_subpage(&sub_c);
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        choose_dir_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_download_dir_picker();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let hyd = Rc::clone(&is_hydrating);
        ask_row.connect_active_notify(move |row| {
            if hyd.get() {
                return;
            }
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting(
                    "ask_download_location",
                    if row.is_active() { "true" } else { "false" },
                );
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        delete_all_btn.connect_clicked(move |_| {
            let Some(win) = win_w.upgrade() else {
                return;
            };
            let inner_w2 = inner_w.clone();
            let win_w2 = Rc::downgrade(&win);
            confirm_destructive(
                win.dialog(),
                tr("settings.bergamot_delete_all_btn"),
                tr("settings.confirm_delete_all_models"),
                tr("settings.bergamot_delete_all_btn"),
                move || {
                    if let Some(inner) = inner_w2.upgrade() {
                        let _ = inner.apply_setting("delete_all_bergamot_models", "true");
                    }
                    if let Some(win2) = win_w2.upgrade() {
                        win2.show_toast(tr("settings.toast_bergamot_all_deleted"));
                    }
                },
            );
        });
    }

    let inner_w_models = Rc::downgrade(ctx.inner);
    let win_w_models = ctx.win_weak.clone();
    let model_rows: Rc<std::cell::RefCell<Vec<adw::ActionRow>>> =
        Rc::new(std::cell::RefCell::new(Vec::new()));
    let model_rows_h = Rc::clone(&model_rows);
    let last_models: Rc<std::cell::RefCell<Option<Vec<BergamotModelItem>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let last_models_h = Rc::clone(&last_models);
    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        dir_row.set_subtitle(&snap.download_dir);
        ask_row.set_active(snap.bool_or("ask_download_location", false));
        bergamot_size_label.set_text(&snap.bergamot_total_size);

        let summary_text = format!(
            "{}{}",
            tr("settings.bergamot_desc_prefix"),
            snap.bergamot_total_size
        );
        bergamot_summary_row.set_subtitle(&summary_text);
        delete_all_btn.set_sensitive(!snap.bergamot_models.is_empty());

        if last_models_h.borrow().as_deref() != Some(snap.bergamot_models.as_slice()) {
            rebuild_bergamot_models(
                &models_group,
                &model_rows_h,
                &snap.bergamot_models,
                &inner_w_models,
                &win_w_models,
            );
            *last_models_h.borrow_mut() = Some(snap.bergamot_models.clone());
        }

        is_hydrating.set(false);
    }));

    dl_group
}

fn rebuild_bergamot_models(
    group: &adw::PreferencesGroup,
    prev_rows: &std::cell::RefCell<Vec<adw::ActionRow>>,
    models: &[BergamotModelItem],
    inner_w: &Weak<Inner>,
    win_w: &Weak<SettingsWindow>,
) {
    for old in prev_rows.borrow_mut().drain(..) {
        group.remove(&old);
    }

    if models.is_empty() {
        let empty_row = adw::ActionRow::new();
        empty_row.set_use_markup(false);
        empty_row.set_subtitle(tr("settings.bergamot_empty"));
        group.add(&empty_row);
        prev_rows.borrow_mut().push(empty_row);
        return;
    }

    for item in models {
        let row = adw::ActionRow::new();
        row.set_use_markup(false);
        let pair_upper = item.pair.to_uppercase();
        let name = tr("settings.bergamot_pack_name").replace("{pair}", &pair_upper);
        let desc = tr("settings.bergamot_pack_desc").replace("{size}", &item.size_formatted);
        row.set_title(&name);
        row.set_subtitle(&desc);
        row.add_css_class("take-tabular");

        let del_btn = Button::with_label(tr("settings.bergamot_delete_btn"));
        del_btn.set_valign(Align::Center);
        let pair = item.pair.clone();
        let iw = inner_w.clone();
        let ww = win_w.clone();
        del_btn.connect_clicked(move |_| {
            if let Some(inner) = iw.upgrade() {
                let _ = inner.apply_setting("delete_bergamot_model", &pair);
            }
            if let Some(win) = ww.upgrade() {
                let msg = tr("settings.toast_bergamot_model_deleted").replace("{pair}", &pair);
                win.show_toast(&msg);
            }
        });
        row.add_suffix(&del_btn);
        group.add(&row);
        prev_rows.borrow_mut().push(row);
    }
}
