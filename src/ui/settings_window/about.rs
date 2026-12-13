use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::make_group;
use super::state::{SettingsSection, SettingsSnapshot};
use super::SectionBuildContext;
use crate::i18n::tr;

const TAKEWEB_LOGO_PNG: &[u8] = include_bytes!("../../../resources/icons/takeweb.png");

pub(super) fn build(sec_box: &GtkBox, ctx: &mut SectionBuildContext<'_>) {
    let sec = SettingsSection::About;

    // Hero card with static TakeWeb logo
    let hero_card = GtkBox::new(Orientation::Vertical, 14);
    hero_card.add_css_class("take-about-hero");

    let hero_top = GtkBox::new(Orientation::Horizontal, 16);
    hero_top.set_valign(Align::Center);

    let logo_img = if let Ok(texture) =
        gtk4::gdk::Texture::from_bytes(&glib::Bytes::from_static(TAKEWEB_LOGO_PNG))
    {
        Image::from_paintable(Some(&texture))
    } else {
        Image::from_icon_name("web-browser-symbolic")
    };
    logo_img.set_pixel_size(64);
    logo_img.set_valign(Align::Center);

    let hero_text = GtkBox::new(Orientation::Vertical, 4);
    hero_text.set_hexpand(true);
    let title = Label::new(Some("TakeWeb"));
    title.set_xalign(0.0);
    title.add_css_class("title-2");

    let version_text = format!(
        "{} {} Beta (64-bit Linux)",
        tr("settings.about_version"),
        env!("CARGO_PKG_VERSION")
    );
    let version = Label::new(Some(&version_text));
    version.set_xalign(0.0);
    version.add_css_class("dim-label");
    version.add_css_class("take-tabular");

    let tagline = Label::new(Some(tr("settings.about_description")));
    tagline.set_xalign(0.0);
    tagline.set_wrap(true);
    tagline.add_css_class("caption");

    hero_text.append(&title);
    hero_text.append(&version);
    hero_text.append(&tagline);

    hero_top.append(&logo_img);
    hero_top.append(&hero_text);
    hero_card.append(&hero_top);

    // Conditional update banner
    let update_banner = GtkBox::new(Orientation::Horizontal, 12);
    update_banner.add_css_class("take-update-banner");
    update_banner.set_visible(false);
    let update_label = Label::new(Some(tr("settings.about_update_available")));
    update_label.set_xalign(0.0);
    update_label.set_hexpand(true);
    update_label.set_wrap(true);
    let download_btn = Button::with_label(tr("settings.about_update_download"));
    download_btn.add_css_class("suggested-action");
    download_btn.set_valign(Align::Center);
    update_banner.append(&update_label);
    update_banner.append(&download_btn);
    hero_card.append(&update_banner);

    // Actions row
    let actions_box = GtkBox::new(Orientation::Horizontal, 8);
    actions_box.set_margin_top(4);
    let check_updates_btn = Button::with_label(tr("settings.about_check_updates_btn"));
    let repo_btn = Button::with_label(tr("settings.about_repo_btn"));
    let startpage_btn = Button::with_label(tr("settings.about_startpage_btn"));
    startpage_btn.add_css_class("suggested-action");
    let welcome_btn = Button::with_label(tr("settings.about_rerun_welcome_btn"));

    actions_box.append(&check_updates_btn);
    actions_box.append(&repo_btn);
    actions_box.append(&startpage_btn);
    actions_box.append(&welcome_btn);
    hero_card.append(&actions_box);

    sec_box.append(&hero_card);

    // Tech specs group
    let info_group = make_group("");

    let license_row = adw::ActionRow::new();
    license_row.set_title(tr("settings.about_license_label"));
    license_row.set_subtitle(tr("settings.about_license_val"));

    let shield_row = adw::ActionRow::new();
    shield_row.set_title(tr("settings.about_shield_label"));
    shield_row.set_subtitle(tr("settings.about_shield_val"));

    let cache_row = adw::ActionRow::new();
    cache_row.set_title(tr("settings.about_cache_label"));
    cache_row.set_subtitle(tr("settings.about_cache_val"));
    let clean_cache_btn = Button::with_label(tr("settings.about_cache_clean"));
    clean_cache_btn.set_valign(Align::Center);
    cache_row.add_suffix(&clean_cache_btn);

    let memory_row = adw::ActionRow::new();
    memory_row.set_title(tr("settings.about_memory_label"));
    memory_row.set_subtitle(tr("settings.about_memory_val"));

    for (row, t, d) in [
        (
            &license_row,
            tr("settings.about_license_label"),
            tr("settings.about_license_val"),
        ),
        (
            &shield_row,
            tr("settings.about_shield_label"),
            tr("settings.about_shield_val"),
        ),
        (
            &cache_row,
            tr("settings.about_cache_label"),
            tr("settings.about_cache_val"),
        ),
        (
            &memory_row,
            tr("settings.about_memory_label"),
            tr("settings.about_memory_val"),
        ),
    ] {
        info_group.add(row);
        ctx.search
            .register_row(sec, &info_group, row, &[t, d], None);
    }
    sec_box.append(&info_group);

    ctx.search.register_row(
        sec,
        &hero_card,
        &hero_top,
        &[
            "TakeWeb",
            &version_text,
            tr("settings.about_description"),
            tr("settings.about_check_updates_btn"),
            tr("settings.about_repo_btn"),
            tr("settings.about_rerun_welcome_btn"),
        ],
        None,
    );

    // Events
    let latest_release_url = Rc::new(RefCell::new(
        "https://github.com/dezaetterg/take-web/releases/latest".to_string(),
    ));

    {
        let inner_w = Rc::downgrade(ctx.inner);
        check_updates_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("check_updates", "true");
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let url_ref = Rc::clone(&latest_release_url);
        download_btn.connect_clicked(move |_| {
            let url = url_ref.borrow().clone();
            if crate::storage::BrowserDatabase::validate_http_url(&url).is_some() {
                if let Some(inner) = inner_w.upgrade() {
                    inner.open_tab(&url, None, true);
                    inner.window.present();
                }
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        repo_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("https://github.com/dezaetterg/take-web", None, true);
                inner.window.present();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        startpage_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("take://start/", None, true);
                inner.window.present();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        welcome_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("take://welcome/", None, true);
                inner.window.present();
            }
            if let Some(win) = win_w.upgrade() {
                win.gtk_window().close();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        clean_cache_btn.connect_clicked(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                let _ = inner.apply_setting("clear_cache", "true");
            }
            if let Some(win) = win_w.upgrade() {
                win.show_toast(tr("settings.toast_cache_cleared"));
            }
        });
    }

    // Hydrator
    let url_ref_h = Rc::clone(&latest_release_url);
    ctx.hydrators.push(Box::new(move |snap: &SettingsSnapshot| {
        if let Some(ref info) = snap.update_available {
            update_label.set_text(&format!(
                "{} ({})",
                tr("settings.about_update_available"),
                info.tag_name
            ));
            *url_ref_h.borrow_mut() = info.release_url.clone();
            update_banner.set_visible(true);
        } else {
            update_banner.set_visible(false);
        }
    }));
}
