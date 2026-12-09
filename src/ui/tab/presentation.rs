use gtk4::gio::ThemedIcon;
use gtk4::prelude::*;
use libadwaita as adw;
use webkit6::prelude::*;
use webkit6::WebView;

use super::{BrowserTab, PRIVACY_URL, SETTINGS_URL, START_URL, TRACKERS_URL, WELCOME_URL};
use crate::browser::BrowserEngine;

impl BrowserTab {
    pub fn display_title_for_url(url: &str) -> String {
        let logical = BrowserEngine::logical_url(url);
        match logical.as_str() {
            START_URL => crate::i18n::tr("tab.startpage_title").to_string(),
            SETTINGS_URL => crate::i18n::tr("tab.settings_title").to_string(),
            WELCOME_URL => crate::i18n::tr("tab.welcome_title").to_string(),
            TRACKERS_URL | PRIVACY_URL => crate::i18n::tr("tab.trackers_title").to_string(),
            "about:blank" => crate::i18n::tr("tab.new_tab_title").to_string(),
            _ => {
                if let Ok(uri) = glib::Uri::parse(url, glib::UriFlags::NONE) {
                    if let Some(host) = uri.host() {
                        if !host.is_empty() {
                            return host.to_string();
                        }
                    }
                }
                url.to_string()
            }
        }
    }

    pub(super) fn is_start_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| BrowserEngine::logical_url(&uri) == START_URL)
            .unwrap_or(false)
    }

    pub(super) fn is_settings_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| BrowserEngine::logical_url(&uri) == SETTINGS_URL)
            .unwrap_or(false)
    }

    pub(super) fn is_welcome_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| BrowserEngine::logical_url(&uri) == WELCOME_URL)
            .unwrap_or(false)
    }

    pub(super) fn is_trackers_page(view: &WebView) -> bool {
        view.uri()
            .map(|uri| {
                let logical = BrowserEngine::logical_url(&uri);
                logical == TRACKERS_URL || logical == PRIVACY_URL
            })
            .unwrap_or(false)
    }

    pub(super) fn resolve_web_title(title: Option<&str>, uri: Option<&str>) -> Option<String> {
        title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .or_else(|| {
                uri.map(Self::display_title_for_url)
                    .filter(|t| !t.is_empty())
            })
    }

    pub(super) fn sync_title(page: &adw::TabPage, view: &WebView) {
        if Self::is_start_page(view) {
            page.set_title(crate::i18n::tr("tab.startpage_title"));
            return;
        }
        if Self::is_settings_page(view) {
            page.set_title(crate::i18n::tr("tab.settings_title"));
            return;
        }
        if Self::is_welcome_page(view) {
            page.set_title(crate::i18n::tr("tab.welcome_title"));
            return;
        }
        if Self::is_trackers_page(view) {
            page.set_title(crate::i18n::tr("tab.trackers_title"));
            return;
        }
        if view.uri().as_deref() == Some("about:blank") {
            return;
        }
        let title_str = view.title().map(|t| t.to_string());
        let uri_str = view.uri().map(|u| u.to_string());
        if let Some(title) = Self::resolve_web_title(title_str.as_deref(), uri_str.as_deref()) {
            page.set_title(&title);
        }
    }

    pub fn internal_icon_name_for_url(url: &str) -> Option<&'static str> {
        let logical = BrowserEngine::logical_url(url);
        match logical.as_str() {
            START_URL | WELCOME_URL => Some("go-home-symbolic"),
            SETTINGS_URL => Some("preferences-system-symbolic"),
            TRACKERS_URL | PRIVACY_URL => Some("security-high-symbolic"),
            _ if BrowserEngine::is_internal_uri(url) => Some("web-browser-symbolic"),
            _ => None,
        }
    }

    pub(super) fn sync_icon(page: &adw::TabPage, view: &WebView, is_private: bool) {
        if let Some(uri) = view.uri() {
            if uri.as_str() == "about:blank" && page.icon().is_some() {
                return;
            }
            if let Some(internal_icon) = Self::internal_icon_name_for_url(&uri) {
                page.set_icon(Some(&ThemedIcon::new(internal_icon)));
                return;
            }
        }
        if let Some(texture) = view.favicon() {
            page.set_icon(Some(&texture));
            if !is_private {
                if let Some(uri) = view.uri() {
                    if !BrowserEngine::is_internal_uri(&uri) {
                        let domain = crate::browser::favicon::FaviconManager::extract_domain(&uri);
                        crate::browser::favicon::FaviconManager::global()
                            .save_texture(&domain, &texture);
                    }
                }
            }
        } else {
            page.set_icon(Some(&ThemedIcon::new("web-browser-symbolic")));
        }
    }

    pub(super) fn sync_audio_indicator(page: &adw::TabPage, view: &WebView) {
        // Internal take:// pages never produce sound
        if Self::is_start_page(view)
            || Self::is_settings_page(view)
            || Self::is_welcome_page(view)
            || Self::is_trackers_page(view)
        {
            page.set_indicator_icon(None::<&ThemedIcon>);
            page.set_indicator_activatable(false);
            return;
        }

        let is_playing = view.is_playing_audio();
        let is_muted = view.is_muted();

        let icon_name = if is_playing {
            if is_muted {
                Some("audio-volume-muted-symbolic")
            } else {
                Some("audio-volume-high-symbolic")
            }
        } else {
            None
        };

        match icon_name {
            Some(name) => {
                page.set_indicator_icon(Some(&ThemedIcon::new(name)));
                page.set_indicator_activatable(true);
            }
            None => {
                page.set_indicator_icon(None::<&ThemedIcon>);
                page.set_indicator_activatable(false);
            }
        }
    }

    pub fn should_apply_letterboxing(
        letterboxing_enabled: bool,
        fp_disabled: bool,
        url: &str,
    ) -> bool {
        letterboxing_enabled && !fp_disabled && !BrowserEngine::is_internal_uri(url)
    }

    pub fn compute_letterbox_margins(avail_w: i32, avail_h: i32) -> (i32, i32, i32, i32) {
        if avail_w < 400 || avail_h < 300 {
            return (0, 0, 0, 0);
        }
        let target_w = (avail_w / 200) * 200;
        let target_h = (avail_h / 100) * 100;
        let dx = (avail_w - target_w).max(0);
        let dy = (avail_h - target_h).max(0);
        (dx / 2, dx - dx / 2, dy / 2, dy - dy / 2)
    }

    pub fn apply_letterboxing_for_url(&self, url: &str, enabled: bool, avail_w: i32, avail_h: i32) {
        let active = Self::should_apply_letterboxing(enabled, false, url);
        let (ms, me, mt, mb) = if active {
            Self::compute_letterbox_margins(avail_w, avail_h)
        } else {
            (0, 0, 0, 0)
        };
        if let Some(ref view) = *self.web_view.borrow() {
            if view.margin_start() != ms {
                view.set_margin_start(ms);
            }
            if view.margin_end() != me {
                view.set_margin_end(me);
            }
            if view.margin_top() != mt {
                view.set_margin_top(mt);
            }
            if view.margin_bottom() != mb {
                view.set_margin_bottom(mb);
            }
        }
        let wants_class = active && (ms > 0 || me > 0 || mt > 0 || mb > 0);
        let has_class = self.container.has_css_class("take-letterbox-container");
        if wants_class && !has_class {
            self.container.add_css_class("take-letterbox-container");
        } else if !wants_class && has_class {
            self.container.remove_css_class("take-letterbox-container");
        }
    }

    pub(crate) fn is_raw_text_or_json_mime(mime: &str) -> bool {
        let base = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        base == "text/plain" || base == "application/json" || base.ends_with("+json")
    }

    pub(crate) fn apply_raw_document_theme(view: &WebView, is_dark: bool) {
        let mime = view
            .main_resource()
            .and_then(|r| r.response())
            .and_then(|resp| resp.mime_type());
        if !mime.as_deref().is_some_and(Self::is_raw_text_or_json_mime) {
            return;
        }
        let raw_js = if is_dark {
            "(() => { if (document.styleSheets && document.styleSheets.length > 0) return; document.documentElement.style.colorScheme = 'dark'; document.documentElement.style.color = '#e6edf3'; if (document.body) document.body.style.color = '#e6edf3'; })();"
        } else {
            "(() => { if (document.styleSheets && document.styleSheets.length > 0) return; document.documentElement.style.colorScheme = ''; document.documentElement.style.color = ''; if (document.body) document.body.style.color = ''; })();"
        };
        view.evaluate_javascript(
            raw_js,
            None,
            Some(crate::browser::engine::IPC_WORLD),
            None::<&gtk4::gio::Cancellable>,
            |_| {},
        );
    }
}

#[cfg(test)]
mod tests {
    use super::BrowserTab;

    #[test]
    fn test_internal_icon_name_for_url() {
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://start"),
            Some("go-home-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://start/"),
            Some("go-home-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://settings"),
            Some("preferences-system-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://settings/#about"),
            Some("preferences-system-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://trackers"),
            Some("security-high-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://privacy"),
            Some("security-high-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("take://test-suite/"),
            Some("web-browser-symbolic")
        );
        assert_eq!(
            BrowserTab::internal_icon_name_for_url("https://www.reddit.com/"),
            None
        );
    }
}
