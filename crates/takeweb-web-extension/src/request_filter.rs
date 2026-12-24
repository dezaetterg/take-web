use std::ffi::{CStr, CString};
use std::sync::Mutex;

use glib::translate::ToGlibPtr;
use takeweb_privacy::ext_protocol::{
    extract_http_origin, extract_process_origin, host_matches_domain_list, normalize_host,
    BlockedRequestEvent, ExtensionConfig, MSG_BLOCKED_EVENT,
};
use takeweb_privacy::headers::{
    compute_referer_action, infer_request_type, is_document_navigation, RefererAction,
    RefererPolicy, CLIENT_HINTS_CSTR, HARDENED_ACCEPT_ENCODING, HARDENED_ACCEPT_HEADER,
};
use takeweb_privacy::https_only::{
    evaluate_https_only, is_public_to_local_subresource, should_block_insecure_websocket,
    HttpsOnlyDecision,
};
use takeweb_privacy::tracker_classify::classify_tracker;
use takeweb_privacy::url_cleaner::UrlCleaner;

use crate::{cstr_to_string, ffi, reload_engine_if_needed, state};

fn matches_site_list(url: &str, public: &[String], private: &[String], is_priv: bool) -> bool {
    if url.is_empty() {
        return false;
    }
    if is_priv {
        host_matches_domain_list(url, private)
    } else {
        host_matches_domain_list(url, public)
    }
}

fn is_scheme(uri: &str, scheme: &str) -> bool {
    uri.get(..scheme.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
}

fn normalize_ws_for_adblock(uri: &str) -> Option<String> {
    if is_scheme(uri, "wss://") {
        Some(format!("https://{}", &uri[6..]))
    } else if is_scheme(uri, "ws://") {
        Some(format!("http://{}", &uri[5..]))
    } else {
        None
    }
}

unsafe fn header_one(headers: *mut ffi::SoupMessageHeaders, name: &CStr) -> Option<String> {
    if headers.is_null() {
        return None;
    }
    cstr_to_string(ffi::soup_message_headers_get_one(headers, name.as_ptr()))
}

unsafe fn header_replace(headers: *mut ffi::SoupMessageHeaders, name: &CStr, value: &str) {
    if headers.is_null() {
        return;
    }
    if let Ok(val_c) = CString::new(value) {
        ffi::soup_message_headers_replace(headers, name.as_ptr(), val_c.as_ptr());
    }
}

unsafe fn header_remove(headers: *mut ffi::SoupMessageHeaders, name: &CStr) {
    if headers.is_null() {
        return;
    }
    ffi::soup_message_headers_remove(headers, name.as_ptr());
}

unsafe fn emit_blocked_event(extension_ptr: usize, ev: &BlockedRequestEvent) {
    if extension_ptr == 0 {
        return;
    }
    static RATE: Mutex<Option<(std::time::Instant, u32)>> = Mutex::new(None);
    {
        let mut guard = RATE.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        match *guard {
            Some((start, count))
                if now.duration_since(start) < std::time::Duration::from_secs(1) =>
            {
                if count >= 60 {
                    return;
                }
                *guard = Some((start, count + 1));
            }
            _ => *guard = Some((now, 1)),
        }
    }
    let Ok(payload) = serde_json::to_string(ev) else {
        return;
    };
    let Ok(msg_name) = CString::new(MSG_BLOCKED_EVENT) else {
        return;
    };
    let variant = glib::Variant::from(payload);
    let msg = ffi::webkit_user_message_new(msg_name.as_ptr(), variant.to_glib_none().0);
    if !msg.is_null() {
        ffi::webkit_web_process_extension_send_message_to_context(
            extension_ptr as *mut ffi::WebKitWebProcessExtension,
            msg,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}

pub(crate) unsafe extern "C" fn on_send_request(
    web_page: *mut ffi::WebKitWebPage,
    request: *mut ffi::WebKitURIRequest,
    redirected_response: *mut ffi::WebKitURIResponse,
    _user_data: ffi::gpointer,
) -> ffi::gboolean {
    if web_page.is_null() || request.is_null() {
        return 0;
    }

    let Some(mut req_uri) = cstr_to_string(ffi::webkit_uri_request_get_uri(request)) else {
        return 0;
    };
    let is_ws = is_scheme(&req_uri, "ws://") || is_scheme(&req_uri, "wss://");
    let is_http = is_scheme(&req_uri, "http://") || is_scheme(&req_uri, "https://");
    if !is_http && !is_ws {
        return 0;
    }

    let page_id = ffi::webkit_web_page_get_id(web_page);
    let page_uri = cstr_to_string(ffi::webkit_web_page_get_uri(web_page)).unwrap_or_default();
    let method = cstr_to_string(ffi::webkit_uri_request_get_http_method(request))
        .unwrap_or_else(|| "GET".to_string());
    let redirected_from = if redirected_response.is_null() {
        None
    } else {
        cstr_to_string(ffi::webkit_uri_response_get_uri(redirected_response))
    };

    let https_only = state()
        .lock()
        .map(|guard| guard.config.https_only)
        .unwrap_or(true);

    if is_ws {
        if should_block_insecure_websocket(https_only, &page_uri, &req_uri)
            || is_public_to_local_subresource(&page_uri, &req_uri, false)
        {
            return 1;
        }
        let Some(norm_uri) = normalize_ws_for_adblock(&req_uri) else {
            return 0;
        };
        let (is_priv, ext_ptr, blocked) = {
            let Ok(mut guard) = state().lock() else {
                return 0;
            };
            let is_priv =
                guard.config.is_private_context || guard.config.private_page_ids.contains(&page_id);
            let ab_exc = !guard.config.adblock_enabled
                || matches_site_list(
                    &page_uri,
                    &guard.config.adblock_disabled_domains,
                    &guard.config.private_adblock_disabled_domains,
                    is_priv,
                );
            let blocked = if !ab_exc {
                reload_engine_if_needed(&mut guard);
                guard.engine.as_ref().is_some_and(|eng| {
                    let src = if page_uri.is_empty() {
                        norm_uri.as_str()
                    } else {
                        page_uri.as_str()
                    };
                    eng.check_request(&norm_uri, src, "websocket", "GET")
                        .blocked
                })
            } else {
                false
            };
            (is_priv, guard.extension_ptr, blocked)
        };
        if blocked {
            let (domain, rule) = classify_tracker(&norm_uri).unwrap_or_else(|| {
                let h = normalize_host(&norm_uri);
                (h, "AdBlock Filter".to_string())
            });
            emit_blocked_event(
                ext_ptr,
                &BlockedRequestEvent {
                    page_id,
                    url: req_uri,
                    domain,
                    rule,
                    is_private: is_priv,
                    redirected: false,
                },
            );
            return 1;
        }
        return 0;
    }

    match evaluate_https_only(https_only, &req_uri, &method, redirected_from.as_deref()) {
        (HttpsOnlyDecision::Allow, _) => {}
        (HttpsOnlyDecision::Block, _) => return 1,
        (HttpsOnlyDecision::Upgrade, Some(upgraded)) => {
            if let Ok(upgraded_c) = CString::new(upgraded.as_str()) {
                ffi::webkit_uri_request_set_uri(request, upgraded_c.as_ptr());
                req_uri = upgraded;
            }
        }
        (HttpsOnlyDecision::Upgrade, None) => {}
    }

    let headers = ffi::webkit_uri_request_get_http_headers(request);

    let sec_fetch_dest = header_one(headers, c"Sec-Fetch-Dest");
    let sec_fetch_mode = header_one(headers, c"Sec-Fetch-Mode");
    let accept_hdr = header_one(headers, c"Accept");
    let referer_hdr = header_one(headers, c"Referer");
    let is_doc_nav = is_document_navigation(
        sec_fetch_dest.as_deref(),
        sec_fetch_mode.as_deref(),
        accept_hdr.as_deref(),
        &req_uri,
    );
    if is_public_to_local_subresource(&page_uri, &req_uri, is_doc_nav) {
        return 1;
    }
    let ambiguous_http_cross_origin = is_ambiguous_plain_http_cross_origin(
        sec_fetch_dest.as_deref(),
        sec_fetch_mode.as_deref(),
        &page_uri,
        &req_uri,
    );

    let effective_source_url = if is_doc_nav
        || page_uri.is_empty()
        || (!page_uri.starts_with("http://") && !page_uri.starts_with("https://"))
    {
        req_uri.clone()
    } else {
        page_uri.clone()
    };

    let (
        send_gpc,
        strict_fp_enabled,
        accept_language,
        is_private,
        adblock_excepted,
        fp_excepted,
        referer_fp_excepted,
        extension_ptr,
        adblock_decision,
    ) = {
        let Ok(mut guard) = state().lock() else {
            return 0;
        };
        if is_doc_nav && !ambiguous_http_cross_origin {
            let nav_origin = extract_process_origin(&req_uri);
            if !nav_origin.is_empty() {
                guard.page_origins.insert(page_id, nav_origin);
            }
        }
        let is_priv =
            guard.config.is_private_context || guard.config.private_page_ids.contains(&page_id);
        let ab_exc = !guard.config.adblock_enabled
            || (!ambiguous_http_cross_origin
                && matches_site_list(
                    &effective_source_url,
                    &guard.config.adblock_disabled_domains,
                    &guard.config.private_adblock_disabled_domains,
                    is_priv,
                ));
        let (fp_exc, referer_fp_exc) = evaluate_fp_exceptions_scoped(
            &guard.config,
            is_priv,
            sec_fetch_dest.as_deref(),
            sec_fetch_mode.as_deref(),
            is_doc_nav,
            &effective_source_url,
            &page_uri,
            &req_uri,
            referer_hdr.as_deref(),
        );

        // Clean URL before adblock evaluation (only on top-level document GET navigations)
        let cleaned_opt = if guard.config.url_cleaning_enabled
            && is_doc_nav
            && method.eq_ignore_ascii_case("GET")
        {
            UrlCleaner::clean_url(&req_uri)
        } else {
            None
        };
        let eval_uri = cleaned_opt.as_deref().unwrap_or(&req_uri);

        let send_gpc = guard.config.send_gpc;
        let strict_fp = guard.config.strict_fp_enabled;
        let std_lang = guard.config.standardize_language;
        let accept_lang = if (!fp_exc || std_lang) && !guard.config.accept_language.is_empty() {
            Some(guard.config.accept_language.clone())
        } else {
            None
        };

        let decision = if !ab_exc {
            // Lazy load adblock network engine only on the first active http(s) request
            // so prewarmed WebProcesses and take:// views consume 0 adblock RAM.
            reload_engine_if_needed(&mut guard);
            guard.engine.as_ref().map(|eng| {
                let (req_type, check_source) = resolve_adblock_check_params(
                    ambiguous_http_cross_origin,
                    is_doc_nav,
                    sec_fetch_dest.as_deref(),
                    accept_hdr.as_deref(),
                    eval_uri,
                    &page_uri,
                    &effective_source_url,
                );
                eng.check_request(eval_uri, check_source, req_type, &method)
            })
        } else {
            None
        };

        let ext_ptr = guard.extension_ptr;
        (
            send_gpc,
            strict_fp,
            accept_lang,
            is_priv,
            ab_exc,
            fp_exc,
            referer_fp_exc,
            ext_ptr,
            (cleaned_opt, decision),
        )
    };

    if let (Some(cleaned), _) = &adblock_decision {
        if let Ok(cleaned_c) = CString::new(cleaned.as_str()) {
            ffi::webkit_uri_request_set_uri(request, cleaned_c.as_ptr());
            let host = normalize_host(&req_uri);
            req_uri = cleaned.clone();
            if !host.is_empty() {
                emit_blocked_event(
                    extension_ptr,
                    &BlockedRequestEvent {
                        page_id,
                        url: req_uri.clone(),
                        domain: host,
                        rule: "URL Tracking Protection".to_string(),
                        is_private,
                        redirected: false,
                    },
                );
            }
        }
    }

    if let (_, Some(decision)) = adblock_decision {
        if decision.blocked {
            let (domain, rule) = classify_tracker(&req_uri).unwrap_or_else(|| {
                let h = normalize_host(&req_uri);
                (h, "AdBlock Filter".to_string())
            });

            if !is_doc_nav {
                if let Some(ref data_uri) = decision.redirect_data_uri {
                    if data_uri.starts_with("data:") {
                        if let Ok(data_c) = CString::new(data_uri.as_str()) {
                            ffi::webkit_uri_request_set_uri(request, data_c.as_ptr());
                            emit_blocked_event(
                                extension_ptr,
                                &BlockedRequestEvent {
                                    page_id,
                                    url: req_uri,
                                    domain,
                                    rule,
                                    is_private,
                                    redirected: true,
                                },
                            );
                            return 0;
                        }
                    }
                }
            }

            emit_blocked_event(
                extension_ptr,
                &BlockedRequestEvent {
                    page_id,
                    url: req_uri,
                    domain,
                    rule,
                    is_private,
                    redirected: false,
                },
            );
            return 1;
        }
    }

    if !headers.is_null() {
        // 1. Global Privacy Control (Sec-GPC: 1)
        if send_gpc && !(fp_excepted && adblock_excepted) {
            header_replace(headers, c"Sec-GPC", "1");
        }

        // 2. Referer trimming / stripping
        if let Some(ref referer) = referer_hdr {
            let policy = if strict_fp_enabled && !referer_fp_excepted {
                RefererPolicy::StripCrossOrigin
            } else {
                RefererPolicy::StrictOriginWhenCrossOrigin
            };
            match compute_referer_action(referer, &req_uri, policy) {
                RefererAction::Keep => {}
                RefererAction::Remove => header_remove(headers, c"Referer"),
                RefererAction::Replace(origin) => header_replace(headers, c"Referer", &origin),
            }
        }

        // 3. Client Hints removal
        if !fp_excepted {
            for &ch_c in CLIENT_HINTS_CSTR {
                header_remove(headers, ch_c);
            }
        }

        // 4. Accept-Language normalization
        if let Some(ref lang) = accept_language {
            header_replace(headers, c"Accept-Language", lang);
        }

        // 5. Accept & Accept-Encoding normalization
        if !fp_excepted {
            if is_doc_nav {
                header_replace(headers, c"Accept", HARDENED_ACCEPT_HEADER);
            }
            if is_doc_nav || header_one(headers, c"Accept-Encoding").is_some() {
                header_replace(headers, c"Accept-Encoding", HARDENED_ACCEPT_ENCODING);
            }
        }
    }

    0
}

fn is_ambiguous_plain_http_cross_origin(
    sec_fetch_dest: Option<&str>,
    sec_fetch_mode: Option<&str>,
    page_uri: &str,
    req_uri: &str,
) -> bool {
    let has_fetch_metadata = sec_fetch_dest.is_some_and(|s| !s.is_empty())
        || sec_fetch_mode.is_some_and(|s| !s.is_empty());
    if has_fetch_metadata || page_uri.is_empty() {
        return false;
    }
    let page_origin = extract_http_origin(page_uri);
    let req_origin = extract_http_origin(req_uri);
    !page_origin.is_empty() && !req_origin.is_empty() && page_origin != req_origin
}

fn is_non_top_document_request_for_fp(
    sec_fetch_dest: Option<&str>,
    sec_fetch_mode: Option<&str>,
    is_doc_nav: bool,
    page_uri: &str,
    req_uri: &str,
) -> bool {
    if let Some(dest) = sec_fetch_dest.filter(|s| !s.is_empty()) {
        return !dest.eq_ignore_ascii_case("document");
    }
    if !is_doc_nav {
        return true;
    }
    is_ambiguous_plain_http_cross_origin(sec_fetch_dest, sec_fetch_mode, page_uri, req_uri)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_fp_exceptions_scoped(
    cfg: &ExtensionConfig,
    is_private: bool,
    sec_fetch_dest: Option<&str>,
    sec_fetch_mode: Option<&str>,
    is_doc_nav: bool,
    effective_source_url: &str,
    page_uri: &str,
    req_uri: &str,
    referer_hdr: Option<&str>,
) -> (bool, bool) {
    if is_ambiguous_plain_http_cross_origin(sec_fetch_dest, sec_fetch_mode, page_uri, req_uri) {
        let disabled = !cfg.anti_fp_enabled;
        return (disabled, disabled);
    }
    let is_non_top = is_non_top_document_request_for_fp(
        sec_fetch_dest,
        sec_fetch_mode,
        is_doc_nav,
        page_uri,
        req_uri,
    );
    let fp_source = if is_non_top
        && !page_uri.is_empty()
        && (page_uri.starts_with("http://") || page_uri.starts_with("https://"))
    {
        page_uri
    } else {
        effective_source_url
    };
    evaluate_fp_header_exceptions(
        cfg,
        is_private,
        is_non_top,
        fp_source,
        page_uri,
        referer_hdr,
    )
}

/// Evaluates per-site header protection exceptions using the top-level/page source context
/// so third-party subresource requests to an excepted domain from an untrusted site cannot
/// strip `Sec-GPC`, `Accept-Encoding`, Client Hints removal, or `Referer` hardening.
fn evaluate_fp_header_exceptions(
    cfg: &ExtensionConfig,
    is_private: bool,
    is_non_top_doc: bool,
    effective_source_url: &str,
    page_uri: &str,
    referer_hdr: Option<&str>,
) -> (bool, bool) {
    let fp_exc = !cfg.anti_fp_enabled
        || matches_site_list(
            effective_source_url,
            &cfg.fp_disabled_domains,
            &cfg.private_fp_disabled_domains,
            is_private,
        )
        || (is_non_top_doc
            && !page_uri.is_empty()
            && matches_site_list(
                page_uri,
                &cfg.fp_disabled_domains,
                &cfg.private_fp_disabled_domains,
                is_private,
            ));
    let referer_fp_exc = fp_exc
        || (!is_non_top_doc
            && referer_hdr.is_some_and(|r| {
                matches_site_list(
                    r,
                    &cfg.fp_disabled_domains,
                    &cfg.private_fp_disabled_domains,
                    is_private,
                )
            }));
    (fp_exc, referer_fp_exc)
}

#[allow(clippy::too_many_arguments)]
fn resolve_adblock_check_params<'a>(
    ambiguous_http_cross_origin: bool,
    is_doc_nav: bool,
    sec_fetch_dest: Option<&'a str>,
    accept_hdr: Option<&'a str>,
    eval_uri: &'a str,
    page_uri: &'a str,
    effective_source_url: &'a str,
) -> (&'static str, &'a str) {
    if ambiguous_http_cross_origin {
        let req_type = if is_doc_nav {
            "subdocument"
        } else {
            infer_request_type(sec_fetch_dest, accept_hdr, eval_uri, false)
        };
        (req_type, page_uri)
    } else {
        (
            infer_request_type(sec_fetch_dest, accept_hdr, eval_uri, is_doc_nav),
            effective_source_url,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_with_exception(domain: &str) -> ExtensionConfig {
        ExtensionConfig {
            anti_fp_enabled: true,
            fp_disabled_domains: vec![domain.to_string()],
            ..ExtensionConfig::default()
        }
    }

    #[test]
    fn subresource_to_excepted_domain_does_not_unlock_headers_on_untrusted_page() {
        let cfg = cfg_with_exception("trusted.example");
        let page_uri = "https://untrusted.example/article";
        let (fp_exc, ref_exc) = evaluate_fp_header_exceptions(
            &cfg,
            false,
            true,
            page_uri,
            page_uri,
            Some("https://trusted.example/"),
        );
        assert!(
            !fp_exc,
            "3P subresource on untrusted page must stay hardened"
        );
        assert!(
            !ref_exc,
            "spoofed/cross-origin referer on subresource must not relax referer policy"
        );
    }

    #[test]
    fn document_navigation_and_subresource_on_excepted_page_honor_exception() {
        let cfg = cfg_with_exception("trusted.example");
        let doc_url = "https://trusted.example/app";
        assert_eq!(
            evaluate_fp_header_exceptions(&cfg, false, false, doc_url, "", None),
            (true, true)
        );
        assert_eq!(
            evaluate_fp_header_exceptions(&cfg, false, true, doc_url, doc_url, None),
            (true, true)
        );
    }

    #[test]
    fn private_exceptions_remain_isolated_and_headers_stay_hardened() {
        let mut cfg = cfg_with_exception("normal-only.example");
        cfg.private_fp_disabled_domains = vec!["private-only.example".to_string()];

        // Normal view does not inherit private-only exceptions
        assert_eq!(
            evaluate_fp_header_exceptions(
                &cfg,
                false,
                false,
                "https://private-only.example/app",
                "",
                None,
            ),
            (false, false)
        );
        // Private view does not inherit normal-only exceptions
        assert_eq!(
            evaluate_fp_header_exceptions(
                &cfg,
                true,
                false,
                "https://normal-only.example/app",
                "",
                None,
            ),
            (false, false)
        );
        // Private view honors private-only exception on top-level navigation
        assert_eq!(
            evaluate_fp_header_exceptions(
                &cfg,
                true,
                false,
                "https://private-only.example/app",
                "",
                None,
            ),
            (true, true)
        );
        // Wire Accept-Encoding never advertises zstd and Strict trims cross-origin referer
        assert!(!HARDENED_ACCEPT_ENCODING.contains("zstd"));
        assert_eq!(
            compute_referer_action(
                "https://origin.example/secret/path?token=1",
                "https://third.example/sub",
                RefererPolicy::StripCrossOrigin,
            ),
            RefererAction::Remove
        );
        assert_eq!(
            compute_referer_action(
                "https://origin.example/secret/path?token=1",
                "https://third.example/sub",
                RefererPolicy::StrictOriginWhenCrossOrigin,
            ),
            RefererAction::Replace("https://origin.example/".to_string())
        );
    }

    #[test]
    fn plain_http_top_document_vs_subresource_scoping() {
        assert!(!is_non_top_document_request_for_fp(
            None,
            None,
            true,
            "",
            "http://trusted.example/page",
        ));
        assert!(is_non_top_document_request_for_fp(
            Some(""),
            None,
            false,
            "",
            "http://trusted.example/sub.js",
        ));
        assert!(!is_non_top_document_request_for_fp(
            Some("document"),
            Some("navigate"),
            false,
            "https://untrusted.example/",
            "https://trusted.example/page",
        ));
        assert!(is_non_top_document_request_for_fp(
            Some("iframe"),
            Some("navigate"),
            true,
            "https://untrusted.example/",
            "https://trusted.example/embed",
        ));

        let cfg = cfg_with_exception("trusted.example");
        let is_non_top =
            is_non_top_document_request_for_fp(None, None, true, "", "http://trusted.example/page");
        let (fp_exc, ref_exc) = evaluate_fp_header_exceptions(
            &cfg,
            false,
            is_non_top,
            "http://trusted.example/page",
            "",
            None,
        );
        assert!(fp_exc);
        assert!(ref_exc);

        let is_subresource_non_top = is_non_top_document_request_for_fp(
            None,
            None,
            false,
            "http://untrusted.example/article",
            "http://untrusted.example/sub.js",
        );
        let (sub_fp_exc, sub_ref_exc) = evaluate_fp_header_exceptions(
            &cfg,
            false,
            is_subresource_non_top,
            "http://untrusted.example/article",
            "http://untrusted.example/article",
            Some("http://trusted.example/"),
        );
        assert!(!sub_fp_exc);
        assert!(!sub_ref_exc);
    }

    #[test]
    fn https_only_config_upgrades_subresources_and_blocks_downgrades() {
        let cfg = ExtensionConfig::default();
        assert!(cfg.https_only);
        assert_eq!(
            evaluate_https_only(cfg.https_only, "http://cdn.example/a.js", "GET", None),
            (
                HttpsOnlyDecision::Upgrade,
                Some("https://cdn.example/a.js".to_string())
            )
        );
        assert_eq!(
            evaluate_https_only(
                cfg.https_only,
                "http://cdn.example/a.js",
                "GET",
                Some("https://cdn.example/redir")
            ),
            (HttpsOnlyDecision::Block, None)
        );
        assert_eq!(
            evaluate_https_only(cfg.https_only, "http://cdn.example/form", "POST", None),
            (HttpsOnlyDecision::Block, None)
        );
    }

    #[test]
    fn plain_http_cross_origin_subdocument_and_client_hints_scoping() {
        // Cross-origin plain-HTTP subdocuments (even with referrerpolicy="no-referrer") keep
        // document-navigation URL cleaning / Accept classification while staying FP-hardened.
        assert!(is_document_navigation(
            None,
            None,
            Some("text/html,application/xhtml+xml"),
            "http://trusted.example/embed",
        ));
        let non_top_no_ref = is_non_top_document_request_for_fp(
            None,
            None,
            true,
            "http://untrusted.example/article",
            "http://trusted.example/embed",
        );
        assert!(non_top_no_ref);

        let cfg = cfg_with_exception("trusted.example");
        let (fp_exc, ref_exc) = evaluate_fp_exceptions_scoped(
            &cfg,
            false,
            None,
            None,
            true,
            "http://trusted.example/embed",
            "http://untrusted.example/article",
            "http://trusted.example/embed",
            None,
        );
        assert!(!fp_exc);
        assert!(!ref_exc);

        // Departing a trusted page toward an untrusted plain-HTTP host must not leak
        // the departing page's FP or Referer exception onto the untrusted destination.
        let (dep_fp_exc, dep_ref_exc) = evaluate_fp_exceptions_scoped(
            &cfg,
            false,
            None,
            None,
            true,
            "http://untrusted.example/tracker",
            "http://trusted.example/app",
            "http://untrusted.example/tracker",
            Some("http://trusted.example/app"),
        );
        assert!(!dep_fp_exc);
        assert!(!dep_ref_exc);

        // Same-origin and fresh-tab plain-HTTP navigations still honor the exception.
        assert_eq!(
            evaluate_fp_exceptions_scoped(
                &cfg,
                false,
                None,
                None,
                true,
                "http://trusted.example/next",
                "http://trusted.example/app",
                "http://trusted.example/next",
                None,
            ),
            (true, true)
        );
        assert_eq!(
            evaluate_fp_exceptions_scoped(
                &cfg,
                false,
                None,
                None,
                true,
                "http://trusted.example/",
                "",
                "http://trusted.example/",
                None,
            ),
            (true, true)
        );

        // Context-level private flag forces private scoping even before page_ids sync.
        let mut priv_cfg = ExtensionConfig {
            is_private_context: true,
            fp_disabled_domains: vec!["normal-only.example".to_string()],
            private_fp_disabled_domains: vec!["private-only.example".to_string()],
            ..ExtensionConfig::default()
        };
        let is_priv = priv_cfg.is_private_context || priv_cfg.private_page_ids.contains(&999);
        assert!(is_priv);
        assert_eq!(
            evaluate_fp_header_exceptions(
                &priv_cfg,
                is_priv,
                false,
                "https://normal-only.example/",
                "",
                None,
            ),
            (false, false)
        );
        priv_cfg.is_private_context = false;
        assert!(!(priv_cfg.is_private_context || priv_cfg.private_page_ids.contains(&999)));

        assert_eq!(
            resolve_adblock_check_params(
                true,
                true,
                None,
                Some("text/html"),
                "http://trusted.example/embed",
                "http://untrusted.example/article",
                "http://trusted.example/embed",
            ),
            ("subdocument", "http://untrusted.example/article")
        );
        assert_eq!(
            resolve_adblock_check_params(
                true,
                false,
                None,
                Some("*/*"),
                "http://cdn.example/tracker.js",
                "http://untrusted.example/article",
                "http://untrusted.example/article",
            ),
            ("script", "http://untrusted.example/article")
        );

        assert_eq!(CLIENT_HINTS_CSTR.len(), 15);
        assert!(CLIENT_HINTS_CSTR.contains(&c"Sec-CH-UA-Form-Factors"));
        assert!(CLIENT_HINTS_CSTR.contains(&c"Sec-CH-Prefers-Color-Scheme"));
        assert!(CLIENT_HINTS_CSTR.contains(&c"Sec-CH-DPR"));
    }

    #[test]
    fn websocket_normalization_and_scheme_checks_are_case_insensitive() {
        assert!(is_scheme("WSS://tracker.example/ws", "wss://"));
        assert!(is_scheme("ws://tracker.example/ws", "ws://"));
        assert!(!is_scheme("https://example.com/", "ws://"));
        assert_eq!(
            normalize_ws_for_adblock("WSS://tracker.example/socket?a=1").as_deref(),
            Some("https://tracker.example/socket?a=1")
        );
        assert_eq!(
            normalize_ws_for_adblock("ws://tracker.example/s").as_deref(),
            Some("http://tracker.example/s")
        );
        assert_eq!(normalize_ws_for_adblock("https://example.com/"), None);
    }
}
