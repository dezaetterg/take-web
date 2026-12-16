mod banners;
mod engine_ipc;
mod popovers;

use super::menu::set_sidebar_visible;
use super::Inner;
use libadwaita as adw;
use std::rc::Rc;

/// Exact host or subdomain-suffix match for WebKit `WebsiteData` domain cleanup.
/// Prevents substring collisions such as clearing `x.com` wiping `netflix.com` or `firefox.com`.
pub(crate) fn website_data_matches_domain(data_name: &str, target_domain: &str) -> bool {
    let normalize = |s: &str| {
        let trimmed = s
            .trim()
            .trim_start_matches('.')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let host = if let Ok(parsed) = url::Url::parse(&trimmed) {
            parsed.host_str().unwrap_or(&trimmed).to_string()
        } else {
            trimmed
                .split('/')
                .next()
                .unwrap_or(&trimmed)
                .split(':')
                .next()
                .unwrap_or(&trimmed)
                .to_string()
        };
        host.strip_prefix("www.").unwrap_or(&host).to_string()
    };

    let data = normalize(data_name);
    let target = normalize(target_domain);
    if data.is_empty() || target.is_empty() {
        return false;
    }

    let suffix_match = |child: &str, parent: &str| {
        child == parent
            || (child.len() > parent.len()
                && child.ends_with(parent)
                && child.as_bytes()[child.len() - parent.len() - 1] == b'.')
    };

    // Match the exact target, subdomains of target (e.g. api.example.com when clearing example.com),
    // or a parent cookie domain that explicitly scopes cookies to the target (e.g. example.com when
    // clearing sub.example.com), while never matching bare TLDs or unrelated domains.
    suffix_match(&data, &target) || (data.contains('.') && suffix_match(&target, &data))
}

pub(super) fn setup_window_listeners(
    inner: &Rc<Inner>,
    tab_bar: &adw::TabBar,
    app: &adw::Application,
) {
    popovers::connect_popovers(inner);
    banners::connect_banners(inner);

    inner.connect_tab_view(tab_bar);
    inner.connect_header();
    inner.connect_sidebar();
    inner.register_tab_actions();
    inner.register_window_actions(app);

    let weak_dl = Rc::downgrade(inner);
    inner
        .download_manager
        .set_can_prompt_callback(move |item_is_private| {
            weak_dl.upgrade().is_some_and(|this| {
                this.is_private_mode.get() == item_is_private
                    && !(item_is_private && this.session_guard.is_locked())
            })
        });

    engine_ipc::connect_engine_ipc(inner);
    apply_initial_settings(inner);
}

fn apply_initial_settings(inner: &Rc<Inner>) {
    // Load & apply persisted browser settings in a single bulk read.
    let all_settings = inner.db.get_all_settings().unwrap_or_default();
    let get_s = |k: &str| all_settings.get(k).map(|s| s.as_str());

    let saved_theme = get_s("theme").unwrap_or("dark");
    inner.apply_theme_setting(saved_theme);

    let saved_gtk_theme_mode = get_s("gtk_theme_mode").unwrap_or("takeweb");
    inner.apply_gtk_theme_mode(saved_gtk_theme_mode);

    let weak_theme = Rc::downgrade(inner);
    adw::StyleManager::default().connect_dark_notify(move |mgr| {
        if let Some(this) = weak_theme.upgrade() {
            let saved = this
                .db
                .get_setting("theme")
                .ok()
                .flatten()
                .unwrap_or_else(|| "dark".to_string());
            if saved == "system" || saved == "auto" {
                this.sync_theme_classes(mgr.is_dark());
            }
        }
    });

    if let Some(v) = get_s("omnibox_suggestions") {
        inner.prefs.omnibox_suggestions.set(v != "false");
    }
    if let Some(v) = get_s("open_tabs_related") {
        inner.prefs.open_tabs_related.set(v != "false");
    }
    if !inner.is_app_mode.get() {
        if let Some(v) = get_s("sidebar_default_visible") {
            let show = v != "false";
            inner.prefs.sidebar_default_visible.set(show);
            set_sidebar_visible(&inner.split_view, show);
        }
        if let Some(v) = get_s("tab_bar_mode") {
            if let Some(mode) = super::TabBarMode::from_setting(v) {
                inner.prefs.tab_bar_mode.set(mode);
            }
        }
        inner.sync_tab_bar_visibility();
    }
    if let Some(v) = get_s("close_window_with_last_tab") {
        inner.prefs.close_window_with_last_tab.set(v != "false");
    }
    if let Some(v) = get_s("tab_sleep_enabled") {
        inner.memory_manager.set_sleep_enabled(v != "false");
    }
    if let Some(v) = get_s("tab_sleep_timeout_mins") {
        if matches!(v, "5" | "15" | "30" | "60") {
            if let Ok(mins) = v.parse::<u64>() {
                inner.memory_manager.set_sleep_timeout_secs(mins * 60);
            }
        }
    }
    if let Some(dir) = get_s("download_dir") {
        inner
            .download_manager
            .set_download_dir(Some(std::path::PathBuf::from(dir)));
    }
    if let Some(ask) = get_s("ask_download_location") {
        inner.download_manager.set_ask_destination(ask == "true");
    }
    if let Some(zoom_str) = get_s("default_zoom") {
        if let Ok(zoom_num) = zoom_str.parse::<f64>() {
            let z = (zoom_num.clamp(30.0, 300.0) / 100.0 * 100.0).round() / 100.0;
            inner.prefs.default_zoom.set(z);
        }
    }

    // Apply WebKit engine settings
    {
        let engine = inner.engine.borrow();
        if let Some(v) = get_s("hardware_acceleration") {
            engine.set_hardware_acceleration(v != "false");
        }
        if let Some(v) = get_s("smooth_scrolling") {
            engine.set_smooth_scrolling(v != "false");
        }
        if let Some(v) = get_s("enable_javascript") {
            engine.set_javascript_enabled(v != "false");
        }
        if let Some(v) = get_s("block_autoplay") {
            engine.set_block_autoplay(v == "true");
        }
        if let Some(v) = get_s("webrtc_protection") {
            engine.set_webrtc_protection(v == "true");
        }
        if let Some(v) = get_s("shield_adblock") {
            engine.set_adblock_enabled(v != "false");
        }
        if let Some(v) = get_s("shield_fingerprint") {
            engine.set_anti_fingerprint(v != "false");
        }
        let strict_fp = match get_s("shield_strict_fingerprint") {
            Some(v) => v == "true",
            None => matches!(get_s("privacy_level"), Some("3") | Some("4")),
        };
        engine.set_strict_fingerprint(strict_fp);
        let letterboxing = match get_s("shield_letterboxing") {
            Some(v) => v == "true",
            None => strict_fp,
        };
        inner.prefs.letterboxing_enabled.set(letterboxing);
        if let Some(v) = get_s("shield_standardize_language") {
            engine.set_standardize_language(v == "true");
        }
        if let Some(v) = get_s("shield_itp") {
            engine.set_itp_enabled(v != "false");
        }
        if let Some(v) = get_s("shield_https_only") {
            engine.set_https_only(v != "false");
        }
        if let Some(v) = get_s("cookie_policy") {
            engine.set_cookie_policy(v);
        }
    }
    inner.sync_letterboxing_for_all_tabs();
}

#[cfg(test)]
mod tests {
    use super::website_data_matches_domain;

    #[test]
    fn website_data_domain_matching_avoids_substring_collateral() {
        assert!(website_data_matches_domain("x.com", "x.com"));
        assert!(website_data_matches_domain("api.x.com", "x.com"));
        assert!(website_data_matches_domain("www.x.com", "x.com"));
        assert!(website_data_matches_domain(".x.com", "x.com"));
        assert!(website_data_matches_domain(
            "example.com",
            "sub.example.com"
        ));

        // Must NEVER wipe unrelated domains sharing a substring!
        assert!(!website_data_matches_domain("netflix.com", "x.com"));
        assert!(!website_data_matches_domain("firefox.com", "x.com"));
        assert!(!website_data_matches_domain("dropbox.com", "x.com"));
        assert!(!website_data_matches_domain("yandex.com", "x.com"));
        assert!(!website_data_matches_domain(
            "notexample.com",
            "example.com"
        ));
        assert!(!website_data_matches_domain("com", "example.com"));
        assert!(!website_data_matches_domain("", "example.com"));
    }
}
