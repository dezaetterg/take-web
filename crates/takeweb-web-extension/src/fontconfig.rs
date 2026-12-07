use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::OnceLock;

use takeweb_privacy::ext_protocol::ExtensionConfig;

use crate::ffi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProcessEnvProfile {
    pub(crate) isolated_fc: bool,
}

impl ProcessEnvProfile {
    pub(crate) fn from_config(cfg: &ExtensionConfig) -> Self {
        Self {
            isolated_fc: cfg.anti_fp_enabled
                && cfg
                    .fontconfig_path
                    .as_deref()
                    .is_some_and(|p| !p.is_empty()),
        }
    }
}

static FONTCONFIG_APPLIED: OnceLock<()> = OnceLock::new();

pub(crate) unsafe fn apply_process_fontconfig(cfg: &ExtensionConfig) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_env_profile_tracks_isolated_fontconfig_toggle() {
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
            ProcessEnvProfile { isolated_fc: true }
        );
        assert_eq!(
            ProcessEnvProfile::from_config(&strict),
            ProcessEnvProfile { isolated_fc: true }
        );
        assert_eq!(
            ProcessEnvProfile::from_config(&disabled),
            ProcessEnvProfile { isolated_fc: false }
        );
    }
}
