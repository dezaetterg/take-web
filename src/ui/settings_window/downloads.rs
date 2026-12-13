use std::cell::Cell;
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, ListBox, Orientation, SelectionMode};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{confirm_destructive, make_group};
use super::state::{BergamotModelItem, SettingsSection, SettingsSnapshot};
use super::{SectionBuildContext, SettingsWindow};
use crate::i18n::tr;
use crate::ui::window::Inner;

pub(super) fn build(sec_box: &GtkBox, ctx: &mut SectionBuildContext<'_>) {
    let sec = SettingsSection::Downloads;
    let is_hydrating = Rc::new(Cell::new(false));

    // Downloads group
    let dl_group = make_group(tr("settings.section_downloads"));

    let dir_row = adw::ActionRow::new();
    dir_row.set_title(tr("settings.download_dir_title"));
    dir_row.set_subtitle("~/Downloads");
    let choose_dir_btn = Button::with_label(tr("settings.choose_download_dir_btn"));
    choose_dir_btn.set_valign(Align::Center);
    dir_row.add_suffix(&choose_dir_btn);
    dl_group.add(&dir_row);

    let ask_row = adw::SwitchRow::new();
    ask_row.set_title(tr("settings.ask_download_title"));
    ask_row.set_subtitle(tr("settings.ask_download_desc"));
    dl_group.add(&ask_row);

    sec_box.append(&dl_group);

    // Offline Bergamot models group
    let bergamot_group = make_group(tr("settings.bergamot_card_title"));
    let bergamot_summary_row = adw::ActionRow::new();
    bergamot_summary_row.set_title("Mozilla Bergamot");
    bergamot_summary_row.add_css_class("take-tabular");
    let delete_all_btn = Button::with_label(tr("settings.bergamot_delete_all_btn"));
    delete_all_btn.set_valign(Align::Center);
    delete_all_btn.add_css_class("destructive-action");
    bergamot_summary_row.add_suffix(&delete_all_btn);
    bergamot_group.add(&bergamot_summary_row);

    let models_list = ListBox::new();
    models_list.set_selection_mode(SelectionMode::None);
    models_list.add_css_class("boxed-list");
    models_list.set_margin_top(6);

    let bergamot_wrap = GtkBox::new(Orientation::Vertical, 4);
    bergamot_wrap.append(&bergamot_group);
    bergamot_wrap.append(&models_list);
    sec_box.append(&bergamot_wrap);

    for (grp, row, texts) in [
        (
            dl_group.upcast_ref::<gtk4::Widget>(),
            dir_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.download_dir_title"),
                tr("settings.download_dir_desc"),
                tr("settings.choose_download_dir_btn"),
            ],
        ),
        (
            dl_group.upcast_ref::<gtk4::Widget>(),
            ask_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.ask_download_title"),
                tr("settings.ask_download_desc"),
            ],
        ),
        (
            bergamot_wrap.upcast_ref::<gtk4::Widget>(),
            bergamot_summary_row.upcast_ref::<gtk4::Widget>(),
            vec![
                tr("settings.bergamot_card_title"),
                "Mozilla Bergamot",
                tr("settings.bergamot_delete_all_btn"),
            ],
        ),
    ] {
        ctx.search.register_row(sec, grp, row, &texts, None);
    }

    // Events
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
                win.gtk_window(),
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

    // Hydrator
    let inner_w_models = Rc::downgrade(ctx.inner);
    let win_w_models = ctx.win_weak.clone();
    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        is_hydrating.set(true);

        dir_row.set_subtitle(&snap.download_dir);
        ask_row.set_active(snap.bool_or("ask_download_location", false));

        let summary_text = format!(
            "{}{}",
            tr("settings.bergamot_desc_prefix"),
            snap.bergamot_total_size
        );
        bergamot_summary_row.set_subtitle(&summary_text);
        delete_all_btn.set_sensitive(!snap.bergamot_models.is_empty());

        rebuild_bergamot_models(
            &models_list,
            &snap.bergamot_models,
            &inner_w_models,
            &win_w_models,
        );

        is_hydrating.set(false);
    }));
}

fn rebuild_bergamot_models(
    list_box: &ListBox,
    models: &[BergamotModelItem],
    inner_w: &Weak<Inner>,
    win_w: &Weak<SettingsWindow>,
) {
    while let Some(child) = list_box.first_child() {
        list_box.remove(&child);
    }

    if models.is_empty() {
        let empty_row = adw::ActionRow::new();
        empty_row.set_subtitle(tr("settings.bergamot_empty"));
        list_box.append(&empty_row);
        return;
    }

    for item in models {
        let row = adw::ActionRow::new();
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
        list_box.append(&row);
    }
}
