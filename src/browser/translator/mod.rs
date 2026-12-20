mod bridge;
mod download;
mod host;
pub mod manifest;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use bridge::{
    build_batch_result_js, build_download_error_js, build_download_progress_js,
    build_host_run_job_js, build_model_manifest_json, build_models_ready_js, build_restore_page_js,
    build_translate_page_js,
};
pub use download::{ensure_plan_downloaded, DownloadProgress};
pub use host::{TRANSLATOR_HOST_HTML, TRANSLATOR_HOST_JS};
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

pub fn installed_models_summary() -> (Vec<InstalledModelInfo>, u64) {
    let mut installed = Vec::new();
    let mut total = if is_wasm_runtime_ready() {
        WASM_RUNTIME_ASSETS.iter().map(|a| a.size).sum::<u64>()
    } else {
        0
    };
    for spec in MODEL_CATALOG {
        if is_model_pair_ready(spec.pair) {
            let bytes = spec.total_bytes();
            total += bytes;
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
    (installed, total)
}

pub fn total_installed_bytes() -> u64 {
    installed_models_summary().1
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
        assert!(
            TRANSLATOR_HOST_HTML.contains(r#"<script src="take://translator/host.js"></script>"#)
        );
        assert!(TRANSLATOR_HOST_JS.contains("BlockingService"));
        assert!(TRANSLATOR_HOST_JS.contains("GEMM_TO_FALLBACK_FUNCTIONS_MAP"));
        assert!(TRANSLATOR_HOST_JS.contains("take-bergamot://models/"));
        assert!(!TRANSLATOR_HOST_JS.contains("take://translator/models/"));
        assert!(!TRANSLATOR_HOST_JS.contains("(...args) => Module.asm[name](...args)"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("DOMParser"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("data-tw"));
        assert!(PAGE_TRANSLATOR_SCRIPT.contains("isHtml"));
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

    #[test]
    fn test_build_host_run_job_js_includes_is_html_flag() {
        let html_js = build_host_run_job_js(
            "req1",
            &["en-ru".to_string()],
            false,
            true,
            &["Hello <span data-tw=\"0\">world</span>".to_string()],
        );
        assert!(html_js.contains("\"isHtml\":true"));

        let text_js = build_host_run_job_js(
            "req2",
            &["en-ru".to_string()],
            false,
            false,
            &["Hello".to_string()],
        );
        assert!(text_js.contains("\"isHtml\":false"));
    }
}
