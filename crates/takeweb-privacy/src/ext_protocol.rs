//! IPC protocol structures shared between the TakeWeb UI process and WebProcess Extension.

use serde::{Deserialize, Serialize};

pub const MSG_CONFIG_UPDATE: &str = "takeweb-config";
pub const MSG_BLOCKED_EVENT: &str = "takeweb-blocked";
pub const MSG_REAP_IDLE: &str = "takeweb-reap-idle";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActivePageRef {
    pub page_id: u64,
    pub origin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReapIdleRequest {
    pub active_pages: Vec<ActivePageRef>,
    pub trim_memory: bool,
    #[serde(default)]
    pub reap_prewarmed: bool,
}

/// Extracts a normalized lowercase `scheme://host[:port]` origin for `http://` and `https://` URIs.
/// Returns an empty string for internal (`take:`, `about:`), `data:`, empty, or invalid URIs.
pub fn extract_http_origin(uri: &str) -> String {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return String::new();
    };
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return String::new();
    }
    let Some(host) = parsed.host_str() else {
        return String::new();
    };
    match parsed.port() {
        Some(port) => format!("{scheme}://{}:{port}", host.to_ascii_lowercase()),
        None => format!("{scheme}://{}", host.to_ascii_lowercase()),
    }
}

/// Extracts a normalized lowercase origin for WebProcess reaping (`http://`, `https://`,
/// `take://`, and `take-bergamot://`). Returns an empty string for `about:blank`, `data:`,
/// `blob:`, empty, or invalid URIs.
pub fn extract_process_origin(uri: &str) -> String {
    let http = extract_http_origin(uri);
    if !http.is_empty() {
        return http;
    }
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return String::new();
    };
    let scheme = parsed.scheme();
    if scheme != "take" && scheme != "take-bergamot" {
        return String::new();
    }
    let Some(host) = parsed.host_str().filter(|h| !h.is_empty()) else {
        return String::new();
    };
    format!("{scheme}://{}", host.to_ascii_lowercase())
}

/// Returns `true` when a WebProcess is stale/idle in `WebProcessCache` and can safely exit:
/// - Reaps a fresh prewarmed WebProcess (`!ever_hosted_page`) only when `reap_prewarmed` is set
///   and it hosts no live pages.
/// - Reaps if all `WebKitWebPage` objects it hosted were finalized (`hosted_pages.is_empty()`).
/// - Otherwise reaps only if none of its hosted `(page_id, origin)` pairs match any active view.
///   Empty origins (e.g. `about:blank` or mid-transition loads) conservatively match.
pub fn should_reap_web_process(
    ever_hosted_page: bool,
    hosted_pages: &[(u64, String)],
    active_pages: &[ActivePageRef],
    reap_prewarmed: bool,
) -> bool {
    if !ever_hosted_page {
        return reap_prewarmed && hosted_pages.is_empty();
    }
    if hosted_pages.is_empty() {
        return true;
    }
    !hosted_pages.iter().any(|(pid, wp_origin)| {
        active_pages.iter().any(|active| {
            active.page_id == *pid
                && (active.origin.is_empty() || wp_origin.is_empty() || active.origin == *wp_origin)
        })
    })
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtensionConfig {
    pub adblock_enabled: bool,
    pub anti_fp_enabled: bool,
    pub strict_fp_enabled: bool,
    pub standardize_language: bool,
    pub url_cleaning_enabled: bool,
    #[serde(default = "default_true")]
    pub https_only: bool,
    pub send_gpc: bool,
    pub accept_language: String,
    pub adblock_disabled_domains: Vec<String>,
    pub fp_disabled_domains: Vec<String>,
    pub private_adblock_disabled_domains: Vec<String>,
    pub private_fp_disabled_domains: Vec<String>,
    pub private_page_ids: Vec<u64>,
    #[serde(default)]
    pub is_private_context: bool,
    pub adblock_dat_path: Option<String>,
    pub adblock_dat_version: u64,
    #[serde(default)]
    pub fontconfig_path: Option<String>,
}

impl Default for ExtensionConfig {
    fn default() -> Self {
        Self {
            adblock_enabled: true,
            anti_fp_enabled: true,
            strict_fp_enabled: false,
            standardize_language: false,
            url_cleaning_enabled: true,
            https_only: true,
            send_gpc: true,
            accept_language: "en-US,en;q=0.9".to_string(),
            adblock_disabled_domains: Vec::new(),
            fp_disabled_domains: Vec::new(),
            private_adblock_disabled_domains: Vec::new(),
            private_fp_disabled_domains: Vec::new(),
            private_page_ids: Vec::new(),
            is_private_context: false,
            adblock_dat_path: None,
            adblock_dat_version: 0,
            fontconfig_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BlockedRequestEvent {
    pub page_id: u64,
    pub url: String,
    pub domain: String,
    pub rule: String,
    pub is_private: bool,
    pub redirected: bool,
}

fn is_valid_scheme(scheme: &str) -> bool {
    let mut bytes = scheme.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
}

fn has_explicit_scheme(input: &str) -> bool {
    let Some((prefix, rest)) = input.split_once(':') else {
        return false;
    };
    if !is_valid_scheme(prefix) {
        return false;
    }
    // `example.com:8080/path` is a bare host with a numeric port, not a URL scheme.
    let head = rest.split(['/', '?', '#']).next().unwrap_or("");
    !(!head.is_empty() && head.bytes().all(|b| b.is_ascii_digit()))
}

/// Normalizes a URL or hostname into a bare lowercase domain without `www.`, port, or
/// userinfo. Uses the same WHATWG URL parser as navigation so backslash/userinfo tricks
/// cannot make the host disagree with the actual browser destination. Returns an empty
/// string for internal/non-HTTP schemes without a host and for malformed input.
pub fn normalize_host(input: &str) -> String {
    if input.chars().any(|c| c.is_control()) {
        return String::new();
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(idx) = trimmed.find("://") {
        if !is_valid_scheme(&trimmed[..idx]) {
            return String::new();
        }
    }
    let parsed = if trimmed.starts_with("//") {
        url::Url::parse(&format!("https:{trimmed}"))
    } else if has_explicit_scheme(trimmed) {
        url::Url::parse(trimmed)
    } else {
        url::Url::parse(&format!("http://{trimmed}"))
    };
    let Ok(parsed) = parsed else {
        return String::new();
    };
    let Some(host) = parsed.host_str() else {
        return String::new();
    };
    let clean = host.trim_matches('.').to_ascii_lowercase();
    let stripped = clean.strip_prefix("www.").unwrap_or(&clean);
    if stripped.is_empty() {
        String::new()
    } else {
        stripped.to_string()
    }
}

/// Returns `true` if `url_or_host` matches any entry in `domains` (exact or subdomain suffix).
/// Both the URL and list entries are normalized so scheme/case/`www.`/port/wildcard variants
/// of the same host still match.
pub fn host_matches_domain_list(url_or_host: &str, domains: &[String]) -> bool {
    if domains.is_empty() {
        return false;
    }
    let norm = normalize_host(url_or_host);
    if norm.is_empty() {
        return false;
    }
    domains.iter().any(|d| {
        let clean = normalize_host(d.trim().trim_start_matches("*.").trim_start_matches('.'));
        !clean.is_empty()
            && (norm == clean
                || (norm.len() > clean.len()
                    && norm.ends_with(clean.as_str())
                    && norm.as_bytes()[norm.len() - clean.len() - 1] == b'.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_matching() {
        let list = vec!["example.com".to_string(), "reddit.com".to_string()];
        assert!(host_matches_domain_list("https://www.example.com/a", &list));
        assert!(host_matches_domain_list(
            "https://sub.reddit.com/r/rust",
            &list
        ));
        assert!(!host_matches_domain_list("https://notexample.com/", &list));
        assert!(!host_matches_domain_list("", &list));
        assert!(!host_matches_domain_list("about:blank", &list));
        let mut huge = "https://sub.reddit.com/path?x=".to_string();
        huge.push_str(&"a".repeat(100_000));
        assert!(host_matches_domain_list(&huge, &list));
    }

    #[test]
    fn test_normalize_host_rejects_tricks_and_normalizes_variants() {
        assert_eq!(
            normalize_host("HTTPS://WWW.Example.COM:8443/path?x=1"),
            "example.com"
        );
        assert_eq!(
            normalize_host("https://user:pass@EXAMPLE.com/"),
            "example.com"
        );
        assert_eq!(normalize_host("example.com:8080/path"), "example.com");
        assert_eq!(normalize_host("https://example.com./"), "example.com");
        assert_eq!(
            normalize_host("https://münchen.de/straße"),
            "xn--mnchen-3ya.de"
        );
        assert_eq!(
            normalize_host("http://[2001:db8::1]:8080/"),
            "[2001:db8::1]"
        );

        // WHATWG URL parser treats backslash as a path separator; host must agree with browser.
        assert_eq!(
            normalize_host("https://example.com\\@evil.com/"),
            "example.com"
        );
        assert_eq!(
            normalize_host("https://user@example.com%5c@evil.com/"),
            "evil.com"
        );

        // Non-HTTP schemes and malformed/control-character input yield no host.
        assert_eq!(normalize_host("javascript:alert(1)"), "");
        assert_eq!(normalize_host("data:text/html,<script>"), "");
        assert_eq!(normalize_host("file:///etc/passwd"), "");
        assert_eq!(normalize_host("about:blank"), "");
        assert_eq!(normalize_host("https://example.com\r\n.evil.com/"), "");
        assert_eq!(normalize_host("not a host"), "");
        assert_eq!(normalize_host(""), "");
    }

    #[test]
    fn test_host_matches_domain_list_normalizes_entries_and_rejects_spoofs() {
        let messy = vec![
            "HTTPS://WWW.Example.COM:443/path".to_string(),
            "*.Reddit.com".to_string(),
            "münchen.de".to_string(),
            " example.org. ".to_string(),
            "not a host".to_string(),
            "".to_string(),
        ];
        assert!(host_matches_domain_list(
            "https://sub.example.com/article",
            &messy
        ));
        assert!(host_matches_domain_list(
            "https://old.reddit.com/r/rust",
            &messy
        ));
        assert!(host_matches_domain_list("https://münchen.de/", &messy));
        assert!(host_matches_domain_list(
            "https://www.example.org/x",
            &messy
        ));
        assert!(!host_matches_domain_list(
            "https://example.com.evil.test/",
            &messy
        ));

        // A URL whose browser host is example.com must not match an exception for evil.com
        // just because the old manual parser treated `\@evil.com` as userinfo.
        let evil = vec!["evil.com".to_string()];
        assert!(!host_matches_domain_list(
            "https://example.com\\@evil.com/",
            &evil
        ));
        assert!(host_matches_domain_list(
            "https://example.com@evil.com/",
            &evil
        ));
    }

    #[test]
    fn test_config_roundtrip() {
        let cfg = ExtensionConfig {
            private_page_ids: vec![7, 42],
            adblock_dat_path: Some("/tmp/engine.dat".to_string()),
            adblock_dat_version: 3,
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: ExtensionConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn test_extract_http_origin() {
        assert_eq!(
            extract_http_origin("HTTPS://Example.COM:8443/path?x=1"),
            "https://example.com:8443"
        );
        assert_eq!(
            extract_http_origin("http://127.0.0.1:8080/a"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            extract_http_origin("https://example.com/"),
            "https://example.com"
        );
        assert_eq!(extract_http_origin("about:blank"), "");
        assert_eq!(extract_http_origin("take://start"), "");
        assert_eq!(extract_http_origin(""), "");
    }

    #[test]
    fn test_extract_process_origin() {
        assert_eq!(
            extract_process_origin("HTTPS://Example.COM:8443/path?x=1"),
            "https://example.com:8443"
        );
        assert_eq!(
            extract_process_origin("http://127.0.0.1:8080/a"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(extract_process_origin("take://start"), "take://start");
        assert_eq!(extract_process_origin("take://START/"), "take://start");
        assert_eq!(
            extract_process_origin("take://start/custom_wallpaper"),
            "take://start"
        );
        assert_eq!(
            extract_process_origin("take-bergamot://models/foo"),
            "take-bergamot://models"
        );
        assert_eq!(extract_process_origin("about:blank"), "");
        assert_eq!(extract_process_origin("data:text/html,hi"), "");
        assert_eq!(extract_process_origin(""), "");
    }

    #[test]
    fn test_should_reap_web_process_cases() {
        let active = vec![ActivePageRef {
            page_id: 10,
            origin: "https://example.com".to_string(),
        }];

        // 1. Fresh prewarmed empty WebProcess -> kept for active context, reaped for inactive
        assert!(!should_reap_web_process(false, &[], &active, false));
        assert!(should_reap_web_process(false, &[], &active, true));
        assert!(!should_reap_web_process(
            false,
            &[(10, "https://example.com".to_string())],
            &active,
            true
        ));

        // 2. Previously hosted a page, now finalized in WebProcessCache -> reap
        assert!(should_reap_web_process(true, &[], &active, false));

        // 3. Closed tab (page_id no longer in active_pages) -> reap
        assert!(should_reap_web_process(
            true,
            &[(99, "https://closed.org".to_string())],
            &active,
            false
        ));

        // 4. Stale PSON cached origin (same page_id swapped to another origin) -> reap
        assert!(should_reap_web_process(
            true,
            &[(10, "https://old-origin.org".to_string())],
            &active,
            false
        ));

        // 5. Active matching page & origin -> keep
        assert!(!should_reap_web_process(
            true,
            &[(10, "https://example.com".to_string())],
            &active,
            false
        ));

        // 6. Mid-transition or unknown URI (empty origin) -> conservatively keep
        assert!(!should_reap_web_process(
            true,
            &[(10, String::new())],
            &active,
            false
        ));
        assert!(!should_reap_web_process(
            true,
            &[(10, "https://example.com".to_string())],
            &[ActivePageRef {
                page_id: 10,
                origin: String::new(),
            }],
            false
        ));

        // 7. Last tab switched to take://start -> reap cached HTTP process; keep take://start
        let active_start = vec![ActivePageRef {
            page_id: 10,
            origin: "take://start".to_string(),
        }];
        assert!(should_reap_web_process(
            true,
            &[(10, "https://example.com".to_string())],
            &active_start,
            false
        ));
        assert!(!should_reap_web_process(
            true,
            &[(10, "take://start".to_string())],
            &active_start,
            false
        ));
        // Navigating away from take://start to HTTP -> reap cached take://start process
        assert!(should_reap_web_process(
            true,
            &[(10, "take://start".to_string())],
            &active,
            false
        ));

        // 8. Shared process hosting one closed page and one active page -> keep
        assert!(!should_reap_web_process(
            true,
            &[
                (99, "https://closed.org".to_string()),
                (10, "https://example.com".to_string()),
            ],
            &active,
            false
        ));
    }

    #[test]
    fn test_reap_idle_request_roundtrip() {
        let req = ReapIdleRequest {
            active_pages: vec![ActivePageRef {
                page_id: 42,
                origin: "https://example.org".to_string(),
            }],
            trim_memory: true,
            reap_prewarmed: true,
        };
        let json = serde_json::to_string(&req).unwrap();
        let parsed: ReapIdleRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req, parsed);

        let legacy_json = r#"{"active_pages":[{"page_id":42,"origin":"https://example.org"}],"trim_memory":false}"#;
        let legacy: ReapIdleRequest = serde_json::from_str(legacy_json).unwrap();
        assert!(!legacy.reap_prewarmed);
    }
}
