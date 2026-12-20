use std::collections::BTreeMap;

use rusqlite::{params, Result as SqlResult};
use serde::{Deserialize, Serialize};

use super::database::{is_favorites_folder, BrowserDatabase, FAVORITES_FOLDER};
use super::models::{Bookmark, HistoryEntry};

pub const MAX_HTML_IMPORT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_JSON_IMPORT_BYTES: usize = 32 * 1024 * 1024;
const MAX_BOOKMARKS: usize = 50_000;
const MAX_HISTORY: usize = 100_000;
const MAX_TITLE_CHARS: usize = 512;
const MAX_URL_BYTES: usize = 4096;
const MAX_FOLDER_CHARS: usize = 128;
const EXPORT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferBookmark {
    pub title: String,
    pub url: String,
    pub folder: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferHistoryEntry {
    pub title: String,
    pub url: String,
    pub visit_time: i64,
    pub visit_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportBundle {
    pub version: u32,
    pub exported_at: i64,
    pub bookmarks: Vec<TransferBookmark>,
    pub history: Vec<TransferHistoryEntry>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub imported_bookmarks: usize,
    pub skipped_bookmarks: usize,
    pub imported_history: usize,
    pub skipped_history: usize,
}

pub fn export_bookmarks_netscape_html(bookmarks: &[Bookmark]) -> String {
    let mut folders: BTreeMap<String, Vec<&Bookmark>> = BTreeMap::new();
    let mut loose: Vec<&Bookmark> = Vec::new();
    for bm in bookmarks {
        if BrowserDatabase::validate_http_url(&bm.url).is_none() {
            continue;
        }
        match bm
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
        {
            Some(f) => folders.entry(f.to_string()).or_default().push(bm),
            None => loose.push(bm),
        }
    }

    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <!-- This is an automatically generated file.\n\
              It will be read and overwritten.\n\
              DO NOT EDIT! -->\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n\
         <H1>Bookmarks</H1>\n\
         <DL><p>\n",
    );

    for (folder, items) in &folders {
        out.push_str(&format!(
            "    <DT><H3>{}</H3>\n    <DL><p>\n",
            escape_html(folder)
        ));
        for bm in items {
            out.push_str(&format!(
                "        <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                escape_html(&bm.url),
                bm.created_at.max(0),
                escape_html(&bm.title)
            ));
        }
        out.push_str("    </DL><p>\n");
    }

    for bm in loose {
        out.push_str(&format!(
            "    <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
            escape_html(&bm.url),
            bm.created_at.max(0),
            escape_html(&bm.title)
        ));
    }

    out.push_str("</DL><p>\n");
    out
}

pub fn parse_bookmarks_netscape_html(html: &str) -> Result<Vec<TransferBookmark>, String> {
    if html.len() > MAX_HTML_IMPORT_BYTES {
        return Err(format!(
            "Bookmark HTML exceeds maximum size ({} > {} bytes)",
            html.len(),
            MAX_HTML_IMPORT_BYTES
        ));
    }

    let mut results = Vec::new();
    let mut folder_stack: Vec<String> = Vec::new();
    let mut pending_folder: Option<String> = None;
    let bytes = html.as_bytes();
    let mut pos = 0usize;

    while let Some(rel_lt) = bytes[pos..].iter().position(|&b| b == b'<') {
        if results.len() >= MAX_BOOKMARKS {
            break;
        }
        let lt = pos + rel_lt;
        let rest = &html[lt + 1..];

        // Skip HTML comments
        if let Some(after_comment) = rest.strip_prefix("!--") {
            if let Some(end) = after_comment.find("-->") {
                pos = lt + 4 + end + 3;
                continue;
            }
            break;
        }

        let Some(rel_gt) = rest.find('>') else {
            break;
        };
        let tag_raw = &rest[..rel_gt];
        let after_gt = lt + 1 + rel_gt + 1;

        let tag_trimmed = tag_raw.trim_start();
        let is_closing = tag_trimmed.starts_with('/');
        let name_src = if is_closing {
            tag_trimmed[1..].trim_start()
        } else {
            tag_trimmed
        };
        let name_end = name_src
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(name_src.len());
        let tag_name = &name_src[..name_end];
        let attrs = name_src.get(name_end..).unwrap_or("");

        if is_closing {
            if tag_name.eq_ignore_ascii_case("dl") {
                let _ = folder_stack.pop();
                pending_folder = None;
            }
            pos = after_gt;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("dl") {
            if let Some(name) = pending_folder.take() {
                folder_stack.push(name);
            }
            pos = after_gt;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("h3") {
            if let Some((text, next_pos)) = read_until_close_tag(html, after_gt, "h3") {
                let decoded = truncate_chars(unescape_html(text.trim()).trim(), MAX_FOLDER_CHARS);
                if !decoded.is_empty() {
                    pending_folder = Some(if is_favorites_folder(&decoded) {
                        FAVORITES_FOLDER.to_string()
                    } else {
                        decoded
                    });
                }
                pos = next_pos;
                continue;
            }
        }

        if tag_name.eq_ignore_ascii_case("a") {
            if let Some((inner_text, next_pos)) = read_until_close_tag(html, after_gt, "a") {
                if let Some(raw_href) = extract_attr_value(attrs, "href") {
                    let decoded_url = unescape_html(raw_href.trim());
                    if decoded_url.len() <= MAX_URL_BYTES
                        && BrowserDatabase::validate_http_url(&decoded_url).is_some()
                    {
                        let title_decoded = unescape_html(inner_text.trim());
                        let final_title = if title_decoded.trim().is_empty() {
                            truncate_chars(&decoded_url, MAX_TITLE_CHARS)
                        } else {
                            truncate_chars(title_decoded.trim(), MAX_TITLE_CHARS)
                        };
                        let created_at = extract_attr_value(attrs, "add_date")
                            .and_then(|s| s.trim().parse::<i64>().ok())
                            .unwrap_or(0);
                        let folder = folder_stack.last().cloned();
                        results.push(TransferBookmark {
                            title: final_title,
                            url: decoded_url,
                            folder,
                            created_at,
                        });
                    }
                }
                pos = next_pos;
                continue;
            }
        }

        pos = after_gt;
    }

    Ok(results)
}

pub fn export_library_json(
    bookmarks: &[Bookmark],
    history: &[HistoryEntry],
) -> Result<String, String> {
    let valid_bookmarks = bookmarks
        .iter()
        .filter(|bm| BrowserDatabase::validate_http_url(&bm.url).is_some())
        .map(|bm| TransferBookmark {
            title: bm.title.clone(),
            url: bm.url.clone(),
            folder: bm.folder.clone(),
            created_at: bm.created_at,
        })
        .collect();

    let valid_history = history
        .iter()
        .filter(|h| BrowserDatabase::validate_http_url(&h.url).is_some())
        .map(|h| TransferHistoryEntry {
            title: h.title.clone(),
            url: h.url.clone(),
            visit_time: h.visit_time,
            visit_count: h.visit_count,
        })
        .collect();

    let bundle = ExportBundle {
        version: EXPORT_VERSION,
        exported_at: BrowserDatabase::now_ts(),
        bookmarks: valid_bookmarks,
        history: valid_history,
    };

    serde_json::to_string_pretty(&bundle).map_err(|e| format!("Failed to serialize JSON: {e}"))
}

pub fn parse_library_json(raw: &str) -> Result<ExportBundle, String> {
    if raw.len() > MAX_JSON_IMPORT_BYTES {
        return Err(format!(
            "Library JSON exceeds maximum size ({} > {} bytes)",
            raw.len(),
            MAX_JSON_IMPORT_BYTES
        ));
    }
    let mut bundle: ExportBundle =
        serde_json::from_str(raw).map_err(|e| format!("Invalid library JSON: {e}"))?;
    if bundle.version != EXPORT_VERSION {
        return Err(format!(
            "Unsupported library JSON version: {} (expected {EXPORT_VERSION})",
            bundle.version
        ));
    }
    if bundle.bookmarks.len() > MAX_BOOKMARKS {
        return Err(format!(
            "Too many bookmarks in JSON ({} > {MAX_BOOKMARKS})",
            bundle.bookmarks.len()
        ));
    }
    if bundle.history.len() > MAX_HISTORY {
        return Err(format!(
            "Too many history entries in JSON ({} > {MAX_HISTORY})",
            bundle.history.len()
        ));
    }
    for bm in &mut bundle.bookmarks {
        bm.title = truncate_chars(bm.title.trim(), MAX_TITLE_CHARS);
        if let Some(ref mut folder) = bm.folder {
            *folder = truncate_chars(folder.trim(), MAX_FOLDER_CHARS);
        }
    }
    for h in &mut bundle.history {
        h.title = truncate_chars(h.title.trim(), MAX_TITLE_CHARS);
    }
    Ok(bundle)
}

pub fn import_bookmarks_into_db(
    db: &BrowserDatabase,
    items: &[TransferBookmark],
) -> SqlResult<ImportStats> {
    db.in_transaction(|tx| import_bookmarks_inner(tx, items))
}

pub fn import_bundle_into_db(
    db: &BrowserDatabase,
    bundle: &ExportBundle,
) -> SqlResult<ImportStats> {
    db.in_transaction(|tx| {
        let mut stats = import_bookmarks_inner(tx, &bundle.bookmarks)?;
        for entry in bundle.history.iter().take(MAX_HISTORY) {
            if entry.url.len() > MAX_URL_BYTES {
                stats.skipped_history += 1;
                continue;
            }
            let Some(valid_url) = BrowserDatabase::validate_http_url(&entry.url) else {
                stats.skipped_history += 1;
                continue;
            };
            let title = if entry.title.trim().is_empty() {
                truncate_chars(valid_url, MAX_TITLE_CHARS)
            } else {
                truncate_chars(entry.title.trim(), MAX_TITLE_CHARS)
            };
            let changed = tx.conn.execute(
                "INSERT OR IGNORE INTO history (title, url, visit_time, visit_count) VALUES (?1, ?2, ?3, ?4)",
                params![
                    title,
                    valid_url,
                    entry.visit_time.max(0),
                    entry.visit_count.max(1)
                ],
            )?;
            if changed > 0 {
                stats.imported_history += 1;
            } else {
                stats.skipped_history += 1;
            }
        }
        Ok(stats)
    })
}

fn import_bookmarks_inner(
    db: &BrowserDatabase,
    items: &[TransferBookmark],
) -> SqlResult<ImportStats> {
    let mut stats = ImportStats::default();
    for item in items.iter().take(MAX_BOOKMARKS) {
        if item.url.len() > MAX_URL_BYTES {
            stats.skipped_bookmarks += 1;
            continue;
        }
        let Some(valid_url) = BrowserDatabase::validate_http_url(&item.url) else {
            stats.skipped_bookmarks += 1;
            continue;
        };
        let title = if item.title.trim().is_empty() {
            truncate_chars(valid_url, MAX_TITLE_CHARS)
        } else {
            truncate_chars(item.title.trim(), MAX_TITLE_CHARS)
        };
        let folder = item
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(|f| truncate_chars(f, MAX_FOLDER_CHARS));
        if db
            .add_bookmark(&title, valid_url, folder.as_deref())
            .is_ok()
        {
            stats.imported_bookmarks += 1;
        } else {
            stats.skipped_bookmarks += 1;
        }
    }
    Ok(stats)
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_html(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn truncate_chars(raw: &str, max_chars: usize) -> String {
    match raw.char_indices().nth(max_chars) {
        Some((idx, _)) => raw[..idx].to_string(),
        None => raw.to_string(),
    }
}

fn read_until_close_tag<'a>(
    html: &'a str,
    content_start: usize,
    tag: &str,
) -> Option<(&'a str, usize)> {
    let mut search = content_start;
    let bytes = html.as_bytes();
    while let Some(rel_lt) = bytes[search..].iter().position(|&b| b == b'<') {
        let lt = search + rel_lt;
        let rest = &html[lt + 1..];
        let trimmed = rest.trim_start();
        if let Some(after_slash) = trimmed.strip_prefix('/') {
            let name_src = after_slash.trim_start();
            let name_end = name_src
                .find(|c: char| c.is_ascii_whitespace() || c == '>')
                .unwrap_or(name_src.len());
            if name_src[..name_end].eq_ignore_ascii_case(tag) {
                if let Some(rel_gt) = name_src[name_end..].find('>') {
                    let close_end = (name_src.as_ptr() as usize - html.as_ptr() as usize)
                        + name_end
                        + rel_gt
                        + 1;
                    return Some((&html[content_start..lt], close_end));
                }
            }
        }
        search = lt + 1;
    }
    None
}

fn extract_attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut pos = 0usize;
    let bytes = attrs.as_bytes();
    let len = bytes.len();

    while pos < len {
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= len {
            break;
        }
        let name_start = pos;
        while pos < len && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'=' {
            pos += 1;
        }
        let attr_name = &attrs[name_start..pos];
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= len || bytes[pos] != b'=' {
            continue;
        }
        pos += 1; // skip '='
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= len {
            break;
        }
        let (value, next_pos) = if bytes[pos] == b'"' {
            let v_start = pos + 1;
            let rel_end = attrs[v_start..].find('"')?;
            (&attrs[v_start..v_start + rel_end], v_start + rel_end + 1)
        } else if bytes[pos] == b'\'' {
            let v_start = pos + 1;
            let rel_end = attrs[v_start..].find('\'')?;
            (&attrs[v_start..v_start + rel_end], v_start + rel_end + 1)
        } else {
            let v_start = pos;
            let rel_end = attrs[v_start..]
                .find(char::is_whitespace)
                .unwrap_or(len - v_start);
            (&attrs[v_start..v_start + rel_end], v_start + rel_end)
        };
        if attr_name.eq_ignore_ascii_case(name) {
            return Some(value);
        }
        pos = next_pos;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netscape_html_roundtrip_escapes_and_filters_unsafe_urls() {
        let bookmarks = vec![
            Bookmark {
                id: 1,
                title: "Rust <Lang> & \"Docs\"".into(),
                url: "https://www.rust-lang.org/?a=1&b=2".into(),
                favicon_url: None,
                folder: Some("Favorites".into()),
                created_at: 1700000001,
            },
            Bookmark {
                id: 2,
                title: "Loose Site".into(),
                url: "https://example.org/".into(),
                favicon_url: None,
                folder: None,
                created_at: 1700000002,
            },
            Bookmark {
                id: 3,
                title: "Bad".into(),
                url: "javascript:alert(1)".into(),
                favicon_url: None,
                folder: Some("Work".into()),
                created_at: 1700000003,
            },
        ];

        let html = export_bookmarks_netscape_html(&bookmarks);
        assert!(!html.contains("javascript:"));
        assert!(html.contains("&lt;Lang&gt;"));
        assert!(html.contains("&amp; &quot;Docs&quot;"));

        let parsed = parse_bookmarks_netscape_html(&html).expect("parse exported html");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].title, "Rust <Lang> & \"Docs\"");
        assert_eq!(parsed[0].url, "https://www.rust-lang.org/?a=1&b=2");
        assert_eq!(parsed[0].folder.as_deref(), Some("Favorites"));
        assert_eq!(parsed[1].url, "https://example.org/");
        assert_eq!(parsed[1].folder, None);
    }

    #[test]
    fn netscape_html_parser_handles_nested_folders_and_rejects_oversized() {
        let sample = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p>
    <DT><H3>Избранное</H3>
    <DL><p>
        <DT><A HREF="https://kernel.org" ADD_DATE="100">Kernel</A>
        <DT><A HREF="data:text/html,<script>alert(1)</script>">Evil</A>
        <DT><A HREF="file:///etc/passwd">Local</A>
        <DT><H3>Sub</H3>
        <DL><p>
            <DT><a href='https://lwn.net'>LWN</a>
        </DL><p>
    </DL><p>
</DL><p>"#;
        let parsed = parse_bookmarks_netscape_html(sample).expect("parse nested");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].folder.as_deref(), Some("Favorites"));
        assert_eq!(parsed[0].created_at, 100);
        assert_eq!(parsed[1].folder.as_deref(), Some("Sub"));
        assert_eq!(parsed[1].url, "https://lwn.net");

        let huge = "a".repeat(MAX_HTML_IMPORT_BYTES + 1);
        assert!(parse_bookmarks_netscape_html(&huge).is_err());
    }

    #[test]
    fn json_bundle_roundtrip_and_db_import_counts() {
        let db = BrowserDatabase::in_memory().expect("in-memory db");
        let bms = vec![Bookmark {
            id: 1,
            title: "Docs".into(),
            url: "https://doc.rust-lang.org".into(),
            favicon_url: None,
            folder: Some("Dev".into()),
            created_at: 42,
        }];
        let hist = vec![
            HistoryEntry {
                id: 1,
                title: "Crate".into(),
                url: "https://crates.io".into(),
                visit_time: 100,
                visit_count: 5,
            },
            HistoryEntry {
                id: 2,
                title: "Skip".into(),
                url: "javascript:void(0)".into(),
                visit_time: 101,
                visit_count: 1,
            },
        ];

        let raw = export_library_json(&bms, &hist).expect("export json");
        assert!(!raw.contains("javascript:"));
        let bundle = parse_library_json(&raw).expect("parse json");
        assert_eq!(bundle.bookmarks.len(), 1);
        assert_eq!(bundle.history.len(), 1);

        let stats = import_bundle_into_db(&db, &bundle).expect("import bundle");
        assert_eq!(stats.imported_bookmarks, 1);
        assert_eq!(stats.imported_history, 1);
        assert_eq!(db.get_bookmarks(Some("Dev")).unwrap().len(), 1);
        assert_eq!(db.get_recent_history(10).unwrap().len(), 1);

        // Second import skips existing history URL without duplicating
        let second = import_bundle_into_db(&db, &bundle).expect("second import");
        assert_eq!(second.imported_history, 0);
        assert_eq!(second.skipped_history, 1);

        let huge = " ".repeat(MAX_JSON_IMPORT_BYTES + 1);
        assert!(parse_library_json(&huge).is_err());
    }

    #[test]
    fn parser_handles_single_line_html_attr_boundaries_and_truncates_fields() {
        let html = concat!(
            "<DL><DT><H3>Work</H3><DL>",
            "<DT><A\tdata-href=\"https://spoof.example\" HREF=\"https://real.example\" ADD_DATE=\"12\">Real</A>",
            "<DT><A data-href=\"https://only-spoof.example\">NoHref</A>",
            "<DT><H3X>Ignored</H3X>",
            "</DL></DL>"
        );
        let parsed = parse_bookmarks_netscape_html(html).expect("parse minified");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].url, "https://real.example");
        assert_eq!(parsed[0].folder.as_deref(), Some("Work"));
        assert_eq!(parsed[0].created_at, 12);

        let long_title = "t".repeat(MAX_TITLE_CHARS + 50);
        let long_folder = "f".repeat(MAX_FOLDER_CHARS + 50);
        let long_url = format!("https://example.com/{}", "u".repeat(MAX_URL_BYTES + 10));
        let json = serde_json::json!({
            "version": 1,
            "exported_at": 1,
            "bookmarks": [
                { "title": long_title, "url": "https://ok.example", "folder": long_folder, "created_at": 1 },
                { "title": "TooLongUrl", "url": long_url, "folder": null, "created_at": 1 }
            ],
            "history": []
        })
        .to_string();
        let bundle = parse_library_json(&json).expect("parse valid version 1");
        assert_eq!(bundle.bookmarks[0].title.chars().count(), MAX_TITLE_CHARS);
        assert_eq!(
            bundle.bookmarks[0]
                .folder
                .as_deref()
                .unwrap()
                .chars()
                .count(),
            MAX_FOLDER_CHARS
        );
        let db = BrowserDatabase::in_memory().expect("in-memory db");
        let stats = import_bundle_into_db(&db, &bundle).expect("import");
        assert_eq!(stats.imported_bookmarks, 1);
        assert_eq!(stats.skipped_bookmarks, 1);

        let bad_version = r#"{"version":99,"exported_at":1,"bookmarks":[],"history":[]}"#;
        assert!(parse_library_json(bad_version).is_err());
    }
}
