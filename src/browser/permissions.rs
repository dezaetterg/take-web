//! WebKit permission request management and site permission models.
//!
//! Handles runtime hardware/capability access requests (geolocation, microphone,
//! camera, notifications, pointer lock, cross-site data access) initiated by web pages.
//! Provides origin extraction, request type inspection, and decision persistence.

use gtk4::prelude::*;
use webkit6::{
    GeolocationPermissionRequest, MediaKeySystemPermissionRequest, NotificationPermissionRequest,
    PermissionRequest, PointerLockPermissionRequest, UserMediaPermissionRequest,
    WebsiteDataAccessPermissionRequest,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionType {
    Geolocation,
    Microphone,
    Camera,
    CameraAndMicrophone,
    DisplayCapture,
    Notifications,
    PointerLock,
    WebsiteDataAccess,
    MediaKeySystem,
    Unknown,
}

impl PermissionType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Geolocation => "geolocation",
            Self::Microphone => "microphone",
            Self::Camera => "camera",
            Self::CameraAndMicrophone => "camera_and_microphone",
            Self::DisplayCapture => "display_capture",
            Self::Notifications => "notifications",
            Self::PointerLock => "pointer_lock",
            Self::WebsiteDataAccess => "website_data_access",
            Self::MediaKeySystem => "drm_media",
            Self::Unknown => "unknown",
        }
    }

    pub fn allows_persistence(&self) -> bool {
        !matches!(self, Self::DisplayCapture | Self::Unknown)
    }

    #[cfg(test)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "geolocation" => Self::Geolocation,
            "microphone" => Self::Microphone,
            "camera" => Self::Camera,
            "camera_and_microphone" => Self::CameraAndMicrophone,
            "display_capture" => Self::DisplayCapture,
            "notifications" => Self::Notifications,
            "pointer_lock" => Self::PointerLock,
            "website_data_access" => Self::WebsiteDataAccess,
            "drm_media" => Self::MediaKeySystem,
            _ => Self::Unknown,
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Geolocation => crate::i18n::tr("permission_bar.perm_geolocation"),
            Self::Microphone => crate::i18n::tr("permission_bar.perm_microphone"),
            Self::Camera => crate::i18n::tr("permission_bar.perm_camera"),
            Self::CameraAndMicrophone => crate::i18n::tr("permission_bar.perm_camera_microphone"),
            Self::DisplayCapture => crate::i18n::tr("permission_bar.perm_display_capture"),
            Self::Notifications => crate::i18n::tr("permission_bar.perm_notifications"),
            Self::PointerLock => crate::i18n::tr("permission_bar.perm_pointer_lock"),
            Self::WebsiteDataAccess => crate::i18n::tr("permission_bar.perm_storage"),
            Self::MediaKeySystem => crate::i18n::tr("permission_bar.perm_media_keys"),
            Self::Unknown => crate::i18n::tr("permission_bar.perm_unknown"),
        }
    }

    pub fn icon_name(&self) -> &'static str {
        match self {
            Self::Geolocation => "find-location-symbolic",
            Self::Microphone => "audio-input-microphone-symbolic",
            Self::Camera | Self::CameraAndMicrophone => "camera-web-symbolic",
            Self::DisplayCapture => "video-display-symbolic",
            Self::Notifications => "preferences-system-notifications-symbolic",
            Self::PointerLock => "input-mouse-symbolic",
            Self::WebsiteDataAccess => "drive-harddisk-symbolic",
            Self::MediaKeySystem => "media-optical-symbolic",
            Self::Unknown => "dialog-question-symbolic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequestInfo {
    pub origin: String,
    pub permission_type: PermissionType,
    pub description: String,
    pub icon_name: &'static str,
    pub extra_details: Option<String>,
    pub allow_remember: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedPermission {
    pub perm_type: PermissionType,
    pub extra_details: Option<String>,
    pub persistence_key: Option<String>,
}

fn normalize_domain_component(raw: Option<&str>) -> Option<String> {
    let clean = raw?.trim().trim_end_matches('.').to_ascii_lowercase();
    if clean.is_empty()
        || clean.len() > 253
        || clean.starts_with('.')
        || clean.starts_with('-')
        || clean.ends_with('-')
        || clean.contains("..")
    {
        return None;
    }
    if !clean
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    Some(clean)
}

/// Scopes cross-site storage access persistence to both requesting and top-level domains.
pub fn storage_access_permission_key(
    requesting_domain: Option<&str>,
    current_domain: Option<&str>,
) -> Option<String> {
    let req = normalize_domain_component(requesting_domain)?;
    let curr = normalize_domain_component(current_domain)?;
    Some(format!("website_data_access:{req}->{curr}"))
}

/// Returns `true` only when `origin` is a well-formed `http://` or `https://` origin.
pub fn is_persistable_origin(origin: &str) -> bool {
    let Ok(parsed) = url::Url::parse(origin.trim()) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some_and(|h| !h.is_empty())
}

/// Inspects a generic `webkit6::PermissionRequest` GInterface and identifies its
/// specific permission category, UI details, and scoped SQLite persistence key.
pub fn inspect_request_detailed(request: &PermissionRequest) -> InspectedPermission {
    if request
        .downcast_ref::<GeolocationPermissionRequest>()
        .is_some()
    {
        return InspectedPermission {
            perm_type: PermissionType::Geolocation,
            extra_details: None,
            persistence_key: Some(PermissionType::Geolocation.as_str().to_string()),
        };
    }

    if let Some(user_media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        if webkit6::functions::user_media_permission_is_for_display_device(user_media) {
            return InspectedPermission {
                perm_type: PermissionType::DisplayCapture,
                extra_details: None,
                persistence_key: None,
            };
        }
        let audio = user_media.is_for_audio_device();
        let video = user_media.is_for_video_device();
        let perm_type = match (audio, video) {
            (true, true) => PermissionType::CameraAndMicrophone,
            (false, true) => PermissionType::Camera,
            (true, false) => PermissionType::Microphone,
            (false, false) => PermissionType::Unknown,
        };
        return InspectedPermission {
            perm_type,
            extra_details: None,
            persistence_key: perm_type
                .allows_persistence()
                .then(|| perm_type.as_str().to_string()),
        };
    }

    if request
        .downcast_ref::<NotificationPermissionRequest>()
        .is_some()
    {
        return InspectedPermission {
            perm_type: PermissionType::Notifications,
            extra_details: None,
            persistence_key: Some(PermissionType::Notifications.as_str().to_string()),
        };
    }

    if request
        .downcast_ref::<PointerLockPermissionRequest>()
        .is_some()
    {
        return InspectedPermission {
            perm_type: PermissionType::PointerLock,
            extra_details: None,
            persistence_key: Some(PermissionType::PointerLock.as_str().to_string()),
        };
    }

    if let Some(storage) = request.downcast_ref::<WebsiteDataAccessPermissionRequest>() {
        let requesting = storage.requesting_domain().map(|d| d.to_string());
        let current = storage.current_domain().map(|d| d.to_string());
        let persistence_key =
            storage_access_permission_key(requesting.as_deref(), current.as_deref());
        let detail = match (requesting, current) {
            (Some(req), Some(curr)) if req != curr => Some(format!("{req} -> {curr}")),
            (Some(req), _) => Some(req),
            (_, Some(curr)) => Some(curr),
            _ => None,
        };
        return InspectedPermission {
            perm_type: PermissionType::WebsiteDataAccess,
            extra_details: detail,
            persistence_key,
        };
    }

    if request
        .downcast_ref::<MediaKeySystemPermissionRequest>()
        .is_some()
    {
        return InspectedPermission {
            perm_type: PermissionType::MediaKeySystem,
            extra_details: None,
            persistence_key: Some(PermissionType::MediaKeySystem.as_str().to_string()),
        };
    }

    InspectedPermission {
        perm_type: PermissionType::Unknown,
        extra_details: None,
        persistence_key: None,
    }
}

/// Extracts a clean origin (e.g. `https://meet.google.com`) or domain from a URI string.
pub fn extract_origin_from_uri(uri: &str) -> String {
    let trimmed = uri.trim();
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if parsed.scheme() == "take" {
            let host = parsed.host_str().unwrap_or("internal");
            return format!("take://{host}");
        }
        let origin = parsed.origin().ascii_serialization();
        if origin != "null" && !origin.is_empty() {
            return origin;
        }
        if let Some(host) = parsed.host_str() {
            return format!("{}://{}", parsed.scheme(), host);
        }
    }
    if let Some(without_scheme) = trimmed.split("://").nth(1) {
        let host = without_scheme.split('/').next().unwrap_or(trimmed);
        return host.to_string();
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_origin_from_uri() {
        assert_eq!(
            extract_origin_from_uri("https://meet.google.com/abc-xyz?auth=1"),
            "https://meet.google.com"
        );
        assert_eq!(
            extract_origin_from_uri("http://localhost:3000/dashboard"),
            "http://localhost:3000"
        );
        assert_eq!(
            extract_origin_from_uri("https://vk.com:8443/feed"),
            "https://vk.com:8443"
        );
        assert_eq!(
            extract_origin_from_uri("take://settings"),
            "take://settings"
        );
    }

    #[test]
    fn test_permission_type_roundtrip() {
        let types = [
            PermissionType::Geolocation,
            PermissionType::Microphone,
            PermissionType::Camera,
            PermissionType::CameraAndMicrophone,
            PermissionType::DisplayCapture,
            PermissionType::Notifications,
            PermissionType::PointerLock,
            PermissionType::WebsiteDataAccess,
            PermissionType::MediaKeySystem,
            PermissionType::Unknown,
        ];

        for p in types {
            assert_eq!(PermissionType::from_str(p.as_str()), p);
            assert!(!p.description().is_empty());
            assert!(!p.icon_name().is_empty());
        }
        assert!(!PermissionType::DisplayCapture.allows_persistence());
        assert!(!PermissionType::Unknown.allows_persistence());
        assert!(PermissionType::Microphone.allows_persistence());
    }

    #[test]
    fn storage_access_key_isolates_requesting_and_current_domains() {
        let k1 =
            storage_access_permission_key(Some("A.Tracker.example."), Some("Top.Example")).unwrap();
        let k2 =
            storage_access_permission_key(Some("b.tracker.example"), Some("top.example")).unwrap();
        assert_eq!(k1, "website_data_access:a.tracker.example->top.example");
        assert_ne!(k1, k2);
        assert_eq!(
            storage_access_permission_key(None, Some("top.example")),
            None
        );
        assert_eq!(
            storage_access_permission_key(Some("../evil"), Some("top.example")),
            None
        );
        assert_eq!(
            storage_access_permission_key(Some(""), Some("top.example")),
            None
        );
    }

    #[test]
    fn persistable_origin_accepts_only_http_and_https() {
        assert!(is_persistable_origin("https://meet.example"));
        assert!(is_persistable_origin("http://localhost:8080"));
        assert!(!is_persistable_origin("about:blank"));
        assert!(!is_persistable_origin("file:///tmp/test.html"));
        assert!(!is_persistable_origin("take://start"));
        assert!(!is_persistable_origin(""));
    }
}
