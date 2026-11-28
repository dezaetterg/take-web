use crate::browser::network::NetworkManager;
use crate::browser::scheme_handler;

pub fn resolve_url(input: &str) -> String {
    resolve_url_with_engine(input, "duckduckgo")
}

pub fn resolve_url_with_engine(input: &str, engine: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "take://start".to_string();
    }

    // Handle all about: URIs and their GIO canonicalizations (about:///blank, about://blank, about:blank, etc.)
    if let Some(rest) = trimmed.strip_prefix("about:") {
        let target = rest.trim_start_matches('/').trim_end_matches('/');
        return match target {
            "" | "blank" => "about:blank".to_string(),
            "start" | "home" | "newtab" => "take://start".to_string(),
            "settings" | "config" | "preferences" => "take://settings".to_string(),
            "trackers" | "privacy" => "take://trackers".to_string(),
            "test-suite" => "take://test-suite".to_string(),
            "translator" => "take://translator".to_string(),
            other => format!("about:{other}"),
        };
    }

    if trimmed.starts_with("take://") && scheme_handler::canonical_load_url(trimmed).is_some() {
        // Fold aliases such as privacy -> trackers
        return trimmed.replacen("take://privacy", "take://trackers", 1);
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
    {
        let candidate = if let Some(upgraded) = NetworkManager::enforce_https_upgrade(trimmed) {
            upgraded
        } else {
            trimmed.to_string()
        };
        return crate::privacy::url_cleaner::UrlCleaner::strip_tracking(&candidate);
    }

    // Domain check (e.g. "github.com", "archlinux.org", "localhost:3000")
    if (trimmed.contains('.') && !trimmed.contains(' ')) || trimmed.starts_with("localhost") {
        let candidate = format!("https://{}", trimmed);
        return crate::privacy::url_cleaner::UrlCleaner::strip_tracking(&candidate);
    }

    let encoded = urlencoding::encode(trimmed);
    if engine.contains("%s") {
        return engine.replace("%s", &encoded);
    }
    if engine.starts_with("http://") || engine.starts_with("https://") {
        if engine.ends_with('=') || engine.ends_with('?') || engine.ends_with('/') {
            return format!("{}{}", engine, encoded);
        } else {
            return format!("{}?q={}", engine, encoded);
        }
    }

    let lang = crate::i18n::current_language();
    let (google_hl, startpage_lang, bing_lang, ddg_kl) = match lang {
        crate::i18n::UiLanguage::Ru => ("ru", "russian", "ru", "ru-ru"),
        crate::i18n::UiLanguage::En => ("en", "english", "en", "us-en"),
    };

    match engine.to_lowercase().as_str() {
        "google" => format!(
            "https://www.google.com/search?q={}&hl={}",
            encoded, google_hl
        ),
        "startpage" => format!(
            "https://www.startpage.com/do/dsearch?q={}&cat=web&language={}",
            encoded, startpage_lang
        ),
        "yandex" => format!("https://yandex.ru/search/?text={}", encoded),
        "bing" => format!(
            "https://www.bing.com/search?q={}&setlang={}",
            encoded, bing_lang
        ),
        "brave" => format!("https://search.brave.com/search?q={}", encoded),
        "ecosia" => format!("https://www.ecosia.org/search?q={}", encoded),
        "qwant" => format!("https://www.qwant.com/?q={}", encoded),
        "wikipedia" => {
            let wp_sub = match lang {
                crate::i18n::UiLanguage::Ru => "ru",
                crate::i18n::UiLanguage::En => "en",
            };
            format!(
                "https://{}.wikipedia.org/wiki/Special:Search?search={}",
                wp_sub, encoded
            )
        }
        "perplexity" => format!("https://www.perplexity.ai/search?q={}", encoded),
        _ => format!("https://duckduckgo.com/?q={}&kl={}", encoded, ddg_kl),
    }
}

/// Maps the real location of bundled pages back to their take:// address.
pub fn logical_url(uri: &str) -> String {
    if let Some(logical) = scheme_handler::logical_from_uri(uri) {
        return if logical == "take://privacy" {
            "take://trackers".to_string()
        } else {
            logical
        };
    }
    if let Some(rest) = uri.strip_prefix("about:") {
        let target = rest.trim_start_matches('/').trim_end_matches('/');
        if target == "blank" || target.is_empty() {
            return "about:blank".to_string();
        }
    }
    uri.to_string()
}

/// Checks if a URI represents an internal browser interface (take:// or about:).
pub fn is_internal_uri(uri: &str) -> bool {
    let logical = logical_url(uri);
    logical.starts_with("take://") || uri.starts_with("take://") || uri.starts_with("about:")
}

// Lightweight URL encoder to avoid extra dependencies
pub(crate) mod urlencoding {
    pub fn encode(s: &str) -> String {
        let mut result = String::with_capacity(s.len() * 3);
        for b in s.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    result.push(b as char);
                }
                b' ' => result.push('+'),
                _ => {
                    result.push_str(&format!("%{:02X}", b));
                }
            }
        }
        result
    }
}
