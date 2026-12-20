#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpsOnlyDecision {
    Allow,
    Upgrade,
    Block,
}

fn is_local_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() || is_cgnat
}

/// Checks if a URL should be upgraded from `http://` to `https://`.
/// Localhost, `.local`/`.lan`/`.internal` hosts, loopback, private, link-local,
/// unspecified, CGNAT, and IPv4-mapped local IPs are spared while lookalike domains
/// such as `localhost.evil.com` are still upgraded.
pub fn enforce_https_upgrade(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if !trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
        return None;
    }
    let rest = &trimmed[7..];
    let parsed = url::Url::parse(trimmed).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }
    let is_local_or_lan = match parsed.host()? {
        url::Host::Domain(domain) => {
            let d = domain.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".local")
                || d.ends_with(".lan")
                || d.ends_with(".internal")
        }
        url::Host::Ipv4(ip) => is_local_ipv4(ip),
        url::Host::Ipv6(ip) => {
            let seg0 = ip.segments()[0];
            let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            ip.is_loopback()
                || ip.is_unspecified()
                || is_unique_local
                || is_link_local
                || ip.to_ipv4_mapped().is_some_and(is_local_ipv4)
        }
    };
    if is_local_or_lan {
        None
    } else {
        Some(format!("https://{rest}"))
    }
}

/// Evaluates whether an outgoing HTTP request should be allowed, upgraded to `https://`,
/// or blocked outright (non-idempotent methods and HTTPS-to-HTTP downgrade redirects).
pub fn evaluate_https_only(
    https_only: bool,
    req_uri: &str,
    method: &str,
    redirected_from_uri: Option<&str>,
) -> (HttpsOnlyDecision, Option<String>) {
    if !https_only {
        return (HttpsOnlyDecision::Allow, None);
    }
    let Some(upgraded) = enforce_https_upgrade(req_uri) else {
        return (HttpsOnlyDecision::Allow, None);
    };
    let redirected_from_https = redirected_from_uri.is_some_and(|u| {
        u.trim_start()
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    });
    if redirected_from_https {
        return (HttpsOnlyDecision::Block, None);
    }
    if !method.eq_ignore_ascii_case("GET") && !method.eq_ignore_ascii_case("HEAD") {
        return (HttpsOnlyDecision::Block, None);
    }
    (HttpsOnlyDecision::Upgrade, Some(upgraded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_public_http_and_exempts_local_lan() {
        assert_eq!(
            enforce_https_upgrade("http://example.com/sub.js"),
            Some("https://example.com/sub.js".to_string())
        );
        assert_eq!(
            enforce_https_upgrade("http://localhost.evil.com/px"),
            Some("https://localhost.evil.com/px".to_string())
        );
        assert_eq!(enforce_https_upgrade("http://localhost:3000/api"), None);
        assert_eq!(enforce_https_upgrade("http://app.localhost/api"), None);
        assert_eq!(enforce_https_upgrade("http://printer.local/"), None);
        assert_eq!(enforce_https_upgrade("http://router.lan/"), None);
        assert_eq!(enforce_https_upgrade("http://svc.internal/"), None);
        assert_eq!(enforce_https_upgrade("http://127.0.0.1:8080/"), None);
        assert_eq!(enforce_https_upgrade("http://192.168.1.1/"), None);
        assert_eq!(enforce_https_upgrade("http://[::1]:8080/"), None);
        assert_eq!(enforce_https_upgrade("http://0.0.0.0:8080/"), None);
        assert_eq!(enforce_https_upgrade("http://[::]:8080/"), None);
        assert_eq!(enforce_https_upgrade("http://100.64.0.1/"), None);
        assert_eq!(enforce_https_upgrade("http://100.127.255.254/"), None);
        assert_eq!(enforce_https_upgrade("http://[::ffff:127.0.0.1]/"), None);
        assert_eq!(enforce_https_upgrade("http://[::ffff:100.64.0.1]/"), None);
        assert_eq!(
            enforce_https_upgrade("http://100.128.0.1/").as_deref(),
            Some("https://100.128.0.1/")
        );
        assert_eq!(
            enforce_https_upgrade("http://100.63.255.255/").as_deref(),
            Some("https://100.63.255.255/")
        );
        assert_eq!(enforce_https_upgrade("https://example.com/"), None);
    }

    #[test]
    fn evaluates_subresource_upgrades_non_get_blocks_and_downgrade_redirects() {
        assert_eq!(
            evaluate_https_only(false, "http://example.com/img.png", "GET", None),
            (HttpsOnlyDecision::Allow, None)
        );
        assert_eq!(
            evaluate_https_only(true, "http://example.com/img.png", "GET", None),
            (
                HttpsOnlyDecision::Upgrade,
                Some("https://example.com/img.png".to_string())
            )
        );
        assert_eq!(
            evaluate_https_only(true, "http://example.com/ping", "HEAD", None),
            (
                HttpsOnlyDecision::Upgrade,
                Some("https://example.com/ping".to_string())
            )
        );
        assert_eq!(
            evaluate_https_only(true, "http://example.com/submit", "POST", None),
            (HttpsOnlyDecision::Block, None)
        );
        assert_eq!(
            evaluate_https_only(
                true,
                "http://example.com/sub.js",
                "GET",
                Some("https://example.com/redirect")
            ),
            (HttpsOnlyDecision::Block, None)
        );
        assert_eq!(
            evaluate_https_only(true, "http://127.0.0.1:8080/api", "POST", None),
            (HttpsOnlyDecision::Allow, None)
        );
    }
}
