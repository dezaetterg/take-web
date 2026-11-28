use gtk4::gio;
use gtk4::glib;
use soup::prelude::*;

pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/dezaetterg/take-web/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/dezaetterg/take-web/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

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
    let tag_name = val.get("tag_name")?.as_str()?.trim();
    if tag_name.is_empty() {
        return None;
    }

    parse_semver(tag_name)?;

    let raw_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or(RELEASES_PAGE_URL);

    let release_url = if raw_url.starts_with("https://github.com/dezaetterg/take-web/") {
        raw_url.to_string()
    } else {
        RELEASES_PAGE_URL.to_string()
    };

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
    session.set_user_agent(&format!("TakeWeb/{CURRENT_VERSION}"));

    let msg = soup::Message::new("GET", LATEST_RELEASE_API_URL).map_err(|e| e.to_string())?;
    if let Some(headers) = msg.request_headers() {
        headers.append("Accept", "application/vnd.github+json");
    }

    let cancellable = gio::Cancellable::new();
    let (tx, rx) = crate::browser::async_util::oneshot::channel();
    session.send_and_read_async(
        &msg,
        glib::Priority::DEFAULT,
        Some(&cancellable),
        move |res| {
            let _ = tx.send(res);
        },
    );

    let bytes = rx
        .await
        .map_err(|_| "Update check request cancelled".to_string())?
        .map_err(|e| e.to_string())?;

    let status = msg.status();
    if status != soup::Status::Ok {
        return Err(format!("GitHub API returned HTTP {status:?}"));
    }

    let body = std::str::from_utf8(bytes.as_ref()).map_err(|e| e.to_string())?;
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
}
