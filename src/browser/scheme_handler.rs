//! Native `take://` URI scheme.
//!
//! Internal pages (start page, welcome, privacy report, test suite) used to be
//! loaded through `file://`, which forced `allow_universal_access_from_file_urls`
//! to be enabled globally – any local HTML file could then read arbitrary files.
//! Serving them from memory through a registered scheme removes that need
//! entirely, and since every asset is embedded with `include_bytes!` there is no
//! filesystem path to traverse.

use gtk4::gio;
use webkit6::prelude::WebViewExt;
use webkit6::{soup, SecurityManager, URISchemeRequest, URISchemeResponse, WebContext};

pub const SCHEME: &str = "take";

/// Strict policy for first-party pages: no remote code, no framing, no `<base>`.
const INTERNAL_CSP: &str = "default-src 'none'; \
    script-src 'self' take:; \
    style-src 'self' 'unsafe-inline' take:; \
    img-src 'self' data: take:; \
    font-src 'self' data: take:; \
    connect-src 'self' take:; \
    form-action 'none'; \
    base-uri 'none'; \
    frame-ancestors 'none'";

/// The test suite needs inline handlers and arbitrary requests.
#[cfg(any(debug_assertions, test))]
const TEST_SUITE_CSP: &str = "default-src * data: blob: 'unsafe-inline' 'unsafe-eval'";

/// Internal Bergamot WASM host page CSP (`take://translator/`).
const TRANSLATOR_CSP: &str = "default-src 'self' take: take-bergamot: blob:; \
    script-src 'self' take: take-bergamot: blob: 'wasm-unsafe-eval'; \
    worker-src 'self' take: take-bergamot: blob:; \
    connect-src 'self' take: take-bergamot: data: blob:; \
    form-action 'none'; \
    base-uri 'none'; \
    frame-ancestors 'none'";

struct Asset {
    mime: &'static str,
    body: &'static [u8],
    csp: &'static str,
}

macro_rules! asset {
    ($mime:expr, $path:expr) => {
        Some(Asset {
            mime: $mime,
            body: include_bytes!(concat!("../../resources/", $path)),
            csp: INTERNAL_CSP,
        })
    };
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const JSON: &str = "application/json; charset=utf-8";
const PNG: &str = "image/png";
const WEBP: &str = "image/webp";

static TEST_SUITE_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Maps `take://<host>/<path>` onto an embedded resource.
fn lookup(host: &str, path: &str) -> Option<Asset> {
    lookup_with_test_mode(
        host,
        path,
        TEST_SUITE_ENABLED.load(std::sync::atomic::Ordering::Relaxed),
    )
}

fn lookup_with_test_mode(host: &str, path: &str, test_mode: bool) -> Option<Asset> {
    #[cfg(not(any(debug_assertions, test)))]
    let _ = test_mode;
    let path = path.trim_start_matches('/');
    match (host, path) {
        ("start", "" | "index.html") => asset!(HTML, "startpage/index.html"),
        ("start", "startpage.css") => asset!(CSS, "startpage/startpage.css"),
        ("start", "startpage.js") => asset!(JS, "startpage/startpage.js"),
        ("start", "takeweb.png") => {
            asset!(PNG, "icons/takeweb_256.png")
        }
        ("start", "purple_hills.png" | "purple_hills.webp") => {
            asset!(WEBP, "startpage/purple_hills.webp")
        }

        ("trackers" | "privacy", "" | "index.html") => asset!(HTML, "trackers/index.html"),
        ("trackers" | "privacy", "trackers.css") => asset!(CSS, "trackers/trackers.css"),
        ("trackers" | "privacy", "trackers.js") => asset!(JS, "trackers/trackers.js"),

        ("welcome", "" | "index.html") => asset!(HTML, "welcome/index.html"),
        ("welcome", "welcome.css") => asset!(CSS, "welcome/welcome.css"),
        ("welcome", "welcome.js") => asset!(JS, "welcome/welcome.js"),
        ("welcome", "takeweb.png") => {
            asset!(PNG, "icons/takeweb_256.png")
        }

        ("locales", "" | "current.json" | "current") => Some(Asset {
            mime: JSON,
            body: crate::i18n::get_current_locale_json().as_bytes(),
            csp: INTERNAL_CSP,
        }),
        ("locales", "en.json" | "en") => Some(Asset {
            mime: JSON,
            body: crate::i18n::EN_JSON.as_bytes(),
            csp: INTERNAL_CSP,
        }),
        ("locales", "ru.json" | "ru") => Some(Asset {
            mime: JSON,
            body: crate::i18n::RU_JSON.as_bytes(),
            csp: INTERNAL_CSP,
        }),

        #[cfg(any(debug_assertions, test))]
        ("test-suite", "" | "index.html") if test_mode => Some(Asset {
            mime: HTML,
            body: include_bytes!("../../resources/test-suite/index.html"),
            csp: TEST_SUITE_CSP,
        }),
        _ => None,
    }
}

fn parse(uri: &str) -> Option<(String, String)> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != SCHEME {
        return None;
    }
    Some((url.host_str()?.to_ascii_lowercase(), url.path().to_string()))
}

fn default_internal_cache_control() -> &'static str {
    // All `take://` assets are embedded in-memory (`include_bytes!`).
    // Using `max-age` alongside `Cross-Origin-Resource-Policy: same-origin`
    // on a `register_uri_scheme_as_local` custom scheme causes WebKit's
    // MemoryCache to reject cached CSS/JS subresources on repeat loads.
    "no-store"
}

fn respond(
    request: &URISchemeRequest,
    status: u32,
    reason: &str,
    mime: &str,
    csp: &str,
    body: &'static [u8],
) {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(body));
    let response = URISchemeResponse::new(&stream, body.len() as i64);
    response.set_status(status, Some(reason));
    response.set_content_type(mime);

    let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    headers.append("Content-Type", mime);
    headers.append("Content-Security-Policy", csp);
    headers.append("X-Content-Type-Options", "nosniff");
    headers.append("Referrer-Policy", "no-referrer");
    headers.append("Cross-Origin-Resource-Policy", "same-origin");
    headers.append("Cache-Control", default_internal_cache_control());
    response.set_http_headers(headers);

    request.finish_with_response(&response);
}

fn respond_owned(
    request: &URISchemeRequest,
    status: u32,
    reason: &str,
    mime: &str,
    csp: &str,
    body: Vec<u8>,
) {
    respond_owned_with_cache(request, status, reason, mime, csp, body, None);
}

fn respond_owned_with_cache(
    request: &URISchemeRequest,
    status: u32,
    reason: &str,
    mime: &str,
    csp: &str,
    body: Vec<u8>,
    cache_control: Option<&str>,
) {
    let len = body.len() as i64;
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(body));
    let response = URISchemeResponse::new(&stream, len);
    response.set_status(status, Some(reason));
    response.set_content_type(mime);

    let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    headers.append("Content-Type", mime);
    headers.append("Content-Security-Policy", csp);
    headers.append("X-Content-Type-Options", "nosniff");
    headers.append("Referrer-Policy", "no-referrer");
    headers.append("Cross-Origin-Resource-Policy", "same-origin");
    headers.append(
        "Cache-Control",
        cache_control.unwrap_or_else(|| default_internal_cache_control()),
    );
    response.set_http_headers(headers);

    request.finish_with_response(&response);
}

type PrivateWallpaperSlot = std::sync::RwLock<Option<(Vec<u8>, &'static str)>>;

static PRIVATE_CUSTOM_WALLPAPER: std::sync::OnceLock<PrivateWallpaperSlot> =
    std::sync::OnceLock::new();

pub fn normal_custom_wallpaper_path() -> std::path::PathBuf {
    glib::user_data_dir()
        .join("takeweb")
        .join("custom_wallpaper")
}

pub fn save_normal_custom_wallpaper(bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
    let dest = normal_custom_wallpaper_path();
    let parent = dest.parent();
    if let Some(parent_dir) = parent {
        crate::browser::fs_util::ensure_private_dir(parent_dir)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_file_name(format!("custom_wallpaper.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&tmp, &dest)?;
        #[cfg(unix)]
        if let Some(parent_dir) = parent {
            if let Ok(dir) = std::fs::File::open(parent_dir) {
                let _ = dir.sync_all();
            }
        }
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

pub fn delete_normal_custom_wallpaper() {
    let _ = std::fs::remove_file(normal_custom_wallpaper_path());
}

pub fn set_private_custom_wallpaper(bytes: Vec<u8>, mime: &'static str) {
    let lock = PRIVATE_CUSTOM_WALLPAPER.get_or_init(|| std::sync::RwLock::new(None));
    let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
    *guard = Some((bytes, mime));
}

pub fn clear_private_custom_wallpaper() {
    if let Some(lock) = PRIVATE_CUSTOM_WALLPAPER.get() {
        let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
}

pub fn detect_raster_wallpaper_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(&bytes[8..12], b"avif" | b"avis")
    {
        Some("image/avif")
    } else {
        None
    }
}

fn respond_normal_custom_wallpaper_async(request: &URISchemeRequest) {
    if crate::ui::window::is_safe_mode() {
        respond(
            request,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"404 Not Found",
        );
        return;
    }
    let is_non_ephemeral = request
        .web_view()
        .is_some_and(|v| v.network_session().is_some_and(|s| !s.is_ephemeral()));
    if !is_non_ephemeral {
        respond(
            request,
            403,
            "Forbidden",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"403 Forbidden",
        );
        return;
    }
    let path = normal_custom_wallpaper_path();
    let req = request.clone();
    glib::spawn_future_local(async move {
        let res = gio::spawn_blocking(move || std::fs::read(&path)).await;
        match res {
            Ok(Ok(bytes)) if !bytes.is_empty() => {
                if let Some(mime) = detect_raster_wallpaper_mime(&bytes) {
                    respond_owned_with_cache(
                        &req,
                        200,
                        "OK",
                        mime,
                        INTERNAL_CSP,
                        bytes,
                        Some("no-store"),
                    );
                    return;
                }
            }
            _ => {}
        }
        respond(
            &req,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"404 Not Found",
        );
    });
}

fn respond_private_custom_wallpaper(request: &URISchemeRequest) {
    let is_ephemeral = request
        .web_view()
        .is_some_and(|v| v.network_session().is_some_and(|s| s.is_ephemeral()));
    if !is_ephemeral {
        respond(
            request,
            403,
            "Forbidden",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"403 Forbidden",
        );
        return;
    }
    let data = PRIVATE_CUSTOM_WALLPAPER
        .get()
        .and_then(|lock| lock.read().unwrap_or_else(|e| e.into_inner()).clone());
    match data {
        Some((bytes, mime)) if !bytes.is_empty() => {
            respond_owned_with_cache(
                request,
                200,
                "OK",
                mime,
                INTERNAL_CSP,
                bytes,
                Some("no-store"),
            );
        }
        _ => respond(
            request,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"404 Not Found",
        ),
    }
}

fn respond_translator_file_async(
    request: &URISchemeRequest,
    file_path: std::path::PathBuf,
    mime: &'static str,
    not_found_body: &'static [u8],
) {
    let request = request.clone();
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || std::fs::read(&file_path)).await;
        match result {
            Ok(Ok(bytes)) => respond_owned(&request, 200, "OK", mime, TRANSLATOR_CSP, bytes),
            _ => respond(
                &request,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                TRANSLATOR_CSP,
                not_found_body,
            ),
        }
    });
}

pub fn resolve_favicon_path(path: &str) -> Option<std::path::PathBuf> {
    let raw = path.trim_start_matches('/');
    let domain = raw.strip_suffix(".png").unwrap_or(raw);
    let key = crate::browser::favicon::FaviconManager::sanitize_domain_key(domain)?;
    crate::browser::favicon::FaviconManager::global().cached_file_path(&key)
}

fn respond_favicon_async(request: &URISchemeRequest, path: &str) {
    let is_non_ephemeral = request
        .web_view()
        .is_some_and(|v| v.network_session().is_some_and(|s| !s.is_ephemeral()));
    if !is_non_ephemeral {
        respond(
            request,
            403,
            "Forbidden",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"403 Forbidden",
        );
        return;
    }
    let Some(file_path) = resolve_favicon_path(path) else {
        respond(
            request,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"404 Not Found",
        );
        return;
    };
    let req = request.clone();
    glib::spawn_future_local(async move {
        let res = gio::spawn_blocking(move || std::fs::read(&file_path)).await;
        match res {
            Ok(Ok(bytes)) if !bytes.is_empty() => {
                respond_owned(&req, 200, "OK", PNG, INTERNAL_CSP, bytes);
            }
            _ => {
                respond(
                    &req,
                    404,
                    "Not Found",
                    "text/plain; charset=utf-8",
                    INTERNAL_CSP,
                    b"404 Not Found",
                );
            }
        }
    });
}

fn handle_translator_host(request: &URISchemeRequest, path: &str) {
    let clean = path.trim_start_matches('/');
    match clean {
        "" | "index.html" => {
            respond(
                request,
                200,
                "OK",
                HTML,
                TRANSLATOR_CSP,
                crate::browser::translator::TRANSLATOR_HOST_HTML.as_bytes(),
            );
        }
        "host.js" => {
            respond(
                request,
                200,
                "OK",
                JS,
                TRANSLATOR_CSP,
                crate::browser::translator::TRANSLATOR_HOST_JS.as_bytes(),
            );
        }
        "bergamot-translator-worker.js" => {
            let file_path = crate::browser::translator::wasm_runtime_dir()
                .join("bergamot-translator-worker.js");
            respond_translator_file_async(request, file_path, JS, b"404 WASM Glue Not Found");
        }
        "bergamot-translator-worker.wasm" => {
            let file_path = crate::browser::translator::wasm_runtime_dir()
                .join("bergamot-translator-worker.wasm");
            respond_translator_file_async(
                request,
                file_path,
                "application/wasm",
                b"404 WASM Binary Not Found",
            );
        }
        p if p.starts_with("models/") && p.ends_with("/manifest.json") => {
            let pair = p["models/".len()..p.len() - "/manifest.json".len()].to_string();
            match crate::browser::translator::build_model_manifest_json(&pair) {
                Some(bytes) => respond_owned(request, 200, "OK", JSON, TRANSLATOR_CSP, bytes),
                None => respond(
                    request,
                    404,
                    "Not Found",
                    "text/plain; charset=utf-8",
                    TRANSLATOR_CSP,
                    b"404 Model Manifest Not Found",
                ),
            }
        }
        _ => respond(
            request,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            TRANSLATOR_CSP,
            b"404 Not Found",
        ),
    }
}

pub fn interpolate_html(raw_html: &str) -> String {
    let mut result = String::with_capacity(raw_html.len());
    let mut cursor = 0;
    while let Some(start_idx) = raw_html[cursor..].find("{{") {
        let abs_start = cursor + start_idx;
        result.push_str(&raw_html[cursor..abs_start]);
        if let Some(end_idx) = raw_html[abs_start..].find("}}") {
            let abs_end = abs_start + end_idx;
            let key = raw_html[abs_start + 2..abs_end].trim();
            if key == "current_lang" {
                result.push_str(crate::i18n::current_language_code());
            } else if key == "current_theme" {
                result.push_str(if crate::ui::styles::is_active_theme_dark() {
                    "dark"
                } else {
                    "light"
                });
            } else if key == "system_lang" {
                result.push_str(crate::i18n::detect_language(None).as_code());
            } else if key == "locales_json" {
                result.push_str(&crate::i18n::get_current_locale_json().replace("</", "<\\/"));
            } else if key == "locales_en_json" {
                result.push_str(&crate::i18n::EN_JSON.replace("</", "<\\/"));
            } else if key == "locales_ru_json" {
                result.push_str(&crate::i18n::RU_JSON.replace("</", "<\\/"));
            } else {
                result.push_str(crate::i18n::tr(key));
            }
            cursor = abs_end + 2;
        } else {
            result.push_str(&raw_html[abs_start..]);
            cursor = raw_html.len();
            break;
        }
    }
    result.push_str(&raw_html[cursor..]);
    result
}

fn handle(request: &URISchemeRequest) {
    let uri = request.uri().map(|u| u.to_string()).unwrap_or_default();

    // Internal pages are read-only documents.
    let method = request
        .http_method()
        .map(|m| m.to_string())
        .unwrap_or_else(|| "GET".into());
    if method != "GET" && method != "HEAD" {
        respond(
            request,
            405,
            "Method Not Allowed",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"405",
        );
        return;
    }

    if let Some((host, path)) = parse(&uri) {
        if host == "start" {
            let clean = path.trim_start_matches('/');
            if clean == "custom_wallpaper" {
                respond_normal_custom_wallpaper_async(request);
                return;
            }
            if clean == "private_custom_wallpaper" {
                respond_private_custom_wallpaper(request);
                return;
            }
        }
        if host == "translator" {
            handle_translator_host(request, &path);
            return;
        }
        if host == "favicon" {
            respond_favicon_async(request, &path);
            return;
        }
        if host == "error" {
            let dummy_err = glib::Error::new(
                glib::FileError::Noent,
                "Sample network error for take://error",
            );
            let (html, csp) =
                crate::browser::error_page::render_error_page_with_csp("take://error", &dummy_err);
            respond_owned(request, 200, "OK", HTML, &csp, html.into_bytes());
            return;
        }
    }

    match parse(&uri).and_then(|(host, path)| lookup(&host, &path)) {
        Some(asset) => {
            if asset.mime == HTML {
                if let Ok(raw_str) = std::str::from_utf8(asset.body) {
                    let interpolated = interpolate_html(raw_str);
                    respond_owned(
                        request,
                        200,
                        "OK",
                        asset.mime,
                        asset.csp,
                        interpolated.into_bytes(),
                    );
                    return;
                }
            }
            respond(request, 200, "OK", asset.mime, asset.csp, asset.body)
        }
        None => {
            log::debug!(
                "scheme not found: {}",
                crate::browser::network::sanitize_url_for_log(&uri)
            );
            respond(
                request,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                INTERNAL_CSP,
                b"404 Not Found",
            );
        }
    }
}

/// Strict allowlist resolver for `take-bergamot://wasm/<file>` and
/// `take-bergamot://models/<pair>/<file>`. Rejects any file or language pair
/// not explicitly declared in `crate::browser::translator`.
pub fn resolve_bergamot_file(uri: &str) -> Option<(std::path::PathBuf, &'static str)> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != crate::browser::translator::BERGAMOT_SCHEME {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path().trim_start_matches('/');
    if path.is_empty() || path.contains("..") || path.contains('\\') {
        return None;
    }

    match host.as_str() {
        "wasm" => {
            let asset = crate::browser::translator::WASM_RUNTIME_ASSETS
                .iter()
                .find(|a| a.filename == path)?;
            let mime = if asset.filename.ends_with(".wasm") {
                "application/wasm"
            } else {
                JS
            };
            Some((
                crate::browser::translator::wasm_runtime_dir().join(asset.filename),
                mime,
            ))
        }
        "models" => {
            let (pair, filename) = path.split_once('/')?;
            let spec = crate::browser::translator::find_model_spec(pair)?;
            let file_asset = spec.files.iter().find(|f| f.filename == filename)?;
            Some((
                crate::browser::translator::model_pair_dir(spec.pair).join(file_asset.filename),
                "application/octet-stream",
            ))
        }
        _ => None,
    }
}

pub fn resolve_bergamot_manifest_pair(uri: &str) -> Option<String> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != crate::browser::translator::BERGAMOT_SCHEME {
        return None;
    }
    if url
        .host_str()
        .is_none_or(|h| !h.eq_ignore_ascii_case("models"))
    {
        return None;
    }
    let path = url.path().trim_start_matches('/');
    if path.is_empty() || path.contains("..") || path.contains('\\') {
        return None;
    }
    let pair = path.strip_suffix("/manifest.json")?;
    if pair.is_empty() || pair.contains('/') {
        return None;
    }
    crate::browser::translator::find_model_spec(pair).map(|spec| spec.pair.to_string())
}

fn is_translator_url(raw: &str) -> bool {
    url::Url::parse(raw).is_ok_and(|u| {
        u.scheme() == SCHEME
            && u.host_str()
                .is_some_and(|h| h.eq_ignore_ascii_case("translator"))
    })
}

fn is_bergamot_request_authorized(
    view_uri: Option<&str>,
    origin: Option<&str>,
    referer: Option<&str>,
) -> bool {
    if let Some(uri) = view_uri {
        return is_translator_url(uri);
    }
    let has_translator_origin = origin.is_some_and(is_translator_url);
    let has_translator_referer = referer.is_some_and(is_translator_url);
    let bad_origin = origin.is_some_and(|o| !is_translator_url(o));
    let bad_referer = referer.is_some_and(|r| !is_translator_url(r));
    !bad_origin && !bad_referer && (has_translator_origin || has_translator_referer)
}

fn handle_bergamot(request: &URISchemeRequest) {
    let view_uri = request
        .web_view()
        .map(|v| v.uri().map(|u| u.to_string()).unwrap_or_default());
    let (origin, referer) = if let Some(headers) = request.http_headers() {
        (
            headers.one("Origin").map(|s| s.to_string()),
            headers.one("Referer").map(|s| s.to_string()),
        )
    } else {
        (None, None)
    };
    if !is_bergamot_request_authorized(view_uri.as_deref(), origin.as_deref(), referer.as_deref()) {
        respond(
            request,
            403,
            "Forbidden",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"403 Forbidden",
        );
        return;
    }

    let uri = request.uri().map(|u| u.to_string()).unwrap_or_default();
    let method = request
        .http_method()
        .map(|m| m.to_string())
        .unwrap_or_else(|| "GET".into());

    if method != "GET" && method != "HEAD" {
        respond(
            request,
            405,
            "Method Not Allowed",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"405",
        );
        return;
    }

    if let Some(pair) = resolve_bergamot_manifest_pair(&uri) {
        if let Some(bytes) = crate::browser::translator::build_model_manifest_json(&pair) {
            let len = bytes.len() as i64;
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
            let response = URISchemeResponse::new(&stream, len);
            response.set_status(200, Some("OK"));
            response.set_content_type(JSON);

            let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
            headers.append("Content-Type", JSON);
            headers.append("Access-Control-Allow-Origin", "take://translator");
            headers.append("Cross-Origin-Resource-Policy", "same-site");
            headers.append("X-Content-Type-Options", "nosniff");
            headers.append("Cache-Control", "no-store");
            response.set_http_headers(headers);

            request.finish_with_response(&response);
        } else {
            respond(
                request,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                INTERNAL_CSP,
                b"404 Not Found",
            );
        }
        return;
    }

    let Some((file_path, mime)) = resolve_bergamot_file(&uri) else {
        respond(
            request,
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            INTERNAL_CSP,
            b"404 Not Found",
        );
        return;
    };

    let request = request.clone();
    glib::spawn_future_local(async move {
        let log_path = file_path.clone();
        let read_res = gio::spawn_blocking(move || std::fs::read(&file_path)).await;
        match read_res {
            Ok(Ok(bytes)) => {
                let len = bytes.len() as i64;
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                let response = URISchemeResponse::new(&stream, len);
                response.set_status(200, Some("OK"));
                response.set_content_type(mime);

                let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
                headers.append("Content-Type", mime);
                headers.append("Access-Control-Allow-Origin", "take://translator");
                headers.append("Cross-Origin-Resource-Policy", "same-site");
                headers.append("X-Content-Type-Options", "nosniff");
                headers.append("Cache-Control", "no-store");
                response.set_http_headers(headers);

                request.finish_with_response(&response);
            }
            Ok(Err(err)) => {
                log::warn!("take-bergamot failed to open {:?}: {err}", log_path);
                respond(
                    &request,
                    500,
                    "Internal Server Error",
                    "text/plain; charset=utf-8",
                    INTERNAL_CSP,
                    b"500 Error Reading Model",
                );
            }
            Err(err) => {
                log::warn!("take-bergamot spawn_blocking failed: {err:?}");
                respond(
                    &request,
                    500,
                    "Internal Server Error",
                    "text/plain; charset=utf-8",
                    INTERNAL_CSP,
                    b"500 Error Reading Model",
                );
            }
        }
    });
}

/// Registers `take://` and `take-bergamot://` and marks them as secure schemes.
pub fn register(context: &WebContext, test_mode: bool) {
    if test_mode {
        TEST_SUITE_ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    context.register_uri_scheme(SCHEME, handle);
    context.register_uri_scheme(crate::browser::translator::BERGAMOT_SCHEME, handle_bergamot);

    if let Some(security) = context.security_manager() {
        register_security(&security);
    }
}

fn register_security(security: &SecurityManager) {
    security.register_uri_scheme_as_secure(SCHEME);
    security.register_uri_scheme_as_display_isolated(SCHEME);
    security.register_uri_scheme_as_local(SCHEME);
    // Note: `take://` is display-isolated and local to prevent any cross-origin
    // requests or subresource probes from web pages into internal UI resources.
    // `take-bergamot://` is a separate read-only allowlisted scheme for local WASM & model weights.
    security.register_uri_scheme_as_secure(crate::browser::translator::BERGAMOT_SCHEME);
    security.register_uri_scheme_as_cors_enabled(crate::browser::translator::BERGAMOT_SCHEME);
}

/// Canonical form used when loading an internal page: `take://host/`.
/// The trailing slash makes relative asset URLs resolve under the same host.
pub fn canonical_load_url(logical: &str) -> Option<String> {
    let (host, _) = parse(logical)?;
    let host = if host == "privacy" {
        "trackers".to_string()
    } else {
        host
    };
    lookup(&host, "")?;
    let fragment = url::Url::parse(logical)
        .ok()
        .and_then(|u| u.fragment().map(str::to_owned));
    Some(match fragment {
        Some(f) => format!("{SCHEME}://{host}/#{f}"),
        None => format!("{SCHEME}://{host}/"),
    })
}

/// `take://welcome/#step2` → `take://welcome`. Returns `None` for non-internal URIs.
pub fn logical_from_uri(uri: &str) -> Option<String> {
    let (host, _) = parse(uri)?;
    Some(format!("{SCHEME}://{host}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_resolves_known_pages_and_rejects_traversal() {
        assert!(lookup("start", "/").is_some());
        assert!(lookup("start", "/startpage.css").is_some());
        assert!(lookup("welcome", "/").is_some());
        assert!(lookup("welcome", "/welcome.js").is_some());
        assert!(lookup("privacy", "/trackers.js").is_some());
        assert!(lookup("locales", "/current.json").is_some());
        assert!(lookup("locales", "/en.json").is_some());
        assert!(!TRANSLATOR_CSP.contains("'unsafe-inline'"));
        assert!(!TRANSLATOR_CSP.contains("'unsafe-eval'"));
        assert!(TRANSLATOR_CSP.contains("'wasm-unsafe-eval'"));
        assert!(lookup("locales", "/ru.json").is_some());
        assert!(lookup("start", "/../settings/settings.js").is_none());
        assert!(lookup("start", "/settings.js").is_none());
        assert!(lookup("settings", "/").is_none());
        assert!(lookup("evil", "/").is_none());
        assert!(lookup_with_test_mode("test-suite", "/", false).is_none());
        assert!(lookup_with_test_mode("test-suite", "/", true).is_some());
    }

    #[test]
    fn test_interpolate_html() {
        let template = "<html lang=\"{{current_lang}}\" data-theme=\"{{current_theme}}\" data-sys=\"{{system_lang}}\"><title>{{app.name}}</title><body>{{settings.header}}</body><script>{{locales_json}}</script><script>{{locales_en_json}}</script><script>{{locales_ru_json}}</script></html>";
        let rendered = interpolate_html(template);
        assert!(rendered.contains("TakeWeb"));
        assert!(rendered.contains("<html lang=\""));
        assert!(
            rendered.contains("data-theme=\"dark\"") || rendered.contains("data-theme=\"light\"")
        );
        assert!(rendered.contains("data-sys=\""));
        assert!(rendered.contains("\"app\":"));
        assert!(!rendered.contains("{{current_theme}}"));
        assert!(!rendered.contains("{{system_lang}}"));
        assert!(!rendered.contains("{{locales_en_json}}"));
        assert!(!rendered.contains("{{locales_ru_json}}"));
        assert!(!rendered.contains("</script><script></script>"));
    }

    #[test]
    fn canonical_urls_and_logical_names() {
        assert_eq!(
            canonical_load_url("take://start").as_deref(),
            Some("take://start/")
        );
        assert_eq!(
            canonical_load_url("take://privacy").as_deref(),
            Some("take://trackers/")
        );
        assert_eq!(
            canonical_load_url("take://welcome#step2").as_deref(),
            Some("take://welcome/#step2")
        );
        assert_eq!(canonical_load_url("take://settings"), None);
        assert_eq!(canonical_load_url("take://nope"), None);
        assert_eq!(
            logical_from_uri("take://welcome/#step2").as_deref(),
            Some("take://welcome")
        );
        assert_eq!(logical_from_uri("https://example.com/"), None);
    }

    #[test]
    fn bergamot_scheme_resolves_allowlisted_and_rejects_traversal() {
        let wasm = resolve_bergamot_file("take-bergamot://wasm/bergamot-translator-worker.wasm");
        assert!(wasm.is_some());
        assert_eq!(wasm.unwrap().1, "application/wasm");

        let model =
            resolve_bergamot_file("take-bergamot://models/en-ru/model.enru.intgemm.alphas.bin");
        assert!(model.is_some());

        assert!(resolve_bergamot_file("take-bergamot://wasm/../../etc/passwd").is_none());
        assert!(resolve_bergamot_file("take-bergamot://models/en-ru/evil.bin").is_none());
        assert!(resolve_bergamot_file("take-bergamot://models/xx-yy/vocab.spm").is_none());
    }

    #[test]
    fn bergamot_manifest_pair_validates_known_pairs() {
        assert_eq!(
            resolve_bergamot_manifest_pair("take-bergamot://models/en-ru/manifest.json").as_deref(),
            Some("en-ru")
        );
        assert!(
            resolve_bergamot_manifest_pair("take-bergamot://models/xx-yy/manifest.json").is_none()
        );
        assert!(
            resolve_bergamot_manifest_pair("take-bergamot://models/../../etc/manifest.json")
                .is_none()
        );
        assert!(resolve_bergamot_manifest_pair("take-bergamot://wasm/manifest.json").is_none());
        assert!(resolve_bergamot_manifest_pair("take://models/en-ru/manifest.json").is_none());
        assert!(
            resolve_bergamot_manifest_pair("take-bergamot://models/en-ru/other.json").is_none()
        );
    }

    #[test]
    fn favicon_scheme_validates_domains_and_blocks_traversal() {
        assert!(resolve_favicon_path("/ozon.ru.png").is_some());
        assert!(resolve_favicon_path("/sub.example.com").is_some());
        assert!(resolve_favicon_path("/../../etc/passwd.png").is_none());
        assert!(resolve_favicon_path("/bad/slash.png").is_none());
        assert!(resolve_favicon_path("/").is_none());
    }

    #[test]
    fn bergamot_scheme_authorization_is_fail_closed() {
        assert!(is_bergamot_request_authorized(
            Some("take://translator/index.html"),
            None,
            None
        ));
        assert!(!is_bergamot_request_authorized(
            Some("https://evil.example/"),
            None,
            None
        ));
        assert!(!is_bergamot_request_authorized(Some(""), None, None));
        assert!(!is_bergamot_request_authorized(None, None, None));
        assert!(!is_bergamot_request_authorized(
            None,
            Some("https://evil.example"),
            Some("take://translator/index.html")
        ));
        assert!(is_bergamot_request_authorized(
            None,
            Some("take://translator"),
            None
        ));
        assert!(is_bergamot_request_authorized(
            None,
            None,
            Some("take://translator/index.html")
        ));
    }

    #[test]
    fn bergamot_auth_enforces_exact_translator_host() {
        assert!(is_bergamot_request_authorized(
            Some("take://translator/"),
            None,
            None
        ));
        assert!(is_bergamot_request_authorized(
            Some("take://translator/index.html"),
            None,
            None
        ));
        assert!(!is_bergamot_request_authorized(
            Some("take://translator-evil/"),
            None,
            None
        ));
        assert!(!is_bergamot_request_authorized(
            Some("take://translator.attacker.com/"),
            None,
            None
        ));
        assert!(!is_bergamot_request_authorized(
            Some("https://translator/"),
            None,
            None
        ));
    }

    #[test]
    fn internal_assets_use_no_store_cache_control() {
        assert_eq!(default_internal_cache_control(), "no-store");
    }
}
