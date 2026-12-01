mod ffi;

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use glib::translate::{from_glib_none, ToGlibPtr};
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::{
    extract_http_origin, host_matches_domain_list, normalize_host, should_reap_web_process,
    BlockedRequestEvent, ExtensionConfig, ReapIdleRequest, MSG_BLOCKED_EVENT, MSG_CONFIG_UPDATE,
    MSG_REAP_IDLE,
};
use takeweb_privacy::headers::{
    compute_referer_action, infer_request_type, is_document_navigation, RefererAction,
    RefererPolicy, CLIENT_HINTS_CSTR, HARDENED_ACCEPT_ENCODING, HARDENED_ACCEPT_HEADER,
};
use takeweb_privacy::tracker_classify::classify_tracker;
use takeweb_privacy::url_cleaner::UrlCleaner;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProcessEnvProfile {
    strict_tz: bool,
    std_lang: bool,
    isolated_fc: bool,
}

impl ProcessEnvProfile {
    fn from_config(cfg: &ExtensionConfig) -> Self {
        Self {
            strict_tz: cfg.anti_fp_enabled && cfg.strict_fp_enabled,
            std_lang: cfg.anti_fp_enabled && cfg.standardize_language,
            isolated_fc: cfg.anti_fp_enabled
                && cfg
                    .fontconfig_path
                    .as_deref()
                    .is_some_and(|p| !p.is_empty()),
        }
    }
}

struct ExtensionState {
    config: ExtensionConfig,
    engine: Option<AdblockEngine>,
    loaded_dat_path: Option<String>,
    loaded_dat_version: u64,
    extension_ptr: usize,
    ever_hosted_page: bool,
    stale_process_env: bool,
    live_pages: HashMap<usize, u64>,
    page_origins: HashMap<u64, String>,
}

static STATE: OnceLock<Mutex<ExtensionState>> = OnceLock::new();
static APPLIED_ENV_PROFILE: OnceLock<ProcessEnvProfile> = OnceLock::new();

fn state() -> &'static Mutex<ExtensionState> {
    STATE.get_or_init(|| {
        Mutex::new(ExtensionState {
            config: ExtensionConfig::default(),
            engine: None,
            loaded_dat_path: None,
            loaded_dat_version: 0,
            extension_ptr: 0,
            ever_hosted_page: false,
            stale_process_env: false,
            live_pages: HashMap::new(),
            page_origins: HashMap::new(),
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

static ORIGINAL_TZ: OnceLock<Option<CString>> = OnceLock::new();
static TZ_LOCALE_APPLIED: OnceLock<()> = OnceLock::new();

unsafe fn apply_process_timezone_and_locale(cfg: &ExtensionConfig) {
    if TZ_LOCALE_APPLIED.set(()).is_err() {
        return;
    }
    let orig_tz = ORIGINAL_TZ.get_or_init(|| {
        std::env::var_os("TZ").and_then(|v| CString::new(v.as_encoded_bytes()).ok())
    });

    if cfg.anti_fp_enabled && cfg.strict_fp_enabled {
        ffi::setenv(c"TZ".as_ptr(), c"UTC".as_ptr(), 1);
    } else if let Some(val) = orig_tz {
        ffi::setenv(c"TZ".as_ptr(), val.as_ptr(), 1);
    } else {
        ffi::unsetenv(c"TZ".as_ptr());
    }
    ffi::tzset();

    if cfg.anti_fp_enabled && cfg.standardize_language {
        ffi::setenv(c"LC_ALL".as_ptr(), c"en_US.UTF-8".as_ptr(), 1);
        ffi::setenv(c"LANG".as_ptr(), c"en_US.UTF-8".as_ptr(), 1);
    }
}

static FONTCONFIG_APPLIED: OnceLock<()> = OnceLock::new();

unsafe fn apply_process_fontconfig(cfg: &ExtensionConfig) {
    if !cfg.anti_fp_enabled {
        return;
    }
    let Some(path) = cfg.fontconfig_path.as_deref().filter(|p| !p.is_empty()) else {
        return;
    };
    let Ok(c_path) = CString::new(path) else {
        return;
    };
    if FONTCONFIG_APPLIED.set(()).is_err() {
        return;
    }

    let mut handle = ffi::dlopen(
        c"libfontconfig.so.1".as_ptr(),
        ffi::RTLD_LAZY | ffi::RTLD_NOLOAD,
    );
    if handle.is_null() {
        handle = ffi::dlopen(c"libfontconfig.so.1".as_ptr(), ffi::RTLD_LAZY);
    }
    if handle.is_null() {
        return;
    }

    let fc_init_ptr = ffi::dlsym(handle, c"FcInit".as_ptr());
    let fc_create_ptr = ffi::dlsym(handle, c"FcConfigCreate".as_ptr());
    let fc_parse_ptr = ffi::dlsym(handle, c"FcConfigParseAndLoad".as_ptr());
    let fc_build_ptr = ffi::dlsym(handle, c"FcConfigBuildFonts".as_ptr());
    let fc_set_current_ptr = ffi::dlsym(handle, c"FcConfigSetCurrent".as_ptr());
    let fc_destroy_ptr = ffi::dlsym(handle, c"FcConfigDestroy".as_ptr());

    if fc_init_ptr.is_null()
        || fc_create_ptr.is_null()
        || fc_parse_ptr.is_null()
        || fc_build_ptr.is_null()
        || fc_set_current_ptr.is_null()
        || fc_destroy_ptr.is_null()
    {
        return;
    }

    let fc_init: unsafe extern "C" fn() -> c_int = std::mem::transmute(fc_init_ptr);
    let fc_config_create: unsafe extern "C" fn() -> *mut c_void =
        std::mem::transmute(fc_create_ptr);
    let fc_config_parse_and_load: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_int =
        std::mem::transmute(fc_parse_ptr);
    let fc_config_build_fonts: unsafe extern "C" fn(*mut c_void) -> c_int =
        std::mem::transmute(fc_build_ptr);
    let fc_config_set_current: unsafe extern "C" fn(*mut c_void) -> c_int =
        std::mem::transmute(fc_set_current_ptr);
    let fc_config_destroy: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(fc_destroy_ptr);

    let _ = fc_init();
    let fc_cfg = fc_config_create();
    if fc_cfg.is_null() {
        return;
    }

    let loaded = fc_config_parse_and_load(fc_cfg, c_path.as_ptr(), 0) != 0
        && fc_config_build_fonts(fc_cfg) != 0
        && fc_config_set_current(fc_cfg) != 0;
    if !loaded {
        fc_config_destroy(fc_cfg);
    }
}

fn matches_site_list(url: &str, public: &[String], private: &[String], is_priv: bool) -> bool {
    !url.is_empty()
        && (host_matches_domain_list(url, public)
            || (is_priv && host_matches_domain_list(url, private)))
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
    let referer_hdr = header_one(headers, c"Referer");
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
        if is_doc_nav {
            let nav_origin = extract_http_origin(&req_uri);
            if !nav_origin.is_empty() {
                guard.page_origins.insert(page_id, nav_origin);
            }
        }
        let is_priv = guard.config.private_page_ids.contains(&page_id);
        let ab_exc = !guard.config.adblock_enabled
            || matches_site_list(
                &effective_source_url,
                &guard.config.adblock_disabled_domains,
                &guard.config.private_adblock_disabled_domains,
                is_priv,
            );
        let is_non_top_doc = is_non_top_document_request(sec_fetch_dest.as_deref(), is_doc_nav);
        let (fp_exc, referer_fp_exc) = evaluate_fp_header_exceptions(
            &guard.config,
            is_priv,
            is_non_top_doc,
            &effective_source_url,
            &page_uri,
            referer_hdr.as_deref(),
        );

        // Clean URL before adblock evaluation (only on top-level document GET navigations)
        let cleaned_opt = if guard.config.url_cleaning_enabled
            && !ab_exc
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

unsafe extern "C" fn on_page_finalized(
    _data: ffi::gpointer,
    where_the_object_was: *mut std::ffi::c_void,
) {
    let exit_stale = if let Ok(mut guard) = state().lock() {
        if let Some(pid) = guard.live_pages.remove(&(where_the_object_was as usize)) {
            if !guard.live_pages.values().any(|&v| v == pid) {
                guard.page_origins.remove(&pid);
            }
        }
        guard.stale_process_env && guard.live_pages.is_empty()
    } else {
        false
    };
    if exit_stale {
        ffi::_exit(0);
    }
}

unsafe extern "C" fn on_page_created(
    _extension: *mut ffi::WebKitWebProcessExtension,
    web_page: *mut ffi::WebKitWebPage,
    _user_data: ffi::gpointer,
) {
    if web_page.is_null() {
        return;
    }
    let page_id = ffi::webkit_web_page_get_id(web_page);
    if let Ok(mut guard) = state().lock() {
        guard.ever_hosted_page = true;
        guard.live_pages.insert(web_page as usize, page_id);
    }
    ffi::g_object_weak_ref(web_page.cast(), on_page_finalized, web_page.cast());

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
    let params = ffi::webkit_user_message_get_parameters(message);
    if params.is_null() {
        return;
    }
    let variant: glib::Variant = from_glib_none(params);
    let Some(json) = variant.str() else {
        return;
    };

    if name == MSG_CONFIG_UPDATE {
        if let Ok(new_cfg) = serde_json::from_str::<ExtensionConfig>(json) {
            let mut trimmed = false;
            let mut exit_idle_stale = false;
            if let Ok(mut guard) = state().lock() {
                let version_changed = guard.loaded_dat_version != new_cfg.adblock_dat_version
                    || guard.loaded_dat_path != new_cfg.adblock_dat_path;
                if (!new_cfg.adblock_enabled
                    || new_cfg.adblock_dat_path.is_none()
                    || version_changed)
                    && guard.engine.is_some()
                {
                    guard.engine = None;
                    guard.loaded_dat_path = None;
                    trimmed = true;
                }
                let next_profile = ProcessEnvProfile::from_config(&new_cfg);
                if let Some(&applied) = APPLIED_ENV_PROFILE.get() {
                    if applied != next_profile {
                        if guard.live_pages.is_empty() {
                            exit_idle_stale = true;
                        } else {
                            guard.stale_process_env = true;
                        }
                    } else {
                        guard.stale_process_env = false;
                    }
                }
                guard.config = new_cfg;
            }
            if exit_idle_stale {
                // Exit idle/prewarmed WebProcess safely so the next navigation spawns
                // with updated TZ/LC_ALL/FONTCONFIG_FILE without calling setenv after spawn.
                ffi::_exit(0);
            }
            if trimmed {
                ffi::malloc_trim(0);
            }
        }
    } else if name == MSG_REAP_IDLE {
        let Ok(req) = serde_json::from_str::<ReapIdleRequest>(json) else {
            return;
        };
        let (ever_hosted, stale_env, hosted_pages) = {
            let Ok(guard) = state().lock() else {
                return;
            };
            let mut hosted = Vec::with_capacity(guard.live_pages.len());
            for (&ptr, &pid) in &guard.live_pages {
                let raw_uri =
                    cstr_to_string(ffi::webkit_web_page_get_uri(ptr as *mut ffi::WebKitWebPage))
                        .unwrap_or_default();
                let origin = extract_http_origin(&raw_uri);
                let eff_origin = if origin.is_empty() {
                    guard.page_origins.get(&pid).cloned().unwrap_or_default()
                } else {
                    origin
                };
                hosted.push((pid, eff_origin));
            }
            (guard.ever_hosted_page, guard.stale_process_env, hosted)
        };

        if (stale_env && hosted_pages.is_empty())
            || should_reap_web_process(ever_hosted, &hosted_pages, &req.active_pages)
        {
            ffi::_exit(0);
        } else if req.trim_memory {
            ffi::malloc_trim(0);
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
                    guard.config = cfg;
                }
            }
        }
        let _ = APPLIED_ENV_PROFILE.set(ProcessEnvProfile::from_config(&guard.config));
        apply_process_timezone_and_locale(&guard.config);
        apply_process_fontconfig(&guard.config);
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

fn is_non_top_document_request(sec_fetch_dest: Option<&str>, is_doc_nav: bool) -> bool {
    match sec_fetch_dest.filter(|s| !s.is_empty()) {
        Some(dest) => !dest.eq_ignore_ascii_case("document"),
        None => !is_doc_nav,
    }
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
    fn process_env_profile_tracks_runtime_strict_and_locale_toggles() {
        let balanced = ExtensionConfig {
            anti_fp_enabled: true,
            strict_fp_enabled: false,
            standardize_language: false,
            fontconfig_path: Some("/tmp/takeweb-fonts.conf".to_string()),
            ..ExtensionConfig::default()
        };
        let strict = ExtensionConfig {
            strict_fp_enabled: true,
            standardize_language: true,
            ..balanced.clone()
        };
        let disabled = ExtensionConfig {
            anti_fp_enabled: false,
            ..strict.clone()
        };
        assert_eq!(
            ProcessEnvProfile::from_config(&balanced),
            ProcessEnvProfile {
                strict_tz: false,
                std_lang: false,
                isolated_fc: true,
            }
        );
        assert_eq!(
            ProcessEnvProfile::from_config(&strict),
            ProcessEnvProfile {
                strict_tz: true,
                std_lang: true,
                isolated_fc: true,
            }
        );
        assert_eq!(
            ProcessEnvProfile::from_config(&disabled),
            ProcessEnvProfile {
                strict_tz: false,
                std_lang: false,
                isolated_fc: false,
            }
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
        assert!(!is_non_top_document_request(None, true));
        assert!(is_non_top_document_request(Some(""), false));
        assert!(!is_non_top_document_request(Some("document"), false));
        assert!(is_non_top_document_request(Some("iframe"), true));

        let cfg = cfg_with_exception("trusted.example");
        let is_non_top = is_non_top_document_request(None, true);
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

        let is_subresource_non_top = is_non_top_document_request(None, false);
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
}
