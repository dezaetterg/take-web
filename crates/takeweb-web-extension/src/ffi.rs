#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
pub struct WebKitWebProcessExtension {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitWebPage {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitURIRequest {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitURIResponse {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WebKitUserMessage {
    _private: [u8; 0],
}

#[repr(C)]
pub struct SoupMessageHeaders {
    _private: [u8; 0],
}

pub type gboolean = i32;
pub type gpointer = *mut c_void;
pub type GCallback = Option<unsafe extern "C" fn()>;
pub type GClosureNotify = Option<unsafe extern "C" fn(gpointer, *mut c_void)>;
pub type GWeakNotify = unsafe extern "C" fn(data: gpointer, where_the_object_was: *mut c_void);

extern "C" {
    pub fn webkit_web_page_get_id(web_page: *mut WebKitWebPage) -> u64;
    pub fn webkit_web_page_get_uri(web_page: *mut WebKitWebPage) -> *const c_char;

    pub fn webkit_uri_request_get_uri(request: *mut WebKitURIRequest) -> *const c_char;
    pub fn webkit_uri_request_set_uri(request: *mut WebKitURIRequest, uri: *const c_char);
    pub fn webkit_uri_request_get_http_method(request: *mut WebKitURIRequest) -> *const c_char;
    pub fn webkit_uri_request_get_http_headers(
        request: *mut WebKitURIRequest,
    ) -> *mut SoupMessageHeaders;

    pub fn webkit_user_message_new(
        name: *const c_char,
        parameters: *mut glib::ffi::GVariant,
    ) -> *mut WebKitUserMessage;
    pub fn webkit_user_message_get_name(message: *mut WebKitUserMessage) -> *const c_char;
    pub fn webkit_user_message_get_parameters(
        message: *mut WebKitUserMessage,
    ) -> *mut glib::ffi::GVariant;

    pub fn webkit_web_process_extension_send_message_to_context(
        extension: *mut WebKitWebProcessExtension,
        message: *mut WebKitUserMessage,
        cancellable: *mut c_void,
        callback: *mut c_void,
        user_data: gpointer,
    );

    pub fn soup_message_headers_get_one(
        hdrs: *mut SoupMessageHeaders,
        name: *const c_char,
    ) -> *const c_char;
    pub fn soup_message_headers_replace(
        hdrs: *mut SoupMessageHeaders,
        name: *const c_char,
        value: *const c_char,
    );
    pub fn soup_message_headers_remove(hdrs: *mut SoupMessageHeaders, name: *const c_char);

    pub fn g_signal_connect_data(
        instance: gpointer,
        detailed_signal: *const c_char,
        c_handler: GCallback,
        data: gpointer,
        destroy_data: GClosureNotify,
        connect_flags: u32,
    ) -> usize;

    pub fn g_object_ref_sink(object: gpointer) -> gpointer;
    pub fn g_object_unref(object: gpointer);
    pub fn g_object_weak_ref(object: gpointer, notify: GWeakNotify, data: gpointer);

    pub fn setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
    pub fn unsetenv(name: *const c_char) -> c_int;
    pub fn tzset();
    pub fn malloc_trim(pad: usize) -> c_int;
    pub fn _exit(status: c_int) -> !;
    pub fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

pub const RTLD_LAZY: c_int = 1;
pub const RTLD_NOLOAD: c_int = 4;
