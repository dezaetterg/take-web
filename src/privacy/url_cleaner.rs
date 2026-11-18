//! High-performance URL query cleaning and tracking parameter stripping.
//!
//! Strips cross-site tracking tokens and analytics parameters (e.g., `utm_*`, `fbclid`, `gclid`,
//! `yclid`, `msclkid`, etc.) from URLs during navigation, Omnibox input, and link copying.
//! This defeats bounce tracking and prevents advertising networks from correlating user sessions.

use url::Url;

/// Comprehensive database of known tracking and campaign query parameters.
const TRACKING_EXACT_PARAMS: &[&str] = &[
    // Google & Alphabet Ad Tracking
    "gclid",
    "gbraid",
    "wbraid",
    "_ga",
    "_gl",
    "gad_source",
    "gclsrc",
    "dclid",
    // Meta (Facebook, Instagram)
    "fbclid",
    "igshid",
    "fref",
    // Yandex
    "yclid",
    "ymclid",
    "_openstat",
    // VK (VKontakte)
    "vk_click_id",
    // Twitter / X
    "twclid",
    // Microsoft / Bing
    "msclkid",
    // TikTok
    "ttclid",
    // Email & Marketing Automation (MailChimp, HubSpot, Vero, Marketo)
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "vero_id",
    "vero_conv",
    "mkt_tok",
    // Affiliate & Ad Network Click Identifiers
    "zanpid",
    "wickedid",
    "irclickid",
    // Generic Referral & Source Tags
    "ref_src",
    "ref_url",
    "from_source",
];

/// Returns `true` if the specified query parameter name is a known tracker.
#[inline]
pub fn is_tracking_param(param_name: &str) -> bool {
    let lower = param_name.to_ascii_lowercase();

    // 1. All UTM parameters (utm_source, utm_medium, utm_campaign, utm_content, utm_term, utm_id, etc.)
    if lower.starts_with("utm_") {
        return true;
    }

    // 2. Exact match against known tracker database
    TRACKING_EXACT_PARAMS.iter().any(|&p| p == lower)
}

pub struct UrlCleaner;

impl UrlCleaner {
    /// Strips tracking parameters from a URL string.
    ///
    /// Returns `Some(cleaned_url)` if at least one tracking parameter was removed.
    /// Returns `None` if the URL had no tracking parameters or is not an HTTP(S) URL.
    pub fn clean_url(raw_url: &str) -> Option<String> {
        let (cleaned, removed_count) = Self::clean_url_counted(raw_url);
        if removed_count > 0 {
            Some(cleaned)
        } else {
            None
        }
    }

    /// Returns `true` for authentication, OAuth, or SSO URLs whose query parameters
    /// and redirect state must never be rewritten or re-encoded.
    pub fn is_auth_or_oauth_url(raw_url: &str) -> bool {
        let Ok(parsed) = Url::parse(raw_url.trim()) else {
            return false;
        };
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let path = parsed.path().to_ascii_lowercase();
        if matches!(
            host.as_str(),
            "accounts.google.com"
                | "accounts.youtube.com"
                | "appleid.apple.com"
                | "login.microsoftonline.com"
                | "login.live.com"
                | "api.twitter.com"
                | "auth.mozilla.org"
        ) {
            return true;
        }
        if (host == "github.com" && path.starts_with("/login"))
            || ((host == "facebook.com" || host == "www.facebook.com" || host == "m.facebook.com")
                && (path.contains("/oauth") || path.starts_with("/login")))
        {
            return true;
        }
        if path.contains("/o/oauth2")
            || path.contains("/oauth2")
            || path.contains("/oauth/")
            || path.starts_with("/gsi/")
            || path.contains("/v3/signin")
            || path.contains("/dialog/oauth")
            || path.contains("/auth/realms/")
        {
            return true;
        }
        parsed.query_pairs().any(|(k, _)| {
            matches!(
                k.as_ref(),
                "redirect_uri"
                    | "client_id"
                    | "response_type"
                    | "code_challenge"
                    | "oauth_token"
                    | "SAMLRequest"
                    | "SAMLResponse"
                    | "flowName"
            )
        })
    }

    /// Strips tracking parameters from a URL string, returning the cleaned URL
    /// (or the original string if unchanged) along with the count of removed parameters.
    ///
    /// Non-tracking query parameters are preserved as exact raw slices so percent-encoding
    /// (`%20` vs `+`, trailing `=`, signed tokens) is never altered.
    pub fn clean_url_counted(raw_url: &str) -> (String, usize) {
        let trimmed = raw_url.trim();

        // Only clean standard web URLs (http / https)
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return (trimmed.to_string(), 0);
        }

        // Fast path: if there is no query delimiter '?' and no fragment '#', no tracking params can exist
        if !trimmed.contains('?') && !trimmed.contains('#') {
            return (trimmed.to_string(), 0);
        }

        if Self::is_auth_or_oauth_url(trimmed) {
            return (trimmed.to_string(), 0);
        }

        let mut parsed = match Url::parse(trimmed) {
            Ok(url) => url,
            Err(_) => return (trimmed.to_string(), 0),
        };

        let mut total_removed = 0;

        // 1. Clean standard query (?key=value&...)
        if let Some(raw_query) = parsed.query().map(str::to_string) {
            if !raw_query.is_empty() {
                let mut kept_raw_parts: Vec<&str> = Vec::new();
                let initial_count = raw_query.split('&').filter(|s| !s.is_empty()).count();
                for raw_pair in raw_query.split('&') {
                    if raw_pair.is_empty() {
                        continue;
                    }
                    let raw_key = raw_pair.split_once('=').map(|(k, _)| k).unwrap_or(raw_pair);
                    let decoded_key = url::form_urlencoded::parse(raw_key.as_bytes())
                        .next()
                        .map(|(k, _)| k.into_owned())
                        .unwrap_or_else(|| raw_key.to_string());
                    if is_tracking_param(&decoded_key) {
                        total_removed += 1;
                    } else {
                        kept_raw_parts.push(raw_pair);
                    }
                }
                if kept_raw_parts.is_empty() {
                    parsed.set_query(None);
                } else if kept_raw_parts.len() < initial_count {
                    let joined = kept_raw_parts.join("&");
                    parsed.set_query(Some(&joined));
                }
            }
        }

        // 2. Clean hash fragment query (#key=value&... or #/path?key=value&...)
        if let Some(raw_frag) = parsed.fragment().map(str::to_string) {
            if !raw_frag.is_empty() {
                if let Some((path_part, query_part)) = raw_frag.split_once('?') {
                    let mut kept_frag_parts: Vec<&str> = Vec::new();
                    let mut frag_removed = 0;
                    for raw_pair in query_part.split('&') {
                        if raw_pair.is_empty() {
                            continue;
                        }
                        let raw_key = raw_pair.split_once('=').map(|(k, _)| k).unwrap_or(raw_pair);
                        let decoded_key = url::form_urlencoded::parse(raw_key.as_bytes())
                            .next()
                            .map(|(k, _)| k.into_owned())
                            .unwrap_or_else(|| raw_key.to_string());
                        if is_tracking_param(&decoded_key) {
                            frag_removed += 1;
                        } else {
                            kept_frag_parts.push(raw_pair);
                        }
                    }
                    if frag_removed > 0 {
                        total_removed += frag_removed;
                        if kept_frag_parts.is_empty() {
                            if path_part.is_empty() {
                                parsed.set_fragment(None);
                            } else {
                                parsed.set_fragment(Some(path_part));
                            }
                        } else {
                            let new_frag = format!("{}?{}", path_part, kept_frag_parts.join("&"));
                            parsed.set_fragment(Some(&new_frag));
                        }
                    }
                } else if raw_frag.contains('=') || is_tracking_param(&raw_frag) {
                    let mut kept_frag_parts: Vec<&str> = Vec::new();
                    let mut frag_removed = 0;
                    for raw_pair in raw_frag.split('&') {
                        if raw_pair.is_empty() {
                            continue;
                        }
                        let raw_key = raw_pair.split_once('=').map(|(k, _)| k).unwrap_or(raw_pair);
                        let decoded_key = url::form_urlencoded::parse(raw_key.as_bytes())
                            .next()
                            .map(|(k, _)| k.into_owned())
                            .unwrap_or_else(|| raw_key.to_string());
                        if is_tracking_param(&decoded_key) {
                            frag_removed += 1;
                        } else {
                            kept_frag_parts.push(raw_pair);
                        }
                    }
                    if frag_removed > 0 {
                        total_removed += frag_removed;
                        if kept_frag_parts.is_empty() {
                            parsed.set_fragment(None);
                        } else {
                            let joined = kept_frag_parts.join("&");
                            parsed.set_fragment(Some(&joined));
                        }
                    }
                }
            }
        }

        if total_removed == 0 {
            return (trimmed.to_string(), 0);
        }

        (parsed.to_string(), total_removed)
    }

    /// Convenience helper that returns the cleaned string directly.
    pub fn strip_tracking(raw_url: &str) -> String {
        Self::clean_url_counted(raw_url).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strips_utm_parameters() {
        let raw =
            "https://example.com/article?utm_source=twitter&utm_medium=social&utm_campaign=launch";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(cleaned.as_deref(), Some("https://example.com/article"));
    }

    #[test]
    fn test_preserves_functional_query_parameters() {
        let raw = "https://example.com/search?q=rust+lang&utm_source=news&page=2";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(
            cleaned.as_deref(),
            Some("https://example.com/search?q=rust+lang&page=2")
        );
    }

    #[test]
    fn test_strips_facebook_google_yandex_click_ids() {
        let raw = "https://example.com/shop?gclid=ABC12345&fbclid=XYZ67890&yclid=98765&item=laptop";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(
            cleaned.as_deref(),
            Some("https://example.com/shop?item=laptop")
        );
    }

    #[test]
    fn test_preserves_fragments_and_ports() {
        let raw = "https://localhost:8080/docs?utm_source=rss&version=1.0#installation";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(
            cleaned.as_deref(),
            Some("https://localhost:8080/docs?version=1.0#installation")
        );
    }

    #[test]
    fn test_case_insensitive_matching() {
        let raw = "https://example.com/?UTM_SOURCE=TEST&FbClId=123";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(cleaned.as_deref(), Some("https://example.com/"));
    }

    #[test]
    fn test_leaves_clean_urls_untouched() {
        let raw = "https://example.com/product?id=42&color=blue";
        assert_eq!(UrlCleaner::clean_url(raw), None);
        assert_eq!(UrlCleaner::strip_tracking(raw), raw);
    }

    #[test]
    fn test_leaves_internal_schemes_untouched() {
        let raw = "take://start";
        assert_eq!(UrlCleaner::clean_url(raw), None);
        assert_eq!(UrlCleaner::strip_tracking(raw), raw);
    }

    #[test]
    fn test_counts_removed_parameters() {
        let raw = "https://example.com/?utm_source=a&utm_medium=b&gclid=c&q=1";
        let (cleaned, count) = UrlCleaner::clean_url_counted(raw);
        assert_eq!(count, 3);
        assert_eq!(cleaned, "https://example.com/?q=1");
    }

    #[test]
    fn test_preserves_raw_encoding_and_oauth_urls() {
        let raw = "https://example.com/search?q=hello%20world&empty=&plus=a+b&utm_source=x";
        assert_eq!(
            UrlCleaner::clean_url(raw).as_deref(),
            Some("https://example.com/search?q=hello%20world&empty=&plus=a+b")
        );

        let google_oauth = "https://accounts.google.com/o/oauth2/v2/auth?client_id=123&redirect_uri=https%3A%2F%2Fwww.reddit.com%2Fauth%2Fgoogle&state=abc%20123&utm_source=reddit";
        assert_eq!(UrlCleaner::clean_url(google_oauth), None);
        assert!(UrlCleaner::is_auth_or_oauth_url(google_oauth));

        let gsi = "https://accounts.google.com/gsi/iframe/select?client_id=123&ref=x";
        assert_eq!(UrlCleaner::clean_url(gsi), None);

        let generic_oauth = "https://www.reddit.com/oauth/authorize?client_id=abc&redirect_uri=https%3A%2F%2Fapp.example%2Fcb&si=keep";
        assert_eq!(UrlCleaner::clean_url(generic_oauth), None);
    }

    #[test]
    fn test_adversarial_and_edge_case_query_patterns() {
        // 1. Percent-encoded parameter keys (%75%74%6d%5f%73%6f%75%72%63%65 = utm_source)
        let encoded_utm = "https://example.com/page?%75%74%6d%5f%73%6f%75%72%63%65=ad&real=1";
        assert_eq!(
            UrlCleaner::clean_url(encoded_utm).as_deref(),
            Some("https://example.com/page?real=1")
        );

        // 2. Standalone flag tracker without '=' (e.g. ?fbclid)
        let flag_tracker = "https://example.com/page?fbclid&valid=true";
        assert_eq!(
            UrlCleaner::clean_url(flag_tracker).as_deref(),
            Some("https://example.com/page?valid=true")
        );

        // 3. Empty tracker parameter value (e.g. ?gclid=)
        let empty_val_tracker = "https://example.com/page?gclid=&item=notebook";
        assert_eq!(
            UrlCleaner::clean_url(empty_val_tracker).as_deref(),
            Some("https://example.com/page?item=notebook")
        );

        // 4. Nested question marks inside parameter values
        let nested_q = "https://example.com/search?query=what%3F&utm_campaign=winter";
        assert_eq!(
            UrlCleaner::clean_url(nested_q).as_deref(),
            Some("https://example.com/search?query=what%3F")
        );

        // 5. Multiple consecutive ampersands with trailing tracker
        let messy = "https://example.com/page?&&utm_source=test&&key=value&&";
        assert_eq!(
            UrlCleaner::clean_url(messy).as_deref(),
            Some("https://example.com/page?key=value")
        );

        // 6. Fragment tracking parameters (e.g. #fbclid=... and #/dashboard?utm_source=...)
        let frag_fb = "https://example.com/item#fbclid=123456";
        assert_eq!(
            UrlCleaner::clean_url(frag_fb).as_deref(),
            Some("https://example.com/item")
        );

        let spa_frag = "https://example.com/app/#/dashboard?utm_source=twitter&fbclid=abc&tab=main";
        assert_eq!(
            UrlCleaner::clean_url(spa_frag).as_deref(),
            Some("https://example.com/app/#/dashboard?tab=main")
        );

        let spa_frag_clean = "https://example.com/app/#/dashboard?utm_source=twitter&fbclid=abc";
        assert_eq!(
            UrlCleaner::clean_url(spa_frag_clean).as_deref(),
            Some("https://example.com/app/#/dashboard")
        );
    }
}
