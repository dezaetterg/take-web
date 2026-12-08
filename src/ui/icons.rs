//! Embedded icon theme ensuring 100% consistent, native GNOME-style symbolic icons
//! across all desktop environments (Sway, Hyprland, i3, KDE Plasma, XFCE, etc.)
//! and minimal Linux distributions without external icon dependencies.

use std::fs;
use std::path::PathBuf;

const TAKEWEB_INDEX_THEME: &str = r#"[Icon Theme]
Name=TakeWeb
Comment=TakeWeb Built-in Icon Theme
Inherits=Adwaita,hicolor
Directories=scalable/actions

[scalable/actions]
Size=16
Context=Actions
Type=Scalable
MinSize=8
MaxSize=512
"#;

static EMBEDDED_ICONS: &[(&str, &str)] = &[
    ("action-unavailable-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/action-unavailable-symbolic.svg")),
    ("application-x-executable-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/application-x-executable-symbolic.svg")),
    ("applications-internet-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/applications-internet-symbolic.svg")),
    ("audio-input-microphone-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/audio-input-microphone-symbolic.svg")),
    ("audio-volume-high-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/audio-volume-high-symbolic.svg")),
    ("audio-volume-muted-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/audio-volume-muted-symbolic.svg")),
    ("bookmark-new-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/bookmark-new-symbolic.svg")),
    ("camera-web-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/camera-web-symbolic.svg")),
    ("channel-insecure-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/channel-insecure-symbolic.svg")),
    ("channel-secure-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/channel-secure-symbolic.svg")),
    ("dialog-error-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/dialog-error-symbolic.svg")),
    ("dialog-question-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/dialog-question-symbolic.svg")),
    ("document-open-recent-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/document-open-recent-symbolic.svg")),
    ("document-open-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/document-open-symbolic.svg")),
    ("document-print-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/document-print-symbolic.svg")),
    ("drive-harddisk-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/drive-harddisk-symbolic.svg")),
    ("edit-delete-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/edit-delete-symbolic.svg")),
    ("edit-find-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/edit-find-symbolic.svg")),
    ("emblem-default-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/emblem-default-symbolic.svg")),
    ("emblem-ok-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/emblem-ok-symbolic.svg")),
    ("find-location-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/find-location-symbolic.svg")),
    ("folder-download-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/folder-download-symbolic.svg")),
    ("folder-open-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/folder-open-symbolic.svg")),
    ("folder-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/folder-symbolic.svg")),
    ("go-down-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/go-down-symbolic.svg")),
    ("go-home-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/go-home-symbolic.svg")),
    ("go-next-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/go-next-symbolic.svg")),
    ("go-previous-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/go-previous-symbolic.svg")),
    ("go-up-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/go-up-symbolic.svg")),
    ("help-about-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/help-about-symbolic.svg")),
    ("input-mouse-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/input-mouse-symbolic.svg")),
    ("list-add-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/list-add-symbolic.svg")),
    ("media-optical-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/media-optical-symbolic.svg")),
    ("network-server-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/network-server-symbolic.svg")),
    ("non-starred-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/non-starred-symbolic.svg")),
    ("object-select-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/object-select-symbolic.svg")),
    ("open-book-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/open-book-symbolic.svg")),
    ("open-menu-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/open-menu-symbolic.svg")),
    ("preferences-desktop-locale-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/preferences-desktop-locale-symbolic.svg")),
    ("preferences-system-notifications-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/preferences-system-notifications-symbolic.svg")),
    ("preferences-system-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/preferences-system-symbolic.svg")),
    ("process-stop-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/process-stop-symbolic.svg")),
    ("security-high-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/security-high-symbolic.svg")),
    ("sidebar-hide-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/sidebar-hide-symbolic.svg")),
    ("sidebar-show-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/sidebar-show-symbolic.svg")),
    ("starred-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/starred-symbolic.svg")),
    ("system-search-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/system-search-symbolic.svg")),
    ("tab-new-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/tab-new-symbolic.svg")),
    ("user-trash-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/user-trash-symbolic.svg")),
    ("view-conceal-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-conceal-symbolic.svg")),
    ("view-dual-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-dual-symbolic.svg")),
    ("view-fullscreen-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-fullscreen-symbolic.svg")),
    ("view-grid-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-grid-symbolic.svg")),
    ("view-list-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-list-symbolic.svg")),
    ("view-more-horizontal-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-more-horizontal-symbolic.svg")),
    ("view-paged-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-paged-symbolic.svg")),
    ("view-pin-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-pin-symbolic.svg")),
    ("view-refresh-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/view-refresh-symbolic.svg")),
    ("weather-clear-night-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/weather-clear-night-symbolic.svg")),
    ("weather-few-clouds-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/weather-few-clouds-symbolic.svg")),
    ("web-browser-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/web-browser-symbolic.svg")),
    ("window-close-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/window-close-symbolic.svg")),
    ("window-new-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/window-new-symbolic.svg")),
    ("zoom-in-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/zoom-in-symbolic.svg")),
    ("zoom-out-symbolic.svg", include_str!("../../resources/icons/TakeWeb/scalable/actions/zoom-out-symbolic.svg")),
];

fn icon_theme_stamp() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(&mut hash, TAKEWEB_INDEX_THEME.as_bytes());
    for (name, content) in EMBEDDED_ICONS {
        mix(&mut hash, name.as_bytes());
        mix(&mut hash, &[0]);
        mix(&mut hash, content.as_bytes());
        mix(&mut hash, &[0xff]);
    }
    format!(
        "{}:{}:{hash:016x}\n",
        env!("CARGO_PKG_VERSION"),
        EMBEDDED_ICONS.len()
    )
}

/// Ensures all 64 symbolic icons are extracted to the user data directory
/// if not already present, guaranteeing 100% standalone reliability on minimal systems.
pub fn ensure_icon_theme_extracted() -> PathBuf {
    let user_icons = glib::user_data_dir().join("takeweb/icons");
    let takeweb_theme = user_icons.join("TakeWeb");
    let actions_dir = takeweb_theme.join("scalable/actions");
    let index_path = takeweb_theme.join("index.theme");
    let stamp_path = takeweb_theme.join(".stamp");
    let expected_stamp = icon_theme_stamp();

    if fs::read_to_string(&stamp_path).ok().as_deref() == Some(expected_stamp.as_str())
        && index_path.is_file()
        && EMBEDDED_ICONS
            .first()
            .is_some_and(|(n, _)| actions_dir.join(n).is_file())
        && EMBEDDED_ICONS
            .last()
            .is_some_and(|(n, _)| actions_dir.join(n).is_file())
    {
        return user_icons;
    }

    let _ = fs::create_dir_all(&actions_dir);
    let _ = fs::write(&index_path, TAKEWEB_INDEX_THEME);

    for (name, content) in EMBEDDED_ICONS {
        let target = actions_dir.join(name);
        let needs_write = match fs::read_to_string(&target) {
            Ok(existing) => existing != *content,
            Err(_) => true,
        };
        if needs_write {
            let _ = fs::write(target, content);
        }
    }

    let _ = fs::write(&stamp_path, expected_stamp);
    user_icons
}

/// Configures the GTK4 IconTheme and process-local GtkSettings so that TakeWeb
/// displays identical, crisp GNOME-style symbolic icons on any Linux desktop or WM.
pub fn setup_icon_theme(display: &gtk4::gdk::Display) {
    let extracted_dir = ensure_icon_theme_extracted();
    let icon_theme = gtk4::IconTheme::for_display(display);

    // Register icon search paths in prioritized order:
    // 1. User data cache (extracted embedded icons)
    icon_theme.add_search_path(&extracted_dir);
    // 2. Local dev and relative directory
    icon_theme.add_search_path("resources/icons");
    // 3. System installed location
    icon_theme.add_search_path("/usr/share/takeweb/icons");
    icon_theme.add_search_path("/usr/share/icons");

    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            icon_theme.add_search_path(parent.join("resources/icons"));
            icon_theme.add_search_path(parent.join("../resources/icons"));
            icon_theme.add_search_path(parent.join("../../resources/icons"));
            icon_theme.add_search_path(parent.join("../share/takeweb/icons"));
            icon_theme.add_search_path(parent.join("../share/icons"));
        }
    }

    // Explicitly set the application icon theme to "TakeWeb" by default
    apply_icon_theme_mode(display, "takeweb");
}

/// Configures or resets the GTK icon theme name according to the selected mode.
/// In "takeweb" mode (default), enforces the built-in "TakeWeb" symbolic icons.
/// In "system" mode, resets the property so GTK uses the system-wide desktop icon theme.
pub fn apply_icon_theme_mode(display: &gtk4::gdk::Display, mode: &str) {
    let settings = gtk4::Settings::for_display(display);
    if mode == "system" {
        settings.reset_property("gtk-icon-theme-name");
    } else {
        settings.set_gtk_icon_theme_name(Some("TakeWeb"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_icons_count_and_content() {
        assert_eq!(
            EMBEDDED_ICONS.len(),
            65,
            "Must embed all 65 required symbolic icons"
        );
        for (name, svg) in EMBEDDED_ICONS {
            assert!(
                name.ends_with(".svg"),
                "Icon filename must end with .svg: {name}"
            );
            assert!(
                svg.contains("<svg"),
                "Icon content must contain <svg tag: {name}"
            );
            assert!(
                svg.contains("</svg>"),
                "Icon content must contain </svg> closing tag: {name}"
            );
        }
    }

    #[test]
    fn test_ensure_icon_theme_extracted() {
        let path = ensure_icon_theme_extracted();
        let actions = path.join("TakeWeb/scalable/actions");
        assert!(actions.exists());
        assert!(path.join("TakeWeb/index.theme").exists());
        assert!(actions.join("sidebar-hide-symbolic.svg").exists());
        assert!(actions.join("sidebar-show-symbolic.svg").exists());
        assert!(actions.join("open-book-symbolic.svg").exists());
        assert!(path.join("TakeWeb/.stamp").exists());
        let second = ensure_icon_theme_extracted();
        assert_eq!(second, path);
    }
}
