//! IPC protocol structures shared between the TakeWeb UI process and WebProcess Extension.

use serde::{Deserialize, Serialize};

pub const MSG_CONFIG_UPDATE: &str = "takeweb-config";
pub const MSG_BLOCKED_EVENT: &str = "takeweb-blocked";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtensionConfig {
    pub adblock_enabled: bool,
    pub anti_fp_enabled: bool,
    pub strict_fp_enabled: bool,
    pub standardize_language: bool,
    pub url_cleaning_enabled: bool,
    pub send_gpc: bool,
    pub accept_language: String,
    pub adblock_disabled_domains: Vec<String>,
    pub fp_disabled_domains: Vec<String>,
    pub private_adblock_disabled_domains: Vec<String>,
    pub private_fp_disabled_domains: Vec<String>,
    pub private_page_ids: Vec<u64>,
    pub adblock_dat_path: Option<String>,
    pub adblock_dat_version: u64,
}

impl Default for ExtensionConfig {
    fn default() -> Self {
        Self {
            adblock_enabled: true,
            anti_fp_enabled: true,
            strict_fp_enabled: false,
            standardize_language: false,
            url_cleaning_enabled: true,
            send_gpc: true,
            accept_language: "en-US,en;q=0.9".to_string(),
            adblock_disabled_domains: Vec::new(),
            fp_disabled_domains: Vec::new(),
            private_adblock_disabled_domains: Vec::new(),
            private_fp_disabled_domains: Vec::new(),
            private_page_ids: Vec::new(),
            adblock_dat_path: None,
            adblock_dat_version: 0,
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
    let trimmed = input.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    let host = if let Ok(parsed) = url::Url::parse(&trimmed) {
        parsed.host_str().unwrap_or("").to_string()
    } else {
        trimmed
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .to_string()
    };
    host.trim_start_matches('.')
        .trim_end_matches('.')
        .strip_prefix("www.")
        .unwrap_or(host.trim_start_matches('.').trim_end_matches('.'))
        .to_string()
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
}
