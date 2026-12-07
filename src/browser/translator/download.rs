use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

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
            }
            let mut part_file = match File::create(&part_path) {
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

    let part_path = dest_path.with_extension("part");
    let msg = soup::Message::new("GET", url)
        .map_err(|e| TranslateDownloadError::NetworkError(e.to_string()))?;

    let stream = soup_send_stream(session, &msg, cancellable)
        .await
        .map_err(|e| {
            if cancellable.is_cancelled() || e.matches(gio::IOErrorEnum::Cancelled) {
                TranslateDownloadError::Cancelled
            } else {
                TranslateDownloadError::NetworkError(e.to_string())
            }
        })?;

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

        let chunk = match stream_read_chunk(&stream, 64 * 1024, cancellable).await {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = cmd_tx.send(WriterCommand::Abort);
                if cancellable.is_cancelled() || e.matches(gio::IOErrorEnum::Cancelled) {
                    return Err(TranslateDownloadError::Cancelled);
                }
                return Err(TranslateDownloadError::NetworkError(e.to_string()));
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
