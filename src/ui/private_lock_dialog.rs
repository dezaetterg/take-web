use gtk4::prelude::*;
use gtk4::{gio, glib, Box as GtkBox, Label, Orientation, PasswordEntry, Widget};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::rc::Rc;

use crate::privacy::session_guard::PrivateSessionGuard;

pub fn show_setup_password_dialog<F, G>(
    parent: &impl IsA<Widget>,
    guard: Rc<PrivateSessionGuard>,
    on_set_done: F,
    on_skip: G,
) where
    F: Fn() + 'static,
    G: Fn() + 'static,
{
    let dialog = adw::AlertDialog::new(
        Some(crate::i18n::tr("private_lock.dialog_title")),
        Some(crate::i18n::tr("private_lock.dialog_message")),
    );
    dialog.add_css_class("take-password-dialog");
    if parent.has_css_class("light-mode") || !adw::StyleManager::default().is_dark() {
        dialog.add_css_class("light-mode");
    }

    let form = GtkBox::new(Orientation::Vertical, 8);
    let entry = PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text(crate::i18n::tr("private_lock.password_optional"))
        .activates_default(true)
        .build();
    form.append(&entry);

    dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
    dialog.add_response("skip", crate::i18n::tr("private_lock.skip"));
    dialog.add_response("set", crate::i18n::tr("private_lock.set_password"));
    dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("set"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&form));

    let on_set_done = Rc::new(on_set_done);
    let on_skip = Rc::new(on_skip);

    dialog.connect_response(None, move |_, response| match response {
        "set" => {
            if guard.is_in_flight() {
                return;
            }
            let password = entry.text().to_string();
            entry.set_text("");
            if password.trim().is_empty() {
                on_skip();
                return;
            }
            let Some(gen_id) = guard.begin_password_setup() else {
                return;
            };
            let guard_clone = Rc::clone(&guard);
            let done_clone = Rc::clone(&on_set_done);
            glib::spawn_future_local(async move {
                let res = gio::spawn_blocking(move || {
                    PrivateSessionGuard::derive_password_material(password)
                })
                .await;
                let material = res.ok().flatten();
                if guard_clone.finish_password_setup(gen_id, material) {
                    done_clone();
                }
            });
        }
        "skip" => {
            entry.set_text("");
            on_skip();
        }
        _ => {
            entry.set_text("");
        }
    });

    dialog.present(Some(parent));
}

pub fn show_unlock_password_dialog<U, W>(
    parent: &impl IsA<Widget>,
    guard: Rc<PrivateSessionGuard>,
    on_unlock: U,
    on_wipe: W,
) where
    U: Fn() + 'static,
    W: Fn() + 'static,
{
    show_unlock_password_dialog_internal(parent, guard, Rc::new(on_unlock), Rc::new(on_wipe), None);
}

fn show_unlock_password_dialog_internal(
    parent: &impl IsA<Widget>,
    guard: Rc<PrivateSessionGuard>,
    on_unlock: Rc<dyn Fn()>,
    on_wipe: Rc<dyn Fn()>,
    error_msg: Option<&str>,
) {
    let dialog = adw::AlertDialog::new(
        Some(crate::i18n::tr("private_lock.unlock_title")),
        Some(crate::i18n::tr("private_lock.unlock_message")),
    );
    dialog.add_css_class("take-password-dialog");
    if parent.has_css_class("light-mode") || !adw::StyleManager::default().is_dark() {
        dialog.add_css_class("light-mode");
    }

    let form = GtkBox::new(Orientation::Vertical, 8);
    let entry = PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text(crate::i18n::tr("private_lock.password_required"))
        .activates_default(true)
        .build();
    form.append(&entry);

    if let Some(msg) = error_msg {
        let err_label = Label::new(Some(msg));
        err_label.add_css_class("error");
        form.append(&err_label);
    }

    dialog.add_response("cancel", crate::i18n::tr("private_lock.cancel"));
    dialog.add_response("wipe", crate::i18n::tr("private_lock.forgot_password"));
    dialog.set_response_appearance("wipe", adw::ResponseAppearance::Destructive);
    dialog.add_response("unlock", crate::i18n::tr("private_lock.unlock"));
    dialog.set_response_appearance("unlock", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("unlock"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&form));

    let parent_clone = parent.clone();
    dialog.connect_response(None, move |_, response| match response {
        "unlock" => {
            let password = entry.text().to_string();
            entry.set_text("");
            match guard.begin_password_check() {
                Ok(None) => {
                    on_unlock();
                }
                Ok(Some(ch)) => {
                    let guard_clone = Rc::clone(&guard);
                    let p = parent_clone.clone();
                    let u = Rc::clone(&on_unlock);
                    let w = Rc::clone(&on_wipe);
                    glib::spawn_future_local(async move {
                        let ok = gio::spawn_blocking(move || {
                            PrivateSessionGuard::verify_password_material(
                                password,
                                ch.salt,
                                ch.expected_hash,
                            )
                        })
                        .await
                        .unwrap_or(false);
                        if guard_clone.finish_password_check(ch.generation, ok) {
                            u();
                        } else if guard_clone.has_password() && guard_clone.is_locked() {
                            show_unlock_password_dialog_internal(
                                &p,
                                guard_clone,
                                u,
                                w,
                                Some(crate::i18n::tr("private_lock.wrong_password_desc")),
                            );
                        }
                    });
                }
                Err(()) => {
                    if guard.is_in_flight() {
                        return;
                    }
                    let p = parent_clone.clone();
                    let g = Rc::clone(&guard);
                    let u = Rc::clone(&on_unlock);
                    let w = Rc::clone(&on_wipe);
                    glib::idle_add_local_once(move || {
                        show_unlock_password_dialog_internal(
                            &p,
                            g,
                            u,
                            w,
                            Some(crate::i18n::tr("private_lock.wrong_password_desc")),
                        );
                    });
                }
            }
        }
        "wipe" => {
            entry.set_text("");
            on_wipe();
        }
        _ => {
            entry.set_text("");
        }
    });

    dialog.present(Some(parent));
}
