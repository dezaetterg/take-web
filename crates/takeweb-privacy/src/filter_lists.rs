//! Catalog, bundled offline snapshots, disk cache paths, and validation for industrial filter lists.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const ADBLOCK_SCHEMA_VERSION: u32 = 2;
pub const MAX_FILTER_LIST_BYTES: usize = 25 * 1024 * 1024;
pub const MIN_FILTER_LIST_RULES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterListId {
    EasyList,
    EasyPrivacy,
    PeterLowe,
    Ublock,
    RuAdList,
}

impl FilterListId {
    pub const ALL: [FilterListId; 5] = [
        FilterListId::EasyList,
        FilterListId::EasyPrivacy,
        FilterListId::PeterLowe,
        FilterListId::Ublock,
        FilterListId::RuAdList,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FilterListId::EasyList => "easylist",
            FilterListId::EasyPrivacy => "easyprivacy",
            FilterListId::PeterLowe => "peterlowe",
            FilterListId::Ublock => "ublock",
            FilterListId::RuAdList => "ruadlist",
        }
    }

    pub fn setting_key(self) -> &'static str {
        match self {
            FilterListId::EasyList => "adblock_list_easylist",
            FilterListId::EasyPrivacy => "adblock_list_easyprivacy",
            FilterListId::PeterLowe => "adblock_list_peterlowe",
            FilterListId::Ublock => "adblock_list_ublock",
            FilterListId::RuAdList => "adblock_list_ruadlist",
        }
    }

    pub fn source_urls(self) -> &'static [&'static str] {
        match self {
            FilterListId::EasyList => &["https://easylist.to/easylist/easylist.txt"],
            FilterListId::EasyPrivacy => &["https://easylist.to/easylist/easyprivacy.txt"],
            FilterListId::PeterLowe => &[
                "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
            ],
            FilterListId::Ublock => &[
                "https://ublockorigin.github.io/uAssets/filters/filters.txt",
                "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
                "https://ublockorigin.github.io/uAssets/filters/badware.txt",
            ],
            FilterListId::RuAdList => &["https://easylist-downloads.adblockplus.org/advblock.txt"],
        }
    }

    pub fn default_enabled(self, is_russian_ui: bool) -> bool {
        match self {
            FilterListId::RuAdList => is_russian_ui,
            _ => true,
        }
    }

    pub fn bundled_gz(self) -> &'static [u8] {
        match self {
            FilterListId::EasyList => {
                include_bytes!("../../../resources/filters/bundled/easylist.txt.gz")
            }
            FilterListId::EasyPrivacy => {
                include_bytes!("../../../resources/filters/bundled/easyprivacy.txt.gz")
            }
            FilterListId::PeterLowe => {
                include_bytes!("../../../resources/filters/bundled/peterlowe.txt.gz")
            }
            FilterListId::Ublock => {
                include_bytes!("../../../resources/filters/bundled/ublock.txt.gz")
            }
            FilterListId::RuAdList => {
                include_bytes!("../../../resources/filters/bundled/ruadlist.txt.gz")
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FilterListsState {
    pub last_updated_unix: u64,
    pub rule_count: usize,
    pub active_lists: Vec<String>,
}

/// Validates downloaded or cached filter list text, rejecting HTML error pages, empty files,
/// or oversized payloads.
pub fn validate_filter_list_text(raw: &str) -> Result<(), String> {
    if raw.len() > MAX_FILTER_LIST_BYTES {
        return Err(format!(
            "Filter list exceeds max size ({} > {} bytes)",
            raw.len(),
            MAX_FILTER_LIST_BYTES
        ));
    }
    if raw.contains('\0') {
        return Err("Filter list payload contains NUL bytes".to_string());
    }
    let trimmed_start = raw.trim_start();
    if trimmed_start.is_empty() {
        return Err("Filter list is empty".to_string());
    }
    let head_lower: String = trimmed_start
        .chars()
        .take(4096)
        .collect::<String>()
        .to_ascii_lowercase();
    if head_lower.contains("<!doctype html")
        || head_lower.starts_with("<html")
        || head_lower.contains("<head>")
        || head_lower.contains("<body")
        || (trimmed_start.starts_with('<') && head_lower.contains("</"))
    {
        return Err("Filter list payload looks like an HTML page".to_string());
    }
    let valid_lines = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('['))
        .count();
    if valid_lines < MIN_FILTER_LIST_RULES {
        return Err(format!(
            "Filter list contains too few rules ({valid_lines} < {MIN_FILTER_LIST_RULES})"
        ));
    }
    Ok(())
}

/// Decompresses the bundled `.txt.gz` snapshot for `id`.
pub fn load_bundled_list_text(id: FilterListId) -> Result<String, String> {
    let mut decoder = GzDecoder::new(id.bundled_gz());
    let mut text = String::new();
    decoder
        .read_to_string(&mut text)
        .map_err(|e| format!("Failed to decompress bundled {}: {e}", id.as_str()))?;
    Ok(text)
}

fn is_scriptlet_rule(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('[') {
        return false;
    }
    const MARKERS: [&str; 6] = ["#%#", "#@#%#", "##^", "#@#^", "#$#", "#@$#"];
    if MARKERS.iter().any(|m| trimmed.contains(m)) {
        return true;
    }
    if let Some(hash_pos) = trimmed.find('#') {
        let cosmetic_lower = trimmed[hash_pos..].to_ascii_lowercase();
        if cosmetic_lower.contains("+js(")
            || cosmetic_lower.contains("#?#+js(")
            || cosmetic_lower.contains("script:inject(")
        {
            return true;
        }
    }
    false
}

/// Drops scriptlet and JS-injection rules from untrusted remote filter lists while
/// preserving network blocking rules, CSS hiding rules, and comments.
pub fn strip_scriptlet_rules(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.lines() {
        if !is_scriptlet_rule(line) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Loads the freshest validated list text for `id`: prefers `lists_dir/<id>.txt` when present
/// and valid, otherwise falls back to the bundled `.txt.gz` snapshot.
pub fn load_effective_list_text(
    id: FilterListId,
    lists_dir: Option<&Path>,
) -> Result<String, String> {
    if let Some(dir) = lists_dir {
        let cached = dir.join(format!("{}.txt", id.as_str()));
        if let Ok(content) = std::fs::read_to_string(&cached) {
            let sanitized = strip_scriptlet_rules(&content);
            if validate_filter_list_text(&sanitized).is_ok() {
                return Ok(sanitized);
            }
        }
    }
    load_bundled_list_text(id)
}

/// Computes a deterministic 16-hex-char cache key for the enabled lists and their text contents.
pub fn compute_engine_cache_key(lists: &[(FilterListId, &str)]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ADBLOCK_SCHEMA_VERSION.to_le_bytes());
    let mut sorted: Vec<(FilterListId, &str)> = lists.to_vec();
    sorted.sort_by_key(|(id, _)| id.as_str());
    for (id, text) in sorted {
        hasher.update(id.as_str().as_bytes());
        hasher.update(b":");
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
        hasher.update(b"\0");
    }
    let digest = hasher.finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub fn count_rule_lines(text: &str) -> usize {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('['))
        .count()
}

pub fn lists_subdir(cache_root: &Path) -> PathBuf {
    cache_root.join("lists")
}

pub fn state_json_path(cache_root: &Path) -> PathBuf {
    cache_root.join("state.json")
}

pub fn read_lists_state(cache_root: &Path) -> FilterListsState {
    let path = state_json_path(cache_root);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn write_lists_state(cache_root: &Path, state: &FilterListsState) {
    static STATE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if std::fs::create_dir_all(cache_root).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(cache_root, std::fs::Permissions::from_mode(0o700));
    }
    let path = state_json_path(cache_root);
    let seq = STATE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_root.join(format!("state.json.tmp.{}.{seq}", std::process::id()));
    let Ok(json) = serde_json::to_vec_pretty(state) else {
        return;
    };
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut file) = opts.open(&tmp) {
        if file.write_all(&json).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            return;
        }
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_filter_list_text() {
        assert!(validate_filter_list_text("").is_err());
        assert!(validate_filter_list_text("<!DOCTYPE html><html><body>404</body></html>").is_err());
        assert!(validate_filter_list_text("||ads.example.com^\n").is_err());
        let valid: String = (0..60).map(|i| format!("||ad{i}.example.com^\n")).collect();
        assert!(validate_filter_list_text(&valid).is_ok());

        let with_nul = format!("{valid}\0");
        assert!(validate_filter_list_text(&with_nul).is_err());

        let late_html = format!("{}<!DOCTYPE html><body>err</body>", " ".repeat(700));
        assert!(validate_filter_list_text(&late_html).is_err());
        assert!(validate_filter_list_text("<error>bad</error>").is_err());
    }

    #[test]
    fn test_bundled_snapshots_decompress_and_validate() {
        for id in FilterListId::ALL {
            let txt = load_bundled_list_text(id).expect("bundled list decompresses");
            validate_filter_list_text(&txt).expect("bundled list validates");
        }
    }

    #[test]
    fn test_strip_scriptlet_rules_from_remote_and_cached_lists() {
        let mut raw = String::from(
            "! comment ##+js(ignored)\n\
             ||tracker.example.com^\n\
             example.com##.ad-slot\n\
             example.com#?#div:has(.ad)\n\
             example.com##+js(set-constant, x, '1)\n\
             example.com#@#+js(nowoif)\n\
             example.com#?#+js(set-constant, y, '1)\n\
             example.com#@?#+js(nowoif)\n\
             example.com#?#script:inject(nowoif.js)\n\
             example.com#@?#script:inject(nowoif.js)\n\
             example.com##script:inject(nowoif.js)\n\
             example.com#@#script:inject(nowoif.js)\n\
             example.com#%#//scriptlet\n\
             example.com#@#%#//scriptlet\n\
             example.com##^script:has-text(ad)\n\
             example.com#@#^script\n\
             example.com##+JS(UPPER_SCRIPTLET, x)\n\
             example.com##SCRIPT:INJECT(upper.js)\n\
             example.com#$#log 'adguard'\n\
             example.com#@$#log 'adguard'\n",
        );
        for i in 0..60 {
            raw.push_str(&format!("||ad{i}.example.org^\n"));
        }

        let stripped = strip_scriptlet_rules(&raw);
        assert!(stripped.contains("! comment ##+js(ignored)"));
        assert!(stripped.contains("||tracker.example.com^"));
        assert!(stripped.contains("example.com##.ad-slot"));
        assert!(stripped.contains("example.com#?#div:has(.ad)"));
        assert!(!stripped.contains("set-constant"));
        assert!(!stripped.contains("nowoif"));
        assert!(!stripped.contains("script:inject"));
        assert!(!stripped.contains("#%#"));
        assert!(!stripped.contains("##^"));
        assert!(!stripped.contains("#@#^"));
        assert!(!stripped.contains("UPPER_SCRIPTLET"));
        assert!(!stripped.contains("upper.js"));
        assert!(!stripped.contains("#$#"));
        assert!(!stripped.contains("#@$#"));

        let tmp = std::env::temp_dir().join(format!("takeweb-filter-strip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("easylist.txt"), &raw).unwrap();

        let loaded = load_effective_list_text(FilterListId::EasyList, Some(&tmp)).unwrap();
        assert!(!loaded.contains("set-constant"));
        assert!(loaded.contains("||tracker.example.com^"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
