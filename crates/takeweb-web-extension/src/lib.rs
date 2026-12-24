mod ffi;
mod fontconfig;
mod request_filter;

use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use glib::translate::from_glib_none;
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::{
    extract_process_origin, should_reap_web_process, ExtensionConfig, ReapIdleRequest,
    MSG_CONFIG_UPDATE, MSG_REAP_IDLE,
};

use fontconfig::{apply_process_fontconfig, ProcessEnvProfile};

pub(crate) struct ExtensionState {
    pub(crate) config: ExtensionConfig,
    pub(crate) engine: Option<AdblockEngine>,
    pub(crate) loaded_dat_path: Option<String>,
    pub(crate) loaded_dat_version: u64,
    pub(crate) extension_ptr: usize,
    pub(crate) ever_hosted_page: bool,
    pub(crate) stale_process_env: bool,
    pub(crate) live_pages: HashMap<usize, u64>,
    pub(crate) page_origins: HashMap<u64, String>,
}

static STATE: OnceLock<Mutex<ExtensionState>> = OnceLock::new();
static APPLIED_ENV_PROFILE: OnceLock<ProcessEnvProfile> = OnceLock::new();

pub(crate) fn state() -> &'static Mutex<ExtensionState> {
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

pub(crate) fn reload_engine_if_needed(st: &mut ExtensionState) {
    let Some(ref path_str) = st.config.adblock_dat_path else {
        return;
    };
    let same_path = st.loaded_dat_path.as_deref() == Some(path_str.as_str());
    let same_ver = st.loaded_dat_version == st.config.adblock_dat_version;
    if same_path && same_ver {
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
            st.loaded_dat_path = Some(path_str.clone());
            st.loaded_dat_version = st.config.adblock_dat_version;
            eprintln!(
                "takeweb-web-extension: failed to load {}: {err}",
                path.display()
            );
        }
    }
}

pub(crate) unsafe fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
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
    ) -> ffi::gboolean = request_filter::on_send_request;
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
                // with updated isolated fontconfig rules cleanly.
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
                let origin = extract_process_origin(&raw_uri);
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
            || should_reap_web_process(
                ever_hosted,
                &hosted_pages,
                &req.active_pages,
                req.reap_prewarmed,
            )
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
