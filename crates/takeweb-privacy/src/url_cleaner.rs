//! High-performance URL query cleaning and tracking parameter stripping.
//!
//! Strips cross-site tracking tokens and analytics parameters (e.g., `utm_*`, `fbclid`, `gclid`,
//! `yclid`, `ysclid`, `rb_clickid`, `msclkid`, etc.) from URLs during navigation, Omnibox input,
//! link copying, and WebProcess `send-request` interception.

use std::collections::HashSet;
use std::sync::OnceLock;
use url::Url;

const MAX_CLEAN_URL_BYTES: usize = 16 * 1024;

fn exact_tracking_params() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| TRACKING_EXACT_PARAMS.iter().copied().collect())
}

/// Comprehensive ClearURLs-grade database of unambiguous tracking and campaign query parameters.
const TRACKING_EXACT_PARAMS: &[&str] = &[
    // Google & Alphabet Ad / Search Tracking
    "gclid",
    "gbraid",
    "wbraid",
    "gclsrc",
    "dclid",
    "ndclid",
    "gad_source",
    "gad_campaignid",
    "_ga",
    "_gl",
    "_gac",
    "srsltid",
    "usg",
    "ved",
    "ei",
    "opi",
    "sca_esv",
    "gs_lcrp",
    "sclient",
    "sourceid",
    "aqs",
    // Meta (Facebook, Instagram, Threads)
    "fbclid",
    "fb_action_ids",
    "fb_action_types",
    "fb_ref",
    "fb_source",
    "fref",
    "mibextid",
    "igshid",
    "igsh",
    // Yandex & Russian Ad / Analytics Networks
    "yclid",
    "ysclid",
    "ymclid",
    "yadclid",
    "yadordid",
    "_openstat",
    "etext",
    "frommarket",
    "stat-id",
    "rb_clickid",
    // VK / Mail.ru
    "vk_click_id",
    "vk_ref",
    // Twitter / X
    "twclid",
    "t",
    // Microsoft / Bing
    "msclkid",
    "cvid",
    "ocid",
    // TikTok
    "ttclid",
    "is_from_webapp",
    "sender_device",
    "sender_web_id",
    "share_id",
    "share_source",
    "u_code",
    // LinkedIn
    "li_fat_id",
    "trk",
    "trkcampaign",
    "trkinfo",
    // Snapchat / Pinterest / Reddit
    "sc_cid",
    "sccid",
    "scid",
    "epik",
    "rdt_cid",
    // Email & Marketing Automation (MailChimp, HubSpot, Vero, Marketo, Eloqua, Braze, ConvertKit)
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "__hssc",
    "__hstc",
    "__hsfp",
    "hsctatracking",
    "vero_id",
    "vero_conv",
    "mkt_tok",
    "ml_subscriber",
    "ml_subscriber_hash",
    "ck_subscriber_id",
    "subscriber_id",
    "email_id",
    "elqtrackid",
    "elqtrack",
    "elqaid",
    "elqat",
    "elqcampaignid",
    "elq",
    "braze_id",
    "dm_i",
    "oly_anon_id",
    "oly_enc_id",
    "s_cid",
    "s_kwcid",
    "ef_id",
    // Attribution & Deep Linking (Branch, Adjust, AppsFlyer)
    "branch_match_id",
    "_branch_match_id",
    "_branch_referrer",
    "adjust_t",
    "adjust_campaign",
    "adjust_adgroup",
    "adjust_creative",
    "af_dp",
    "af_web_dp",
    "af_c_id",
    "af_adset",
    "af_ad",
    "af_channel",
    "af_media_type",
    "deep_link_value",
    // Affiliate & Ad Network Click Identifiers
    "zanpid",
    "wickedid",
    "irclickid",
    "irgwc",
    "clickid",
    "click_id",
    "awc",
    "cjevent",
    "cjdata",
    "ranmid",
    "raneaid",
    "ransiteid",
    "aff_id",
    "affid",
    "affiliate_id",
    "partner_id",
    "subid",
    "subid1",
    "subid2",
    "subid3",
    "subid4",
    "subid5",
    // Analytics Vendors (Adobe, AT Internet, Webtrekk, Eulerian, Piano, Matomo, HubSpot)
    "at_medium",
    "at_campaign",
    "at_custom1",
    "at_custom2",
    "at_custom3",
    "at_custom4",
    "wt_mc",
    "wt_zmc",
    "xtor",
    "xtref",
    "cmpid",
    "icid",
    "icid2",
    "ito",
    "n_cid",
    "ns_mchannel",
    "ns_source",
    "ns_campaign",
    "ns_linkname",
    "ns_fee",
    "pk_campaign",
    "pk_kwd",
    "pk_source",
    "pk_medium",
    "pk_content",
    "mtm_campaign",
    "mtm_kwd",
    "mtm_source",
    "mtm_medium",
    "mtm_content",
    "mtm_cid",
    "mtm_group",
    "mtm_placement",
    // Yahoo / Oath / Verizon
    "guccounter",
    "guce_referrer",
    "guce_referrer_sig",
    "ncid",
    // AliExpress / Alibaba / eBay / Amazon
    "spm",
    "scm",
    "pvid",
    "algo_pvid",
    "algo_exp_id",
    "btsid",
    "ws_ab_test",
    "aff_fcid",
    "aff_fsk",
    "aff_platform",
    "aff_trace_key",
    "terminal_id",
    "_trksid",
    "_trkparms",
    "amdata",
    "dib",
    "dib_tag",
    "sprefix",
    "crid",
    "linkcode",
    // Generic Referral & Campaign Tags
    "ref_src",
    "ref_url",
    "ref_",
    "from_source",
    "campaign_id",
    "ad_id",
    "adset_id",
    "c_id",
    "mbid",
    "cmp",
    "epi",
];

const TRACKING_PREFIXES: &[&str] = &[
    "utm_",
    "mtm_",
    "pk_",
    "hsa_",
    "mc_",
    "oly_",
    "vero_",
    "wicked",
    "pf_rd_",
    "pd_rd_",
    "at_custom",
    "__hs",
    "adjust_",
    "af_",
];

/// Returns `true` if `param_name` is a domain-scoped tracking parameter on `host`.
#[inline]
fn is_host_scoped_tracking_param(host: &str, lower_param: &str) -> bool {
    let host_matches = |domain: &str| {
        host == domain
            || (host.len() > domain.len()
                && host.ends_with(domain)
                && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
    };

    if host_matches("youtube.com") || host == "youtu.be" {
        return matches!(lower_param, "si" | "feature" | "pp" | "ab_channel");
    }
    if host_matches("spotify.com") {
        return matches!(lower_param, "si" | "nd" | "context");
    }
    if host_matches("instagram.com") || host_matches("tiktok.com") {
        return matches!(lower_param, "si" | "_r" | "_t");
    }
    if host_matches("amazon.com")
        || host_matches("amazon.co.uk")
        || host_matches("amazon.de")
        || host_matches("amazon.fr")
        || host_matches("amazon.ca")
        || host_matches("amazon.jp")
    {
        return matches!(lower_param, "tag" | "psc" | "qid" | "sr" | "ref");
    }
    if host_matches("x.com") || host_matches("twitter.com") {
        return matches!(lower_param, "s" | "t");
    }
    if host_matches("reddit.com") {
        return matches!(lower_param, "rdt" | "share_id" | "utm_name");
    }
    false
}

/// Returns `true` if the specified query parameter name is a known global tracker.
#[inline]
pub fn is_tracking_param(param_name: &str) -> bool {
    let lower = param_name.to_ascii_lowercase();
    if TRACKING_PREFIXES.iter().any(|&p| lower.starts_with(p)) {
        return true;
    }
    // Keep generic "t" (used as timestamp/tab on many sites) out of global list unless host-scoped on X/Twitter.
    if lower == "t" {
        return false;
    }
    exact_tracking_params().contains(lower.as_str())
}

#[inline]
fn is_tracking_param_for_host(host: &str, param_name: &str) -> bool {
    let lower = param_name.to_ascii_lowercase();
    if TRACKING_PREFIXES.iter().any(|&p| lower.starts_with(p)) {
        return true;
    }
    if lower != "t" && exact_tracking_params().contains(lower.as_str()) {
        return true;
    }
    !host.is_empty() && is_host_scoped_tracking_param(host, &lower)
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
        let trimmed = raw_url.trim();
        if trimmed.len() > MAX_CLEAN_URL_BYTES {
            return false;
        }
        let Ok(parsed) = Url::parse(trimmed) else {
            return false;
        };
        let host = parsed
            .host_str()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase();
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
                | "id.vk.com"
                | "oauth.vk.com"
                | "esia.gosuslugi.ru"
                | "login.yahoo.com"
                | "passport.yandex.ru"
                | "passport.yandex.com"
                | "passport.yandex.by"
                | "passport.yandex.kz"
                | "passport.yandex.ua"
                | "passport.yandex.uz"
                | "passport.yandex.com.tr"
        ) || host.ends_with(".auth0.com")
        {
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
        let is_auth_path = path.contains("/auth")
            || path.contains("/login")
            || path.contains("/signin")
            || path.contains("/sso")
            || path.contains("/authorize");
        parsed.query_pairs().any(|(k, _)| match k.as_ref() {
            "SAMLRequest" | "SAMLResponse" | "oauth_token" | "code_challenge" => true,
            "redirect_uri" | "client_id" => is_auth_path,
            _ => false,
        })
    }

    /// Strips tracking parameters from a URL string, returning the cleaned URL
    /// (or the original string if unchanged) along with the count of removed parameters.
    ///
    /// Non-tracking query parameters are preserved as exact raw slices so percent-encoding
    /// (`%20` vs `+`, trailing `=`, signed tokens) is never altered.
    pub fn clean_url_counted(raw_url: &str) -> (String, usize) {
        let trimmed = raw_url.trim();
        if trimmed.len() > MAX_CLEAN_URL_BYTES {
            log::debug!(
                "Skipping URL cleaning: length {} exceeds {} bytes",
                trimmed.len(),
                MAX_CLEAN_URL_BYTES
            );
            return (trimmed.to_string(), 0);
        }

        // Only clean standard web URLs (http / https)
        if !trimmed
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
            && !trimmed
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        {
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
        let host = parsed
            .host_str()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase();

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
                    if is_tracking_param_for_host(&host, &decoded_key) {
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
                        if is_tracking_param_for_host(&host, &decoded_key) {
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
                } else if raw_frag.contains('=') || is_tracking_param_for_host(&host, &raw_frag) {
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
                        if is_tracking_param_for_host(&host, &decoded_key) {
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
        let raw = "https://example.com/shop?gclid=ABC12345&fbclid=XYZ67890&yclid=98765&ysclid=111&rb_clickid=222&item=laptop";
        let cleaned = UrlCleaner::clean_url(raw);
        assert_eq!(
            cleaned.as_deref(),
            Some("https://example.com/shop?item=laptop")
        );
    }

    #[test]
    fn test_strips_domain_scoped_and_extended_trackers() {
        let yt = "https://www.youtube.com/watch?v=dQw4w9WgXcQ&si=tracking123&feature=share";
        assert_eq!(
            UrlCleaner::clean_url(yt).as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );

        let spotify = "https://open.spotify.com/track/123?si=abc999";
        assert_eq!(
            UrlCleaner::clean_url(spotify).as_deref(),
            Some("https://open.spotify.com/track/123")
        );

        // Unrelated site with `si` or `t` should not be broken
        let custom = "https://example.com/api?si=session123&t=42";
        assert_eq!(UrlCleaner::clean_url(custom), None);

        let hubspot = "https://blog.example.com/post?_hsenc=p2ANq&_hsmi=99&mc_cid=12&igsh=xyz&id=7";
        assert_eq!(
            UrlCleaner::clean_url(hubspot).as_deref(),
            Some("https://blog.example.com/post?id=7")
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

        let non_auth_with_client_id =
            "https://example.com/article?client_id=123&utm_source=newsletter&page=2";
        assert!(!UrlCleaner::is_auth_or_oauth_url(non_auth_with_client_id));
        assert_eq!(
            UrlCleaner::clean_url(non_auth_with_client_id).as_deref(),
            Some("https://example.com/article?client_id=123&page=2")
        );

        let trailing_dot_yt = "https://www.youtube.com./watch?v=dQw4w9WgXcQ&si=abc123";
        assert_eq!(
            UrlCleaner::clean_url(trailing_dot_yt).as_deref(),
            Some("https://www.youtube.com./watch?v=dQw4w9WgXcQ")
        );

        let trailing_dot_oauth =
            "https://accounts.google.com./o/oauth2/v2/auth?client_id=123&utm_source=x";
        assert!(UrlCleaner::is_auth_or_oauth_url(trailing_dot_oauth));
        assert_eq!(UrlCleaner::clean_url(trailing_dot_oauth), None);
    }

    #[test]
    fn test_adversarial_and_edge_case_query_patterns() {
        let encoded_utm = "https://example.com/page?%75%74%6d%5f%73%6f%75%72%63%65=ad&real=1";
        assert_eq!(
            UrlCleaner::clean_url(encoded_utm).as_deref(),
            Some("https://example.com/page?real=1")
        );

        let flag_tracker = "https://example.com/page?fbclid&valid=true";
        assert_eq!(
            UrlCleaner::clean_url(flag_tracker).as_deref(),
            Some("https://example.com/page?valid=true")
        );

        let empty_val_tracker = "https://example.com/page?gclid=&item=notebook";
        assert_eq!(
            UrlCleaner::clean_url(empty_val_tracker).as_deref(),
            Some("https://example.com/page?item=notebook")
        );

        let nested_q = "https://example.com/search?query=what%3F&utm_campaign=winter";
        assert_eq!(
            UrlCleaner::clean_url(nested_q).as_deref(),
            Some("https://example.com/search?query=what%3F")
        );

        let messy = "https://example.com/page?&&utm_source=test&&key=value&&";
        assert_eq!(
            UrlCleaner::clean_url(messy).as_deref(),
            Some("https://example.com/page?key=value")
        );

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

        let uppercase_scheme = "HTTP://example.com/?utm_source=x&q=1";
        assert_eq!(
            UrlCleaner::clean_url(uppercase_scheme).as_deref(),
            Some("http://example.com/?q=1")
        );

        let mut huge = "https://example.com/path?q=1".to_string();
        for i in 0..5000 {
            huge.push_str(&format!("&p{i}=v"));
        }
        assert_eq!(UrlCleaner::clean_url(&huge), None);
    }

    #[test]
    fn yandex_passport_allowlist_does_not_match_spoof_domains() {
        assert!(UrlCleaner::is_auth_or_oauth_url(
            "https://passport.yandex.ru/?utm_source=x"
        ));
        assert!(UrlCleaner::is_auth_or_oauth_url(
            "https://passport.yandex.com.tr/?utm_source=x"
        ));
        assert!(!UrlCleaner::is_auth_or_oauth_url(
            "https://passport.yandex.evil.com/?utm_source=x"
        ));
        assert_eq!(
            UrlCleaner::clean_url("https://passport.yandex.evil.com/?utm_source=x").as_deref(),
            Some("https://passport.yandex.evil.com/")
        );
        assert_eq!(
            UrlCleaner::clean_url("https://passport.yandex.ru/?utm_source=x"),
            None
        );
    }
}
