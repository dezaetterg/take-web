pub mod manifest;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use gtk4::gio;
use gtk4::prelude::*;
use serde::{Deserialize, Serialize};
use soup::prelude::*;

use crate::browser::async_util::oneshot;
use crate::i18n::tr;

pub use manifest::{
    BergamotAsset, BergamotFileRole, BergamotModelSpec, MODEL_CATALOG, SUPPORTED_SOURCE_LANGS,
    SUPPORTED_TARGET_LANGS, WASM_RUNTIME_ASSETS,
};

pub const PAGE_TRANSLATOR_SCRIPT: &str =
    include_str!("../../../resources/scripts/page_translator.js");

pub const BERGAMOT_SCHEME: &str = "take-bergamot";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationPlan {
    pub source_lang: String,
    pub target_lang: String,
    pub is_pivot: bool,
    pub pairs: Vec<String>,
    pub total_bytes: u64,
    pub missing_bytes: u64,
}

impl TranslationPlan {
    pub fn is_ready_on_disk(&self) -> bool {
        self.missing_bytes == 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledModelInfo {
    pub pair: String,
    pub source_lang: String,
    pub target_lang: String,
    pub version: String,
    pub size_bytes: u64,
    pub formatted_size: String,
}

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

pub fn bergamot_models_dir() -> PathBuf {
    let mut dir = glib::user_data_dir();
    dir.push("takeweb");
    dir.push("models");
    dir.push("bergamot");
    dir
}

pub fn wasm_runtime_dir() -> PathBuf {
    bergamot_models_dir().join("wasm")
}

pub fn model_pair_dir(pair: &str) -> PathBuf {
    bergamot_models_dir().join(pair)
}

pub fn find_model_spec(pair: &str) -> Option<&'static BergamotModelSpec> {
    MODEL_CATALOG.iter().find(|m| m.pair == pair)
}

pub fn format_bytes_lang(bytes: u64, lang: crate::i18n::UiLanguage) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let (mb_u, kb_u, b_u) = match lang {
        crate::i18n::UiLanguage::Ru => ("МБ", "КБ", "Б"),
        crate::i18n::UiLanguage::En => ("MB", "KB", "B"),
    };
    if bytes >= 1024 * 1024 {
        format!("{:.1} {mb_u}", bytes as f64 / MB)
    } else if bytes >= 1024 {
        format!("{:.0} {kb_u}", bytes as f64 / KB)
    } else {
        format!("{bytes} {b_u}")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    format_bytes_lang(bytes, crate::i18n::current_language())
}

pub fn sanitize_lang_code(code: &str, fallback: &str) -> String {
    let cleaned: String = code
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == '-')
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        fallback.to_string()
    } else if cleaned.starts_with("zh") {
        "zh".to_string()
    } else {
        cleaned
    }
}

pub fn check_magic_bytes(header: &[u8], role: BergamotFileRole) -> bool {
    if header.is_empty() {
        return false;
    }
    // Reject HTML error pages or Git LFS pointer text files masquerading as binaries
    if header.starts_with(b"<!DOCTYPE")
        || header.starts_with(b"<!doctype")
        || header.starts_with(b"<html")
        || header.starts_with(b"<HTML")
        || header.starts_with(b"version https://git-lfs")
    {
        return false;
    }
    match role {
        BergamotFileRole::WasmBinary => header.len() >= 4 && &header[0..4] == b"\0asm",
        BergamotFileRole::WasmGlue => header.len() >= 16,
        BergamotFileRole::Model
        | BergamotFileRole::Lex
        | BergamotFileRole::Vocab
        | BergamotFileRole::SrcVocab
        | BergamotFileRole::TrgVocab => header.len() >= 16,
    }
}

pub fn is_asset_present_fast(path: &Path, asset: &BergamotAsset) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != asset.size {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 32];
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    check_magic_bytes(&header[..n], asset.role)
}

pub fn verify_asset_sha256(path: &Path, asset: &BergamotAsset) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != asset.size {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Some(mut checksum) = glib::Checksum::new(glib::ChecksumType::Sha256) else {
        return false;
    };
    let mut buf = vec![0u8; 64 * 1024];
    let mut first_chunk = true;
    loop {
        let Ok(n) = file.read(&mut buf) else {
            return false;
        };
        if n == 0 {
            break;
        }
        if first_chunk {
            first_chunk = false;
            if !check_magic_bytes(&buf[..n.min(32)], asset.role) {
                return false;
            }
        }
        checksum.update(&buf[..n]);
    }
    checksum
        .string()
        .is_some_and(|digest| digest.eq_ignore_ascii_case(asset.sha256))
}

pub fn is_wasm_runtime_ready() -> bool {
    let dir = wasm_runtime_dir();
    WASM_RUNTIME_ASSETS
        .iter()
        .all(|asset| is_asset_present_fast(&dir.join(asset.filename), asset))
}

pub fn is_model_pair_ready(pair: &str) -> bool {
    let Some(spec) = find_model_spec(pair) else {
        return false;
    };
    let dir = model_pair_dir(pair);
    spec.files
        .iter()
        .all(|asset| is_asset_present_fast(&dir.join(asset.filename), asset))
}

pub fn resolve_translation_plan(source_lang: &str, target_lang: &str) -> Option<TranslationPlan> {
    let tgt = sanitize_lang_code(target_lang, "ru");
    let raw_src = sanitize_lang_code(source_lang, "auto");
    let src = if raw_src == "auto" {
        if tgt == "en" {
            "ru".to_string()
        } else {
            "en".to_string()
        }
    } else {
        raw_src
    };

    if src == tgt {
        return None;
    }

    let direct_pair = format!("{src}-{tgt}");
    let pairs: Vec<&'static str> = if let Some(spec) = find_model_spec(&direct_pair) {
        vec![spec.pair]
    } else {
        let hop1 = format!("{src}-en");
        let hop2 = format!("en-{tgt}");
        let spec1 = find_model_spec(&hop1)?;
        let spec2 = find_model_spec(&hop2)?;
        vec![spec1.pair, spec2.pair]
    };

    let is_pivot = pairs.len() > 1;
    let wasm_dir = wasm_runtime_dir();
    let mut total_bytes: u64 = 0;
    let mut missing_bytes: u64 = 0;

    for asset in WASM_RUNTIME_ASSETS {
        total_bytes += asset.size;
        if !is_asset_present_fast(&wasm_dir.join(asset.filename), asset) {
            missing_bytes += asset.size;
        }
    }

    for pair in &pairs {
        if let Some(spec) = find_model_spec(pair) {
            let dir = model_pair_dir(pair);
            for asset in spec.files {
                total_bytes += asset.size;
                if !is_asset_present_fast(&dir.join(asset.filename), asset) {
                    missing_bytes += asset.size;
                }
            }
        }
    }

    Some(TranslationPlan {
        source_lang: src,
        target_lang: tgt,
        is_pivot,
        pairs: pairs.into_iter().map(str::to_string).collect(),
        total_bytes,
        missing_bytes,
    })
}

pub fn list_installed_models() -> Vec<InstalledModelInfo> {
    let mut installed = Vec::new();
    for spec in MODEL_CATALOG {
        if is_model_pair_ready(spec.pair) {
            let bytes = spec.total_bytes();
            installed.push(InstalledModelInfo {
                pair: spec.pair.to_string(),
                source_lang: spec.source_lang.to_string(),
                target_lang: spec.target_lang.to_string(),
                version: spec.version.to_string(),
                size_bytes: bytes,
                formatted_size: format_bytes(bytes),
            });
        }
    }
    installed
}

pub fn total_installed_bytes() -> u64 {
    let mut total = 0u64;
    if is_wasm_runtime_ready() {
        total += WASM_RUNTIME_ASSETS.iter().map(|a| a.size).sum::<u64>();
    }
    for spec in MODEL_CATALOG {
        if is_model_pair_ready(spec.pair) {
            total += spec.total_bytes();
        }
    }
    total
}

pub fn delete_model_pair(pair: &str) -> Result<u64, String> {
    let clean_pair = pair.trim();
    let Some(spec) = find_model_spec(clean_pair) else {
        return Err(format!("Unknown model pair: {clean_pair}"));
    };
    let dir = model_pair_dir(spec.pair);
    if !dir.exists() {
        return Ok(0);
    }
    let freed = spec.total_bytes();
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(freed)
}

pub fn delete_all_models() -> Result<u64, String> {
    let dir = bergamot_models_dir();
    if !dir.exists() {
        return Ok(0);
    }
    let freed = total_installed_bytes();
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(freed)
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

pub fn build_configure_translator_js(
    source_lang: &str,
    target_lang: &str,
    selection_popup_enabled: bool,
) -> String {
    let src = sanitize_lang_code(source_lang, "auto");
    let tgt = sanitize_lang_code(target_lang, "ru");
    let sel_bool = if selection_popup_enabled {
        "true"
    } else {
        "false"
    };

    let src_json = serde_json::to_string(&src).unwrap_or_else(|_| "\"auto\"".to_string());
    let tgt_json = serde_json::to_string(&tgt).unwrap_or_else(|_| "\"ru\"".to_string());
    let ui_strings = serde_json::json!({
        "title": tr("translate_popup_selection_title"),
        "badge": tr("translate_local_wasm_badge"),
        "translateButton": tr("translate_selection_button"),
        "translateSelection": tr("translate_popup_translate_btn"),
        "translatePage": tr("translate_popup_page_btn"),
        "restorePage": tr("translate_action_restore"),
        "copy": tr("translate_popup_copy_btn"),
        "copied": tr("translate_popup_copied"),
        "close": tr("translate_popup_close_btn"),
        "downloading": tr("translate_status_downloading"),
        "loadingWasm": tr("translate_status_loading_wasm"),
    });

    format!(
        "if (window.__TakeTranslator) {{ \
            window.__TakeTranslator.setConfig({{ \
                sourceLang: {src_json}, \
                targetLang: {tgt_json}, \
                selectionPopupEnabled: {sel_bool}, \
                uiStrings: {ui_strings} \
            }}); \
        }}"
    )
}

pub fn build_plan_manifest_json(
    plan: &TranslationPlan,
    action: &str,
    request_id: &str,
) -> serde_json::Value {
    let mut models_json = Vec::new();
    for pair in &plan.pairs {
        if let Some(spec) = find_model_spec(pair) {
            let mut model_url = String::new();
            let mut lex_url = String::new();
            let mut vocab_urls = Vec::new();

            for file in spec.files {
                let url = format!("{BERGAMOT_SCHEME}://models/{}/{}", spec.pair, file.filename);
                match file.role {
                    BergamotFileRole::Model => model_url = url,
                    BergamotFileRole::Lex => lex_url = url,
                    BergamotFileRole::Vocab | BergamotFileRole::SrcVocab => {
                        vocab_urls.insert(0, url);
                    }
                    BergamotFileRole::TrgVocab => {
                        vocab_urls.push(url);
                    }
                    _ => {}
                }
            }

            models_json.push(serde_json::json!({
                "pair": spec.pair,
                "sourceLang": spec.source_lang,
                "targetLang": spec.target_lang,
                "modelUrl": model_url,
                "lexUrl": lex_url,
                "vocabUrls": vocab_urls,
            }));
        }
    }

    serde_json::json!({
        "action": action,
        "requestId": request_id,
        "sourceLang": plan.source_lang,
        "targetLang": plan.target_lang,
        "isPivot": plan.is_pivot,
        "wasmGlueUrl": format!("{BERGAMOT_SCHEME}://wasm/bergamot-translator-worker.js"),
        "wasmBinaryUrl": format!("{BERGAMOT_SCHEME}://wasm/bergamot-translator-worker.wasm"),
        "models": models_json,
    })
}

pub fn build_models_ready_js(
    plan: &TranslationPlan,
    action: &str,
    request_id: &str,
    selection_popup_enabled: bool,
) -> String {
    let cfg_js = build_configure_translator_js(
        &plan.source_lang,
        &plan.target_lang,
        selection_popup_enabled,
    );
    let manifest = build_plan_manifest_json(plan, action, request_id);
    format!(
        "{cfg_js} if (window.__TakeTranslator && window.__TakeTranslator.onModelsReady) {{ \
            window.__TakeTranslator.onModelsReady({manifest}); \
        }}"
    )
}

pub fn build_download_progress_js(progress: &DownloadProgress) -> String {
    let payload = serde_json::json!({
        "currentFile": progress.current_file,
        "downloadedBytes": progress.downloaded_bytes,
        "totalBytes": progress.total_bytes,
        "fraction": progress.fraction,
        "formattedDownloaded": format_bytes(progress.downloaded_bytes),
        "formattedTotal": format_bytes(progress.total_bytes),
    });
    format!(
        "if (window.__TakeTranslator && window.__TakeTranslator.onDownloadProgress) {{ \
            window.__TakeTranslator.onDownloadProgress({payload}); \
        }}"
    )
}

pub fn build_download_error_js(error_msg: &str) -> String {
    let payload = serde_json::json!({
        "error": error_msg,
    });
    format!(
        "if (window.__TakeTranslator && window.__TakeTranslator.onDownloadError) {{ \
            window.__TakeTranslator.onDownloadError({payload}); \
        }}"
    )
}

pub fn build_translate_page_js(
    source_lang: &str,
    target_lang: &str,
    selection_popup_enabled: bool,
) -> String {
    let src = sanitize_lang_code(source_lang, "auto");
    let tgt = sanitize_lang_code(target_lang, "ru");
    let cfg_js = build_configure_translator_js(&src, &tgt, selection_popup_enabled);
    format!(
        "{cfg_js} if (window.__TakeTranslator) {{ window.__TakeTranslator.translatePage('{src}', '{tgt}'); }}"
    )
}

pub fn build_restore_page_js() -> &'static str {
    "if (window.__TakeTranslator) { window.__TakeTranslator.restorePage(); }"
}

pub const TRANSLATOR_HOST_HTML: &str = r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>TakeWeb Bergamot Host</title>
</head>
<body>
<script>
(function() {
    'use strict';

    const GEMM_TO_FALLBACK_FUNCTIONS_MAP = {
        int8_prepare_a: 'int8PrepareAFallback',
        int8_prepare_b: 'int8PrepareBFallback',
        int8_prepare_b_from_transposed: 'int8PrepareBFromTransposedFallback',
        int8_prepare_b_from_quantized_transposed: 'int8PrepareBFromQuantizedTransposedFallback',
        int8_prepare_bias: 'int8PrepareBiasFallback',
        int8_multiply_and_add_bias: 'int8MultiplyAndAddBiasFallback',
        int8_select_columns_of_b: 'int8SelectColumnsOfBFallback'
    };

    const MODEL_CONFIG = [
        'beam-size: 1',
        'normalize: 1.0',
        'word-penalty: 0',
        'cpu-threads: 0',
        'gemm-precision: int8shiftAlphaAll',
        'skip-cost: true',
        'alignment: soft',
        'quiet: true',
        'quiet-translation: true',
        'max-length-break: 128',
        'mini-batch-words: 1024',
        'workspace: 128',
        'max-length-factor: 2.0',
        ''
    ].join('\n');

    function postHostIpc(payload) {
        try {
            if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.takeTranslatorHost) {
                window.webkit.messageHandlers.takeTranslatorHost.postMessage(JSON.stringify(payload));
            }
        } catch (err) {
            console.error('[BergamotHost] IPC post failed:', err);
        }
    }

    function loadScript(src) {
        return new Promise((resolve, reject) => {
            const s = document.createElement('script');
            s.src = src;
            s.async = true;
            s.onload = () => {
                s.remove();
                resolve();
            };
            s.onerror = () => {
                s.remove();
                reject(new Error('Failed to load script: ' + src));
            };
            document.head.appendChild(s);
        });
    }

    async function fetchBinaryBuffer(url) {
        const resp = await fetch(url);
        if (!resp.ok) {
            throw new Error('Failed to fetch ' + url + ': HTTP ' + resp.status);
        }
        return await resp.arrayBuffer();
    }

    function prepareAlignedMemoryFromBuffer(Module, arrayBuf, alignment) {
        const src = new Uint8Array(arrayBuf);
        const memory = new Module.AlignedMemory(src.byteLength, alignment);
        memory.getByteArrayView().set(src);
        return memory;
    }

    let runtimePromise = null;
    let wasmModule = null;
    let blockingService = null;
    const loadedModels = new Map();
    const loadingModels = new Map();
    let jobQueue = Promise.resolve();

    function ensureRuntime() {
        if (blockingService && wasmModule) {
            return Promise.resolve();
        }
        if (runtimePromise) {
            return runtimePromise;
        }
        runtimePromise = (async () => {
            const wasmBuf = await fetchBinaryBuffer('take-bergamot://wasm/bergamot-translator-worker.wasm');
            const wasmBytes = new Uint8Array(wasmBuf);

            await new Promise((resolve, reject) => {
                const Module = {
                    wasmBinary: wasmBytes,
                    instantiateWasm(info, accept) {
                        try {
                            const wasmGemm = Object.fromEntries(
                                Object.entries(GEMM_TO_FALLBACK_FUNCTIONS_MAP).map(([key, name]) => [
                                    key,
                                    (...args) => Module.asm[name](...args)
                                ])
                            );
                            WebAssembly.instantiate(wasmBytes, {
                                ...info,
                                wasm_gemm: wasmGemm
                            }).then((result) => {
                                accept(result.instance || result);
                            }).catch(reject);
                        } catch (err) {
                            reject(err);
                        }
                        return {};
                    },
                    onRuntimeInitialized() {
                        try {
                            blockingService = new Module.BlockingService({ cacheSize: 16384 });
                            wasmModule = Module;
                            resolve();
                        } catch (err) {
                            reject(err);
                        }
                    },
                    onAbort(what) {
                        reject(new Error('Bergamot WASM aborted: ' + what));
                    }
                };
                window.Module = Module;
                loadScript('take://translator/bergamot-translator-worker.js').catch(reject);
            });
        })().catch((err) => {
            runtimePromise = null;
            throw err;
        });

        return runtimePromise;
    }

    async function ensureModel(pair) {
        if (loadedModels.has(pair)) {
            return loadedModels.get(pair);
        }
        if (loadingModels.has(pair)) {
            return await loadingModels.get(pair);
        }
        const p = (async () => {
            await ensureRuntime();
            const manifestResp = await fetch('take://translator/models/' + encodeURIComponent(pair) + '/manifest.json');
            if (!manifestResp.ok) {
                throw new Error('Model manifest missing for ' + pair + ': HTTP ' + manifestResp.status);
            }
            const data = await manifestResp.json();
            if (!data || !data.model || !data.lex || !Array.isArray(data.vocabs) || data.vocabs.length === 0) {
                throw new Error('Model payload missing for ' + pair);
            }
            const [modelBuf, lexBuf, ...vocabBufs] = await Promise.all([
                fetchBinaryBuffer(data.model),
                fetchBinaryBuffer(data.lex),
                ...data.vocabs.map((url) => fetchBinaryBuffer(url))
            ]);
            const modelMem = prepareAlignedMemoryFromBuffer(wasmModule, modelBuf, 256);
            const lexMem = prepareAlignedMemoryFromBuffer(wasmModule, lexBuf, 64);
            const vocabs = new wasmModule.AlignedMemoryList();
            for (let i = 0; i < vocabBufs.length; i++) {
                const vocabMem = prepareAlignedMemoryFromBuffer(wasmModule, vocabBufs[i], 64);
                vocabs.push_back(vocabMem);
            }

            const model = new wasmModule.TranslationModel(
                MODEL_CONFIG,
                modelMem,
                lexMem,
                vocabs,
                null
            );
            loadedModels.set(pair, model);
            loadingModels.delete(pair);
            return model;
        })().catch((err) => {
            loadingModels.delete(pair);
            throw err;
        });

        loadingModels.set(pair, p);
        return await p;
    }

    async function executeJob(job) {
        await ensureRuntime();
        for (let i = 0; i < job.pairs.length; i++) {
            await ensureModel(job.pairs[i]);
        }

        const texts = job.texts || [];
        if (texts.length === 0) {
            return [];
        }

        const input = new wasmModule.VectorString();
        const options = new wasmModule.VectorResponseOptions();
        for (let i = 0; i < texts.length; i++) {
            input.push_back(String(texts[i]));
            options.push_back({ alignment: false, html: false, qualityScores: false });
        }

        let responses = null;
        try {
            if (job.isPivot && job.pairs.length === 2) {
                const m1 = loadedModels.get(job.pairs[0]);
                const m2 = loadedModels.get(job.pairs[1]);
                responses = blockingService.translateViaPivoting(m1, m2, input, options);
            } else {
                const m1 = loadedModels.get(job.pairs[0]);
                responses = blockingService.translate(m1, input, options);
            }

            const out = [];
            for (let i = 0; i < texts.length; i++) {
                out.push(responses.get(i).getTranslatedText());
            }
            return out;
        } finally {
            if (responses) {
                responses.delete();
            }
            input.delete();
            options.delete();
        }
    }

    window.__bergamotHost = {
        runJob(job) {
            jobQueue = jobQueue.then(async () => {
                try {
                    const translations = await executeJob(job);
                    postHostIpc({
                        type: 'jobDone',
                        requestId: job.requestId,
                        translations
                    });
                } catch (err) {
                    console.error('[BergamotHost] Job failed:', err);
                    postHostIpc({
                        type: 'jobError',
                        requestId: job.requestId,
                        error: (err && err.message) ? err.message : String(err)
                    });
                }
            });
        },
        evictModels() {
            loadedModels.forEach((model) => {
                try { model.delete(); } catch (_) {}
            });
            loadedModels.clear();
        }
    };

    postHostIpc({ type: 'hostReady' });
})();
</script>
</body>
</html>
"#;

/// Returns a JSON manifest with `take-bergamot://models/<pair>/<file>` URLs
/// so the translator host fetches raw binaries instead of encoding/decoding base64.
pub fn build_model_manifest_json(pair: &str) -> Option<Vec<u8>> {
    let spec = find_model_spec(pair)?;
    let mut model_url = None;
    let mut lex_url = None;
    let mut vocab_urls: Vec<String> = Vec::new();

    for file in spec.files {
        let url = format!("{BERGAMOT_SCHEME}://models/{}/{}", spec.pair, file.filename);
        match file.role {
            BergamotFileRole::Model => model_url = Some(url),
            BergamotFileRole::Lex => lex_url = Some(url),
            BergamotFileRole::Vocab | BergamotFileRole::SrcVocab => vocab_urls.insert(0, url),
            BergamotFileRole::TrgVocab => vocab_urls.push(url),
            _ => {}
        }
    }

    if vocab_urls.is_empty() {
        return None;
    }

    let payload = serde_json::json!({
        "model": model_url?,
        "lex": lex_url?,
        "vocabs": vocab_urls,
    });
    serde_json::to_vec(&payload).ok()
}

pub fn build_host_run_job_js(
    request_id: &str,
    pairs: &[String],
    is_pivot: bool,
    texts: &[String],
) -> String {
    let job = serde_json::json!({
        "requestId": request_id,
        "pairs": pairs,
        "isPivot": is_pivot,
        "texts": texts,
    });
    format!(
        "if (window.__bergamotHost && window.__bergamotHost.runJob) {{ \
            window.__bergamotHost.runJob({job}); \
        }}"
    )
}

pub fn build_batch_result_js(
    request_id: &str,
    translations: Option<&[String]>,
    error: Option<&str>,
) -> String {
    let payload = serde_json::json!({
        "requestId": request_id,
        "translations": translations,
        "error": error,
    });
    format!(
        "if (window.__TakeTranslator && window.__TakeTranslator.onBatchResult) {{ \
            window.__TakeTranslator.onBatchResult({payload}); \
        }}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_page_translator_script_embedded_and_local_only() {
        assert!(!PAGE_TRANSLATOR_SCRIPT.is_empty());
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("__TakeTranslator"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("IntersectionObserver"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("MutationObserver"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("WeakMap"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("translateBatch"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("onBatchResult"));
        assert!(TRANSLATOR_HOST_HTML.contains("BlockingService"));
        assert!(TRANSLATOR_HOST_HTML.contains("GEMM_TO_FALLBACK_FUNCTIONS_MAP"));
        assert!(!PAGE_TRANSLATOR_SCRIPT.contains("translate.googleapis.com"));
        assert!(!PAGE_TRANSLATOR_SCRIPT.contains("translate.yandex.net"));
        assert!(!PAGE_TRANSLATOR_SCRIPT.contains("api-free.deepl.com"));
    }

    #[test]
    fn test_sanitize_lang_code_prevents_injection() {
        assert_eq!(sanitize_lang_code("en", "auto"), "en");
        assert_eq!(sanitize_lang_code("RU'; alert(1);//", "auto"), "rualert");
        assert_eq!(sanitize_lang_code("12345", "auto"), "auto");
        assert_eq!(sanitize_lang_code("zh-Hans", "auto"), "zh");
    }

    #[test]
    fn test_build_translate_and_restore_js() {
        let js = build_translate_page_js("en", "ru", true);
        assert!(js.contains("translatePage('en', 'ru')"));
        assert!(js.contains("selectionPopupEnabled: true"));
        assert!(js.contains("\"en\""));
        assert!(js.contains("\"ru\""));

        let restore = build_restore_page_js();
        assert!(restore.contains("restorePage()"));
    }

    #[test]
    fn test_build_model_manifest_json_returns_bergamot_urls() {
        let bytes = build_model_manifest_json("en-ru").expect("en-ru manifest");
        let parsed: serde_json::Value =
            serde_json::from_slice(&bytes).expect("valid manifest json");
        let model = parsed["model"].as_str().unwrap_or("");
        let lex = parsed["lex"].as_str().unwrap_or("");
        let vocabs = parsed["vocabs"].as_array().expect("vocabs array");
        assert!(model.starts_with("take-bergamot://models/en-ru/"));
        assert!(lex.starts_with("take-bergamot://models/en-ru/"));
        assert!(!vocabs.is_empty());
        assert!(build_model_manifest_json("xx-yy").is_none());
    }

    #[test]
    fn test_bergamot_models_dir_uses_takeweb_path() {
        let path = bergamot_models_dir();
        let path_str = path.to_string_lossy();
        assert!(path_str.contains("takeweb"));
        assert!(path_str.ends_with("models/bergamot"));
    }

    #[test]
    fn test_resolve_translation_plan_direct_and_pivot() {
        let direct = resolve_translation_plan("en", "ru").expect("direct en-ru plan");
        assert!(!direct.is_pivot);
        assert_eq!(direct.pairs, vec!["en-ru".to_string()]);
        assert!(direct.total_bytes > 20_000_000);

        let pivot = resolve_translation_plan("es", "ru").expect("pivot es->en->ru plan");
        assert!(pivot.is_pivot);
        assert_eq!(pivot.pairs, vec!["es-en".to_string(), "en-ru".to_string()]);
        assert!(pivot.total_bytes > 40_000_000);

        let same = resolve_translation_plan("ru", "ru");
        assert!(same.is_none());
    }

    #[test]
    fn test_check_magic_bytes_rejects_html_and_lfs() {
        assert!(check_magic_bytes(
            b"\0asm\x01\x00\x00\x00",
            BergamotFileRole::WasmBinary
        ));
        assert!(!check_magic_bytes(
            b"<!DOCTYPE html><html>",
            BergamotFileRole::WasmBinary
        ));
        assert!(!check_magic_bytes(
            b"version https://git-lfs.github.com/spec/v1\n",
            BergamotFileRole::Model
        ));
    }

    #[test]
    fn test_format_bytes_lang_localizes_units() {
        use crate::i18n::UiLanguage;
        assert_eq!(format_bytes_lang(512, UiLanguage::En), "512 B");
        assert_eq!(format_bytes_lang(512, UiLanguage::Ru), "512 Б");
        assert_eq!(format_bytes_lang(2048, UiLanguage::En), "2 KB");
        assert_eq!(format_bytes_lang(2048, UiLanguage::Ru), "2 КБ");
        assert_eq!(format_bytes_lang(3 * 1024 * 1024, UiLanguage::En), "3.0 MB");
        assert_eq!(format_bytes_lang(3 * 1024 * 1024, UiLanguage::Ru), "3.0 МБ");
    }

    #[test]
    fn test_build_translate_page_js_injects_translate_button_label() {
        let js = build_translate_page_js("en", "ru", false);
        assert!(js.contains("\"translateButton\""));
    }
}
