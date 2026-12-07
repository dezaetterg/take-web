use crate::i18n::UiLanguage;

#[derive(Clone, Copy)]
pub struct SearchEngineInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub short_name: &'static str,
    pub monogram: &'static str,
    pub description_ru: &'static str,
    pub description_en: &'static str,
    pub show_in_picker: bool,
}

pub const SEARCH_ENGINES: &[SearchEngineInfo] = &[
    SearchEngineInfo {
        id: "duckduckgo",
        name: "DuckDuckGo",
        short_name: "DuckDuckGo",
        monogram: "D",
        description_ru: "Приватный поиск без слежки",
        description_en: "Privacy search without tracking",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "google",
        name: "Google",
        short_name: "Google",
        monogram: "G",
        description_ru: "Мировой эталон полноты и точности",
        description_en: "Global standard for search accuracy",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "yandex",
        name: "Yandex",
        short_name: "Yandex",
        monogram: "Y",
        description_ru: "Поиск для рунета и локальных сервисов",
        description_en: "Optimized for Russian language and services",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "brave",
        name: "Brave Search",
        short_name: "Brave",
        monogram: "B",
        description_ru: "Собственный независимый веб-индекс",
        description_en: "Independent privacy-preserving index",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "startpage",
        name: "Startpage",
        short_name: "Startpage",
        monogram: "S",
        description_ru: "Конфиденциальные результаты Google",
        description_en: "Private Google search results",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "bing",
        name: "Microsoft Bing",
        short_name: "Bing",
        monogram: "M",
        description_ru: "Интеллектуальный поиск Microsoft",
        description_en: "Microsoft search engine",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "ecosia",
        name: "Ecosia",
        short_name: "Ecosia",
        monogram: "E",
        description_ru: "Финансирует посадку деревьев",
        description_en: "Plants trees with search queries",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "qwant",
        name: "Qwant",
        short_name: "Qwant",
        monogram: "Q",
        description_ru: "Европейский приватный поиск (GDPR)",
        description_en: "European privacy search (GDPR)",
        show_in_picker: true,
    },
    SearchEngineInfo {
        id: "wikipedia",
        name: "Wikipedia",
        short_name: "Wikipedia",
        monogram: "W",
        description_ru: "Свободная энциклопедия",
        description_en: "The free encyclopedia",
        show_in_picker: false,
    },
    SearchEngineInfo {
        id: "perplexity",
        name: "Perplexity",
        short_name: "Perplexity",
        monogram: "P",
        description_ru: "AI-поиск с источниками",
        description_en: "AI answer engine",
        show_in_picker: false,
    },
];

pub fn picker_engines() -> impl Iterator<Item = &'static SearchEngineInfo> {
    SEARCH_ENGINES.iter().filter(|e| e.show_in_picker)
}

impl SearchEngineInfo {
    /// Returns engine display name localized for `lang`.
    pub fn localized_name(&self, lang: crate::i18n::UiLanguage) -> &'static str {
        match (self.id, lang) {
            ("yandex", crate::i18n::UiLanguage::Ru) => "Яндекс",
            _ => self.name,
        }
    }

    /// Returns short engine name localized for `lang`.
    pub fn localized_short_name(&self, lang: crate::i18n::UiLanguage) -> &'static str {
        match (self.id, lang) {
            ("yandex", crate::i18n::UiLanguage::Ru) => "Яндекс",
            _ => self.short_name,
        }
    }

    /// Returns single-character monogram localized for `lang`.
    pub fn localized_monogram(&self, lang: crate::i18n::UiLanguage) -> &'static str {
        match (self.id, lang) {
            ("yandex", crate::i18n::UiLanguage::Ru) => "Я",
            _ => self.monogram,
        }
    }
}

pub fn display_name(id: &str) -> &str {
    display_name_lang(id, crate::i18n::current_language())
}

pub fn display_name_lang(id: &str, lang: crate::i18n::UiLanguage) -> &str {
    SEARCH_ENGINES
        .iter()
        .find(|e| e.id.eq_ignore_ascii_case(id))
        .map(|e| e.localized_short_name(lang))
        .unwrap_or(id)
}

pub fn build_search_url(engine: &str, encoded_query: &str, lang: UiLanguage) -> String {
    if engine.contains("%s") {
        return engine.replace("%s", encoded_query);
    }
    if engine.starts_with("http://") || engine.starts_with("https://") {
        if engine.ends_with('=') || engine.ends_with('?') || engine.ends_with('/') {
            return format!("{engine}{encoded_query}");
        }
        return format!("{engine}?q={encoded_query}");
    }

    let (google_hl, startpage_lang, bing_lang, ddg_kl, wp_sub) = match lang {
        UiLanguage::Ru => ("ru", "russian", "ru", "ru-ru", "ru"),
        UiLanguage::En => ("en", "english", "en", "us-en", "en"),
    };

    match engine.to_lowercase().as_str() {
        "google" => format!("https://www.google.com/search?q={encoded_query}&hl={google_hl}"),
        "startpage" => {
            format!("https://www.startpage.com/do/dsearch?q={encoded_query}&cat=web&language={startpage_lang}")
        }
        "yandex" => format!("https://yandex.ru/search/?text={encoded_query}"),
        "bing" => format!("https://www.bing.com/search?q={encoded_query}&setlang={bing_lang}"),
        "brave" => format!("https://search.brave.com/search?q={encoded_query}"),
        "ecosia" => format!("https://www.ecosia.org/search?q={encoded_query}"),
        "qwant" => format!("https://www.qwant.com/?q={encoded_query}"),
        "wikipedia" => {
            format!("https://{wp_sub}.wikipedia.org/wiki/Special:Search?search={encoded_query}")
        }
        "perplexity" => format!("https://www.perplexity.ai/search?q={encoded_query}"),
        _ => format!("https://duckduckgo.com/?q={encoded_query}&kl={ddg_kl}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_builds_builtin_and_custom_urls() {
        assert_eq!(
            build_search_url("google", "rust", UiLanguage::En),
            "https://www.google.com/search?q=rust&hl=en"
        );
        assert_eq!(
            build_search_url("duckduckgo", "privacy", UiLanguage::Ru),
            "https://duckduckgo.com/?q=privacy&kl=ru-ru"
        );
        assert_eq!(
            build_search_url("https://kagi.com/search?q=%s", "takeweb", UiLanguage::En),
            "https://kagi.com/search?q=takeweb"
        );
        assert_eq!(display_name("brave"), "Brave");
        assert_eq!(display_name_lang("yandex", UiLanguage::En), "Yandex");
        assert_eq!(display_name_lang("yandex", UiLanguage::Ru), "Яндекс");
        let yandex = SEARCH_ENGINES.iter().find(|e| e.id == "yandex").unwrap();
        assert_eq!(yandex.localized_monogram(UiLanguage::En), "Y");
        assert_eq!(yandex.localized_monogram(UiLanguage::Ru), "Я");
        assert_eq!(display_name("custom-engine"), "custom-engine");
        assert_eq!(picker_engines().count(), 8);
    }
}
