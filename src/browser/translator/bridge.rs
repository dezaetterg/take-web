use super::{
    find_model_spec, format_bytes, sanitize_lang_code, BergamotFileRole, DownloadProgress,
    TranslationPlan, BERGAMOT_SCHEME,
};
use crate::i18n::tr;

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
    is_html: bool,
    texts: &[String],
) -> String {
    let job = serde_json::json!({
        "requestId": request_id,
        "pairs": pairs,
        "isPivot": is_pivot,
        "isHtml": is_html,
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
