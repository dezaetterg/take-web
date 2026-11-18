use std::rc::Rc;
use gtk4::glib;
use webkit6::prelude::*;

use super::super::Inner;

impl Inner {
    pub(crate) fn install_current_page_as_pwa(self: &Rc<Self>) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        let url = tab.logical_url();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            self.toast(crate::i18n::tr("pwa_install_invalid_url"));
            return;
        }

        let parsed_url = match url::Url::parse(&url) {
            Ok(u) => u,
            Err(_) => {
                self.toast(crate::i18n::tr("pwa_install_invalid_url"));
                return;
            }
        };

        let host = parsed_url.host_str().unwrap_or("app").to_string();
        let domain_clean = host.trim_start_matches("www.");
        let page_title = tab
            .view()
            .and_then(|v| v.title())
            .map(|t| t.to_string())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| domain_clean.to_string());

        let slug: String = domain_clean
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let app_id = format!("takeweb-app-{}", slug);

        // Save favicon if available to ~/.local/share/icons/<app_id>.png
        let icons_dir = glib::user_data_dir().join("icons");
        let _ = std::fs::create_dir_all(&icons_dir);
        let icon_path = icons_dir.join(format!("{app_id}.png"));

        let mut icon_saved = false;
        if let Some(texture) = tab.view().and_then(|v| v.favicon()) {
            if texture.save_to_png(&icon_path).is_ok() {
                icon_saved = true;
            }
        }
        if !icon_saved {
            let cached_fav = glib::user_data_dir()
                .join("takeweb")
                .join("favicons")
                .join(format!("{domain_clean}.png"));
            if cached_fav.exists() {
                let _ = std::fs::copy(&cached_fav, &icon_path);
                icon_saved = true;
            }
        }
        if !icon_saved {
            let fallback = std::path::PathBuf::from("/usr/share/takeweb/icons/takeweb.png");
            if fallback.exists() {
                let _ = std::fs::copy(&fallback, &icon_path);
            } else if let Ok(exe) = std::env::current_exe() {
                if let Some(parent) = exe.parent() {
                    let local_icon = parent.join("resources/icons/takeweb.png");
                    if local_icon.exists() {
                        let _ = std::fs::copy(&local_icon, &icon_path);
                    }
                }
            }
        }

        let apps_dir = glib::user_data_dir().join("applications");
        let _ = std::fs::create_dir_all(&apps_dir);
        let desktop_path = apps_dir.join(format!("{app_id}.desktop"));

        let exe_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.canonicalize().ok().or(Some(p)))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "takeweb".to_string());

        if let Ok(curr_exe) = std::env::current_exe() {
            if let Some(home) = std::env::var_os("HOME") {
                let local_bin = std::path::PathBuf::from(home).join(".local/bin/takeweb");
                if local_bin.exists() && curr_exe != local_bin {
                    let _ = std::fs::copy(&curr_exe, &local_bin);
                }
            }
        }

        let desktop_content = format!(
            "[Desktop Entry]\n\
            Version=1.0\n\
            Type=Application\n\
            Name={page_title}\n\
            Comment=Web App powered by TakeWeb\n\
            Exec={exe_path} --app={url}\n\
            Icon={icon_str}\n\
            Terminal=false\n\
            Categories=Network;WebBrowser;\n\
            StartupWMClass=takeweb\n",
            page_title = page_title,
            exe_path = exe_path,
            url = url,
            icon_str = icon_path.to_string_lossy(),
        );

        match std::fs::write(&desktop_path, desktop_content) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &desktop_path,
                        std::fs::Permissions::from_mode(0o755),
                    );
                }
                let _ = std::process::Command::new("update-desktop-database")
                    .arg(&apps_dir)
                    .spawn();
                log::info!("Installed PWA desktop entry at {}", desktop_path.display());
                let toast_msg = format!(
                    "{} {}",
                    crate::i18n::tr("pwa_installed_success"),
                    page_title
                );
                self.toast(&toast_msg);
            }
            Err(e) => {
                log::error!("Failed to create .desktop file: {e}");
                self.toast(crate::i18n::tr("pwa_install_failed"));
            }
        }
    }
}
