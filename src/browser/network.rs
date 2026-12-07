use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4::gio;
use webkit6::{
    CookieAcceptPolicy, MemoryPressureSettings, NetworkSession, TLSErrorsPolicy, WebsiteDataTypes,
};

/// Standard Accept header for WebKit (eliminates libsoup/WebKitGTK fingerprinting)
#[cfg(test)]
pub const HARDENED_ACCEPT_HEADER: &str =
    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
/// Standard Accept-Encoding header supported by libsoup3 / WebKitGTK
#[allow(dead_code)]
pub const HARDENED_ACCEPT_ENCODING_HEADER: &str =
    takeweb_privacy::headers::HARDENED_ACCEPT_ENCODING;
/// Standardized native Linux WebKitGTK User-Agent for Hardened profile (matches host OS, JSC stack, GnuTLS, and upstream GNOME Web/Epiphany default)
pub const HARDENED_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";

pub const HARDENED_TLS_PRIORITY: &str = "NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2";

pub fn apply_tls_hardening() {
    static TLS_INIT: std::sync::Once = std::sync::Once::new();
    TLS_INIT.call_once(|| {
        if std::env::var_os("G_TLS_GNUTLS_PRIORITY").is_none() {
            std::env::set_var("G_TLS_GNUTLS_PRIORITY", HARDENED_TLS_PRIORITY);
        }
    });
}

#[derive(Clone)]
pub struct NetworkManager {
    session: NetworkSession,
    https_only: Rc<Cell<bool>>,
}

impl NetworkManager {
    /// Creates and initializes the shared NetworkSession with persistent disk cache,
    /// ITP enabled, strict TLS policy, and memory limits.
    pub fn new() -> Self {
        apply_tls_hardening();
        let mut cache_dir = glib::user_cache_dir();
        cache_dir.push("takeweb");
        cache_dir.push("http-cache");

        let mut data_dir = glib::user_data_dir();
        data_dir.push("takeweb");
        data_dir.push("network-data");

        if let Err(err) = std::fs::create_dir_all(&cache_dir) {
            log::warn!(
                "Could not create http-cache directory {}: {err}",
                cache_dir.display()
            );
        }
        if let Err(err) = std::fs::create_dir_all(&data_dir) {
            log::warn!(
                "Could not create network data directory {}: {err}",
                data_dir.display()
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p700 = std::fs::Permissions::from_mode(0o700);
            for dir in [
                cache_dir.parent(),
                Some(cache_dir.as_path()),
                data_dir.parent(),
                Some(data_dir.as_path()),
            ]
            .into_iter()
            .flatten()
            {
                let _ = std::fs::set_permissions(dir, p700.clone());
            }
        }

        let cache_str = cache_dir.to_str();
        let data_str = data_dir.to_str();

        static MEMORY_PRESSURE_ONCE: std::sync::Once = std::sync::Once::new();
        MEMORY_PRESSURE_ONCE.call_once(|| {
            // 1. Memory pressure configuration (must be configured before creating first NetworkSession):
            // Dynamically configured according to physical RAM and memory pressure:
            // <=4GB: 384MB, <=8GB: 512MB, >8GB: 768MB with progressive cleanup thresholds.
            let (limit_mb, cons_threshold, strict_threshold, kill_threshold) =
                crate::browser::performance::detect_memory_pressure_plan();
            let mut pressure = MemoryPressureSettings::new();
            pressure.set_memory_limit(limit_mb);
            // Set in descending order (kill -> strict -> conservative) so that
            // conservative < strict < kill invariant holds at every step against defaults.
            pressure.set_kill_threshold(kill_threshold);
            pressure.set_strict_threshold(strict_threshold);
            pressure.set_conservative_threshold(cons_threshold);
            pressure.set_poll_interval(5.0);
            NetworkSession::set_memory_pressure_settings(&mut pressure);
            log::info!(
                "NetworkSession memory pressure configured: limit={}MB (cons={:.2}, strict={:.2}, kill={:.2})",
                limit_mb,
                cons_threshold,
                strict_threshold,
                kill_threshold,
            );
        });

        static CACHE_PRUNE_ONCE: std::sync::Once = std::sync::Once::new();
        CACHE_PRUNE_ONCE.call_once(|| {
            const MAX_DISK_CACHE_BYTES: u64 = 500 * 1024 * 1024;
            Self::prune_disk_cache_dir(&cache_dir, MAX_DISK_CACHE_BYTES);
        });

        // 2. Persistent NetworkSession using ~/.cache/takeweb/http-cache/
        let session = NetworkSession::new(data_str, cache_str);

        // 3. Intelligent Tracking Prevention (ITP) & default third-party cookie isolation
        session.set_itp_enabled(true);
        if let Some(cm) = session.cookie_manager() {
            cm.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
        }

        // 4. Enable favicon database
        if let Some(dm) = session.website_data_manager() {
            dm.set_favicons_enabled(true);
        }

        // 5. Strict TLS policy for HTTPS-Only mode
        session.set_tls_errors_policy(TLSErrorsPolicy::Fail);

        log::info!(
            "NetworkSession initialized: cache_dir={}, itp=true, https_only=true",
            cache_dir.display(),
        );

        Self {
            session,
            https_only: Rc::new(Cell::new(true)),
        }
    }

    /// Creates an isolated in-memory ephemeral NetworkSession for Private Browsing.
    pub fn new_ephemeral() -> Self {
        let session = NetworkSession::new_ephemeral();
        session.set_itp_enabled(true);
        if let Some(cm) = session.cookie_manager() {
            cm.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
        }
        if let Some(dm) = session.website_data_manager() {
            dm.set_favicons_enabled(false);
        }
        session.set_tls_errors_policy(TLSErrorsPolicy::Fail);
        Self {
            session,
            https_only: Rc::new(Cell::new(true)),
        }
    }

    /// Accessor for the underlying WebKit NetworkSession.
    pub fn session(&self) -> &NetworkSession {
        &self.session
    }

    /// Returns whether HTTPS-Only mode is currently enabled on this NetworkManager.
    pub fn is_https_only(&self) -> bool {
        self.https_only.get()
    }

    /// Toggles Intelligent Tracking Prevention (ITP).
    pub fn set_itp_enabled(&self, enabled: bool) {
        self.session.set_itp_enabled(enabled);
        log::info!("ITP set to: {enabled}");
    }

    /// Toggles HTTPS-Only mode enforcement.
    pub fn set_https_only(&self, enabled: bool) {
        self.https_only.set(enabled);
        log::info!("HTTPS-Only mode set to: {enabled}");
    }

    /// Parses a string cookie policy setting into a WebKit CookieAcceptPolicy.
    pub fn parse_cookie_policy(policy_str: &str) -> CookieAcceptPolicy {
        match policy_str {
            "always" => CookieAcceptPolicy::Always,
            "never" => CookieAcceptPolicy::Never,
            _ => CookieAcceptPolicy::NoThirdParty,
        }
    }

    /// Updates WebKit cookie accept policy.
    pub fn set_cookie_policy(&self, policy_str: &str) {
        if let Some(cm) = self.session.cookie_manager() {
            cm.set_accept_policy(Self::parse_cookie_policy(policy_str));
            log::info!("Cookie accept policy updated to: {policy_str}");
        }
    }

    /// Checks if a URL should be upgraded from `http://` to `https://`.
    /// Localhost, `.local`/`.lan`/`.internal` hosts, loopback, and private/link-local LAN IPs
    /// are spared while lookalike domains such as `localhost.evil.com` are still upgraded.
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
            url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
            url::Host::Ipv6(ip) => {
                let seg0 = ip.segments()[0];
                let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
                let is_link_local = (seg0 & 0xffc0) == 0xfe80;
                ip.is_loopback() || is_unique_local || is_link_local
            }
        };
        if is_local_or_lan {
            None
        } else {
            Some(format!("https://{rest}"))
        }
    }

    /// Calculates recursive directory size in bytes, skipping symlinks.
    pub fn get_dir_size(dir: &Path) -> u64 {
        let mut total = 0u64;
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if ft.is_file() {
                    if let Ok(meta) = std::fs::symlink_metadata(&path) {
                        total = total.saturating_add(meta.len());
                    }
                } else if ft.is_dir() {
                    total = total.saturating_add(Self::get_dir_size(&path));
                }
            }
        }
        total
    }

    /// Recursively prunes oldest cache files if total size exceeds `max_bytes`.
    pub fn prune_disk_cache_dir(dir: &Path, max_bytes: u64) {
        let current_size = Self::get_dir_size(dir);
        if current_size <= max_bytes {
            return;
        }

        log::info!(
            "Disk cache size ({} bytes) exceeds limit ({} bytes), pruning oldest cache files...",
            current_size,
            max_bytes
        );

        let mut files = Vec::new();
        Self::collect_files(dir, &mut files);

        // Sort oldest first
        files.sort_by_key(|(_, _, modified)| *modified);

        let mut to_free = current_size.saturating_sub(max_bytes);
        for (path, size, _) in files {
            if to_free == 0 {
                break;
            }
            if let Err(err) = std::fs::remove_file(&path) {
                log::warn!("Could not remove cache file {}: {err}", path.display());
            } else {
                to_free = to_free.saturating_sub(size);
            }
        }
    }

    fn collect_files(dir: &Path, files: &mut Vec<(PathBuf, u64, std::time::SystemTime)>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if ft.is_file() {
                    if let Ok(meta) = std::fs::symlink_metadata(&path) {
                        let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                        files.push((path, meta.len(), mtime));
                    }
                } else if ft.is_dir() {
                    Self::collect_files(&path, files);
                }
            }
        }
    }

    /// Clears the WebKit disk and memory caches via WebsiteDataManager.
    pub fn clear_cache(&self) {
        if let Some(dm) = self.session.website_data_manager() {
            dm.clear(
                WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE,
                glib::TimeSpan::from_seconds(0),
                None::<&gio::Cancellable>,
                |res| {
                    if let Err(err) = res {
                        log::warn!("Failed to clear WebKit cache: {err}");
                    } else {
                        log::info!("WebKit HTTP cache cleared successfully");
                    }
                },
            );
        }
    }

    /// Standardizes outgoing request headers (Accept, Accept-Language, and Client Hints)
    /// when anti-fingerprinting or language standardization is enabled. Spares images,
    /// fonts, stylesheets, and media subresources from header rewriting to preserve HTTP/2 compression.
    #[cfg(test)]
    pub fn sanitize_request_headers(
        request: &webkit6::URIRequest,
        sanitize_fp_headers: bool,
        standardize_language: bool,
    ) {
        if !sanitize_fp_headers && !standardize_language {
            return;
        }
        let Some(headers) = request.http_headers() else {
            return;
        };

        // Do not touch subresources like images, stylesheets, media, fonts
        if let Some(accept) = headers.one("Accept") {
            let acc_lower = accept.to_ascii_lowercase();
            if acc_lower.contains("image/")
                || acc_lower.contains("text/css")
                || acc_lower.contains("font/")
                || acc_lower.contains("audio/")
                || acc_lower.contains("video/")
            {
                return;
            }
        }

        // Fast-path extension check for image/font resources (ignore query/fragment suffixes)
        if let Some(uri) = request.uri() {
            let path_part = uri
                .split(['?', '#'])
                .next()
                .unwrap_or(uri.as_str())
                .to_ascii_lowercase();
            if path_part.ends_with(".png")
                || path_part.ends_with(".jpg")
                || path_part.ends_with(".jpeg")
                || path_part.ends_with(".webp")
                || path_part.ends_with(".gif")
                || path_part.ends_with(".svg")
                || path_part.ends_with(".ico")
                || path_part.ends_with(".avif")
                || path_part.ends_with(".woff")
                || path_part.ends_with(".woff2")
                || path_part.ends_with(".ttf")
            {
                return;
            }
        }

        if sanitize_fp_headers {
            let should_replace_accept = match headers.one("Accept") {
                Some(acc) => acc.contains("q=0.01"),
                None => false,
            };
            if should_replace_accept {
                headers.replace("Accept", HARDENED_ACCEPT_HEADER);
            }

            // Remove Chromium / Linux Client Hints headers
            headers.remove("Sec-CH-UA");
            headers.remove("Sec-CH-UA-Mobile");
            headers.remove("Sec-CH-UA-Platform");
            headers.remove("Sec-CH-UA-Model");
            headers.remove("Sec-CH-UA-Platform-Version");
        }

        let accept_lang = if standardize_language {
            crate::i18n::UiLanguage::En.accept_language_header()
        } else {
            crate::i18n::current_language().accept_language_header()
        };
        headers.replace("Accept-Language", accept_lang);
    }
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enforce_https_upgrade() {
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://example.com"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://apple.com/mac"),
            Some("https://apple.com/mac".to_string())
        );
        // Must NOT exempt lookalike domains starting with "localhost"
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://localhost.evil.com/login"),
            Some("https://localhost.evil.com/login".to_string())
        );
        // Spares localhost, .local, loopback, and private/link-local LAN IPs
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://localhost:3000"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://app.localhost:5173"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://printer.local/"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://127.0.0.1:8080"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://127.0.0.2:8080"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://192.168.1.1/admin"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://10.0.0.5:8000/"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://172.16.0.1/"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://[::1]:8080"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("http://[fe80::1]/"),
            None
        );
        assert_eq!(
            NetworkManager::enforce_https_upgrade("HTTP://EXAMPLE.COM/login?next=1").as_deref(),
            Some("https://EXAMPLE.COM/login?next=1")
        );
        // Already https or custom schemes
        assert_eq!(
            NetworkManager::enforce_https_upgrade("https://example.com"),
            None
        );
        assert_eq!(NetworkManager::enforce_https_upgrade("take://start"), None);
    }

    #[test]
    fn test_cache_dir_pruning() {
        let temp_dir = std::env::temp_dir().join("take_cache_test");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);

        let file1 = temp_dir.join("cache_1.bin");
        let file2 = temp_dir.join("cache_2.bin");

        let _ = std::fs::write(&file1, vec![0u8; 1000]);
        // Slight pause to ensure different timestamps
        std::thread::sleep(std::time::Duration::from_millis(15));
        let _ = std::fs::write(&file2, vec![0u8; 1000]);

        assert_eq!(NetworkManager::get_dir_size(&temp_dir), 2000);

        // Prune to 1500 bytes (should delete file1)
        NetworkManager::prune_disk_cache_dir(&temp_dir, 1500);
        assert!(NetworkManager::get_dir_size(&temp_dir) <= 1500);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_cache_dir_pruning_ignores_symlinks() {
        let base_dir = std::env::temp_dir().join("take_cache_symlink_test");
        let cache_dir = base_dir.join("cache");
        let outside_file = base_dir.join("outside_secret.txt");
        let _ = std::fs::remove_dir_all(&base_dir);
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::write(&outside_file, vec![b'x'; 5000]);

        let link_path = cache_dir.join("symlink_entry");
        std::os::unix::fs::symlink(&outside_file, &link_path).unwrap();
        let real_file = cache_dir.join("real.bin");
        let _ = std::fs::write(&real_file, vec![0u8; 1000]);

        assert_eq!(NetworkManager::get_dir_size(&cache_dir), 1000);
        NetworkManager::prune_disk_cache_dir(&cache_dir, 500);
        assert!(outside_file.exists());
        assert!(!real_file.exists());

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn test_sanitize_request_headers_hardened() {
        let req = webkit6::URIRequest::new("https://example.com");
        if let Some(headers) = req.http_headers() {
            headers.append("Accept", "text/html, */*; q=0.01");
            headers.append("Accept-Language", "ru-RU");
            headers.append("Sec-CH-UA", "\"Chromium\";v=\"120\"");
        }
        NetworkManager::sanitize_request_headers(&req, true, false);
        if let Some(headers) = req.http_headers() {
            assert_eq!(
                headers.one("Accept").as_deref(),
                Some(HARDENED_ACCEPT_HEADER)
            );
            assert_eq!(
                headers.one("Accept-Language").as_deref(),
                Some(crate::i18n::current_language().accept_language_header())
            );
            assert_eq!(headers.one("Sec-CH-UA"), None);
        }

        let req_en = webkit6::URIRequest::new("https://example.com");
        if let Some(headers) = req_en.http_headers() {
            headers.append("Accept-Language", "ru-RU");
        }
        NetworkManager::sanitize_request_headers(&req_en, true, true);
        if let Some(headers) = req_en.http_headers() {
            assert_eq!(
                headers.one("Accept-Language").as_deref(),
                Some("en-US,en;q=0.9")
            );
        }
    }

    #[test]
    fn test_sanitize_request_headers_preserves_subresources() {
        let req = webkit6::URIRequest::new("https://example.com/image.png");
        if let Some(headers) = req.http_headers() {
            headers.append("Accept", "image/webp,image/*;q=0.8");
            headers.append("Sec-CH-UA", "\"Chromium\";v=\"120\"");
        }
        NetworkManager::sanitize_request_headers(&req, true, true);
        if let Some(headers) = req.http_headers() {
            assert_eq!(
                headers.one("Accept").as_deref(),
                Some("image/webp,image/*;q=0.8")
            );
            // Untouched for image subresources
            assert_eq!(
                headers.one("Sec-CH-UA").as_deref(),
                Some("\"Chromium\";v=\"120\"")
            );
        }
    }

    #[test]
    fn test_sanitize_request_headers_preserves_subresources_with_query() {
        let req = webkit6::URIRequest::new("https://example.com/image.png?width=512&format=png");
        if let Some(headers) = req.http_headers() {
            headers.append("Accept", "image/webp,image/*;q=0.8");
            headers.append("Sec-CH-UA", "\"Chromium\";v=\"120\"");
        }
        NetworkManager::sanitize_request_headers(&req, true, true);
        if let Some(headers) = req.http_headers() {
            assert_eq!(
                headers.one("Sec-CH-UA").as_deref(),
                Some("\"Chromium\";v=\"120\"")
            );
        }
    }

    #[test]
    fn test_hardened_user_agent_is_native_linux_webkit() {
        assert!(HARDENED_USER_AGENT.contains("X11; Linux x86_64"));
        assert!(HARDENED_USER_AGENT
            .contains("AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15"));
        assert!(!HARDENED_USER_AGENT.contains("Macintosh"));
        assert_eq!(
            NetworkManager::parse_cookie_policy("always"),
            CookieAcceptPolicy::Always
        );
        assert_eq!(
            NetworkManager::parse_cookie_policy("never"),
            CookieAcceptPolicy::Never
        );
        assert_eq!(
            NetworkManager::parse_cookie_policy("no_third_party"),
            CookieAcceptPolicy::NoThirdParty
        );
    }

    #[test]
    fn test_tls_hardening_priority() {
        assert_eq!(
            HARDENED_TLS_PRIORITY,
            "NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2"
        );
        assert!(HARDENED_TLS_PRIORITY.contains("VERS-TLS1.3"));
        assert!(HARDENED_TLS_PRIORITY.contains("VERS-TLS1.2"));
        assert!(HARDENED_TLS_PRIORITY.contains("-VERS-ALL"));

        std::env::remove_var("G_TLS_GNUTLS_PRIORITY");
        apply_tls_hardening();
        let prio = std::env::var("G_TLS_GNUTLS_PRIORITY").unwrap();
        assert_eq!(prio, HARDENED_TLS_PRIORITY);
    }
}
