use rusqlite::{params, Result};

use super::super::models::{OmniboxItemType, OmniboxResult};
use super::BrowserDatabase;

impl BrowserDatabase {
    /// Full-text search across bookmarks and history for Omnibox autocomplete.
    /// Prioritizes bookmarks over history and deduplicates URLs.
    pub fn search_omnibox(&self, query: &str, limit: usize) -> Result<Vec<OmniboxResult>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            // Empty query: return top bookmarks and recent history
            let mut stmt = self.conn.prepare(
                r#"
                SELECT title, url, 'bookmark' as item_type, created_at as sort_key FROM bookmarks
                UNION ALL
                SELECT title, url, 'history' as item_type, visit_time as sort_key FROM history
                WHERE url NOT IN (SELECT url FROM bookmarks)
                ORDER BY sort_key DESC
                LIMIT ?1
                "#,
            )?;
            let rows = stmt.query_map(params![limit as i64], |row| {
                let type_str: String = row.get(2)?;
                let item_type = if type_str == "bookmark" {
                    OmniboxItemType::Bookmark
                } else {
                    OmniboxItemType::History
                };
                Ok(OmniboxResult {
                    title: row.get(0)?,
                    url: row.get(1)?,
                    item_type,
                })
            })?;
            return rows.collect();
        }

        // 1. Try fast FTS5 search with prefix matching
        let fts_query = Self::sanitize_fts5_query(trimmed);
        if !fts_query.is_empty() {
            let sql = r#"
                SELECT title, url, item_type
                FROM (
                    SELECT title, url, item_type, score,
                           ROW_NUMBER() OVER (
                                PARTITION BY url
                                ORDER BY (CASE WHEN item_type = 'bookmark' THEN 0 ELSE 1 END), score
                           ) as rn
                    FROM (
                        SELECT title, url, 'bookmark' AS item_type, bm25(bookmarks_fts) AS score
                        FROM bookmarks_fts
                        WHERE bookmarks_fts MATCH ?1
                        UNION ALL
                        SELECT title, url, 'history' AS item_type, bm25(history_fts) AS score
                        FROM history_fts
                        WHERE history_fts MATCH ?1
                    )
                )
                WHERE rn = 1
                ORDER BY (CASE WHEN item_type = 'bookmark' THEN 0 ELSE 1 END), score
                LIMIT ?2
            "#;
            if let Ok(mut stmt) = self.conn.prepare(sql) {
                if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |row| {
                    let type_str: String = row.get(2)?;
                    let item_type = if type_str == "bookmark" {
                        OmniboxItemType::Bookmark
                    } else {
                        OmniboxItemType::History
                    };
                    Ok(OmniboxResult {
                        title: row.get(0)?,
                        url: row.get(1)?,
                        item_type,
                    })
                }) {
                    let collected: Result<Vec<OmniboxResult>> = rows.collect();
                    if let Ok(results) = collected {
                        if !results.is_empty() {
                            return Ok(results);
                        }
                    }
                }
            }
        }

        // 2. Fallback to SQL LIKE substring search
        let pattern = format!("%{trimmed}%");
        let mut stmt = self.conn.prepare(
            r#"
            SELECT title, url, 'bookmark' as item_type
            FROM bookmarks
            WHERE title LIKE ?1 OR url LIKE ?1
            UNION
            SELECT title, url, 'history' as item_type
            FROM history
            WHERE (title LIKE ?1 OR url LIKE ?1)
              AND url NOT IN (SELECT url FROM bookmarks WHERE title LIKE ?1 OR url LIKE ?1)
            LIMIT ?2
            "#,
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], |row| {
            let type_str: String = row.get(2)?;
            let item_type = if type_str == "bookmark" {
                OmniboxItemType::Bookmark
            } else {
                OmniboxItemType::History
            };
            Ok(OmniboxResult {
                title: row.get(0)?,
                url: row.get(1)?,
                item_type,
            })
        })?;
        rows.collect()
    }

    fn sanitize_fts5_query(input: &str) -> String {
        let words: Vec<String> = input
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| !s.is_empty() && *s != "AND" && *s != "OR" && *s != "NOT")
            .map(|s| format!("\"{s}\"*"))
            .collect();
        words.join(" ")
    }
}
