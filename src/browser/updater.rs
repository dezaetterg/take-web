use gtk4::gio;
use gtk4::glib;
use soup::prelude::*;

pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/dezaetterg/take-web/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/dezaetterg/take-web/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_RELEASE_JSON_BYTES: usize = 256 * 1024;

fn is_valid_tag_name(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn sanitize_release_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.contains("..") {
        return RELEASES_PAGE_URL.to_string();
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return RELEASES_PAGE_URL.to_string();
    };
    let has_bad_segment = parsed
        .path_segments()
        .is_some_and(|mut segs| segs.any(|s| s.is_empty() || s == "." || s == ".."));
    if parsed.scheme() == "https"
        && parsed.host_str() == Some("github.com")
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed
            .path()
            .starts_with("/dezaetterg/take-web/releases/tag/")
        && !has_bad_segment
    {
        parsed.to_string()
    } else {
        RELEASES_PAGE_URL.to_string()
    }
}

fn is_https_uri(uri: Option<&glib::Uri>) -> bool {
    uri.is_some_and(|u| u.scheme().eq_ignore_ascii_case("https"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub release_url: String,
    pub is_newer: bool,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }

    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch: u64 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };

    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    match (parse_semver(current), parse_semver(latest_tag)) {
        (Some(curr), Some(latest)) => latest > curr,
        _ => false,
    }
}

pub fn parse_latest_release_json(body: &str, current_version: &str) -> Option<ReleaseUpdateInfo> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    if val.get("draft").and_then(|v| v.as_bool()) == Some(true)
        || val.get("prerelease").and_then(|v| v.as_bool()) == Some(true)
    {
        return None;
    }
    let tag_name = val.get("tag_name")?.as_str()?.trim();
    if !is_valid_tag_name(tag_name) {
        return None;
    }

    parse_semver(tag_name)?;

    let raw_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or(RELEASES_PAGE_URL);

    let release_url = sanitize_release_url(raw_url);

    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let is_newer = is_newer_version(current_version, tag_name);

    Some(ReleaseUpdateInfo {
        current_version: current_version.trim_start_matches(['v', 'V']).to_string(),
        latest_version,
        tag_name: tag_name.to_string(),
        release_url,
        is_newer,
    })
}

pub async fn fetch_latest_release() -> Result<ReleaseUpdateInfo, String> {
    let session = soup::Session::new();
    session.set_timeout(15);
    session.set_user_agent(crate::browser::network::HARDENED_USER_AGENT);

    let msg = soup::Message::new("GET", LATEST_RELEASE_API_URL).map_err(|e| e.to_string())?;
    if let Some(headers) = msg.request_headers() {
        headers.append("Accept", "application/vnd.github+json");
    }

    let cancellable = gio::Cancellable::new();
    let redirect_cancel = cancellable.clone();
    msg.connect_restarted(move |m| {
        if !is_https_uri(m.uri().as_ref()) {
            redirect_cancel.cancel();
        }
    });
    let (tx, rx) = crate::browser::async_util::oneshot::channel();
    let cancel_send = cancellable.clone();
    session.send_async(
        &msg,
        glib::Priority::DEFAULT,
        Some(&cancel_send),
        move |res| {
            let _ = tx.send(res);
        },
    );

    let stream = rx
        .await
        .map_err(|_| "Update check request cancelled".to_string())?
        .map_err(|e| e.to_string())?;

    if !is_https_uri(msg.uri().as_ref()) {
        cancellable.cancel();
        return Err("Update check redirected to non-HTTPS URI".to_string());
    }

    let status = msg.status();
    if status != soup::Status::Ok {
        return Err(format!("GitHub API returned HTTP {status:?}"));
    }

    if let Some(headers) = msg.response_headers() {
        let cl = headers.content_length();
        if cl > MAX_RELEASE_JSON_BYTES as i64 {
            cancellable.cancel();
            return Err(format!("GitHub API response too large ({cl} bytes)"));
        }
    }

    let mut raw = Vec::new();
    loop {
        let (chunk_tx, chunk_rx) = crate::browser::async_util::oneshot::channel();
        stream.read_bytes_async(
            32 * 1024,
            glib::Priority::DEFAULT,
            Some(&cancellable),
            move |res| {
                let _ = chunk_tx.send(res);
            },
        );
        let chunk = chunk_rx
            .await
            .map_err(|_| "Update check stream cancelled".to_string())?
            .map_err(|e| e.to_string())?;
        if chunk.is_empty() {
            break;
        }
        if raw.len().saturating_add(chunk.len()) > MAX_RELEASE_JSON_BYTES {
            cancellable.cancel();
            return Err(format!(
                "GitHub API response exceeded {MAX_RELEASE_JSON_BYTES} bytes"
            ));
        }
        raw.extend_from_slice(&chunk);
    }

    let body = std::str::from_utf8(&raw).map_err(|e| e.to_string())?;
    parse_latest_release_json(body, CURRENT_VERSION)
        .ok_or_else(|| "Invalid GitHub release JSON payload".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_semver() {
        assert_eq!(parse_semver("0.1.2"), Some((0, 1, 2)));
        assert_eq!(parse_semver("v0.1.3"), Some((0, 1, 3)));
        assert_eq!(parse_semver("V1.2.0-beta.1"), Some((1, 2, 0)));
        assert_eq!(parse_semver("0.2"), Some((0, 2, 0)));
        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("invalid"), None);
    }

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("0.1.2", "v0.1.3"));
        assert!(is_newer_version("0.1.2", "0.2.0"));
        assert!(is_newer_version("0.1.2", "v1.0.0"));
        assert!(!is_newer_version("0.1.2", "v0.1.2"));
        assert!(!is_newer_version("0.1.2", "v0.1.1"));
        assert!(!is_newer_version("0.1.2", "0.1.0"));
    }

    #[test]
    fn test_parse_latest_release_json() {
        let sample = r#"{
            "tag_name": "v0.1.3",
            "html_url": "https://github.com/dezaetterg/take-web/releases/tag/v0.1.3"
        }"#;
        let info = parse_latest_release_json(sample, "0.1.2").expect("valid release json");
        assert!(info.is_newer);
        assert_eq!(info.tag_name, "v0.1.3");
        assert_eq!(info.latest_version, "0.1.3");
        assert_eq!(
            info.release_url,
            "https://github.com/dezaetterg/take-web/releases/tag/v0.1.3"
        );

        let same_ver = parse_latest_release_json(sample, "0.1.3").expect("valid release json");
        assert!(!same_ver.is_newer);
    }

    #[test]
    fn test_release_json_rejects_draft_prerelease_and_url_traversal() {
        let draft = r#"{"tag_name":"v0.3.0","draft":true,"html_url":"https://github.com/dezaetterg/take-web/releases/tag/v0.3.0"}"#;
        assert!(parse_latest_release_json(draft, "0.2.0").is_none());

        let pre = r#"{"tag_name":"v0.3.0","prerelease":true,"html_url":"https://github.com/dezaetterg/take-web/releases/tag/v0.3.0"}"#;
        assert!(parse_latest_release_json(pre, "0.2.0").is_none());

        let bad_tag = r#"{"tag_name":"v0.3.0/../../evil","html_url":"https://github.com/dezaetterg/take-web/releases/tag/v0.3.0"}"#;
        assert!(parse_latest_release_json(bad_tag, "0.2.0").is_none());

        let traversal = r#"{"tag_name":"v0.3.0","html_url":"https://github.com/dezaetterg/take-web/releases/tag/../../evil"}"#;
        let info = parse_latest_release_json(traversal, "0.2.0").expect("valid tag");
        assert_eq!(info.release_url, RELEASES_PAGE_URL);
        assert_eq!(
            sanitize_release_url("https://evil.example/dezaetterg/take-web/releases/tag/v1"),
            RELEASES_PAGE_URL
        );
    }
}
