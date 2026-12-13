use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;

use super::controls::{make_group, make_nav_row, make_subpage};
use super::state::SettingsSnapshot;
use super::SectionBuildContext;
use crate::i18n::tr;

const TAKEWEB_LOGO_PNG: &[u8] = include_bytes!("../../../resources/icons/takeweb_256.png");

pub(super) fn build_group(
    ctx: &mut SectionBuildContext<'_>,
) -> (adw::PreferencesGroup, adw::NavigationPage) {
    let about_group = make_group("");
    let version_short = format!("{} Beta", env!("CARGO_PKG_VERSION"));
    let (nav_row, nav_badge) = make_nav_row(tr("settings.nav_about"), &version_short);
    about_group.add(&nav_row);

    // Subpage: About TakeWeb
    let page = adw::PreferencesPage::new();

    let hero_group = make_group("");
    let hero_row = adw::PreferencesRow::new();
    hero_row.set_activatable(false);

    let hero_box = GtkBox::new(Orientation::Vertical, 12);
    hero_box.add_css_class("take-about-hero");

    let hero_top = GtkBox::new(Orientation::Horizontal, 14);
    hero_top.set_valign(Align::Center);

    let logo_img = if let Ok(texture) =
        gtk4::gdk::Texture::from_bytes(&glib::Bytes::from_static(TAKEWEB_LOGO_PNG))
    {
        Image::from_paintable(Some(&texture))
    } else {
        Image::from_icon_name("web-browser-symbolic")
    };
    logo_img.set_pixel_size(56);
    logo_img.set_valign(Align::Center);

    let hero_text = GtkBox::new(Orientation::Vertical, 3);
    hero_text.set_hexpand(true);
    let title = Label::new(Some("TakeWeb"));
    title.set_xalign(0.0);
    title.add_css_class("title-3");

    let version_text = format!(
        "{} {} Beta (64-bit Linux)",
        tr("settings.about_version"),
        env!("CARGO_PKG_VERSION")
    );
    let version = Label::new(Some(&version_text));
    version.set_xalign(0.0);
    version.add_css_class("dim-label");
    version.add_css_class("caption");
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
    hero_box.append(&hero_top);

    // Conditional update banner
    let update_banner = GtkBox::new(Orientation::Horizontal, 10);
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
    hero_box.append(&update_banner);

    hero_row.set_child(Some(&hero_box));
    hero_group.add(&hero_row);
    page.add(&hero_group);

    let info_group = make_group("");
    let license_row = adw::ActionRow::new();
    license_row.set_use_markup(false);
    license_row.set_title(tr("settings.about_license_label"));
    license_row.set_subtitle(tr("settings.about_license_val"));
    info_group.add(&license_row);

    let shield_row = adw::ActionRow::new();
    shield_row.set_use_markup(false);
    shield_row.set_title(tr("settings.about_shield_label"));
    shield_row.set_subtitle(tr("settings.about_shield_val"));
    info_group.add(&shield_row);

    let cache_row = adw::ActionRow::new();
    cache_row.set_use_markup(false);
    cache_row.set_title(tr("settings.about_cache_label"));
    cache_row.set_subtitle(tr("settings.about_cache_val"));
    let clean_cache_btn = Button::with_label(tr("settings.about_cache_clean"));
    clean_cache_btn.set_valign(Align::Center);
    cache_row.add_suffix(&clean_cache_btn);
    info_group.add(&cache_row);

    let memory_row = adw::ActionRow::new();
    memory_row.set_use_markup(false);
    memory_row.set_title(tr("settings.about_memory_label"));
    memory_row.set_subtitle(tr("settings.about_memory_val"));
    info_group.add(&memory_row);
    page.add(&info_group);

    let actions_group = make_group("");
    let check_updates_row = make_link_action_row(tr("settings.about_check_updates_btn"));
    let repo_row = make_link_action_row(tr("settings.about_repo_btn"));
    let startpage_row = make_link_action_row(tr("settings.about_startpage_btn"));
    let welcome_row = make_link_action_row(tr("settings.about_rerun_welcome_btn"));
    actions_group.add(&check_updates_row);
    actions_group.add(&repo_row);
    actions_group.add(&startpage_row);
    actions_group.add(&welcome_row);
    page.add(&actions_group);

    let subpage = make_subpage(tr("settings.section_about"), &page);

    {
        let win_w = ctx.win_weak.clone();
        let sub_c = subpage.clone();
        nav_row.connect_activated(move |_| {
            if let Some(win) = win_w.upgrade() {
                win.push_subpage(&sub_c);
            }
        });
    }

    let latest_release_url = Rc::new(RefCell::new(
        "https://github.com/dezaetterg/take-web/releases/latest".to_string(),
    ));

    {
        let inner_w = Rc::downgrade(ctx.inner);
        check_updates_row.connect_activated(move |_| {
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
        let win_w = ctx.win_weak.clone();
        repo_row.connect_activated(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("https://github.com/dezaetterg/take-web", None, true);
                inner.window.present();
            }
            if let Some(win) = win_w.upgrade() {
                win.close();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        startpage_row.connect_activated(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("take://start/", None, true);
                inner.window.present();
            }
            if let Some(win) = win_w.upgrade() {
                win.close();
            }
        });
    }

    {
        let inner_w = Rc::downgrade(ctx.inner);
        let win_w = ctx.win_weak.clone();
        welcome_row.connect_activated(move |_| {
            if let Some(inner) = inner_w.upgrade() {
                inner.open_tab("take://welcome/", None, true);
                inner.window.present();
            }
            if let Some(win) = win_w.upgrade() {
                win.close();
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
            nav_badge.set_text(&info.tag_name);
        } else {
            update_banner.set_visible(false);
            nav_badge.set_text("");
        }
    }));

    (about_group, subpage)
}

fn make_link_action_row(title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_activatable(true);
    let arrow = Image::from_icon_name("go-next-symbolic");
    arrow.add_css_class("dim-label");
    row.add_suffix(&arrow);
    row
}
