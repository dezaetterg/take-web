use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{OnceLock, RwLock};

use gtk4::gio;
use gtk4::prelude::Cast;
use soup::prelude::SessionExt;
use webkit6::{
    CookieAcceptPolicy, CookiePersistentStorage, MemoryPressureSettings, NetworkProxyMode,
    NetworkProxySettings, NetworkSession, TLSErrorsPolicy, WebsiteDataTypes,
};

const FAIL_CLOSED_PROXY_URL: &str = "http://127.0.0.1:0";

fn active_proxy_slot() -> &'static RwLock<(String, String)> {
    static ACTIVE_PROXY: OnceLock<RwLock<(String, String)>> = OnceLock::new();
    ACTIVE_PROXY.get_or_init(|| RwLock::new(("default".to_string(), String::new())))
}

pub(crate) fn set_active_proxy_config(mode: &str, url: &str) {
    if let Ok(mut slot) = active_proxy_slot().write() {
        slot.0 = mode.to_string();
        slot.1 = url.to_string();
    }
}

pub(crate) fn active_proxy_config() -> (String, String) {
    active_proxy_slot()
        .read()
        .map(|g| (g.0.clone(), g.1.clone()))
        .unwrap_or_else(|_| ("default".to_string(), String::new()))
}

pub fn build_soup_proxy_resolver(mode: &str, url: &str) -> Option<gio::ProxyResolver> {
    match mode {
        "none" => Some(gio::SimpleProxyResolver::new(
            Some("direct://"),
            &[] as &[&str],
        )),
        "custom" => match NetworkManager::validate_proxy_url(url) {
            Ok(valid) if !valid.is_empty() => {
                Some(gio::SimpleProxyResolver::new(Some(&valid), &[] as &[&str]))
            }
            _ => Some(gio::SimpleProxyResolver::new(
                Some(FAIL_CLOSED_PROXY_URL),
                &[] as &[&str],
            )),
        },
        _ => None,
    }
}

pub fn create_hardened_soup_session(timeout_secs: u32) -> soup::Session {
    let session = soup::Session::new();
    session.set_timeout(timeout_secs);
    session.set_user_agent(HARDENED_USER_AGENT);
    let (mode, url) = active_proxy_config();
    if let Some(resolver) = build_soup_proxy_resolver(&mode, &url) {
        let proxy_resolver = resolver.upcast::<gio::ProxyResolver>();
        session.set_proxy_resolver(Some(&proxy_resolver));
    }
    session
}

/// Standard Accept-Encoding header supported by libsoup3 / WebKitGTK
#[allow(dead_code)]
pub const HARDENED_ACCEPT_ENCODING_HEADER: &str =
    takeweb_privacy::headers::HARDENED_ACCEPT_ENCODING;
/// Standardized native Linux WebKitGTK User-Agent for Hardened profile (matches host OS, JSC stack, GnuTLS, and upstream GNOME Web/Epiphany default)
pub const HARDENED_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";

pub const HARDENED_TLS_PRIORITY: &str = "SECURE128:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2:-CIPHER-ALL:+AES-256-GCM:+CHACHA20-POLY1305:+AES-128-GCM:-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA:-MAC-ALL:+AEAD:-SIGN-RSA-SHA1:-SIGN-ECDSA-SHA1";

/// Sets `G_TLS_GNUTLS_PRIORITY` once so GLib/GnuTLS restricts TLS to 1.2+.
/// Must be called from `main()` before spawning background threads.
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

        let fallback_root = || -> std::io::Result<PathBuf> {
            let runtime = glib::user_runtime_dir().join("takeweb-utf8");
            let root = if runtime.to_str().is_some() {
                runtime
            } else {
                #[cfg(unix)]
                let uid = {
                    extern "C" {
                        fn geteuid() -> u32;
                    }
                    unsafe { geteuid() }
                };
                #[cfg(not(unix))]
                let uid = 0u32;
                std::env::temp_dir().join(format!("takeweb-utf8-{uid}"))
            };
            crate::browser::fs_util::ensure_owned_private_dir(&root)?;
            Ok(root)
        };
        let resolve_fallback_dir = |leaf: &str| -> std::io::Result<PathBuf> {
            let alt = fallback_root()?.join(leaf);
            crate::browser::fs_util::ensure_owned_private_dir(&alt)?;
            Ok(alt)
        };
        let mut storage_paths_ok = true;
        let cache_dir = if cache_dir.to_str().is_some() {
            cache_dir
        } else {
            match resolve_fallback_dir("http-cache") {
                Ok(alt) => {
                    log::warn!(
                        "Cache path is non-UTF-8; using private fallback {}",
                        alt.display()
                    );
                    alt
                }
                Err(err) => {
                    log::error!("Failed to prepare private cache fallback: {err}");
                    storage_paths_ok = false;
                    cache_dir
                }
            }
        };
        let data_dir = if data_dir.to_str().is_some() {
            data_dir
        } else {
            match resolve_fallback_dir("network-data") {
                Ok(alt) => {
                    log::warn!(
                        "Data path is non-UTF-8; using private fallback {}",
                        alt.display()
                    );
                    alt
                }
                Err(err) => {
                    log::error!("Failed to prepare private data fallback: {err}");
                    storage_paths_ok = false;
                    data_dir
                }
            }
        };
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
            let prune_dir = cache_dir.clone();
            gio::spawn_blocking(move || {
                Self::prune_disk_cache_dir(&prune_dir, MAX_DISK_CACHE_BYTES);
            });
        });

        // 2. Persistent NetworkSession using ~/.cache/takeweb/http-cache/
        // Fail closed to an ephemeral session if non-UTF-8 fallback validation failed.
        let session = if storage_paths_ok && cache_str.is_some() && data_str.is_some() {
            NetworkSession::new(data_str, cache_str)
        } else {
            log::error!(
                "Falling back to ephemeral NetworkSession because storage dirs failed validation"
            );
            NetworkSession::new_ephemeral()
        };

        // 3. Persistent SQLite cookie jar (normal session only), ITP, and third-party cookie isolation
        session.set_itp_enabled(true);
        let cookie_db = Self::persistent_cookie_storage_path(&data_dir);
        let restrict_cookie_files = |base: &Path| {
            for suffix in ["", "-wal", "-shm"] {
                let candidate = PathBuf::from(format!("{}{suffix}", base.display()));
                if candidate.exists() {
                    crate::browser::fs_util::set_private_file_mode(&candidate);
                }
            }
        };
        restrict_cookie_files(&cookie_db);
        if let Some(cm) = session.cookie_manager() {
            if let Some(cookie_str) = cookie_db.to_str() {
                cm.set_persistent_storage(cookie_str, CookiePersistentStorage::Sqlite);
            }
            cm.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
        }
        restrict_cookie_files(&cookie_db);
        let cookie_db_deferred = cookie_db.clone();
        glib::timeout_add_seconds_local_once(2, move || {
            restrict_cookie_files(&cookie_db_deferred);
        });

        // 4. Enable favicon database
        if let Some(dm) = session.website_data_manager() {
            dm.set_favicons_enabled(true);
        }

        // 5. Strict TLS policy for HTTPS-Only mode
        session.set_tls_errors_policy(TLSErrorsPolicy::Fail);

        log::info!(
            "NetworkSession initialized: cache_dir={}, cookies_db={}, itp=true, https_only=true",
            cache_dir.display(),
            cookie_db.display(),
        );

        Self {
            session,
            https_only: Rc::new(Cell::new(true)),
        }
    }

    /// Returns the SQLite cookie storage path inside the normal-session network data directory.
    pub fn persistent_cookie_storage_path(data_dir: &Path) -> PathBuf {
        data_dir.join("cookies.sqlite")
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

    /// Validates a custom HTTP/HTTPS/SOCKS proxy URL. Empty string clears the proxy.
    pub fn validate_proxy_url(raw: &str) -> Result<String, &'static str> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(String::new());
        }
        if trimmed.len() > 512 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("invalid proxy URL length or characters");
        }
        let parsed = url::Url::parse(trimmed).map_err(|_| "invalid proxy URL")?;
        if !matches!(
            parsed.scheme(),
            "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
        ) {
            return Err("unsupported proxy scheme");
        }
        if parsed.host_str().is_none_or(str::is_empty) {
            return Err("proxy URL must include a host");
        }
        let lower_scheme = parsed.scheme();
        if lower_scheme == "socks5" || lower_scheme == "socks4" {
            let upgraded = if lower_scheme == "socks5" {
                "socks5h"
            } else {
                "socks4a"
            };
            if let Some(rest) = trimmed.get(lower_scheme.len()..) {
                return Ok(format!("{upgraded}{rest}"));
            }
        }
        Ok(trimmed.to_string())
    }

    /// Applies HTTP/SOCKS proxy configuration to this NetworkSession.
    pub fn apply_proxy_settings(&self, mode: &str, url: &str) {
        set_active_proxy_config(mode, url);
        match mode {
            "none" => {
                self.session
                    .set_proxy_settings(NetworkProxyMode::NoProxy, None);
                log::info!("Proxy mode set to: none");
            }
            "custom" => {
                match Self::validate_proxy_url(url) {
                    Ok(valid) if !valid.is_empty() => {
                        let settings = NetworkProxySettings::new(Some(&valid), &[]);
                        self.session
                            .set_proxy_settings(NetworkProxyMode::Custom, Some(&settings));
                        log::info!(
                            "Proxy mode set to: custom ({})",
                            sanitize_url_for_log(&valid)
                        );
                    }
                    _ => {
                        let settings = NetworkProxySettings::new(Some(FAIL_CLOSED_PROXY_URL), &[]);
                        self.session
                            .set_proxy_settings(NetworkProxyMode::Custom, Some(&settings));
                        log::warn!("Custom proxy URL empty or invalid; failing closed via local dead proxy");
                    }
                }
            }
            _ => {
                self.session
                    .set_proxy_settings(NetworkProxyMode::Default, None);
                log::info!("Proxy mode set to: default");
            }
        }
    }

    /// Checks if a URL should be upgraded from `http://` to `https://`.
    /// Localhost, `.local`/`.lan`/`.internal` hosts, loopback, and private/link-local LAN IPs
    /// are spared while lookalike domains such as `localhost.evil.com` are still upgraded.
    pub fn enforce_https_upgrade(url: &str) -> Option<String> {
        takeweb_privacy::https_only::enforce_https_upgrade(url)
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

    /// Clears history-correlated WebKit traces (HSTS cache and favicon database)
    /// while keeping active site logins/cookies intact.
    pub fn clear_history_traces(&self) {
        if let Some(dm) = self.session.website_data_manager() {
            dm.clear(
                WebsiteDataTypes::HSTS_CACHE,
                glib::TimeSpan::from_seconds(0),
                None::<&gio::Cancellable>,
                |res| {
                    if let Err(err) = res {
                        log::warn!("Failed to clear WebKit HSTS cache: {err}");
                    } else {
                        log::info!("WebKit HSTS cache cleared successfully");
                    }
                },
            );
            if let Some(fdb) = dm.favicon_database() {
                fdb.clear();
            }
        }
    }

    /// Clears all WebKit website data (cookies, localStorage, IndexedDB,
    /// Service Workers, HSTS cache, ITP data, DOM cache, and HTTP caches).
    pub fn clear_site_data(&self) {
        if let Some(dm) = self.session.website_data_manager() {
            dm.clear(
                WebsiteDataTypes::ALL,
                glib::TimeSpan::from_seconds(0),
                None::<&gio::Cancellable>,
                |res| {
                    if let Err(err) = res {
                        log::warn!("Failed to clear WebKit site data: {err}");
                    } else {
                        log::info!("WebKit site data cleared successfully");
                    }
                },
            );
            if let Some(fdb) = dm.favicon_database() {
                fdb.clear();
            }
        }
    }
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

fn suppress_url_logs_from_env() -> bool {
    std::env::var("TAKEWEB_NO_URL_LOGS").is_ok_and(|v| {
        let trimmed = v.trim();
        trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
    })
}

pub(crate) fn sanitize_url_for_log_with_policy(raw: &str, suppress_urls: bool) -> String {
    if suppress_urls {
        return "<redacted>".to_string();
    }
    let Ok(parsed) = url::Url::parse(raw) else {
        return "<redacted>".to_string();
    };
    match parsed.scheme() {
        "http" | "https" => {
            let Some(host) = parsed.host_str() else {
                return "<redacted>".to_string();
            };
            if let Some(port) = parsed.port() {
                format!("{}://{host}:{port}", parsed.scheme())
            } else {
                format!("{}://{host}", parsed.scheme())
            }
        }
        "take" => format!("take://{}", parsed.host_str().unwrap_or("")),
        "about" => raw.to_string(),
        scheme => format!("{scheme}://<redacted>"),
    }
}

pub fn sanitize_url_for_log(raw: &str) -> String {
    sanitize_url_for_log_with_policy(raw, suppress_url_logs_from_env())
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
            "SECURE128:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2:-CIPHER-ALL:+AES-256-GCM:+CHACHA20-POLY1305:+AES-128-GCM:-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA:-MAC-ALL:+AEAD:-SIGN-RSA-SHA1:-SIGN-ECDSA-SHA1"
        );
        assert!(HARDENED_TLS_PRIORITY.contains("+VERS-TLS1.3"));
        assert!(HARDENED_TLS_PRIORITY.contains("+VERS-TLS1.2"));
        assert!(HARDENED_TLS_PRIORITY.contains("-VERS-ALL"));
        assert!(HARDENED_TLS_PRIORITY.contains("-CIPHER-ALL"));
        assert!(HARDENED_TLS_PRIORITY.contains("-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA"));
        assert!(HARDENED_TLS_PRIORITY.contains("-MAC-ALL:+AEAD"));
        assert!(HARDENED_TLS_PRIORITY.contains("-SIGN-RSA-SHA1"));
        assert!(HARDENED_TLS_PRIORITY.contains("-SIGN-ECDSA-SHA1"));
        assert!(!HARDENED_TLS_PRIORITY.contains("CBC"));

        std::env::remove_var("G_TLS_GNUTLS_PRIORITY");
        apply_tls_hardening();
        let prio = std::env::var("G_TLS_GNUTLS_PRIORITY").unwrap();
        assert_eq!(prio, HARDENED_TLS_PRIORITY);
    }

    #[test]
    fn test_persistent_cookie_storage_path() {
        assert_eq!(
            NetworkManager::persistent_cookie_storage_path(Path::new("/tmp/net")),
            PathBuf::from("/tmp/net/cookies.sqlite")
        );
    }

    #[test]
    fn test_sanitize_url_for_log() {
        assert_eq!(
            sanitize_url_for_log("https://user:secret@example.com:8443/cb?token=abc#frag"),
            "https://example.com:8443"
        );
        assert_eq!(
            sanitize_url_for_log("http://news.example.org/article?id=42"),
            "http://news.example.org"
        );
        assert_eq!(
            sanitize_url_for_log("take://start/foo?bar=1"),
            "take://start"
        );
        assert_eq!(sanitize_url_for_log("about:blank"), "about:blank");
        assert_eq!(
            sanitize_url_for_log("data:text/html,secret"),
            "data://<redacted>"
        );
        assert_eq!(sanitize_url_for_log("not-a-valid-url"), "<redacted>");
        assert_eq!(
            sanitize_url_for_log_with_policy("https://example.com/secret?a=1", true),
            "<redacted>"
        );
        assert_eq!(
            sanitize_url_for_log_with_policy("take://start", true),
            "<redacted>"
        );
        assert_eq!(
            sanitize_url_for_log_with_policy("https://example.com/a?b=c", false),
            "https://example.com"
        );
    }

    #[test]
    fn validate_proxy_url_accepts_supported_schemes_and_rejects_bad_inputs() {
        assert_eq!(NetworkManager::validate_proxy_url("  ").unwrap(), "");
        assert_eq!(
            NetworkManager::validate_proxy_url("socks5h://127.0.0.1:9050").unwrap(),
            "socks5h://127.0.0.1:9050"
        );
        assert_eq!(
            NetworkManager::validate_proxy_url("socks5://127.0.0.1:9050").unwrap(),
            "socks5h://127.0.0.1:9050"
        );
        assert_eq!(
            NetworkManager::validate_proxy_url("SOCKS5://127.0.0.1:9050").unwrap(),
            "socks5h://127.0.0.1:9050"
        );
        assert_eq!(
            NetworkManager::validate_proxy_url("socks4://127.0.0.1:1080").unwrap(),
            "socks4a://127.0.0.1:1080"
        );
        assert_eq!(
            NetworkManager::validate_proxy_url("http://127.0.0.1:8080").unwrap(),
            "http://127.0.0.1:8080"
        );
        assert!(NetworkManager::validate_proxy_url("javascript:alert(1)").is_err());
        assert!(NetworkManager::validate_proxy_url("file:///etc/passwd").is_err());
        assert!(NetworkManager::validate_proxy_url("http://bad host:8080").is_err());
        assert!(NetworkManager::validate_proxy_url("socks5://").is_err());
        let too_long = format!("http://127.0.0.1:8080/{}", "a".repeat(520));
        assert!(NetworkManager::validate_proxy_url(&too_long).is_err());
    }

    #[test]
    fn build_soup_proxy_resolver_handles_all_modes_and_fails_closed() {
        use gtk4::gio::prelude::ProxyResolverExt;

        assert!(build_soup_proxy_resolver("default", "").is_none());

        let direct = build_soup_proxy_resolver("none", "").expect("none uses direct://");
        let direct_res = direct
            .lookup("https://example.com", None::<&gio::Cancellable>)
            .unwrap();
        assert_eq!(direct_res.as_slice(), &["direct://"]);

        let custom = build_soup_proxy_resolver("custom", "socks5://127.0.0.1:9050")
            .expect("valid custom proxy");
        let custom_res = custom
            .lookup("https://example.com", None::<&gio::Cancellable>)
            .unwrap();
        assert_eq!(custom_res.as_slice(), &["socks5h://127.0.0.1:9050"]);

        for bad in ["", "   ", "javascript:alert(1)", "http://bad host:8080"] {
            let fc = build_soup_proxy_resolver("custom", bad)
                .expect("invalid custom proxy must fail closed");
            let fc_res = fc
                .lookup("https://example.com", None::<&gio::Cancellable>)
                .unwrap();
            assert_eq!(fc_res.as_slice(), &[FAIL_CLOSED_PROXY_URL]);
        }
    }
}
