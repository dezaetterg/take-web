//! Pure-Rust HTTP header privacy policy evaluation for the WebProcess Extension.

use url::Url;

pub const HARDENED_ACCEPT_HEADER: &str =
    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
/// Encodings natively decoded by libsoup3 / WebKitGTK (excludes unsupported `zstd`).
pub const HARDENED_ACCEPT_ENCODING: &str = "gzip, deflate, br";

pub const CLIENT_HINTS_HEADERS: &[&str] = &[
    "Sec-CH-UA",
    "Sec-CH-UA-Mobile",
    "Sec-CH-UA-Platform",
    "Sec-CH-UA-Model",
    "Sec-CH-UA-Platform-Version",
    "Sec-CH-UA-Full-Version",
    "Sec-CH-UA-Full-Version-List",
    "Sec-CH-UA-Arch",
    "Sec-CH-UA-Bitness",
    "Sec-CH-UA-WoW64",
    "Sec-CH-UA-Form-Factors",
    "Sec-CH-Prefers-Color-Scheme",
    "Sec-CH-DPR",
    "Sec-CH-Viewport-Width",
    "Sec-CH-Viewport-Height",
];

pub const CLIENT_HINTS_CSTR: &[&std::ffi::CStr] = &[
    c"Sec-CH-UA",
    c"Sec-CH-UA-Mobile",
    c"Sec-CH-UA-Platform",
    c"Sec-CH-UA-Model",
    c"Sec-CH-UA-Platform-Version",
    c"Sec-CH-UA-Full-Version",
    c"Sec-CH-UA-Full-Version-List",
    c"Sec-CH-UA-Arch",
    c"Sec-CH-UA-Bitness",
    c"Sec-CH-UA-WoW64",
    c"Sec-CH-UA-Form-Factors",
    c"Sec-CH-Prefers-Color-Scheme",
    c"Sec-CH-DPR",
    c"Sec-CH-Viewport-Width",
    c"Sec-CH-Viewport-Height",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefererPolicy {
    StrictOriginWhenCrossOrigin,
    StripCrossOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefererAction {
    Keep,
    Remove,
    Replace(String),
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme().eq_ignore_ascii_case(b.scheme())
        && a.host_str().map(str::to_ascii_lowercase) == b.host_str().map(str::to_ascii_lowercase)
        && a.port_or_known_default() == b.port_or_known_default()
}

pub fn compute_referer_action(
    referer: &str,
    request_url: &str,
    policy: RefererPolicy,
) -> RefererAction {
    let trimmed = referer.trim();
    if trimmed.is_empty() {
        return RefererAction::Keep;
    }

    let Ok(ref_url) = Url::parse(trimmed) else {
        return RefererAction::Remove;
    };
    let Ok(req_url) = Url::parse(request_url.trim()) else {
        return RefererAction::Remove;
    };

    if ref_url.scheme() != "http" && ref_url.scheme() != "https" {
        return RefererAction::Remove;
    }

    if same_origin(&ref_url, &req_url) {
        return RefererAction::Keep;
    }

    // Never send Referer on HTTPS -> HTTP downgrade
    if ref_url.scheme() == "https" && req_url.scheme() == "http" {
        return RefererAction::Remove;
    }

    match policy {
        RefererPolicy::StripCrossOrigin => RefererAction::Remove,
        RefererPolicy::StrictOriginWhenCrossOrigin => {
            let Some(host) = ref_url.host_str() else {
                return RefererAction::Remove;
            };
            let origin = match ref_url.port() {
                Some(port) => format!("{}://{host}:{port}/", ref_url.scheme()),
                None => format!("{}://{host}/", ref_url.scheme()),
            };
            if origin == trimmed {
                RefererAction::Keep
            } else {
                RefererAction::Replace(origin)
            }
        }
    }
}

pub fn is_document_navigation(
    sec_fetch_dest: Option<&str>,
    sec_fetch_mode: Option<&str>,
    accept: Option<&str>,
    uri: &str,
) -> bool {
    if let Some(dest) = sec_fetch_dest {
        if !dest.is_empty() {
            return dest.eq_ignore_ascii_case("document");
        }
    }
    if let Some(mode) = sec_fetch_mode {
        if !mode.is_empty() {
            return mode.eq_ignore_ascii_case("navigate");
        }
    }
    if let Some(acc) = accept {
        if !acc.trim().is_empty() {
            let lower = acc.to_ascii_lowercase();
            return lower.contains("text/html") || lower.contains("application/xhtml+xml");
        }
    }
    let path_part = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase();
    !(path_part.ends_with(".js")
        || path_part.ends_with(".mjs")
        || path_part.ends_with(".css")
        || path_part.ends_with(".png")
        || path_part.ends_with(".jpg")
        || path_part.ends_with(".jpeg")
        || path_part.ends_with(".webp")
        || path_part.ends_with(".gif")
        || path_part.ends_with(".svg")
        || path_part.ends_with(".ico")
        || path_part.ends_with(".woff")
        || path_part.ends_with(".woff2")
        || path_part.ends_with(".ttf")
        || path_part.ends_with(".mp4")
        || path_part.ends_with(".webm"))
}

pub fn infer_request_type(
    sec_fetch_dest: Option<&str>,
    accept: Option<&str>,
    uri: &str,
    is_doc_nav: bool,
) -> &'static str {
    if let Some(dest) = sec_fetch_dest {
        match dest.to_ascii_lowercase().as_str() {
            "document" => return "document",
            "iframe" | "frame" => return "subdocument",
            "script" => return "script",
            "style" => return "stylesheet",
            "image" => return "image",
            "font" => return "font",
            "audio" | "video" => return "media",
            "object" | "embed" => return "object",
            "empty" => {
                if let Some(acc) = accept {
                    let lower = acc.to_ascii_lowercase();
                    if lower.contains("application/json") {
                        return "xmlhttprequest";
                    }
                }
            }
            _ => {}
        }
    }

    if is_doc_nav {
        return "document";
    }

    let path_part = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase();
    if path_part.ends_with(".js") || path_part.ends_with(".mjs") {
        return "script";
    }
    if path_part.ends_with(".css") {
        return "stylesheet";
    }
    if path_part.ends_with(".png")
        || path_part.ends_with(".jpg")
        || path_part.ends_with(".jpeg")
        || path_part.ends_with(".webp")
        || path_part.ends_with(".gif")
        || path_part.ends_with(".svg")
        || path_part.ends_with(".ico")
        || path_part.ends_with(".avif")
    {
        return "image";
    }
    if path_part.ends_with(".woff")
        || path_part.ends_with(".woff2")
        || path_part.ends_with(".ttf")
        || path_part.ends_with(".otf")
    {
        return "font";
    }
    if path_part.ends_with(".mp4")
        || path_part.ends_with(".webm")
        || path_part.ends_with(".mp3")
        || path_part.ends_with(".m3u8")
    {
        return "media";
    }

    if let Some(acc) = accept {
        let lower = acc.to_ascii_lowercase();
        if lower.contains("image/") {
            return "image";
        }
        if lower.contains("text/css") {
            return "stylesheet";
        }
        if lower.contains("font/") {
            return "font";
        }
        if lower.contains("audio/") || lower.contains("video/") {
            return "media";
        }
        if lower.contains("javascript") {
            return "script";
        }
    }

    "xmlhttprequest"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_referer_policy() {
        assert_eq!(
            compute_referer_action(
                "https://example.com/a/b?token=1",
                "https://example.com/c",
                RefererPolicy::StrictOriginWhenCrossOrigin
            ),
            RefererAction::Keep
        );
        assert_eq!(
            compute_referer_action(
                "https://example.com/secret/page?q=1",
                "https://other.org/track",
                RefererPolicy::StrictOriginWhenCrossOrigin
            ),
            RefererAction::Replace("https://example.com/".to_string())
        );
        assert_eq!(
            compute_referer_action(
                "https://example.com/secret/page",
                "https://other.org/track",
                RefererPolicy::StripCrossOrigin
            ),
            RefererAction::Remove
        );
        assert_eq!(
            compute_referer_action(
                "https://example.com/page",
                "http://insecure.org/",
                RefererPolicy::StrictOriginWhenCrossOrigin
            ),
            RefererAction::Remove
        );
    }

    #[test]
    fn test_request_type_inference() {
        assert!(is_document_navigation(
            Some("document"),
            Some("navigate"),
            Some("text/html,*/*;q=0.8"),
            "https://example.com/"
        ));
        assert!(!is_document_navigation(
            Some("script"),
            Some("no-cors"),
            Some("*/*"),
            "https://cdn.example.com/app.js"
        ));
        assert_eq!(
            infer_request_type(
                Some("script"),
                Some("*/*"),
                "https://cdn.example.com/app.js",
                false
            ),
            "script"
        );
        assert!(!is_document_navigation(
            Some("empty"),
            Some("cors"),
            Some("*/*"),
            "https://www.facebook.com/api/graphql"
        ));
        assert_eq!(
            infer_request_type(
                Some("empty"),
                Some("*/*"),
                "https://www.facebook.com/api/graphql",
                false
            ),
            "xmlhttprequest"
        );
        assert!(!is_document_navigation(
            None,
            None,
            Some("application/json"),
            "https://www.facebook.com/ajax/bz"
        ));
        assert_eq!(
            infer_request_type(
                None,
                Some("application/json"),
                "https://www.facebook.com/ajax/bz",
                false
            ),
            "xmlhttprequest"
        );
        assert!(!is_document_navigation(
            Some("iframe"),
            Some("navigate"),
            Some("text/html"),
            "https://www.google.com/recaptcha/enterprise/anchor"
        ));
        assert_eq!(
            infer_request_type(
                Some("iframe"),
                Some("text/html"),
                "https://www.google.com/recaptcha/enterprise/anchor",
                false
            ),
            "subdocument"
        );
        assert_eq!(
            infer_request_type(
                None,
                Some("image/webp,image/*;q=0.8"),
                "https://cdn.example.com/banner",
                false
            ),
            "image"
        );
    }

    #[test]
    fn test_hardened_accept_encoding_excludes_zstd() {
        assert_eq!(HARDENED_ACCEPT_ENCODING, "gzip, deflate, br");
        assert!(!HARDENED_ACCEPT_ENCODING.contains("zstd"));
    }
}
