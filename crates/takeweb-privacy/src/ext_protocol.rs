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

/// Returns `true` when a WebProcess is stale/idle in `WebProcessCache` and can safely exit:
/// - Never reaps a fresh prewarmed WebProcess (`!ever_hosted_page`).
/// - Reaps if all `WebKitWebPage` objects it hosted were finalized (`hosted_pages.is_empty()`).
/// - Otherwise reaps only if none of its hosted `(page_id, origin)` pairs match any active view.
///   Empty origins (e.g. `about:blank`, `take://`, or mid-transition loads) conservatively match.
pub fn should_reap_web_process(
    ever_hosted_page: bool,
    hosted_pages: &[(u64, String)],
    active_pages: &[ActivePageRef],
) -> bool {
    if !ever_hosted_page {
        return false;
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

/// Normalizes a URL or hostname into a bare lowercase domain without `www.` or port.
pub fn normalize_host(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (had_scheme, after_scheme) = if let Some(idx) = trimmed.find("://") {
        let scheme = &trimmed[..idx];
        if !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
        {
            (true, &trimmed[idx + 3..])
        } else {
            return String::new();
        }
    } else {
        (false, trimmed)
    };
    let end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..end];
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port
            .find(']')
            .map(|end_bracket| &host_port[..=end_bracket])
            .unwrap_or(host_port)
    } else {
        if !had_scheme {
            if let Some((_, after_colon)) = host_port.split_once(':') {
                if !after_colon.is_empty() && !after_colon.bytes().all(|b| b.is_ascii_digit()) {
                    return String::new();
                }
            }
        }
        host_port.split(':').next().unwrap_or("")
    };
    let clean = host.trim_matches('.');
    let lower = clean.to_ascii_lowercase();
    lower.strip_prefix("www.").unwrap_or(&lower).to_string()
}

/// Returns `true` if `url_or_host` matches any entry in `domains` (exact or subdomain suffix).
pub fn host_matches_domain_list(url_or_host: &str, domains: &[String]) -> bool {
    if domains.is_empty() {
        return false;
    }
    let norm = normalize_host(url_or_host);
    if norm.is_empty() {
        return false;
    }
    domains.iter().any(|d| {
        let clean = d.trim().to_ascii_lowercase();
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
    fn test_should_reap_web_process_cases() {
        let active = vec![ActivePageRef {
            page_id: 10,
            origin: "https://example.com".to_string(),
        }];

        // 1. Fresh prewarmed empty WebProcess -> never reap
        assert!(!should_reap_web_process(false, &[], &active));

        // 2. Previously hosted a page, now finalized in WebProcessCache -> reap
        assert!(should_reap_web_process(true, &[], &active));

        // 3. Closed tab (page_id no longer in active_pages) -> reap
        assert!(should_reap_web_process(
            true,
            &[(99, "https://closed.org".to_string())],
            &active
        ));

        // 4. Stale PSON cached origin (same page_id swapped to another origin) -> reap
        assert!(should_reap_web_process(
            true,
            &[(10, "https://old-origin.org".to_string())],
            &active
        ));

        // 5. Active matching page & origin -> keep
        assert!(!should_reap_web_process(
            true,
            &[(10, "https://example.com".to_string())],
            &active
        ));

        // 6. Mid-transition or internal URI (empty origin) -> conservatively keep
        assert!(!should_reap_web_process(
            true,
            &[(10, String::new())],
            &active
        ));
        assert!(!should_reap_web_process(
            true,
            &[(10, "https://example.com".to_string())],
            &[ActivePageRef {
                page_id: 10,
                origin: String::new(),
            }]
        ));

        // 7. Shared process hosting one closed page and one active page -> keep
        assert!(!should_reap_web_process(
            true,
            &[
                (99, "https://closed.org".to_string()),
                (10, "https://example.com".to_string()),
            ],
            &active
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
        };
        let json = serde_json::to_string(&req).unwrap();
        let parsed: ReapIdleRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req, parsed);
    }
}
