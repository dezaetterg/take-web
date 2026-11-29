//! Shared tracker classification rules used by both the UI process and WebProcess extension.

const MAX_CLASSIFY_URL_BYTES: usize = 16 * 1024;

/// Classifies a resource URL against known tracker patterns and returns `(domain, rule_description)`.
pub fn classify_tracker(url_str: &str) -> Option<(String, String)> {
    let trimmed = url_str.trim();
    if trimmed.is_empty() {
        return None;
    }

    let bounded = if trimmed.len() > MAX_CLASSIFY_URL_BYTES {
        let mut end = MAX_CLASSIFY_URL_BYTES;
        while !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        &trimmed[..end]
    } else {
        trimmed
    };

    let (host, path) = if let Some(idx) = bounded.find("://") {
        let after = &bounded[idx + 3..];
        let auth_end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let auth = &after[..auth_end];
        let host_port = auth.rsplit_once('@').map(|(_, h)| h).unwrap_or(auth);
        let raw_host = if host_port.starts_with('[') {
            host_port
                .find(']')
                .map(|b| &host_port[..=b])
                .unwrap_or(host_port)
        } else {
            host_port.split(':').next().unwrap_or("")
        };
        let rest = &after[auth_end..];
        let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
        let raw_path = if rest[..path_end].is_empty() {
            "/"
        } else {
            &rest[..path_end]
        };
        (raw_host.to_ascii_lowercase(), raw_path.to_ascii_lowercase())
    } else {
        let lower = bounded.to_ascii_lowercase();
        if lower.starts_with('/') {
            (String::new(), lower)
        } else {
            (lower.clone(), lower)
        }
    };

    if path.contains("gen_204") {
        return Some((
            "google.com/gen_204".to_string(),
            "Google Telemetry (gen_204)".to_string(),
        ));
    }
    if path.contains("client_204") {
        return Some((
            "google.com/client_204".to_string(),
            "Google Telemetry (client_204)".to_string(),
        ));
    }
    if host.contains("ogads-pa.") || host.starts_with("ogads-pa.clients6.google.") {
        return Some((
            "ogads-pa.clients6.google.com".to_string(),
            "Google Ad Personalization".to_string(),
        ));
    }
    if host.starts_with("play.google.") && path.contains("log") {
        return Some((
            "play.google.com/log".to_string(),
            "Google Play Telemetry".to_string(),
        ));
    }

    if host.contains("facebook.com") && path.contains("/tr") {
        return Some((
            "pixel.facebook.com".to_string(),
            "Meta Pixel & Social".to_string(),
        ));
    }

    if host.contains("yandex.") && path.contains("/clck") {
        return Some((
            "yandex.ru/clck".to_string(),
            "Yandex Telemetry (clck)".to_string(),
        ));
    }

    let trackers: &[(&[&str], &str, &str)] = &[
        (
            &["google-analytics.com", "googletagmanager.com"],
            "google-analytics.com",
            "Google Analytics",
        ),
        (
            &[
                "doubleclick.net",
                "googleadservices.com",
                "googlesyndication.com",
                "googletagservices.com",
                "2mdn.net",
                "admob.com",
            ],
            "doubleclick.net",
            "Google Advertising",
        ),
        (
            &["facebook.net", "connect.facebook.net", "pixel.facebook.com"],
            "facebook.net",
            "Meta Pixel & Social",
        ),
        (
            &[
                "mc.yandex.ru",
                "mc.yandex.com",
                "an.yandex.ru",
                "awaps.yandex.net",
            ],
            "mc.yandex.ru",
            "Yandex Metrika",
        ),
        (
            &["hotjar.com", "hotjar.io"],
            "hotjar.com",
            "Hotjar Behavioral",
        ),
        (
            &[
                "fullstory.com",
                "logrocket.io",
                "logrocket.com",
                "mouseflow.com",
                "crazyegg.com",
                "smartlook.com",
            ],
            "fullstory.com",
            "Session Replay Telemetry",
        ),
        (&["clarity.ms"], "clarity.ms", "Microsoft Clarity"),
        (
            &["criteo.com", "criteo.net"],
            "criteo.com",
            "Criteo Retargeting",
        ),
        (
            &["scorecardresearch.com", "comscore.com"],
            "scorecardresearch.com",
            "ScorecardResearch",
        ),
        (
            &[
                "adnxs.com",
                "appnexus.com",
                "rubiconproject.com",
                "pubmatic.com",
                "openx.net",
                "casalemedia.com",
                "smartadserver.com",
                "adform.net",
                "teads.tv",
                "3lift.com",
                "sharethrough.com",
            ],
            "adnxs.com",
            "Programmatic Ad Exchange",
        ),
        (&["taboola.com"], "taboola.com", "Taboola Recommendations"),
        (
            &["outbrain.com"],
            "outbrain.com",
            "Outbrain Recommendations",
        ),
        (
            &["amazon-adsystem.com"],
            "amazon-adsystem.com",
            "Amazon AdSystem",
        ),
        (&["adroll.com"], "adroll.com", "AdRoll Retargeting"),
        (&["quantserve.com"], "quantserve.com", "Quantcast Analytics"),
        (
            &["segment.io", "segment.com"],
            "segment.io",
            "Segment Telemetry",
        ),
        (
            &[
                "mixpanel.com",
                "amplitude.com",
                "posthog.com",
                "heapanalytics.com",
                "braze.com",
                "appsflyer.com",
                "adjust.com",
                "branch.io",
                "chartbeat.com",
                "chartbeat.net",
                "parsely.com",
                "optimizely.com",
                "abtasty.com",
            ],
            "mixpanel.com",
            "Product & Attribution Telemetry",
        ),
        (
            &["analytics.twitter.com", "ads-twitter.com"],
            "analytics.twitter.com",
            "Twitter Conversion",
        ),
        (&["top-fwz1.mail.ru"], "mail.ru", "Mail.ru Analytics"),
        (&["analytics.tiktok.com"], "tiktok.com", "TikTok Pixel"),
        (&["bat.bing.com"], "bing.com", "Microsoft Bing Ads"),
        (
            &[
                "newrelic.com",
                "nr-data.net",
                "bugsnag.com",
                "browser-intake-datadoghq.com",
            ],
            "newrelic.com",
            "New Relic & APM Telemetry",
        ),
        (&["sentry.io"], "sentry.io", "Sentry Telemetry"),
    ];

    for (patterns, domain, rule) in trackers {
        for pattern in *patterns {
            if host == *pattern
                || (host.len() > pattern.len()
                    && host.ends_with(*pattern)
                    && host.as_bytes()[host.len() - pattern.len() - 1] == b'.')
            {
                return Some((domain.to_string(), rule.to_string()));
            }
        }
    }

    if (host.contains("tracker") || host.contains("telemetry") || host.contains("analytics"))
        && !host.contains("github")
        && !host.contains("gitlab")
    {
        return Some((host, "Generic Web Telemetry".to_string()));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_tracker_huge_url() {
        let mut huge = "https://sub.doubleclick.net/pixel?data=".to_string();
        huge.push_str(&"x".repeat(100_000));
        assert_eq!(
            classify_tracker(&huge),
            Some((
                "doubleclick.net".to_string(),
                "Google Advertising".to_string()
            ))
        );

        let mut benign = "https://example.org/page?data=".to_string();
        benign.push_str(&"y".repeat(100_000));
        assert_eq!(classify_tracker(&benign), None);
    }
}
