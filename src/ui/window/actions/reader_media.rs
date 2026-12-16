use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

use super::super::Inner;
use crate::ui::tab::BrowserTab;

pub(crate) fn is_reader_toggle_allowed(url: &str, is_error_page: bool) -> bool {
    !is_error_page && (url.starts_with("http://") || url.starts_with("https://"))
}

pub(crate) fn resolve_auto_translate_target(
    global_enabled: bool,
    global_target: &str,
    per_language: &std::collections::HashMap<String, String>,
    source_lang: &str,
) -> Option<String> {
    if global_enabled && source_lang != global_target {
        return Some(global_target.to_string());
    }
    if let Some(target) = per_language.get(source_lang) {
        if source_lang != target {
            return Some(target.clone());
        }
    }
    if let Some(target) = per_language.get("auto") {
        if source_lang != target {
            return Some(target.clone());
        }
    }
    None
}

impl Inner {
    pub(crate) fn has_auto_translate_enabled(&self) -> bool {
        self.translator.auto_enabled.get() || !self.translator.auto_languages.borrow().is_empty()
    }

    pub(crate) fn auto_translate_target_for(&self, source_lang: &str) -> Option<String> {
        let global_target = self.translator.auto_target.borrow();
        let langs = self.translator.auto_languages.borrow();
        resolve_auto_translate_target(
            self.translator.auto_enabled.get(),
            global_target.as_str(),
            &langs,
            source_lang,
        )
    }

    pub(crate) fn maybe_trigger_auto_translate(
        self: &Rc<Self>,
        tab: &Rc<BrowserTab>,
        detected_lang: &str,
        url: &str,
    ) {
        if tab.is_private || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return;
        }

        if let Some(ref last_url) = *tab.auto_translated_for_uri.borrow() {
            if last_url == url {
                return;
            }
        }

        if let Some(target_lang) = self.auto_translate_target_for(detected_lang) {
            if detected_lang != target_lang {
                *tab.auto_translated_for_uri.borrow_mut() = Some(url.to_string());
                log::info!(
                    "Auto-translating tab #{} from {} to {} for {}",
                    tab.id,
                    detected_lang,
                    target_lang,
                    url
                );
                self.start_bergamot_translation_flow_for_tab(
                    Some(Rc::clone(tab)),
                    detected_lang,
                    &target_lang,
                    "page",
                    "auto_page",
                    false,
                );
            }
        }
    }

    pub(crate) fn trigger_auto_translate_if_needed(
        self: &Rc<Self>,
        tab: &Rc<BrowserTab>,
        url: &str,
    ) {
        if tab.is_private || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return;
        }

        if !self.has_auto_translate_enabled() {
            return;
        }

        if let Some(ref last_url) = *tab.auto_translated_for_uri.borrow() {
            if last_url == url {
                return;
            }
        }

        let detected = tab.detected_lang.borrow().clone();
        if let Some(detected) = detected {
            self.maybe_trigger_auto_translate(tab, &detected, url);
            return;
        }

        let Some(view) = tab.view() else {
            return;
        };
        let view_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        if takeweb_privacy::ext_protocol::extract_http_origin(&view_uri).is_empty() {
            return;
        }

        let was_injected = tab.translator_injected.get();
        self.ensure_translator_injected(tab, &view);
        if was_injected {
            view.evaluate_javascript(
                "if (window.__TakeTranslator && window.__TakeTranslator.detectPageLanguage) { window.__TakeTranslator.detectPageLanguage(); }",
                Some(crate::browser::engine::IPC_WORLD),
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    }

    pub(crate) fn toggle_reader_mode(self: &Rc<Self>) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        let url = tab.logical_url();
        if !is_reader_toggle_allowed(&url, tab.is_error_page.get()) {
            self.toast(crate::i18n::tr("reader_mode_not_available"));
            return;
        }

        let theme = self
            .db
            .get_setting("reader_theme")
            .ok()
            .flatten()
            .filter(|t| matches!(t.as_str(), "auto" | "light" | "sepia" | "dark"))
            .unwrap_or_else(|| "auto".to_string());
        let font_size: u32 = self
            .db
            .get_setting("reader_font_size")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u32>().ok())
            .map(|n| n.clamp(14, 26))
            .unwrap_or(18);
        let config_json = serde_json::json!({
            "theme": theme,
            "fontSize": font_size,
            "strings": {
                "exit": crate::i18n::tr("reader_mode.exit"),
                "fontDown": crate::i18n::tr("reader_mode.font_smaller"),
                "fontUp": crate::i18n::tr("reader_mode.font_larger"),
                "theme": crate::i18n::tr("reader_mode.theme"),
                "defaultTitle": crate::i18n::tr("reader_mode.menu"),
            }
        });

        if let Some(view) = tab.view() {
            let script = format!(
                "if (!window.__TakeReaderMode) {{ {} }} if (window.__TakeReaderMode) {{ window.__TakeReaderMode.toggle({}); }}",
                crate::browser::reader::READER_MODE_SCRIPT,
                config_json
            );
            view.evaluate_javascript(
                &script,
                Some(crate::browser::engine::IPC_WORLD),
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    }

    pub(crate) fn on_reader_mode_changed(
        &self,
        active: bool,
        source_url: &str,
        theme: Option<&str>,
        font_size: Option<u32>,
        is_private: bool,
    ) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        let matches_active_tab = tab.is_private == is_private
            && !source_url.is_empty()
            && (tab
                .view()
                .and_then(|v| v.uri())
                .is_some_and(|u| u.as_str() == source_url)
                || tab.logical_url() == source_url);
        if !matches_active_tab {
            log::debug!("Ignored takeReaderMode IPC from inactive or mismatched tab");
            return;
        }
        if !is_private && !self.is_private_mode.get() {
            if let Some(t) = theme {
                if matches!(t, "auto" | "light" | "sepia" | "dark") {
                    let _ = self.db.set_setting("reader_theme", t);
                    if self.async_db.is_enabled() {
                        self.async_db.set_setting("reader_theme", t);
                    }
                }
            }
            if let Some(sz) = font_size {
                let clamped = sz.clamp(14, 26).to_string();
                let _ = self.db.set_setting("reader_font_size", &clamped);
                if self.async_db.is_enabled() {
                    self.async_db.set_setting("reader_font_size", &clamped);
                }
            }
        }
        self.is_reader_active.set(active);
        if active {
            self.header.reader_button.add_css_class("suggested-action");
            self.header.reader_button.add_css_class("active");
        } else {
            self.header
                .reader_button
                .remove_css_class("suggested-action");
            self.header.reader_button.remove_css_class("active");
        }
    }

    pub(crate) fn dispatch_media_command(
        self: &Rc<Self>,
        cmd: crate::browser::mpris::MediaCommand,
    ) {
        use crate::browser::mpris::MediaCommand;
        if !matches!(cmd, MediaCommand::Raise | MediaCommand::Quit) && self.is_private_mode.get() {
            return;
        }
        match cmd {
            MediaCommand::Raise => {
                self.window.present();
            }
            MediaCommand::Quit => {
                self.window.close();
            }
            MediaCommand::PlayPause => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "const m = Array.from(document.querySelectorAll('video, audio')); \
                            if (m.length > 0) { \
                                const anyPlaying = m.some(el => !el.paused && !el.ended); \
                                m.forEach(el => anyPlaying ? el.pause() : el.play()); \
                            }";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Play => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "document.querySelectorAll('video, audio').forEach(el => el.play());";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Pause => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "document.querySelectorAll('video, audio').forEach(el => el.pause());";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Stop => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelectorAll('video, audio').forEach(el => { el.pause(); el.currentTime = 0; });";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Next => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelector('.ytp-next-button')?.click();";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Previous => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelector('.ytp-prev-button')?.click();";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_reader_toggle_allowed, resolve_auto_translate_target};
    use std::collections::HashMap;

    #[test]
    fn reader_toggle_requires_non_error_http_page() {
        assert!(is_reader_toggle_allowed("https://example.com/post", false));
        assert!(is_reader_toggle_allowed("http://example.com/post", false));
        assert!(!is_reader_toggle_allowed("https://example.com/post", true));
        assert!(!is_reader_toggle_allowed("take://start", false));
        assert!(!is_reader_toggle_allowed("about:blank", false));
        assert!(!is_reader_toggle_allowed("file:///tmp/page.mht", false));
    }

    #[test]
    fn auto_translate_target_respects_global_per_lang_and_same_lang() {
        let empty = HashMap::new();
        assert_eq!(
            resolve_auto_translate_target(true, "ru", &empty, "en").as_deref(),
            Some("ru")
        );
        assert_eq!(
            resolve_auto_translate_target(true, "ru", &empty, "ru"),
            None
        );
        assert_eq!(
            resolve_auto_translate_target(false, "ru", &empty, "en"),
            None
        );

        let mut langs = HashMap::new();
        langs.insert("de".to_string(), "en".to_string());
        langs.insert("auto".to_string(), "ru".to_string());
        assert_eq!(
            resolve_auto_translate_target(false, "ru", &langs, "de").as_deref(),
            Some("en")
        );
        assert_eq!(
            resolve_auto_translate_target(false, "ru", &langs, "fr").as_deref(),
            Some("ru")
        );
        assert_eq!(
            resolve_auto_translate_target(false, "ru", &langs, "ru"),
            None
        );
    }
}
