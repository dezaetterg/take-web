use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gtk4::gio::prelude::*;
use webkit6::Download;

static DOWNLOAD_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStatus {
    Downloading,
    Finished,
    Failed,
    Cancelled,
}

pub struct DownloadItem {
    pub id: u64,
    pub download: Download,
    pub filename: String,
    pub destination: PathBuf,
    pub part_destination: Option<PathBuf>,
    pub used_part_file: bool,
    pub preexisted_before_download: bool,
    pub progress: f64,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub status: DownloadStatus,
    pub error_message: Option<String>,
    pub is_private: bool,
}

type DownloadListener = Box<dyn Fn()>;
type DownloadCommittedCallback = Rc<dyn Fn(bool)>;
type DownloadPromptPredicate = Box<dyn Fn(bool) -> bool>;
type ListenerList = Rc<RefCell<Vec<DownloadListener>>>;
type ItemList = Rc<RefCell<Vec<Rc<RefCell<DownloadItem>>>>>;

struct PendingSaveAs {
    is_private: bool,
    url: Option<String>,
    expires_at: std::time::Instant,
}

pub struct DownloadManager {
    items: ItemList,
    pending_items: ItemList,
    listeners: ListenerList,
    on_download_committed: RefCell<Option<DownloadCommittedCallback>>,
    custom_download_dir: RefCell<Option<PathBuf>>,
    reserved_destinations: RefCell<std::collections::HashSet<PathBuf>>,
    ask_destination: Cell<bool>,
    pending_save_as: RefCell<Vec<PendingSaveAs>>,
    parent_window: RefCell<Option<gtk4::Window>>,
    can_prompt_cb: RefCell<Option<DownloadPromptPredicate>>,
    active_dialog_cancellables: RefCell<Vec<gtk4::gio::Cancellable>>,
}

impl DownloadManager {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            items: Rc::new(RefCell::new(Vec::new())),
            pending_items: Rc::new(RefCell::new(Vec::new())),
            listeners: Rc::new(RefCell::new(Vec::new())),
            on_download_committed: RefCell::new(None),
            custom_download_dir: RefCell::new(None),
            reserved_destinations: RefCell::new(std::collections::HashSet::new()),
            ask_destination: Cell::new(false),
            pending_save_as: RefCell::new(Vec::new()),
            parent_window: RefCell::new(None),
            can_prompt_cb: RefCell::new(None),
            active_dialog_cancellables: RefCell::new(Vec::new()),
        })
    }

    pub fn set_on_download_committed(&self, cb: impl Fn(bool) + 'static) {
        *self.on_download_committed.borrow_mut() = Some(Rc::new(cb));
    }

    fn notify_download_committed(&self, is_private: bool) {
        let cb = self.on_download_committed.borrow().clone();
        if let Some(cb) = cb {
            cb(is_private);
        }
    }

    pub(crate) fn is_item_committed(&self, id: u64) -> bool {
        self.items.borrow().iter().any(|it| it.borrow().id == id)
    }

    pub(crate) fn commit_pending_item(&self, id: u64) -> Option<bool> {
        let taken = {
            let mut pending = self.pending_items.borrow_mut();
            let pos = pending.iter().position(|it| it.borrow().id == id)?;
            pending.remove(pos)
        };
        let is_private = taken.borrow().is_private;
        self.items.borrow_mut().push(taken);
        self.notify_listeners();
        self.notify_download_committed(is_private);
        Some(is_private)
    }

    pub(crate) fn drop_pending_item(&self, id: u64) -> bool {
        let mut pending = self.pending_items.borrow_mut();
        if let Some(pos) = pending.iter().position(|it| it.borrow().id == id) {
            pending.remove(pos);
            true
        } else {
            false
        }
    }

    /// Associates the main application window with FileDialog popups.
    pub fn set_parent_window(&self, win: Option<gtk4::Window>) {
        *self.parent_window.borrow_mut() = win;
    }

    /// Controls whether an interactive Save-As dialog may prompt for `is_private`.
    pub fn set_can_prompt_callback(&self, cb: impl Fn(bool) -> bool + 'static) {
        *self.can_prompt_cb.borrow_mut() = Some(Box::new(cb));
    }

    /// Cancels any open interactive Save-As dialogs across mode transitions.
    pub fn cancel_active_dialogs(&self) {
        self.pending_save_as.borrow_mut().clear();
        let cancels: Vec<gtk4::gio::Cancellable> = self
            .active_dialog_cancellables
            .borrow_mut()
            .drain(..)
            .collect();
        for c in cancels {
            c.cancel();
        }
    }

    /// Marks the next matching download as requiring an explicit Save-As dialog.
    pub fn request_save_as_for_next_download(&self, is_private: bool, url: Option<&str>) {
        let now = std::time::Instant::now();
        let mut pending = self.pending_save_as.borrow_mut();
        pending.retain(|e| now <= e.expires_at);
        pending.push(PendingSaveAs {
            is_private,
            url: url.map(str::to_string),
            expires_at: now + std::time::Duration::from_secs(10),
        });
    }

    pub(crate) fn consume_save_as_request(&self, is_private: bool, req_uri: Option<&str>) -> bool {
        let now = std::time::Instant::now();
        let mut pending = self.pending_save_as.borrow_mut();
        pending.retain(|e| now <= e.expires_at);
        let idx = req_uri
            .and_then(|uri| {
                pending
                    .iter()
                    .position(|e| e.is_private == is_private && e.url.as_deref() == Some(uri))
            })
            .or_else(|| pending.iter().position(|e| e.is_private == is_private));
        if let Some(i) = idx {
            pending.remove(i);
            true
        } else {
            false
        }
    }

    /// Returns true if `path` points to a sensitive system root or a directory inside one.
    pub fn is_dangerous_system_dir(path: &Path) -> bool {
        use std::path::Component;

        let mut normalized = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::RootDir => normalized.push("/"),
                Component::Normal(seg) => normalized.push(seg),
                Component::ParentDir => {
                    normalized.pop();
                }
                Component::CurDir | Component::Prefix(_) => {}
            }
        }
        if normalized == Path::new("/") {
            return true;
        }
        let is_allowed_run_subdir = {
            let mut comps = normalized.components();
            matches!(
                (comps.next(), comps.next(), comps.next()),
                (
                    Some(Component::RootDir),
                    Some(Component::Normal(c1)),
                    Some(Component::Normal(c2))
                ) if c1 == "run"
                    && ((c2 == "media" && comps.next().is_some())
                        || (c2 == "user"
                            && matches!(
                                comps.next(),
                                Some(Component::Normal(uid))
                                    if !uid.is_empty()
                                        && uid
                                            .to_str()
                                            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
                            )
                            && matches!(comps.next(), Some(Component::Normal(doc)) if doc == "doc")
                            && comps.next().is_some()))
            )
        };
        if is_allowed_run_subdir {
            return false;
        }
        let dangerous_prefixes = [
            "/bin", "/sbin", "/usr", "/etc", "/root", "/proc", "/sys", "/dev", "/boot", "/lib",
            "/lib64", "/run", "/var/run",
        ];
        dangerous_prefixes
            .iter()
            .any(|prefix| normalized == Path::new(prefix) || normalized.starts_with(prefix))
    }

    /// Returns true if `path` is an absolute, non-system path safe for downloads.
    pub fn is_safe_download_dir(path: &Path) -> bool {
        if !path.is_absolute() || Self::is_dangerous_system_dir(path) {
            return false;
        }
        // Resolve symlinks via the path itself or its nearest existing ancestor.
        for ancestor in path.ancestors() {
            if std::fs::symlink_metadata(ancestor).is_ok() {
                let Ok(canonical) = std::fs::canonicalize(ancestor) else {
                    return false;
                };
                return !Self::is_dangerous_system_dir(&canonical);
            }
        }
        true
    }

    /// Sets custom download directory from settings, rejecting relative or system paths.
    pub fn set_download_dir(&self, dir: Option<PathBuf>) -> bool {
        match dir {
            Some(path) if Self::is_safe_download_dir(&path) => {
                *self.custom_download_dir.borrow_mut() = Some(path);
                true
            }
            Some(path) => {
                log::warn!(
                    "Rejected invalid or dangerous download directory: {}",
                    path.display()
                );
                false
            }
            None => {
                *self.custom_download_dir.borrow_mut() = None;
                true
            }
        }
    }

    /// Sets whether to ask for destination location.
    pub fn set_ask_destination(&self, ask: bool) {
        self.ask_destination.set(ask);
    }

    /// Clears any in-RAM downloads that originated from private (incognito) browsing.
    pub fn clear_private_downloads(&self) {
        self.pending_save_as.borrow_mut().retain(|e| !e.is_private);
        let mut to_cancel = Vec::new();
        let mut to_release = Vec::new();
        let mut to_cleanup = Vec::new();
        for list in [&self.items, &self.pending_items] {
            let items = list.borrow();
            for item in items.iter() {
                let mut guard = item.borrow_mut();
                if guard.is_private {
                    if guard.status == DownloadStatus::Downloading {
                        to_cancel.push(guard.download.clone());
                        to_cleanup.push((
                            guard.part_destination.take(),
                            guard.destination.clone(),
                            guard.used_part_file,
                            guard.preexisted_before_download,
                        ));
                    }
                    if !guard.destination.as_os_str().is_empty() {
                        to_release.push(guard.destination.clone());
                    }
                }
            }
        }
        for dl in to_cancel {
            dl.cancel();
        }
        for (part, dest, used_part, preexisted) in to_cleanup {
            cleanup_incomplete_download_file(part.as_deref(), &dest, used_part, preexisted);
        }
        for path in to_release {
            self.release_reserved_destination(&path);
        }
        self.pending_items
            .borrow_mut()
            .retain(|it| !it.borrow().is_private);
        self.items.borrow_mut().retain(|it| !it.borrow().is_private);
        self.notify_listeners();
    }

    pub fn has_items_for_mode(&self, is_private: bool) -> bool {
        self.items
            .borrow()
            .iter()
            .any(|it| it.borrow().is_private == is_private)
    }

    /// Returns active download directory (custom or ~/Downloads fallback).
    pub fn active_download_dir(&self) -> PathBuf {
        self.custom_download_dir
            .borrow()
            .clone()
            .unwrap_or_else(Self::default_download_dir)
    }

    /// Returns the user's Downloads directory (or ~/Downloads fallback).
    pub fn default_download_dir() -> PathBuf {
        glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join("Downloads")
        })
    }

    pub(crate) fn stage_download_item(&self, item: Rc<RefCell<DownloadItem>>, defer_ui: bool) {
        let is_private = item.borrow().is_private;
        if defer_ui {
            self.pending_items.borrow_mut().push(item);
        } else {
            self.items.borrow_mut().push(item);
            self.notify_listeners();
            self.notify_download_committed(is_private);
        }
    }

    /// Handles a new download initiated by WebKit.
    pub fn handle_download(self: &Rc<Self>, download: &Download, is_private: bool) {
        let id = DOWNLOAD_COUNTER.fetch_add(1, Ordering::SeqCst);

        let initial_uri = download
            .request()
            .and_then(|r| r.uri())
            .map(|s| s.to_string());
        let force_ask = self.consume_save_as_request(is_private, initial_uri.as_deref());
        let defer_ui = force_ask || self.ask_destination.get();

        let item = Rc::new(RefCell::new(DownloadItem {
            id,
            download: download.clone(),
            filename: "downloading...".to_string(),
            destination: PathBuf::new(),
            part_destination: None,
            used_part_file: false,
            preexisted_before_download: false,
            progress: 0.0,
            received_bytes: 0,
            total_bytes: 0,
            status: DownloadStatus::Downloading,
            error_message: None,
            is_private,
        }));

        self.stage_download_item(Rc::clone(&item), defer_ui);

        // 1. Decide destination dynamically using WebKit's resolved suggested filename
        let item_weak = Rc::downgrade(&item);
        let mgr_weak = Rc::downgrade(self);
        download.connect_decide_destination(move |dl, suggested| {
            let mgr = match mgr_weak.upgrade() {
                Some(m) => m,
                None => return false,
            };

            let req_uri = dl.request().and_then(|r| r.uri()).map(|s| s.to_string());
            let mime = dl
                .response()
                .and_then(|r| r.mime_type())
                .map(|s| s.to_string());

            let final_filename =
                Self::resolve_suggested_filename(suggested, req_uri.as_deref(), mime.as_deref());

            let should_ask = force_ask || mgr.ask_destination.get();
            let is_allowed = mgr
                .can_prompt_cb
                .borrow()
                .as_ref()
                .is_none_or(|cb| cb(is_private));
            if (is_private || should_ask) && !is_allowed {
                if !mgr.drop_pending_item(id) {
                    if let Some(it) = item_weak.upgrade() {
                        it.borrow_mut().status = DownloadStatus::Cancelled;
                    }
                    mgr.notify_listeners();
                }
                dl.cancel();
                return true;
            }

            let candidate_dir = mgr.active_download_dir();
            let target_dir = if Self::is_safe_download_dir(&candidate_dir) {
                candidate_dir
            } else {
                log::warn!(
                    "Rejected unsafe active download directory {}; falling back to default",
                    candidate_dir.display()
                );
                Self::default_download_dir()
            };
            if let Err(err) = std::fs::create_dir_all(&target_dir) {
                log::warn!(
                    "Could not create download directory {}: {err}",
                    target_dir.display()
                );
            }

            if should_ask {
                let can_prompt = mgr
                    .can_prompt_cb
                    .borrow()
                    .as_ref()
                    .is_none_or(|cb| cb(is_private));
                if !can_prompt {
                    if !mgr.drop_pending_item(id) {
                        if let Some(it) = item_weak.upgrade() {
                            it.borrow_mut().status = DownloadStatus::Cancelled;
                        }
                        mgr.notify_listeners();
                    }
                    dl.cancel();
                    return true;
                }
                let file_dialog = gtk4::FileDialog::new();
                file_dialog.set_title(crate::i18n::tr("downloads.save_file_as"));
                file_dialog.set_initial_name(Some(&final_filename));
                let initial_folder = gtk4::gio::File::for_path(&target_dir);
                file_dialog.set_initial_folder(Some(&initial_folder));

                let parent_win = mgr.parent_window.borrow().clone();
                let dl_clone = dl.clone();
                let item_w = item_weak.clone();
                let mgr_w = mgr_weak.clone();
                let fname_clone = final_filename.clone();
                let dialog_cancel = gtk4::gio::Cancellable::new();
                mgr.active_dialog_cancellables
                    .borrow_mut()
                    .push(dialog_cancel.clone());
                let cancel_cb = dialog_cancel.clone();

                file_dialog.save(parent_win.as_ref(), Some(&dialog_cancel), move |result| {
                    if let Some(m) = mgr_w.upgrade() {
                        m.active_dialog_cancellables
                            .borrow_mut()
                            .retain(|c| c != &cancel_cb);
                    }
                    match result {
                        Ok(file) => {
                            let still_allowed = !cancel_cb.is_cancelled()
                                && mgr_w.upgrade().is_some_and(|m| {
                                    m.can_prompt_cb
                                        .borrow()
                                        .as_ref()
                                        .is_none_or(|cb| cb(is_private))
                                });
                            if !still_allowed {
                                let dropped =
                                    mgr_w.upgrade().is_some_and(|m| m.drop_pending_item(id));
                                if !dropped {
                                    if let Some(it) = item_w.upgrade() {
                                        it.borrow_mut().status = DownloadStatus::Cancelled;
                                    }
                                    if let Some(m) = mgr_w.upgrade() {
                                        m.notify_listeners();
                                    }
                                }
                                dl_clone.cancel();
                                return;
                            }
                            if let Some(path) = file.path() {
                                let expected =
                                    dl_clone.response().map(|r| r.content_length()).unwrap_or(0);
                                let check_dir = path.parent().unwrap_or(&path);
                                if !has_enough_disk_space(
                                    crate::browser::fs_util::available_disk_bytes(check_dir),
                                    expected,
                                ) {
                                    if let Some(it) = item_w.upgrade() {
                                        let mut guard = it.borrow_mut();
                                        guard.filename = path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or(fname_clone);
                                        guard.status = DownloadStatus::Failed;
                                        guard.error_message = Some(
                                            crate::i18n::tr("downloads.insufficient_disk_space")
                                                .to_string(),
                                        );
                                    }
                                    if let Some(m) = mgr_w.upgrade() {
                                        if m.commit_pending_item(id).is_none() {
                                            m.notify_listeners();
                                        }
                                    }
                                    dl_clone.cancel();
                                    return;
                                }
                                let dest_str = path.to_string_lossy().to_string();
                                let chosen_name = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or(fname_clone);
                                let preexisted = path.symlink_metadata().is_ok();
                                let is_priv = if let Some(it) = item_w.upgrade() {
                                    let mut guard = it.borrow_mut();
                                    guard.filename = chosen_name;
                                    guard.destination = path;
                                    guard.part_destination = None;
                                    guard.used_part_file = false;
                                    guard.preexisted_before_download = preexisted;
                                    guard.is_private
                                } else {
                                    false
                                };
                                if let Some(m) = mgr_w.upgrade() {
                                    if m.commit_pending_item(id).is_none() {
                                        m.notify_listeners();
                                    }
                                }
                                if !is_priv {
                                    log::info!("FileDialog user selected: {dest_str}");
                                }
                                dl_clone.set_destination(&dest_str);
                                dl_clone.set_allow_overwrite(true);
                            } else {
                                let dropped =
                                    mgr_w.upgrade().is_some_and(|m| m.drop_pending_item(id));
                                if !dropped {
                                    if let Some(it) = item_w.upgrade() {
                                        it.borrow_mut().status = DownloadStatus::Cancelled;
                                    }
                                    if let Some(m) = mgr_w.upgrade() {
                                        m.notify_listeners();
                                    }
                                }
                                dl_clone.cancel();
                            }
                        }
                        Err(err) => {
                            log::info!("FileDialog cancelled or failed: {err}");
                            let dropped = mgr_w.upgrade().is_some_and(|m| m.drop_pending_item(id));
                            if !dropped {
                                if let Some(it) = item_w.upgrade() {
                                    let mut guard = it.borrow_mut();
                                    guard.status = DownloadStatus::Cancelled;
                                }
                                if let Some(m) = mgr_w.upgrade() {
                                    m.notify_listeners();
                                }
                            }
                            dl_clone.cancel();
                        }
                    }
                });

                return true;
            }

            let expected_bytes = dl.response().map(|r| r.content_length()).unwrap_or(0);
            if !has_enough_disk_space(
                crate::browser::fs_util::available_disk_bytes(&target_dir),
                expected_bytes,
            ) {
                if let Some(it) = item_weak.upgrade() {
                    let mut guard = it.borrow_mut();
                    guard.filename = final_filename;
                    guard.status = DownloadStatus::Failed;
                    guard.error_message =
                        Some(crate::i18n::tr("downloads.insufficient_disk_space").to_string());
                }
                if mgr.commit_pending_item(id).is_none() {
                    mgr.notify_listeners();
                }
                dl.cancel();
                return true;
            }

            let destination = mgr.reserve_unique_destination(&target_dir, &final_filename);
            let part_dest = part_path_for(&destination);
            let part_str = part_dest.to_string_lossy().to_string();

            let is_priv = if let Some(it) = item_weak.upgrade() {
                let mut guard = it.borrow_mut();
                guard.filename = final_filename;
                guard.destination = destination;
                guard.part_destination = Some(part_dest);
                guard.used_part_file = true;
                guard.preexisted_before_download = false;
                guard.is_private
            } else {
                false
            };
            if mgr.commit_pending_item(id).is_none() {
                mgr.notify_listeners();
            }

            if !is_priv {
                log::info!("Download destination resolved for suggested '{suggested}': {part_str}");
            }
            dl.set_destination(&part_str);
            dl.set_allow_overwrite(false);
            true
        });

        // 2. Progress updates
        let item_weak = Rc::downgrade(&item);
        let mgr_weak = Rc::downgrade(self);
        download.connect_estimated_progress_notify(move |dl| {
            if let Some(item) = item_weak.upgrade() {
                let mut guard = item.borrow_mut();
                guard.progress = dl.estimated_progress();
                if let Some(resp) = dl.response() {
                    let total = resp.content_length();
                    if total > 0 {
                        guard.total_bytes = total;
                    }
                }
            }
            if let Some(mgr) = mgr_weak.upgrade() {
                if mgr.is_item_committed(id) {
                    mgr.notify_listeners();
                }
            }
        });

        // 3. Received data
        let item_weak = Rc::downgrade(&item);
        let mgr_weak = Rc::downgrade(self);
        download.connect_received_data(move |dl, len| {
            if let Some(item) = item_weak.upgrade() {
                let mut guard = item.borrow_mut();
                guard.received_bytes = dl.received_data_length();
                if guard.total_bytes == 0 {
                    guard.total_bytes = guard.received_bytes.max(len);
                }
            }
            if let Some(mgr) = mgr_weak.upgrade() {
                if mgr.is_item_committed(id) {
                    mgr.notify_listeners();
                }
            }
        });

        // 4. Download finished
        let item_weak = Rc::downgrade(&item);
        let mgr_weak = Rc::downgrade(self);
        download.connect_finished(move |_dl| {
            let mut finished_dest = None;
            let mgr_opt = mgr_weak.upgrade();
            if let Some(item) = item_weak.upgrade() {
                let mut guard = item.borrow_mut();
                if guard.status == DownloadStatus::Downloading {
                    let part_dest = guard.part_destination.take();
                    if let Some(part_path) = part_dest {
                        if part_path != guard.destination && part_path.exists() {
                            let mut target = guard.destination.clone();
                            if target.symlink_metadata().is_ok() {
                                if let (Some(parent), Some(mgr)) =
                                    (target.parent(), mgr_opt.as_ref())
                                {
                                    let old_target = target.clone();
                                    let fname = guard.filename.clone();
                                    target = mgr.reserve_unique_destination(parent, &fname);
                                    mgr.release_reserved_destination(&old_target);
                                }
                            }
                            if let Err(err) = std::fs::rename(&part_path, &target) {
                                let _ = std::fs::remove_file(&part_path);
                                guard.status = DownloadStatus::Failed;
                                guard.error_message = Some(format!("rename failed: {err}"));
                                if !target.as_os_str().is_empty() {
                                    finished_dest = Some(target);
                                }
                                log::warn!(
                                    "Failed to finalize download {}: {err}",
                                    guard.destination.display()
                                );
                            } else {
                                guard.destination = target;
                            }
                        }
                    }
                    if guard.status == DownloadStatus::Downloading {
                        guard.status = DownloadStatus::Finished;
                        guard.progress = 1.0;
                        if !guard.destination.as_os_str().is_empty() {
                            finished_dest = Some(guard.destination.clone());
                        }
                        if !guard.is_private {
                            log::info!(
                                "Download id={} finished: {}",
                                guard.id,
                                guard.destination.display()
                            );
                        }
                    }
                }
            }
            if let Some(mgr) = mgr_opt {
                if let Some(dest) = finished_dest {
                    mgr.release_reserved_destination(&dest);
                }
                if mgr.is_item_committed(id) {
                    mgr.notify_listeners();
                }
            }
        });

        // 5. Download failed
        let item_weak = Rc::downgrade(&item);
        let mgr_weak = Rc::downgrade(self);
        download.connect_failed(move |_, err| {
            let mut failed_dest = None;
            if let Some(item) = item_weak.upgrade() {
                let mut guard = item.borrow_mut();
                if !guard.destination.as_os_str().is_empty() {
                    failed_dest = Some(guard.destination.clone());
                }
                if guard.status != DownloadStatus::Finished {
                    cleanup_incomplete_download_file(
                        guard.part_destination.take().as_deref(),
                        &guard.destination,
                        guard.used_part_file,
                        guard.preexisted_before_download,
                    );
                }
                if guard.status != DownloadStatus::Cancelled {
                    let msg = err.message().to_string();
                    if msg.to_lowercase().contains("cancell") {
                        guard.status = DownloadStatus::Cancelled;
                    } else {
                        guard.status = DownloadStatus::Failed;
                        guard.error_message = Some(msg);
                    }
                }
                log::info!(
                    "Download id={} finished with status {:?}",
                    guard.id,
                    guard.status
                );
            }
            if let Some(mgr) = mgr_weak.upgrade() {
                if let Some(dest) = failed_dest {
                    mgr.release_reserved_destination(&dest);
                }
                if !mgr.drop_pending_item(id) {
                    mgr.notify_listeners();
                }
            }
        });
    }

    /// Cancels an in-progress download.
    pub fn cancel_download(&self, id: u64) {
        let mut dl_to_cancel = None;
        let mut released_dest = None;
        {
            let items = self.items.borrow();
            if let Some(item) = items.iter().find(|i| i.borrow().id == id) {
                let mut guard = item.borrow_mut();
                if guard.status == DownloadStatus::Downloading {
                    dl_to_cancel = Some(guard.download.clone());
                    guard.status = DownloadStatus::Cancelled;
                    if !guard.destination.as_os_str().is_empty() {
                        released_dest = Some(guard.destination.clone());
                    }
                    cleanup_incomplete_download_file(
                        guard.part_destination.take().as_deref(),
                        &guard.destination,
                        guard.used_part_file,
                        guard.preexisted_before_download,
                    );
                    log::info!("Download id={} was cancelled by user", id);
                }
            }
        }
        if let Some(dl) = dl_to_cancel {
            dl.cancel();
        }
        if let Some(dest) = released_dest {
            self.release_reserved_destination(&dest);
        }
        self.notify_listeners();
    }

    /// Registers a listener for download updates (for UI reactive rendering).
    pub fn add_listener<F: Fn() + 'static>(&self, listener: F) {
        self.listeners.borrow_mut().push(Box::new(listener));
    }

    fn notify_listeners(&self) {
        for listener in self.listeners.borrow().iter() {
            listener();
        }
    }

    /// List of current downloads.
    pub fn items(&self) -> Vec<Rc<RefCell<DownloadItem>>> {
        self.items.borrow().clone()
    }

    /// Resolves an optimal and safe filename using WebKit's suggested name,
    /// falling back to the URL path or response MIME type if generic.
    pub fn resolve_suggested_filename(
        suggested: &str,
        uri: Option<&str>,
        mime_type: Option<&str>,
    ) -> String {
        let sanitized = Self::sanitize_filename(suggested);
        let base_name = if sanitized != "download.bin" && !sanitized.is_empty() {
            sanitized
        } else if let Some(raw_uri) = uri {
            url::Url::parse(raw_uri)
                .ok()
                .and_then(|u| {
                    u.path_segments()?
                        .next_back()
                        .map(Self::sanitize_filename)
                        .filter(|s| s != "download.bin" && !s.is_empty())
                })
                .unwrap_or_else(|| "download".to_string())
        } else {
            "download".to_string()
        };

        let mime_ext = mime_type.and_then(|m| {
            let ext = match m.trim().to_lowercase().as_str() {
                "application/pdf" => "pdf",
                "image/png" => "png",
                "image/jpeg" | "image/jpg" => "jpg",
                "image/webp" => "webp",
                "image/gif" => "gif",
                "image/svg+xml" => "svg",
                "text/html" => "html",
                "text/plain" => "txt",
                "application/json" => "json",
                "application/zip" => "zip",
                "application/gzip" | "application/x-gzip" => "tar.gz",
                "application/x-tar" => "tar",
                "video/mp4" => "mp4",
                "video/webm" => "webm",
                "audio/mpeg" | "audio/mp3" => "mp3",
                "audio/ogg" => "ogg",
                _ => "",
            };
            if !ext.is_empty() {
                Some(ext)
            } else {
                None
            }
        });

        // If the filename has no extension and we know the MIME extension, append it
        if !base_name.contains('.') {
            if let Some(ext) = mime_ext {
                return format!("{base_name}.{ext}");
            }
        }

        if base_name == "download" {
            "download.bin".to_string()
        } else {
            base_name
        }
    }

    fn is_stripped_filename_char(c: char) -> bool {
        c.is_control()
            || matches!(
                c,
                '/' | '\\'
                    | '\0'
                    | '\u{061C}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            )
    }

    /// Sanitizes an untrusted filename suggested by a remote server or Content-Disposition.
    /// Strips directory components, path traversal tokens (`..`), control/BiDi/zero-width chars,
    /// and leading periods. Falls back to "download.bin" if empty.
    pub fn sanitize_filename(suggested: &str) -> String {
        let base = std::path::Path::new(suggested)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(suggested);

        let filtered: String = base
            .chars()
            .filter(|c| !Self::is_stripped_filename_char(*c))
            .collect();

        let trimmed = filtered.trim().trim_start_matches('.');
        if trimmed.is_empty() || trimmed == ".." {
            return "download.bin".to_string();
        }
        if trimmed.len() <= 200 {
            return trimmed.to_string();
        }

        let truncate_utf8 = |s: &str, max_bytes: usize| -> String {
            let mut end = max_bytes.min(s.len());
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            s[..end].to_string()
        };

        let capped = match trimmed.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && ext.len() <= 20 => {
                let suffix = format!(".{ext}");
                let budget = 200usize.saturating_sub(suffix.len());
                let head = truncate_utf8(stem, budget);
                if head.is_empty() {
                    truncate_utf8(trimmed, 200)
                } else {
                    format!("{head}{suffix}")
                }
            }
            _ => truncate_utf8(trimmed, 200),
        };
        let clean = capped.trim().trim_start_matches('.').to_string();
        if clean.is_empty() || clean == ".." {
            "download.bin".to_string()
        } else {
            clean
        }
    }

    #[cfg(test)]
    pub fn unique_destination(dir: &Path, filename: &str) -> PathBuf {
        Self::unique_destination_with_check(dir, filename, |cand| {
            std::fs::symlink_metadata(cand).is_err()
        })
    }

    fn unique_destination_with_check(
        dir: &Path,
        filename: &str,
        mut is_free: impl FnMut(&Path) -> bool,
    ) -> PathBuf {
        let safe_filename = Self::sanitize_filename(filename);
        let candidate = dir.join(&safe_filename);
        if is_free(&candidate) {
            return candidate;
        }

        let (stem, ext) = match safe_filename.rsplit_once('.') {
            Some((s, e)) => (s, format!(".{e}")),
            None => (safe_filename.as_str(), String::new()),
        };

        for i in 1..1000 {
            let next = dir.join(format!("{stem} ({i}){ext}"));
            if is_free(&next) {
                return next;
            }
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        dir.join(format!("{stem}-{}-{nanos}{ext}", std::process::id()))
    }

    pub fn reserve_unique_destination(&self, dir: &Path, filename: &str) -> PathBuf {
        let mut reserved = self.reserved_destinations.borrow_mut();
        let chosen = Self::unique_destination_with_check(dir, filename, |cand| {
            !reserved.contains(cand)
                && std::fs::symlink_metadata(cand).is_err()
                && std::fs::symlink_metadata(part_path_for(cand)).is_err()
        });
        reserved.insert(chosen.clone());
        chosen
    }

    pub fn release_reserved_destination(&self, path: &Path) {
        self.reserved_destinations.borrow_mut().remove(path);
    }
}

pub(crate) fn part_path_for(final_path: &Path) -> PathBuf {
    let mut name = final_path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("download"));
    name.push(".part");
    final_path.with_file_name(name)
}

pub(crate) fn has_enough_disk_space(available: Option<u64>, expected_bytes: u64) -> bool {
    const SAFETY_MARGIN_BYTES: u64 = 16 * 1024 * 1024;
    match available {
        Some(avail) => avail >= expected_bytes.saturating_add(SAFETY_MARGIN_BYTES),
        None => true,
    }
}

fn cleanup_incomplete_download_file(
    part_path: Option<&Path>,
    destination: &Path,
    used_part_file: bool,
    preexisted_before_download: bool,
) {
    if used_part_file {
        if let Some(part) = part_path {
            if part.exists() {
                let _ = std::fs::remove_file(part);
            }
        }
    } else if !preexisted_before_download
        && !destination.as_os_str().is_empty()
        && destination.exists()
    {
        let _ = std::fs::remove_file(destination);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(
            DownloadManager::sanitize_filename("valid_file.pdf"),
            "valid_file.pdf"
        );
        assert_eq!(
            DownloadManager::sanitize_filename("../../../etc/passwd"),
            "passwd"
        );
        assert_eq!(
            DownloadManager::sanitize_filename("/home/user/.bashrc"),
            "bashrc"
        );
        assert_eq!(DownloadManager::sanitize_filename(".."), "download.bin");
        assert_eq!(DownloadManager::sanitize_filename(""), "download.bin");
        assert_eq!(
            DownloadManager::sanitize_filename("test\0injection.bin"),
            "testinjection.bin"
        );
        assert_eq!(DownloadManager::sanitize_filename("...hidden"), "hidden");
    }

    #[test]
    fn test_resolve_suggested_filename() {
        // 1. Direct suggested filename from WebKit
        assert_eq!(
            DownloadManager::resolve_suggested_filename("presentation.pptx", None, None),
            "presentation.pptx"
        );
        // 2. Traversal in suggested filename sanitized
        assert_eq!(
            DownloadManager::resolve_suggested_filename("../../document.pdf", None, None),
            "document.pdf"
        );
        // 3. Fallback to URI path when suggested is generic
        assert_eq!(
            DownloadManager::resolve_suggested_filename(
                "download.bin",
                Some("https://example.com/assets/images/logo.png?v=2"),
                None
            ),
            "logo.png"
        );
        // 4. Fallback to MIME type when suggested and URI are generic
        assert_eq!(
            DownloadManager::resolve_suggested_filename(
                "",
                Some("https://example.com/api/export"),
                Some("application/pdf")
            ),
            "export.pdf"
        );
        assert_eq!(
            DownloadManager::resolve_suggested_filename("", None, Some("image/jpeg")),
            "download.jpg"
        );
        // 5. Total fallback
        assert_eq!(
            DownloadManager::resolve_suggested_filename("", None, None),
            "download.bin"
        );
    }

    #[test]
    fn test_unique_destination_non_existent() {
        let temp_dir = std::env::temp_dir().join("take_download_test_unique");
        let dest = DownloadManager::unique_destination(&temp_dir, "archive.tar.gz");
        assert_eq!(dest, temp_dir.join("archive.tar.gz"));
    }

    #[test]
    fn test_unique_destination_traversal_prevented() {
        let temp_dir = std::env::temp_dir().join("take_download_test_trav");
        let dest = DownloadManager::unique_destination(&temp_dir, "../../evil.sh");
        assert_eq!(dest, temp_dir.join("evil.sh"));
    }

    #[test]
    fn test_unique_destination_handles_collisions() {
        let temp_dir = std::env::temp_dir().join("take_download_test_collision");
        let _ = std::fs::create_dir_all(&temp_dir);
        let first_file = temp_dir.join("document.pdf");
        let _ = std::fs::write(&first_file, b"test");

        let dest = DownloadManager::unique_destination(&temp_dir, "document.pdf");
        assert_eq!(dest, temp_dir.join("document (1).pdf"));

        let _ = std::fs::remove_file(&first_file);
        let _ = std::fs::remove_dir(&temp_dir);
    }

    #[test]
    fn test_sanitize_filename_multibyte_utf8_no_panic() {
        let cyr = format!("a{}", "ф".repeat(120));
        let out_cyr = DownloadManager::sanitize_filename(&cyr);
        assert!(out_cyr.len() <= 200);
        assert!(out_cyr.starts_with('a'));

        let emoji_ext = format!("{}.tar.gz", "🦀".repeat(60));
        let out_emoji = DownloadManager::sanitize_filename(&emoji_ext);
        assert!(out_emoji.len() <= 200);
        assert!(out_emoji.ends_with(".gz"));
    }

    #[cfg(unix)]
    #[test]
    fn test_unique_destination_skips_dangling_symlink() {
        let temp_dir = std::env::temp_dir().join(format!(
            "take_download_test_dangling_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let link = temp_dir.join("report.pdf");
        std::os::unix::fs::symlink("/nonexistent/target.pdf", &link).unwrap();

        let dest = DownloadManager::unique_destination(&temp_dir, "report.pdf");
        assert_eq!(dest, temp_dir.join("report (1).pdf"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_is_safe_download_dir_rejects_symlink_to_etc() {
        let temp_dir = std::env::temp_dir().join(format!(
            "take_download_test_etc_link_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let link = temp_dir.join("to_etc");
        std::os::unix::fs::symlink("/etc", &link).unwrap();

        assert!(!DownloadManager::is_safe_download_dir(&link));
        assert!(!DownloadManager::is_safe_download_dir(&link.join("sub")));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_is_dangerous_system_dir_allows_flatpak_portal_and_media() {
        assert!(!DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000/doc/a1b2c3d4/Downloads"
        )));
        assert!(!DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000/doc/a1b2c3d4"
        )));
        assert!(!DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/media/kim/USB/Downloads"
        )));

        assert!(DownloadManager::is_dangerous_system_dir(Path::new("/run")));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/systemd"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/media"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000/bus"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000/doc"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/1000/doc/../../bus"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/run/user/notauid/doc/a1b2c3d4"
        )));
        assert!(DownloadManager::is_dangerous_system_dir(Path::new(
            "/var/run"
        )));
    }

    #[test]
    fn sanitize_filename_strips_bidi_and_zero_width() {
        let spoofed = "invoice\u{202E}gpj.exe";
        assert_eq!(
            DownloadManager::sanitize_filename(spoofed),
            "invoicegpj.exe"
        );

        let zw = "doc\u{200B}\u{200E}\u{FEFF}\u{2066}name.pdf";
        assert_eq!(DownloadManager::sanitize_filename(zw), "docname.pdf");
    }

    #[test]
    fn reserve_unique_destination_avoids_inflight_collisions() {
        let temp_dir = std::env::temp_dir().join(format!("takeweb_dl_res_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let mgr = DownloadManager::new();
        let d1 = mgr.reserve_unique_destination(&temp_dir, "report.pdf");
        let d2 = mgr.reserve_unique_destination(&temp_dir, "report.pdf");
        assert_eq!(d1, temp_dir.join("report.pdf"));
        assert_eq!(d2, temp_dir.join("report (1).pdf"));

        mgr.release_reserved_destination(&d1);
        let d3 = mgr.reserve_unique_destination(&temp_dir, "report.pdf");
        assert_eq!(d3, temp_dir.join("report.pdf"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn save_as_request_is_one_shot_and_mode_scoped() {
        let mgr = DownloadManager::new();

        // Exact URL match and one-shot consumption
        mgr.request_save_as_for_next_download(false, Some("https://example.com/a.png"));
        assert!(!mgr.consume_save_as_request(true, Some("https://example.com/a.png")));
        assert!(mgr.consume_save_as_request(false, Some("https://example.com/a.png")));
        assert!(!mgr.consume_save_as_request(false, Some("https://example.com/a.png")));

        // Redirect fallback within the same privacy mode
        mgr.request_save_as_for_next_download(false, Some("https://example.com/redirect"));
        assert!(mgr.consume_save_as_request(false, Some("https://cdn.example.com/final.png")));
        assert!(!mgr.consume_save_as_request(false, Some("https://cdn.example.com/final.png")));

        // clear_private_downloads clears only private requests
        mgr.request_save_as_for_next_download(false, Some("https://example.com/normal.jpg"));
        mgr.request_save_as_for_next_download(true, Some("https://example.com/private.jpg"));
        mgr.clear_private_downloads();
        assert!(!mgr.consume_save_as_request(true, Some("https://example.com/private.jpg")));
        assert!(mgr.consume_save_as_request(false, Some("https://example.com/normal.jpg")));
    }

    #[test]
    fn pending_download_hidden_until_committed_or_dropped_on_cancel() {
        let mgr = DownloadManager::new();
        let committed_modes = Rc::new(RefCell::new(Vec::new()));
        let committed_ref = Rc::clone(&committed_modes);
        mgr.set_on_download_committed(move |is_priv| {
            committed_ref.borrow_mut().push(is_priv);
        });
        let listener_calls = Rc::new(Cell::new(0usize));
        let listener_ref = Rc::clone(&listener_calls);
        mgr.add_listener(move || {
            listener_ref.set(listener_ref.get() + 1);
        });

        let make_item = |id: u64, is_private: bool| {
            Rc::new(RefCell::new(DownloadItem {
                id,
                download: glib::Object::new::<Download>(),
                filename: "photo.png".to_string(),
                destination: PathBuf::new(),
                part_destination: None,
                used_part_file: false,
                preexisted_before_download: false,
                progress: 0.0,
                received_bytes: 0,
                total_bytes: 0,
                status: DownloadStatus::Downloading,
                error_message: None,
                is_private,
            }))
        };

        // Pending download stays hidden until user confirms Save As.
        mgr.stage_download_item(make_item(101, false), true);
        assert!(!mgr.has_items_for_mode(false));
        assert!(!mgr.is_item_committed(101));
        assert!(committed_modes.borrow().is_empty());
        assert_eq!(listener_calls.get(), 0);

        // Confirming moves the item into active downloads and fires the UI commit hook once.
        assert_eq!(mgr.commit_pending_item(101), Some(false));
        assert!(mgr.has_items_for_mode(false));
        assert!(mgr.is_item_committed(101));
        assert_eq!(*committed_modes.borrow(), vec![false]);
        assert_eq!(listener_calls.get(), 1);
        assert_eq!(mgr.commit_pending_item(101), None);

        // Cancelling a Save-As prompt drops the pending item cleanly with no UI trigger.
        mgr.stage_download_item(make_item(102, true), true);
        assert!(!mgr.has_items_for_mode(true));
        assert!(mgr.drop_pending_item(102));
        assert!(!mgr.drop_pending_item(102));
        assert!(!mgr.has_items_for_mode(true));
        assert_eq!(*committed_modes.borrow(), vec![false]);
        assert_eq!(listener_calls.get(), 1);
    }

    #[test]
    fn part_path_disk_check_and_cleanup_work_as_expected() {
        assert_eq!(
            part_path_for(Path::new("/tmp/archive.tar.gz")),
            PathBuf::from("/tmp/archive.tar.gz.part")
        );
        assert_eq!(
            part_path_for(Path::new("/tmp/noext")),
            PathBuf::from("/tmp/noext.part")
        );

        let margin = 16 * 1024 * 1024;
        assert!(has_enough_disk_space(None, u64::MAX));
        assert!(has_enough_disk_space(Some(margin + 1024), 1024));
        assert!(!has_enough_disk_space(Some(margin + 1023), 1024));
        assert!(!has_enough_disk_space(Some(1024), u64::MAX));

        let dir = std::env::temp_dir().join(format!("takeweb_dl_part_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let final_path = dir.join("file.bin");
        let part_path = part_path_for(&final_path);
        std::fs::write(&part_path, b"partial").unwrap();
        std::fs::write(&final_path, b"existing").unwrap();
        // Auto-download cleanup removes only .part, never destination (even on second call with None)
        cleanup_incomplete_download_file(Some(&part_path), &final_path, true, false);
        assert!(!part_path.exists());
        assert!(final_path.exists());
        cleanup_incomplete_download_file(None, &final_path, true, false);
        assert!(final_path.exists());

        // Save-As cleanup never deletes a pre-existing user file
        cleanup_incomplete_download_file(None, &final_path, false, true);
        assert!(final_path.exists());

        // Save-As cleanup removes a newly created incomplete file
        let fresh_save_as = dir.join("fresh.bin");
        std::fs::write(&fresh_save_as, b"incomplete").unwrap();
        cleanup_incomplete_download_file(None, &fresh_save_as, false, false);
        assert!(!fresh_save_as.exists());

        // reserve_unique_destination skips candidates whose .part file already exists
        let mgr = DownloadManager::new();
        let colliding = dir.join("report.pdf");
        std::fs::write(part_path_for(&colliding), b"stale").unwrap();
        let chosen = mgr.reserve_unique_destination(&dir, "report.pdf");
        assert_eq!(chosen, dir.join("report (1).pdf"));

        std::fs::write(&part_path, b"complete").unwrap();
        let _ = std::fs::remove_file(&final_path);
        std::fs::rename(&part_path, &final_path).unwrap();
        assert!(!part_path.exists());
        assert_eq!(std::fs::read(&final_path).unwrap(), b"complete");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
