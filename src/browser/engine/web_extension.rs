use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, RwLock};

use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::{
    ActivePageRef, BlockedRequestEvent, ExtensionConfig, ReapIdleRequest, MSG_CONFIG_UPDATE,
    MSG_REAP_IDLE,
};
use takeweb_privacy::filter_lists::FilterListId;
use webkit6::{UserMessage, WebContext};

use super::{BrowserEngine, TrackerCallback};

const EXT_FILENAME: &str = "libtakeweb_web_extension.so";

fn stage_extension_into_cache(so_path: &Path) -> Option<PathBuf> {
    let stage_dir = glib::user_cache_dir().join("takeweb").join("web-ext");
    if std::fs::create_dir_all(&stage_dir).is_err() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&stage_dir, std::fs::Permissions::from_mode(0o700));
    }
    let target = stage_dir.join(EXT_FILENAME);
    let needs_copy = match (std::fs::metadata(so_path), std::fs::metadata(&target)) {
        (Ok(src_m), Ok(dst_m)) => {
            src_m.len() != dst_m.len() || src_m.modified().ok() > dst_m.modified().ok()
        }
        (Ok(_), Err(_)) => true,
        _ => return None,
    };
    if needs_copy {
        let tmp = stage_dir.join(format!("{EXT_FILENAME}.tmp"));
        if std::fs::copy(so_path, &tmp).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700));
            }
            let _ = std::fs::rename(&tmp, &target);
        }
    }
    if target.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700));
        }
        Some(stage_dir)
    } else {
        None
    }
}

/// Resolves the clean directory containing `libtakeweb_web_extension.so` for WebKitGTK.
pub fn resolve_web_extension_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("TAKEWEB_WEB_EXTENSION_DIR") {
        let dir = PathBuf::from(env_dir);
        if dir.join(EXT_FILENAME).is_file() {
            return Some(dir);
        }
    }

    let mut candidate_files: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let ext_sub = exe_dir.join("extensions");
            if ext_sub.join(EXT_FILENAME).is_file() {
                return Some(ext_sub);
            }
            candidate_files.push(exe_dir.join(EXT_FILENAME));
            if let Some(parent) = exe_dir.parent() {
                candidate_files.push(parent.join(EXT_FILENAME));
                if let Some(grandparent) = parent.parent() {
                    candidate_files.push(grandparent.join(EXT_FILENAME));
                }
            }
        }
    }

    for so_path in &candidate_files {
        if so_path.is_file() {
            if let Some(staged) = stage_extension_into_cache(so_path) {
                return Some(staged);
            }
        }
    }

    let user_ext_dir = glib::user_data_dir().join("takeweb").join("extensions");
    for clean_dir in [
        PathBuf::from("/app/lib/takeweb/extensions"),
        PathBuf::from("/usr/lib/takeweb/extensions"),
        PathBuf::from("/usr/local/lib/takeweb/extensions"),
        user_ext_dir,
    ] {
        if clean_dir.join(EXT_FILENAME).is_file() {
            return Some(clean_dir);
        }
    }

    #[cfg(debug_assertions)]
    {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for so_path in [
            manifest_dir
                .join("target")
                .join("release")
                .join(EXT_FILENAME),
            manifest_dir.join("target").join("debug").join(EXT_FILENAME),
        ] {
            if so_path.is_file() {
                if let Some(staged) = stage_extension_into_cache(&so_path) {
                    return Some(staged);
                }
            }
        }
    }
    None
}

#[derive(Clone)]
pub(super) struct SharedExtensionContext {
    pub(super) web_context: WebContext,
    pub(super) adblock_engine: Arc<RwLock<Option<AdblockEngine>>>,
    pub(super) adblock_dat_path: Rc<RefCell<Option<String>>>,
    pub(super) adblock_dat_version: Rc<Cell<u64>>,
    pub(super) adblock_rule_count: Rc<Cell<usize>>,
    pub(super) adblock_enabled: Rc<Cell<bool>>,
    pub(super) anti_fp_enabled: Rc<Cell<bool>>,
    pub(super) strict_fp_enabled: Rc<Cell<bool>>,
    pub(super) standardize_language_enabled: Rc<Cell<bool>>,
    pub(super) https_only_enabled: Rc<Cell<bool>>,
    pub(super) url_cleaning_enabled: bool,
    pub(super) adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_adblock_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_fp_disabled_domains: Rc<RefCell<Vec<String>>>,
    pub(super) private_page_ids: Rc<RefCell<Vec<u64>>>,
    pub(super) extension_config: Rc<RefCell<ExtensionConfig>>,
}

impl SharedExtensionContext {
    fn cached_fontconfig_path() -> Option<String> {
        static ISOLATED_FONTCONFIG_PATH: std::sync::OnceLock<Option<String>> =
            std::sync::OnceLock::new();
        ISOLATED_FONTCONFIG_PATH
            .get_or_init(|| {
                crate::browser::engine::fontconfig::ensure_isolated_fontconfig_file()
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .clone()
    }

    pub(super) fn build_config(&self) -> ExtensionConfig {
        let accept_language = if self.standardize_language_enabled.get() {
            crate::i18n::UiLanguage::En.accept_language_header()
        } else {
            crate::i18n::current_language().accept_language_header()
        };
        ExtensionConfig {
            adblock_enabled: self.adblock_enabled.get(),
            anti_fp_enabled: self.anti_fp_enabled.get(),
            strict_fp_enabled: self.strict_fp_enabled.get(),
            standardize_language: self.standardize_language_enabled.get(),
            url_cleaning_enabled: self.url_cleaning_enabled,
            https_only: self.https_only_enabled.get(),
            send_gpc: true,
            accept_language: accept_language.to_string(),
            adblock_disabled_domains: self.adblock_disabled_domains.borrow().clone(),
            fp_disabled_domains: self.fp_disabled_domains.borrow().clone(),
            private_adblock_disabled_domains: self
                .private_adblock_disabled_domains
                .borrow()
                .clone(),
            private_fp_disabled_domains: self.private_fp_disabled_domains.borrow().clone(),
            private_page_ids: self.private_page_ids.borrow().clone(),
            adblock_dat_path: self.adblock_dat_path.borrow().clone(),
            adblock_dat_version: self.adblock_dat_version.get(),
            fontconfig_path: Self::cached_fontconfig_path(),
        }
    }

    pub(super) fn broadcast(&self) {
        let cfg = self.build_config();
        *self.extension_config.borrow_mut() = cfg.clone();
        if let Ok(json) = serde_json::to_string(&cfg) {
            let msg = UserMessage::new(MSG_CONFIG_UPDATE, Some(&glib::Variant::from(json)));
            self.web_context.send_message_to_all_extensions(&msg);
        }
    }
}

pub(super) fn attach_web_extension(
    web_context: &WebContext,
    ext_dir: &Path,
    config_slot: Rc<RefCell<ExtensionConfig>>,
    tracker_callback: Rc<RefCell<Option<TrackerCallback>>>,
    private_page_ids: Rc<RefCell<Vec<u64>>>,
) {
    let ext_dir_str = ext_dir.to_string_lossy().into_owned();
    let cfg_init = config_slot.clone();
    web_context.connect_initialize_web_process_extensions(move |ctx| {
        ctx.set_web_process_extensions_directory(&ext_dir_str);
        if let Ok(json) = serde_json::to_string(&*cfg_init.borrow()) {
            ctx.set_web_process_extensions_initialization_user_data(&glib::Variant::from(json));
        }
    });

    web_context.connect_user_message_received(move |_ctx, msg| {
        if msg.name().as_deref() != Some(takeweb_privacy::ext_protocol::MSG_BLOCKED_EVENT) {
            return false;
        }
        let Some(params) = msg.parameters() else {
            return true;
        };
        let Some(json) = params.str() else {
            return true;
        };
        if let Ok(ev) = serde_json::from_str::<BlockedRequestEvent>(json) {
            let is_priv = ev.is_private || private_page_ids.borrow().contains(&ev.page_id);
            if let Some(ref cb) = *tracker_callback.borrow() {
                cb(&ev.domain, &ev.rule, is_priv, Some(ev.page_id));
            }
        }
        true
    });
}

impl BrowserEngine {
    pub(super) fn shared_extension_ctx(&self) -> SharedExtensionContext {
        SharedExtensionContext {
            web_context: self.web_context.clone(),
            adblock_engine: self.adblock_engine.clone(),
            adblock_dat_path: self.adblock_dat_path.clone(),
            adblock_dat_version: self.adblock_dat_version.clone(),
            adblock_rule_count: self.adblock_rule_count.clone(),
            adblock_enabled: self.adblock_enabled.clone(),
            anti_fp_enabled: self.anti_fp_enabled.clone(),
            strict_fp_enabled: self.strict_fp_enabled.clone(),
            standardize_language_enabled: self.standardize_language_enabled.clone(),
            https_only_enabled: self.https_only_enabled.clone(),
            url_cleaning_enabled: self.current_profile().enables_url_tracking_protection(),
            adblock_disabled_domains: self.adblock_disabled_domains.clone(),
            fp_disabled_domains: self.fp_disabled_domains.clone(),
            private_adblock_disabled_domains: self.private_adblock_disabled_domains.clone(),
            private_fp_disabled_domains: self.private_fp_disabled_domains.clone(),
            private_page_ids: self.private_page_ids.clone(),
            extension_config: self.extension_config.clone(),
        }
    }

    pub fn broadcast_extension_config(&self) {
        self.shared_extension_ctx().broadcast();
    }

    /// Asks child `WebKitWebProcess` extensions to exit gracefully (`_exit(0)`) when their
    /// hosted `WebKitWebPage` instances are no longer active (closed tabs or stale PSON
    /// `WebProcessCache` origins), while leaving live active tabs and empty prewarmed helpers
    /// untouched. Optionally calls `malloc_trim(0)` inside active WebProcesses.
    pub fn reap_idle_web_processes(
        &self,
        active_pages: &[ActivePageRef],
        trim_memory: bool,
    ) -> bool {
        crate::browser::performance::trim_process_memory();
        if !self.web_extension_loaded {
            return false;
        }
        let req = ReapIdleRequest {
            active_pages: active_pages.to_vec(),
            trim_memory,
        };
        if let Ok(json) = serde_json::to_string(&req) {
            let msg = UserMessage::new(MSG_REAP_IDLE, Some(&glib::Variant::from(json)));
            self.web_context.send_message_to_all_extensions(&msg);
            return true;
        }
        false
    }

    pub fn adblock_rule_count(&self) -> usize {
        self.adblock_rule_count.get()
    }

    pub fn is_adblock_updating(&self) -> bool {
        self.adblock_updating.get()
    }

    pub fn set_adblock_updating(&self, updating: bool) {
        self.adblock_updating.set(updating);
    }

    pub fn enabled_filter_lists(&self) -> Vec<FilterListId> {
        self.enabled_filter_lists.borrow().clone()
    }
}
