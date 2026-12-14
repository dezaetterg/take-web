use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use gtk4::gio;
use gtk4::prelude::*;
use soup::prelude::*;

use super::{
    check_magic_bytes, find_model_spec, model_pair_dir, verify_asset_sha256, wasm_runtime_dir,
    BergamotAsset, TranslationPlan, WASM_RUNTIME_ASSETS,
};
use crate::browser::async_util::oneshot;
use crate::i18n::tr;

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub current_file: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub fraction: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateDownloadError {
    Cancelled,
    NetworkError(String),
    ValidationFailed(String),
    IoError(String),
}

impl std::fmt::Display for TranslateDownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "{}", tr("translate_status_cancelled")),
            Self::NetworkError(msg) => write!(f, "{}: {msg}", tr("translate_status_error_network")),
            Self::ValidationFailed(msg) => {
                write!(f, "{}: {msg}", tr("translate_status_error_corrupt"))
            }
            Self::IoError(msg) => write!(f, "I/O: {msg}"),
        }
    }
}

async fn soup_send_stream(
    session: &soup::Session,
    msg: &soup::Message,
    cancellable: &gio::Cancellable,
) -> Result<gio::InputStream, glib::Error> {
    let (tx, rx) = oneshot::channel();
    session.send_async(
        msg,
        glib::Priority::DEFAULT,
        Some(cancellable),
        move |res| {
            let _ = tx.send(res);
        },
    );
    match rx.await {
        Ok(res) => res,
        Err(_) => Err(glib::Error::new(
            gio::IOErrorEnum::Cancelled,
            "Download cancelled",
        )),
    }
}

async fn stream_read_chunk(
    stream: &gio::InputStream,
    count: usize,
    cancellable: &gio::Cancellable,
) -> Result<glib::Bytes, glib::Error> {
    let (tx, rx) = oneshot::channel();
    stream.read_bytes_async(
        count,
        glib::Priority::DEFAULT,
        Some(cancellable),
        move |res| {
            let _ = tx.send(res);
        },
    );
    match rx.await {
        Ok(res) => res,
        Err(_) => Err(glib::Error::new(
            gio::IOErrorEnum::Cancelled,
            "Download cancelled",
        )),
    }
}

enum WriterCommand {
    Chunk(
        glib::Bytes,
        oneshot::Sender<Result<(), TranslateDownloadError>>,
    ),
    Finish(oneshot::Sender<Result<(), TranslateDownloadError>>),
    Abort,
}

fn is_https_uri(uri: Option<&glib::Uri>) -> bool {
    uri.is_some_and(|u| u.scheme().eq_ignore_ascii_case("https"))
}

pub(crate) fn is_https_url_str(url: &str) -> bool {
    url.trim_start()
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

pub(crate) fn unique_part_path(dest_path: &Path) -> PathBuf {
    static PART_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let fname = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("asset");
    dest_path.with_file_name(format!("{fname}.part.{}.{seq}", std::process::id()))
}

fn open_private_part_file(part_path: &Path) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(part_path)
}

fn spawn_asset_writer(
    part_path: PathBuf,
    dest_path: PathBuf,
    asset: BergamotAsset,
) -> Result<std::sync::mpsc::Sender<WriterCommand>, TranslateDownloadError> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<WriterCommand>();
    let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), TranslateDownloadError>>();

    std::thread::Builder::new()
        .name("takeweb-model-writer".into())
        .spawn(move || {
            if let Some(parent) = dest_path.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    let _ = init_tx.send(Err(TranslateDownloadError::IoError(e.to_string())));
                    return;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
                }
            }
            let mut part_file = match open_private_part_file(&part_path) {
                Ok(f) => f,
                Err(e) => {
                    let _ = init_tx.send(Err(TranslateDownloadError::IoError(e.to_string())));
                    return;
                }
            };
            let Some(mut checksum) = glib::Checksum::new(glib::ChecksumType::Sha256) else {
                let _ = fs::remove_file(&part_path);
                let _ = init_tx.send(Err(TranslateDownloadError::ValidationFailed(
                    "Failed to initialize SHA-256".to_string(),
                )));
                return;
            };
            let _ = init_tx.send(Ok(()));

            let mut written: u64 = 0;
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    WriterCommand::Chunk(bytes, ack) => {
                        let slice = bytes.as_ref();
                        if let Err(e) = part_file.write_all(slice) {
                            let _ = fs::remove_file(&part_path);
                            let _ = ack.send(Err(TranslateDownloadError::IoError(e.to_string())));
                            return;
                        }
                        checksum.update(slice);
                        written += slice.len() as u64;
                        let _ = ack.send(Ok(()));
                    }
                    WriterCommand::Finish(ack) => {
                        let finish_res = (|| -> Result<(), TranslateDownloadError> {
                            part_file
                                .flush()
                                .map_err(|e| TranslateDownloadError::IoError(e.to_string()))?;
                            drop(part_file);

                            if written != asset.size {
                                return Err(TranslateDownloadError::ValidationFailed(format!(
                                    "Size mismatch for {}: got {written}, expected {}",
                                    asset.filename, asset.size
                                )));
                            }

                            let computed_hash = checksum.string().unwrap_or_default();
                            if !computed_hash.eq_ignore_ascii_case(asset.sha256) {
                                return Err(TranslateDownloadError::ValidationFailed(format!(
                                    "SHA-256 mismatch for {}",
                                    asset.filename
                                )));
                            }

                            fs::rename(&part_path, &dest_path)
                                .map_err(|e| TranslateDownloadError::IoError(e.to_string()))?;
                            Ok(())
                        })();
                        if finish_res.is_err() {
                            let _ = fs::remove_file(&part_path);
                        }
                        let _ = ack.send(finish_res);
                        return;
                    }
                    WriterCommand::Abort => {
                        let _ = fs::remove_file(&part_path);
                        return;
                    }
                }
            }
            let _ = fs::remove_file(&part_path);
        })
        .map_err(|e| TranslateDownloadError::IoError(e.to_string()))?;

    init_rx
        .recv()
        .map_err(|_| TranslateDownloadError::IoError("Writer thread terminated".to_string()))??;
    Ok(cmd_tx)
}

async fn download_single_asset_from_url<F>(
    session: &soup::Session,
    url: &str,
    dest_path: &Path,
    asset: &BergamotAsset,
    (base_downloaded, total_plan_bytes): (u64, u64),
    cancellable: &gio::Cancellable,
    on_progress: &F,
) -> Result<(), TranslateDownloadError>
where
    F: Fn(DownloadProgress),
{
    if cancellable.is_cancelled() {
        return Err(TranslateDownloadError::Cancelled);
    }

    if dest_path.parent().is_none() {
        return Err(TranslateDownloadError::IoError(
            "Invalid destination path".to_string(),
        ));
    }
    if !is_https_url_str(url) {
        return Err(TranslateDownloadError::NetworkError(
            "Non-HTTPS download source rejected".to_string(),
        ));
    }

    let part_path = unique_part_path(dest_path);
    let msg = soup::Message::new("GET", url)
        .map_err(|e| TranslateDownloadError::NetworkError(e.to_string()))?;
    let req_cancel = gio::Cancellable::new();
    if cancellable.is_cancelled() {
        return Err(TranslateDownloadError::Cancelled);
    }
    let forward_cancel = req_cancel.clone();
    let cancel_handler = cancellable.connect_cancelled(move |_| {
        forward_cancel.cancel();
    });
    struct CancelForwardGuard<'a> {
        outer: &'a gio::Cancellable,
        id: Option<gio::CancelledHandlerId>,
    }
    impl Drop for CancelForwardGuard<'_> {
        fn drop(&mut self) {
            if let Some(id) = self.id.take() {
                self.outer.disconnect_cancelled(id);
            }
        }
    }
    let _cancel_guard = CancelForwardGuard {
        outer: cancellable,
        id: cancel_handler,
    };
    if cancellable.is_cancelled() {
        return Err(TranslateDownloadError::Cancelled);
    }

    let redirect_aborted = Arc::new(AtomicBool::new(false));
    let redirect_flag = Arc::clone(&redirect_aborted);
    let redirect_cancel = req_cancel.clone();
    msg.connect_restarted(move |m| {
        if !is_https_uri(m.uri().as_ref()) {
            redirect_flag.store(true, Ordering::SeqCst);
            redirect_cancel.cancel();
        }
    });

    let stream = soup_send_stream(session, &msg, &req_cancel)
        .await
        .map_err(|e| {
            classify_send_error(
                redirect_aborted.load(Ordering::SeqCst),
                cancellable.is_cancelled(),
                e.matches(gio::IOErrorEnum::Cancelled),
                e.to_string(),
            )
        })?;
    if !is_https_uri(msg.uri().as_ref()) {
        return Err(TranslateDownloadError::NetworkError(
            "Download redirected to non-HTTPS URI".to_string(),
        ));
    }

    let status = msg.status();
    if status != soup::Status::Ok {
        return Err(TranslateDownloadError::NetworkError(format!(
            "HTTP {:?}",
            status
        )));
    }

    let cmd_tx = spawn_asset_writer(part_path, dest_path.to_path_buf(), *asset)?;
    let mut written: u64 = 0;
    let mut first_chunk = true;

    loop {
        if cancellable.is_cancelled() {
            let _ = cmd_tx.send(WriterCommand::Abort);
            return Err(TranslateDownloadError::Cancelled);
        }

        let chunk = match stream_read_chunk(&stream, 64 * 1024, &req_cancel).await {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = cmd_tx.send(WriterCommand::Abort);
                return Err(classify_send_error(
                    redirect_aborted.load(Ordering::SeqCst),
                    cancellable.is_cancelled(),
                    e.matches(gio::IOErrorEnum::Cancelled),
                    e.to_string(),
                ));
            }
        };

        if chunk.is_empty() {
            break;
        }

        let slice = chunk.as_ref();
        if first_chunk {
            first_chunk = false;
            if !check_magic_bytes(&slice[..slice.len().min(32)], asset.role) {
                let _ = cmd_tx.send(WriterCommand::Abort);
                return Err(TranslateDownloadError::ValidationFailed(format!(
                    "Invalid file header for {}",
                    asset.filename
                )));
            }
        }

        written += slice.len() as u64;
        if written > asset.size + 64 * 1024 {
            let _ = cmd_tx.send(WriterCommand::Abort);
            return Err(TranslateDownloadError::ValidationFailed(format!(
                "File {} exceeded expected size ({})",
                asset.filename, asset.size
            )));
        }

        let (ack_tx, ack_rx) = oneshot::channel();
        if cmd_tx.send(WriterCommand::Chunk(chunk, ack_tx)).is_err() {
            return Err(TranslateDownloadError::IoError(
                "Writer thread closed unexpectedly".to_string(),
            ));
        }
        ack_rx
            .await
            .map_err(|_| TranslateDownloadError::IoError("Writer ack failed".to_string()))??;

        let current_total = (base_downloaded + written).min(total_plan_bytes);
        let fraction = if total_plan_bytes > 0 {
            (current_total as f64 / total_plan_bytes as f64).clamp(0.0, 1.0)
        } else {
            1.0
        };
        on_progress(DownloadProgress {
            current_file: asset.filename.to_string(),
            downloaded_bytes: current_total,
            total_bytes: total_plan_bytes,
            fraction,
        });
    }

    let (finish_tx, finish_rx) = oneshot::channel();
    if cmd_tx.send(WriterCommand::Finish(finish_tx)).is_err() {
        return Err(TranslateDownloadError::IoError(
            "Writer thread closed before finish".to_string(),
        ));
    }
    finish_rx
        .await
        .map_err(|_| TranslateDownloadError::IoError("Writer finish failed".to_string()))?
}

pub async fn ensure_plan_downloaded<F>(
    plan: &TranslationPlan,
    cancellable: &gio::Cancellable,
    on_progress: F,
) -> Result<(), TranslateDownloadError>
where
    F: Fn(DownloadProgress),
{
    let mut tasks: Vec<(PathBuf, BergamotAsset)> = Vec::new();
    let wasm_dir = wasm_runtime_dir();
    for asset in WASM_RUNTIME_ASSETS {
        tasks.push((wasm_dir.join(asset.filename), *asset));
    }
    for pair in &plan.pairs {
        if let Some(spec) = find_model_spec(pair) {
            let dir = model_pair_dir(pair);
            for asset in spec.files {
                tasks.push((dir.join(asset.filename), *asset));
            }
        }
    }

    let total_plan_bytes: u64 = tasks.iter().map(|(_, a)| a.size).sum();
    let mut completed_bytes: u64 = 0;

    let session = soup::Session::new();
    session.set_timeout(30);
    session.set_user_agent("TakeWeb/0.1 (Mozilla Bergamot Local Neural Translator)");

    for (dest_path, asset) in tasks {
        if cancellable.is_cancelled() {
            return Err(TranslateDownloadError::Cancelled);
        }

        let check_path = dest_path.clone();
        let verified = gio::spawn_blocking(move || verify_asset_sha256(&check_path, &asset))
            .await
            .unwrap_or(false);
        if verified {
            completed_bytes += asset.size;
            let fraction = if total_plan_bytes > 0 {
                (completed_bytes as f64 / total_plan_bytes as f64).clamp(0.0, 1.0)
            } else {
                1.0
            };
            on_progress(DownloadProgress {
                current_file: asset.filename.to_string(),
                downloaded_bytes: completed_bytes,
                total_bytes: total_plan_bytes,
                fraction,
            });
            continue;
        }

        let primary_res = download_single_asset_from_url(
            &session,
            asset.primary_url,
            &dest_path,
            &asset,
            (completed_bytes, total_plan_bytes),
            cancellable,
            &on_progress,
        )
        .await;

        if let Err(err) = primary_res {
            if err == TranslateDownloadError::Cancelled || asset.fallback_url == asset.primary_url {
                return Err(err);
            }
            log::warn!(
                "Primary URL failed for {} ({err}), trying fallback mirror...",
                asset.filename
            );
            download_single_asset_from_url(
                &session,
                asset.fallback_url,
                &dest_path,
                &asset,
                (completed_bytes, total_plan_bytes),
                cancellable,
                &on_progress,
            )
            .await?;
        }

        completed_bytes += asset.size;
    }

    Ok(())
}

fn classify_send_error(
    redirect_aborted: bool,
    outer_cancelled: bool,
    err_is_cancelled: bool,
    err_msg: String,
) -> TranslateDownloadError {
    if redirect_aborted {
        return TranslateDownloadError::NetworkError(
            "Download redirected to non-HTTPS URI".to_string(),
        );
    }
    if outer_cancelled || err_is_cancelled {
        return TranslateDownloadError::Cancelled;
    }
    TranslateDownloadError::NetworkError(err_msg)
}

#[cfg(test)]
mod tests {
    use super::{
        classify_send_error, is_https_url_str, open_private_part_file, unique_part_path,
        TranslateDownloadError,
    };
    use std::path::Path;

    #[test]
    fn classify_error_treats_non_https_redirect_as_network_error() {
        assert_eq!(
            classify_send_error(true, false, true, "Cancelled".to_string()),
            TranslateDownloadError::NetworkError(
                "Download redirected to non-HTTPS URI".to_string()
            )
        );
        assert_eq!(
            classify_send_error(false, true, true, "Cancelled".to_string()),
            TranslateDownloadError::Cancelled
        );
        assert_eq!(
            classify_send_error(false, false, false, "timeout".to_string()),
            TranslateDownloadError::NetworkError("timeout".to_string())
        );
    }

    #[test]
    fn model_part_path_is_unique_and_https_check_enforced() {
        assert!(is_https_url_str("https://cdn.example.com/model.bin"));
        assert!(is_https_url_str("HTTPS://cdn.example.com/model.bin"));
        assert!(!is_https_url_str("http://cdn.example.com/model.bin"));

        let dest = Path::new("/tmp/bergamot-model.intgemm.bin");
        let p1 = unique_part_path(dest);
        let p2 = unique_part_path(dest);
        assert_ne!(p1, p2);
        assert!(p1
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("bergamot-model.intgemm.bin.part.")));

        let temp_dir = std::env::temp_dir().join(format!("takeweb_dl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");
        let part = unique_part_path(&temp_dir.join("vocab.spm"));
        let file = open_private_part_file(&part).expect("open unique part file");
        drop(file);
        assert!(open_private_part_file(&part).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&part).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
