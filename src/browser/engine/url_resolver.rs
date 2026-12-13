use crate::browser::network::NetworkManager;
use crate::browser::scheme_handler;

#[cfg(test)]
pub fn resolve_url(input: &str) -> String {
    resolve_url_with_engine(input, "duckduckgo")
}

#[cfg(test)]
pub fn resolve_url_with_engine(input: &str, engine: &str) -> String {
    resolve_url_with_options(input, engine, true)
}

pub fn resolve_url_with_options(input: &str, engine: &str, https_only: bool) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "take://start".to_string();
    }

    // Handle all about: URIs and their GIO canonicalizations (about:///blank, about://blank, about:blank, etc.)
    if let Some(rest) = trimmed.strip_prefix("about:") {
        let (path_part, fragment) = match rest.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (rest, None),
        };
        let target = path_part.trim_start_matches('/').trim_end_matches('/');
        return match target {
            "" | "blank" => "about:blank".to_string(),
            "start" | "home" | "newtab" => "take://start".to_string(),
            "welcome" => "take://welcome".to_string(),
            "settings" | "config" | "preferences" => match fragment.filter(|f| !f.is_empty()) {
                Some(f) => format!("take://settings#{f}"),
                None => "take://settings".to_string(),
            },
            "trackers" | "privacy" => "take://trackers".to_string(),
            "test-suite" => "take://test-suite".to_string(),
            "translator" => "take://translator".to_string(),
            other => format!("about:{other}"),
        };
    }

    let trimmed_lower = trimmed.to_ascii_lowercase();
    if trimmed_lower == "take://settings"
        || trimmed_lower.starts_with("take://settings/")
        || trimmed_lower.starts_with("take://settings#")
        || trimmed_lower.starts_with("take://settings?")
    {
        return trimmed.to_string();
    }

    if trimmed.starts_with("take://") && scheme_handler::canonical_load_url(trimmed).is_some() {
        // Fold aliases such as privacy -> trackers
        return trimmed.replacen("take://privacy", "take://trackers", 1);
    }

    if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        || trimmed
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || trimmed
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
    {
        let candidate = if https_only {
            NetworkManager::enforce_https_upgrade(trimmed).unwrap_or_else(|| trimmed.to_string())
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
    crate::browser::search_engines::build_search_url(
        engine,
        &encoded,
        crate::i18n::current_language(),
    )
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
