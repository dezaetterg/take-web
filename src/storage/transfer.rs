use std::collections::BTreeMap;

use rusqlite::{params, Result as SqlResult};
use serde::{Deserialize, Serialize};

use super::database::{is_favorites_folder, BrowserDatabase, FAVORITES_FOLDER};
use super::models::{Bookmark, HistoryEntry};

pub const MAX_HTML_IMPORT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_JSON_IMPORT_BYTES: usize = 32 * 1024 * 1024;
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

    for raw_line in html.lines() {
        let lower = raw_line.to_ascii_lowercase();

        if lower.contains("</dl") {
            let _ = folder_stack.pop();
            pending_folder = None;
            continue;
        }

        if let Some(h3_name) = extract_tag_text(raw_line, &lower, "h3") {
            let decoded = unescape_html(h3_name.trim());
            if !decoded.is_empty() {
                pending_folder = Some(if is_favorites_folder(&decoded) {
                    FAVORITES_FOLDER.to_string()
                } else {
                    decoded
                });
            }
            if lower.contains("<dl") {
                if let Some(name) = pending_folder.take() {
                    folder_stack.push(name);
                }
            }
            continue;
        }

        if lower.contains("<dl") {
            if let Some(name) = pending_folder.take() {
                folder_stack.push(name);
            }
            continue;
        }

        if let Some((attrs, inner_text)) = extract_anchor(raw_line, &lower) {
            if let Some(raw_href) = extract_attr_value(attrs, "href") {
                let decoded_url = unescape_html(raw_href.trim());
                if BrowserDatabase::validate_http_url(&decoded_url).is_some() {
                    let title = unescape_html(inner_text.trim());
                    let final_title = if title.is_empty() {
                        decoded_url.clone()
                    } else {
                        title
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
        }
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
    serde_json::from_str::<ExportBundle>(raw).map_err(|e| format!("Invalid library JSON: {e}"))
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
        for entry in &bundle.history {
            let Some(valid_url) = BrowserDatabase::validate_http_url(&entry.url) else {
                stats.skipped_history += 1;
                continue;
            };
            let title = if entry.title.trim().is_empty() {
                valid_url
            } else {
                entry.title.trim()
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
    for item in items {
        let Some(valid_url) = BrowserDatabase::validate_http_url(&item.url) else {
            stats.skipped_bookmarks += 1;
            continue;
        };
        let title = if item.title.trim().is_empty() {
            valid_url
        } else {
            item.title.trim()
        };
        let folder = item
            .folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty());
        if db.add_bookmark(title, valid_url, folder).is_ok() {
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

fn extract_tag_text<'a>(raw: &'a str, lower: &str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let start = lower.find(&open)?;
    let after_open = raw.get(start + open.len()..)?;
    let close_bracket = after_open.find('>')?;
    let content_start = start + open.len() + close_bracket + 1;
    let close_tag = format!("</{tag}>");
    let rest_lower = lower.get(content_start..)?;
    let content_end = rest_lower.find(&close_tag)?;
    raw.get(content_start..content_start + content_end)
}

fn extract_anchor<'a>(raw: &'a str, lower: &str) -> Option<(&'a str, &'a str)> {
    let start = lower.find("<a ")?;
    let attrs_start = start + 3;
    let after_open = raw.get(attrs_start..)?;
    let close_bracket = after_open.find('>')?;
    let attrs = raw.get(attrs_start..attrs_start + close_bracket)?;
    let text_start = attrs_start + close_bracket + 1;
    let text_end = lower.get(text_start..)?.find("</a>")?;
    let text = raw.get(text_start..text_start + text_end)?;
    Some((attrs, text))
}

fn extract_attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let lower = attrs.to_ascii_lowercase();
    let needle = format!("{name}=");
    let pos = lower.find(&needle)?;
    let val_start = pos + needle.len();
    let rest = attrs.get(val_start..)?;
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(&stripped[..end])
    } else if let Some(stripped) = rest.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        Some(&stripped[..end])
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        Some(&rest[..end])
    }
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
}
