mod ffi;

use std::ffi::{c_char, CStr, CString};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use glib::translate::{from_glib_none, ToGlibPtr};
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::{
    host_matches_domain_list, normalize_host, BlockedRequestEvent, ExtensionConfig,
    MSG_BLOCKED_EVENT, MSG_CONFIG_UPDATE,
};
use takeweb_privacy::headers::{
    compute_referer_action, infer_request_type, is_document_navigation, RefererAction,
    RefererPolicy, CLIENT_HINTS_HEADERS, HARDENED_ACCEPT_ENCODING, HARDENED_ACCEPT_HEADER,
};
use takeweb_privacy::tracker_classify::classify_tracker;
use takeweb_privacy::url_cleaner::UrlCleaner;

struct ExtensionState {
    config: ExtensionConfig,
    engine: Option<AdblockEngine>,
    loaded_dat_path: Option<String>,
    loaded_dat_version: u64,
    extension_ptr: usize,
}

static STATE: OnceLock<Mutex<ExtensionState>> = OnceLock::new();

fn state() -> &'static Mutex<ExtensionState> {
    STATE.get_or_init(|| {
        Mutex::new(ExtensionState {
            config: ExtensionConfig::default(),
            engine: None,
            loaded_dat_path: None,
            loaded_dat_version: 0,
            extension_ptr: 0,
        })
    })
}

fn reload_engine_if_needed(st: &mut ExtensionState) {
    let Some(ref path_str) = st.config.adblock_dat_path else {
        return;
    };
    let same_path = st.loaded_dat_path.as_deref() == Some(path_str.as_str());
    let same_ver = st.loaded_dat_version == st.config.adblock_dat_version;
    if st.engine.is_some() && same_path && same_ver {
        return;
    }
    let path = Path::new(path_str);
    match AdblockEngine::from_dat_file(path) {
        Ok(eng) => {
            st.engine = Some(eng);
            st.loaded_dat_path = Some(path_str.clone());
            st.loaded_dat_version = st.config.adblock_dat_version;
        }
        Err(err) => {
            eprintln!(
                "takeweb-web-extension: failed to load {}: {err}",
                path.display()
            );
        }
    }
}

unsafe fn apply_process_timezone_and_locale(cfg: &ExtensionConfig) {
    if !cfg.anti_fp_enabled {
        return;
    }
    let is_ru = !cfg.standardize_language
        && cfg
            .accept_language
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("ru");
    let tz = if is_ru {
        c"Europe/Moscow"
    } else {
        c"America/New_York"
    };
    ffi::setenv(c"TZ".as_ptr(), tz.as_ptr(), 1);
    ffi::tzset();
    if cfg.standardize_language {
        ffi::setenv(c"LC_ALL".as_ptr(), c"en_US.UTF-8".as_ptr(), 1);
        ffi::setenv(c"LANG".as_ptr(), c"en_US.UTF-8".as_ptr(), 1);
    }
}

unsafe fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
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

unsafe extern "C" fn on_send_request(
    web_page: *mut ffi::WebKitWebPage,
    request: *mut ffi::WebKitURIRequest,
    _redirected_response: *mut ffi::WebKitURIResponse,
    _user_data: ffi::gpointer,
) -> ffi::gboolean {
    if web_page.is_null() || request.is_null() {
        return 0;
    }

    let Some(mut req_uri) = cstr_to_string(ffi::webkit_uri_request_get_uri(request)) else {
        return 0;
    };
    if !req_uri.starts_with("http://") && !req_uri.starts_with("https://") {
        return 0;
    }

    let page_id = ffi::webkit_web_page_get_id(web_page);
    let page_uri = cstr_to_string(ffi::webkit_web_page_get_uri(web_page)).unwrap_or_default();
    let method = cstr_to_string(ffi::webkit_uri_request_get_http_method(request))
        .unwrap_or_else(|| "GET".to_string());
    let headers = ffi::webkit_uri_request_get_http_headers(request);

    let sec_fetch_dest = header_one(headers, c"Sec-Fetch-Dest");
    let sec_fetch_mode = header_one(headers, c"Sec-Fetch-Mode");
    let accept_hdr = header_one(headers, c"Accept");
    let is_doc_nav = is_document_navigation(
        sec_fetch_dest.as_deref(),
        sec_fetch_mode.as_deref(),
        accept_hdr.as_deref(),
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

    let (config, is_private, adblock_excepted, fp_excepted, extension_ptr, adblock_decision) = {
        let Ok(guard) = state().lock() else {
            return 0;
        };
        let cfg = &guard.config;
        let is_priv = cfg.private_page_ids.contains(&page_id);
        let ab_exc = !cfg.adblock_enabled
            || host_matches_domain_list(&effective_source_url, &cfg.adblock_disabled_domains)
            || (is_priv
                && host_matches_domain_list(
                    &effective_source_url,
                    &cfg.private_adblock_disabled_domains,
                ));
        let fp_exc = !cfg.anti_fp_enabled
            || host_matches_domain_list(&effective_source_url, &cfg.fp_disabled_domains)
            || host_matches_domain_list(&req_uri, &cfg.fp_disabled_domains)
            || (is_priv
                && (host_matches_domain_list(
                    &effective_source_url,
                    &cfg.private_fp_disabled_domains,
                ) || host_matches_domain_list(&req_uri, &cfg.private_fp_disabled_domains)));

        // Clean URL before adblock evaluation so cleaned URL is checked & sent
        let cleaned_opt =
            if cfg.url_cleaning_enabled && !ab_exc && method.eq_ignore_ascii_case("GET") {
                UrlCleaner::clean_url(&req_uri)
            } else {
                None
            };
        let eval_uri = cleaned_opt.as_deref().unwrap_or(&req_uri);

        let decision = if !ab_exc {
            guard.engine.as_ref().map(|eng| {
                let req_type = infer_request_type(
                    sec_fetch_dest.as_deref(),
                    accept_hdr.as_deref(),
                    eval_uri,
                    is_doc_nav,
                );
                eng.check_request(eval_uri, &effective_source_url, req_type, &method)
            })
        } else {
            None
        };

        (
            cfg.clone(),
            is_priv,
            ab_exc,
            fp_exc,
            guard.extension_ptr,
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
        if config.send_gpc && !(fp_excepted && adblock_excepted) {
            header_replace(headers, c"Sec-GPC", "1");
        }

        // 2. Referer trimming / stripping
        if let Some(referer) = header_one(headers, c"Referer") {
            let policy = if config.strict_fp_enabled && !fp_excepted {
                RefererPolicy::StripCrossOrigin
            } else {
                RefererPolicy::StrictOriginWhenCrossOrigin
            };
            match compute_referer_action(&referer, &req_uri, policy) {
                RefererAction::Keep => {}
                RefererAction::Remove => header_remove(headers, c"Referer"),
                RefererAction::Replace(origin) => header_replace(headers, c"Referer", &origin),
            }
        }

        // 3. Client Hints removal
        if !fp_excepted {
            for ch in CLIENT_HINTS_HEADERS {
                if let Ok(ch_c) = CString::new(*ch) {
                    header_remove(headers, &ch_c);
                }
            }
        }

        // 4. Accept-Language normalization
        if (!fp_excepted || config.standardize_language) && !config.accept_language.is_empty() {
            header_replace(headers, c"Accept-Language", &config.accept_language);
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

unsafe extern "C" fn on_page_created(
    _extension: *mut ffi::WebKitWebProcessExtension,
    web_page: *mut ffi::WebKitWebPage,
    _user_data: ffi::gpointer,
) {
    if web_page.is_null() {
        return;
    }
    let sig = CString::new("send-request").expect("cstr");
    let cb: unsafe extern "C" fn(
        *mut ffi::WebKitWebPage,
        *mut ffi::WebKitURIRequest,
        *mut ffi::WebKitURIResponse,
        ffi::gpointer,
    ) -> ffi::gboolean = on_send_request;
    ffi::g_signal_connect_data(
        web_page.cast(),
        sig.as_ptr(),
        Some(std::mem::transmute::<
            unsafe extern "C" fn(
                *mut ffi::WebKitWebPage,
                *mut ffi::WebKitURIRequest,
                *mut ffi::WebKitURIResponse,
                ffi::gpointer,
            ) -> ffi::gboolean,
            unsafe extern "C" fn(),
        >(cb)),
        std::ptr::null_mut(),
        None,
        0,
    );
}

unsafe extern "C" fn on_user_message_received(
    _extension: *mut ffi::WebKitWebProcessExtension,
    message: *mut ffi::WebKitUserMessage,
    _user_data: ffi::gpointer,
) {
    if message.is_null() {
        return;
    }
    let Some(name) = cstr_to_string(ffi::webkit_user_message_get_name(message)) else {
        return;
    };
    if name != MSG_CONFIG_UPDATE {
        return;
    }
    let params = ffi::webkit_user_message_get_parameters(message);
    if params.is_null() {
        return;
    }
    let variant: glib::Variant = from_glib_none(params);
    if let Some(json) = variant.str() {
        if let Ok(new_cfg) = serde_json::from_str::<ExtensionConfig>(json) {
            apply_process_timezone_and_locale(&new_cfg);
            if let Ok(mut guard) = state().lock() {
                guard.config = new_cfg;
                reload_engine_if_needed(&mut guard);
            }
        }
    }
}

/// WebKitGTK 6.0 WebProcessExtension entry point.
///
/// # Safety
/// Called by WebKitGTK when spawning a WebProcess; `extension` must be a valid
/// `WebKitWebProcessExtension*` and `user_data` must be null or a valid `GVariant*`.
#[no_mangle]
pub unsafe extern "C" fn webkit_web_process_extension_initialize_with_user_data(
    extension: *mut ffi::WebKitWebProcessExtension,
    user_data: *const glib::ffi::GVariant,
) {
    if extension.is_null() {
        return;
    }

    if let Ok(mut guard) = state().lock() {
        guard.extension_ptr = extension as usize;
        if !user_data.is_null() {
            let variant: glib::Variant = from_glib_none(user_data);
            if let Some(json) = variant.str() {
                if let Ok(cfg) = serde_json::from_str::<ExtensionConfig>(json) {
                    apply_process_timezone_and_locale(&cfg);
                    guard.config = cfg;
                }
            }
        }
        apply_process_timezone_and_locale(&guard.config);
        reload_engine_if_needed(&mut guard);
    }

    let page_sig = CString::new("page-created").expect("cstr");
    let page_cb: unsafe extern "C" fn(
        *mut ffi::WebKitWebProcessExtension,
        *mut ffi::WebKitWebPage,
        ffi::gpointer,
    ) = on_page_created;
    ffi::g_signal_connect_data(
        extension.cast(),
        page_sig.as_ptr(),
        Some(std::mem::transmute::<
            unsafe extern "C" fn(
                *mut ffi::WebKitWebProcessExtension,
                *mut ffi::WebKitWebPage,
                ffi::gpointer,
            ),
            unsafe extern "C" fn(),
        >(page_cb)),
        std::ptr::null_mut(),
        None,
        0,
    );

    let msg_sig = CString::new("user-message-received").expect("cstr");
    let msg_cb: unsafe extern "C" fn(
        *mut ffi::WebKitWebProcessExtension,
        *mut ffi::WebKitUserMessage,
        ffi::gpointer,
    ) = on_user_message_received;
    ffi::g_signal_connect_data(
        extension.cast(),
        msg_sig.as_ptr(),
        Some(std::mem::transmute::<
            unsafe extern "C" fn(
                *mut ffi::WebKitWebProcessExtension,
                *mut ffi::WebKitUserMessage,
                ffi::gpointer,
            ),
            unsafe extern "C" fn(),
        >(msg_cb)),
        std::ptr::null_mut(),
        None,
        0,
    );
}
