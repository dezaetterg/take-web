use std::cell::{Cell, RefCell};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use sha2::{Digest, Sha256};
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::ext_protocol::{
    ActivePageRef, BlockedRequestEvent, ExtensionConfig, ReapIdleRequest, MSG_CONFIG_UPDATE,
    MSG_REAP_IDLE,
};
use takeweb_privacy::filter_lists::FilterListId;
use webkit6::{UserMessage, WebContext};

use super::{BrowserEngine, TrackerCallback};

const EXT_FILENAME: &str = "libtakeweb_web_extension.so";
const MAX_EXTENSION_BYTES: usize = 32 * 1024 * 1024;
const SYSTEM_EXT_DIRS: [&str; 3] = [
    "/app/lib/takeweb/extensions",
    "/usr/lib/takeweb/extensions",
    "/usr/local/lib/takeweb/extensions",
];

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(unix)]
fn set_mode_0700(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_mode_0700(_path: &Path) {}

fn read_regular_file_sha256(path: &Path) -> Option<(Vec<u8>, [u8; 32])> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let len = meta.len();
    if len == 0 || len as usize > MAX_EXTENSION_BYTES {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(len as usize);
    let read_bytes = file
        .take((MAX_EXTENSION_BYTES as u64) + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if read_bytes == 0 || read_bytes > MAX_EXTENSION_BYTES {
        return None;
    }
    let digest: [u8; 32] = Sha256::digest(&buf).into();
    Some((buf, digest))
}

fn ensure_private_dir(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return false;
    }
    set_mode_0700(dir);
    true
}

fn prune_stale_stage_dirs(staging_root: &Path, current_pid: u32) {
    let Ok(entries) = std::fs::read_dir(staging_root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let Some(pid_str) = name_str.strip_prefix("web-ext-") else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == current_pid {
            continue;
        }
        if !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub(crate) fn stage_extension_in_dir(so_path: &Path, stage_dir: &Path) -> Option<PathBuf> {
    let (src_bytes, src_hash) = read_regular_file_sha256(so_path)?;
    if !ensure_private_dir(stage_dir) {
        return None;
    }

    if let Ok(entries) = std::fs::read_dir(stage_dir) {
        for entry in entries.flatten() {
            if entry.file_name() != EXT_FILENAME {
                let p = entry.path();
                if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    let _ = std::fs::remove_dir_all(&p);
                } else {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }

    let target = stage_dir.join(EXT_FILENAME);
    let up_to_date = read_regular_file_sha256(&target)
        .map(|(_, dst_hash)| dst_hash == src_hash)
        .unwrap_or(false);

    if !up_to_date {
        if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            let _ = std::fs::remove_file(&target);
        }
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = stage_dir.join(format!(".{EXT_FILENAME}.tmp.{}.{seq}", std::process::id()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o700);
        }
        let mut tmp_file = opts.open(&tmp).ok()?;
        if tmp_file.write_all(&src_bytes).is_err() || tmp_file.sync_all().is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        drop(tmp_file);
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
    }

    set_mode_0700(&target);
    read_regular_file_sha256(&target)
        .filter(|(_, h)| *h == src_hash)
        .map(|_| stage_dir.to_path_buf())
}

fn stage_extension_securely(so_path: &Path) -> Option<PathBuf> {
    let pid = std::process::id();
    let dir_name = format!("web-ext-{pid}");
    let runtime_root = glib::user_runtime_dir().join("takeweb");
    if ensure_private_dir(&runtime_root) {
        prune_stale_stage_dirs(&runtime_root, pid);
        if let Some(staged) = stage_extension_in_dir(so_path, &runtime_root.join(&dir_name)) {
            return Some(staged);
        }
    }
    let cache_root = glib::user_cache_dir().join("takeweb");
    if ensure_private_dir(&cache_root) {
        prune_stale_stage_dirs(&cache_root, pid);
        if let Some(staged) = stage_extension_in_dir(so_path, &cache_root.join(&dir_name)) {
            return Some(staged);
        }
    }
    None
}

pub(crate) fn candidate_files_for_exe(exe_path: &Path, debug_build: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Some(exe_dir) = exe_path.parent() else {
        return files;
    };
    files.push(exe_dir.join("extensions").join(EXT_FILENAME));
    files.push(exe_dir.join(EXT_FILENAME));
    if debug_build {
        if let Some(parent) = exe_dir.parent() {
            files.push(parent.join(EXT_FILENAME));
            if let Some(grandparent) = parent.parent() {
                files.push(grandparent.join(EXT_FILENAME));
            }
        }
    }
    files
}

fn first_system_extension_dir() -> Option<PathBuf> {
    for raw in SYSTEM_EXT_DIRS {
        let dir = PathBuf::from(raw);
        if dir.join(EXT_FILENAME).is_file() {
            return Some(dir);
        }
    }
    None
}

fn is_system_install_exe(exe_path: &Path) -> bool {
    exe_path.starts_with("/app/") || exe_path.starts_with("/usr/")
}

/// Resolves the clean directory containing `libtakeweb_web_extension.so` for WebKitGTK.
pub fn resolve_web_extension_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Ok(env_dir) = std::env::var("TAKEWEB_WEB_EXTENSION_DIR") {
        let candidate = PathBuf::from(env_dir).join(EXT_FILENAME);
        if candidate.is_file() {
            if let Some(staged) = stage_extension_securely(&candidate) {
                return Some(staged);
            }
        }
    }

    let exe_path = std::env::current_exe().ok();
    if exe_path.as_deref().is_some_and(is_system_install_exe) {
        if let Some(sys_dir) = first_system_extension_dir() {
            return Some(sys_dir);
        }
    }

    if let Some(ref exe) = exe_path {
        for so_path in candidate_files_for_exe(exe, cfg!(debug_assertions)) {
            if so_path.is_file() {
                if let Some(staged) = stage_extension_securely(&so_path) {
                    return Some(staged);
                }
            }
        }
    }

    if let Some(sys_dir) = first_system_extension_dir() {
        return Some(sys_dir);
    }

    let user_ext_file = glib::user_data_dir()
        .join("takeweb")
        .join("extensions")
        .join(EXT_FILENAME);
    if user_ext_file.is_file() {
        if let Some(staged) = stage_extension_securely(&user_ext_file) {
            return Some(staged);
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
                if let Some(staged) = stage_extension_securely(&so_path) {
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
    pub(super) private_web_context: WebContext,
    pub(super) strict_web_context: WebContext,
    pub(super) strict_private_web_context: WebContext,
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
    pub(super) private_extension_config: Rc<RefCell<ExtensionConfig>>,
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

    fn build_base_config(&self) -> ExtensionConfig {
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
            adblock_disabled_domains: Vec::new(),
            fp_disabled_domains: Vec::new(),
            private_adblock_disabled_domains: Vec::new(),
            private_fp_disabled_domains: Vec::new(),
            private_page_ids: Vec::new(),
            is_private_context: false,
            adblock_dat_path: self.adblock_dat_path.borrow().clone(),
            adblock_dat_version: self.adblock_dat_version.get(),
            fontconfig_path: Self::cached_fontconfig_path(),
        }
    }

    pub(super) fn build_normal_config(&self) -> ExtensionConfig {
        let mut cfg = self.build_base_config();
        cfg.is_private_context = false;
        cfg.adblock_disabled_domains = self.adblock_disabled_domains.borrow().clone();
        cfg.fp_disabled_domains = self.fp_disabled_domains.borrow().clone();
        cfg
    }

    pub(super) fn build_private_config(&self) -> ExtensionConfig {
        let mut cfg = self.build_base_config();
        cfg.is_private_context = true;
        cfg.private_adblock_disabled_domains =
            self.private_adblock_disabled_domains.borrow().clone();
        cfg.private_fp_disabled_domains = self.private_fp_disabled_domains.borrow().clone();
        cfg.private_page_ids = self.private_page_ids.borrow().clone();
        cfg
    }

    pub(super) fn broadcast(&self) {
        let normal_cfg = self.build_normal_config();
        *self.extension_config.borrow_mut() = normal_cfg.clone();
        if let Ok(json) = serde_json::to_string(&normal_cfg) {
            let msg = UserMessage::new(MSG_CONFIG_UPDATE, Some(&glib::Variant::from(json)));
            self.web_context.send_message_to_all_extensions(&msg);
            self.strict_web_context.send_message_to_all_extensions(&msg);
        }

        let private_cfg = self.build_private_config();
        *self.private_extension_config.borrow_mut() = private_cfg.clone();
        if let Ok(json) = serde_json::to_string(&private_cfg) {
            let msg = UserMessage::new(MSG_CONFIG_UPDATE, Some(&glib::Variant::from(json)));
            self.private_web_context
                .send_message_to_all_extensions(&msg);
            self.strict_private_web_context
                .send_message_to_all_extensions(&msg);
        }
    }
}

pub(super) fn attach_web_extension(
    web_context: &WebContext,
    ext_dir: &Path,
    config_slot: Rc<RefCell<ExtensionConfig>>,
    tracker_callback: Rc<RefCell<Option<TrackerCallback>>>,
    private_page_ids: Rc<RefCell<Vec<u64>>>,
    force_private_context: bool,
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
            let is_priv = force_private_context
                || ev.is_private
                || private_page_ids.borrow().contains(&ev.page_id);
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
            private_web_context: self.private_web_context.clone(),
            strict_web_context: self.strict_web_context.clone(),
            strict_private_web_context: self.strict_private_web_context.clone(),
            adblock_engine: self.adblock_engine.clone(),
            adblock_dat_path: self.adblock_dat_path.clone(),
            adblock_dat_version: self.adblock_dat_version.clone(),
            adblock_rule_count: self.adblock_rule_count.clone(),
            adblock_enabled: self.adblock_enabled.clone(),
            anti_fp_enabled: self.anti_fp_enabled.clone(),
            strict_fp_enabled: self.strict_fp_enabled.clone(),
            standardize_language_enabled: self.standardize_language_enabled.clone(),
            https_only_enabled: self.https_only_enabled.clone(),
            url_cleaning_enabled: true,
            adblock_disabled_domains: self.adblock_disabled_domains.clone(),
            fp_disabled_domains: self.fp_disabled_domains.clone(),
            private_adblock_disabled_domains: self.private_adblock_disabled_domains.clone(),
            private_fp_disabled_domains: self.private_fp_disabled_domains.clone(),
            private_page_ids: self.private_page_ids.clone(),
            extension_config: self.extension_config.clone(),
            private_extension_config: self.private_extension_config.clone(),
        }
    }

    pub fn broadcast_extension_config(&self) {
        self.shared_extension_ctx().broadcast();
    }

    /// Asks child `WebKitWebProcess` extensions to exit gracefully (`_exit(0)`) when their
    /// hosted `WebKitWebPage` instances are no longer active (closed tabs or stale PSON
    /// `WebProcessCache` origins), or when an inactive `WebContext` still holds an empty
    /// prewarmed helper. Optionally calls `malloc_trim(0)` inside active WebProcesses.
    pub fn reap_idle_web_processes(
        &self,
        normal_pages: &[ActivePageRef],
        private_pages: &[ActivePageRef],
        trim_memory: bool,
    ) -> bool {
        crate::browser::performance::trim_process_memory();
        if !self.web_extension_loaded {
            return false;
        }

        let use_strict = self.anti_fp_enabled.get() && self.strict_fp_enabled.get();
        let send = |ctx: &WebContext, active_pages: &[ActivePageRef], reap_prewarmed: bool| {
            let Ok(json) = serde_json::to_string(&ReapIdleRequest {
                active_pages: active_pages.to_vec(),
                trim_memory,
                reap_prewarmed,
            }) else {
                return false;
            };
            let msg = UserMessage::new(MSG_REAP_IDLE, Some(&glib::Variant::from(json)));
            ctx.send_message_to_all_extensions(&msg);
            true
        };

        let mut sent = false;
        sent |= send(&self.web_context, normal_pages, use_strict);
        sent |= send(&self.strict_web_context, normal_pages, !use_strict);
        sent |= send(
            &self.private_web_context,
            private_pages,
            private_pages.is_empty() || use_strict,
        );
        sent |= send(
            &self.strict_private_web_context,
            private_pages,
            private_pages.is_empty() || !use_strict,
        );
        sent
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_overwrites_same_size_tampered_binary_and_removes_rogue_files() {
        let base = std::env::temp_dir().join(format!("takeweb-ext-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let stage_dir = base.join("stage");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&stage_dir).unwrap();

        let src_so = src_dir.join(EXT_FILENAME);
        let genuine_bytes = b"\x7fELF-genuine-takeweb-extension-payload";
        std::fs::write(&src_so, genuine_bytes).unwrap();

        // Plant a same-length tampered file in stage_dir (written after src so mtime >= src) and a rogue .so.
        let tampered_bytes = b"\x7fELF-tamperd-takeweb-extension-payload";
        assert_eq!(genuine_bytes.len(), tampered_bytes.len());
        let staged_target = stage_dir.join(EXT_FILENAME);
        let rogue_so = stage_dir.join("libevil.so");
        std::fs::write(&staged_target, tampered_bytes).unwrap();
        std::fs::write(&rogue_so, b"\x7fELF-evil").unwrap();

        let out_dir = stage_extension_in_dir(&src_so, &stage_dir).expect("stage succeeds");
        assert_eq!(out_dir, stage_dir);
        assert_eq!(std::fs::read(&staged_target).unwrap(), genuine_bytes);
        assert!(!rogue_so.exists(), "rogue extra .so must be deleted");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn release_candidate_discovery_does_not_probe_home_parents() {
        let exe = Path::new("/home/user/.local/bin/takeweb");
        let release_candidates = candidate_files_for_exe(exe, false);
        assert_eq!(
            release_candidates,
            vec![
                PathBuf::from("/home/user/.local/bin/extensions/libtakeweb_web_extension.so"),
                PathBuf::from("/home/user/.local/bin/libtakeweb_web_extension.so"),
            ]
        );
        assert!(!release_candidates
            .iter()
            .any(|p| p == Path::new("/home/user/libtakeweb_web_extension.so")));
        assert!(!release_candidates
            .iter()
            .any(|p| p == Path::new("/home/user/.local/libtakeweb_web_extension.so")));
    }
}
