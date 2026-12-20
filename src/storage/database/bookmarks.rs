use rusqlite::{params, OptionalExtension, Result};

use super::super::models::Bookmark;
use super::{is_favorites_folder, BrowserDatabase, FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER};

impl BrowserDatabase {
    /// Validates that an URL has a valid `http` or `https` scheme and a non-empty host.
    pub fn validate_http_url(raw: &str) -> Option<&str> {
        let trimmed = raw.trim();
        let parsed = url::Url::parse(trimmed).ok()?;
        if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
            Some(trimmed)
        } else {
            None
        }
    }

    pub fn add_bookmark(&self, title: &str, url: &str, folder: Option<&str>) -> Result<i64> {
        let valid_url = Self::validate_http_url(url).ok_or_else(|| {
            rusqlite::Error::InvalidParameterName(
                "Bookmark URL must have a valid http:// or https:// scheme".to_string(),
            )
        })?;
        let canonical_folder = folder.map(|f| {
            if is_favorites_folder(f) {
                FAVORITES_FOLDER
            } else {
                f
            }
        });
        let next_pos: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM bookmarks",
            [],
            |row| row.get(0),
        )?;
        self.conn.execute(
            r#"
            INSERT INTO bookmarks (title, url, folder, created_at, position)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                folder = excluded.folder
            "#,
            params![title, valid_url, canonical_folder, Self::now_ts(), next_pos],
        )?;
        // last_insert_rowid() is not updated by the DO UPDATE branch, so look the row up.
        self.conn.query_row(
            "SELECT id FROM bookmarks WHERE url = ?1",
            params![valid_url],
            |row| row.get(0),
        )
    }

    pub fn get_bookmarks(&self, folder: Option<&str>) -> Result<Vec<Bookmark>> {
        let map_row = |row: &rusqlite::Row| {
            Ok(Bookmark {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                favicon_url: row.get(3)?,
                folder: row.get(4)?,
                created_at: row.get(5)?,
            })
        };

        match folder {
            Some(name) => {
                if is_favorites_folder(name) {
                    let mut stmt = self.conn.prepare(
                        "SELECT id, title, url, favicon_url, folder, created_at FROM bookmarks WHERE folder = ?1 OR folder = ?2 ORDER BY position ASC, id ASC",
                    )?;
                    let rows = stmt
                        .query_map(params![FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER], map_row)?;
                    rows.collect()
                } else {
                    let mut stmt = self.conn.prepare(
                        "SELECT id, title, url, favicon_url, folder, created_at FROM bookmarks WHERE folder = ?1 ORDER BY position ASC, id ASC",
                    )?;
                    let rows = stmt.query_map(params![name], map_row)?;
                    rows.collect()
                }
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, title, url, favicon_url, folder, created_at FROM bookmarks ORDER BY position ASC, id ASC",
                )?;
                let rows = stmt.query_map([], map_row)?;
                rows.collect()
            }
        }
    }

    #[cfg(test)]
    pub fn is_bookmarked(&self, url: &str) -> Result<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM bookmarks WHERE url = ?1",
                params![url],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn get_all_bookmark_urls(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT url FROM bookmarks")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut set = std::collections::HashSet::new();
        for row in rows {
            set.insert(row?);
        }
        Ok(set)
    }

    pub fn get_bookmark_by_id(&self, id: i64) -> Result<Option<Bookmark>> {
        self.conn
            .query_row(
                "SELECT id, title, url, favicon_url, folder, created_at FROM bookmarks WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Bookmark {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        url: row.get(2)?,
                        favicon_url: row.get(3)?,
                        folder: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                },
            )
            .optional()
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_bookmark_by_url(&self, url: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])?;
        Ok(())
    }

    /// Deletes a bookmark ONLY if it is inside the favorites folder.
    pub fn delete_favorite_bookmark(&self, id: i64) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM bookmarks WHERE id = ?1 AND (folder = ?2 OR folder = ?3)",
            params![id, FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER],
        )
    }

    /// Deletes a bookmark by URL ONLY if it is inside the favorites folder.
    pub fn delete_favorite_bookmark_by_url(&self, url: &str) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM bookmarks WHERE url = ?1 AND (folder = ?2 OR folder = ?3)",
            params![url, FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER],
        )
    }

    pub fn reorder_bookmarks(&self, ordered_ids: &[i64]) -> Result<()> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        self.in_transaction(|db| {
            let mut stmt = db
                .conn
                .prepare("UPDATE bookmarks SET position = ?2 WHERE id = ?1")?;
            for (idx, id) in ordered_ids.iter().enumerate() {
                stmt.execute(params![id, idx as i64])?;
            }
            Ok(())
        })
    }

    pub fn reorder_favorite_bookmarks(&self, ordered_ids: &[i64]) -> Result<()> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        self.in_transaction(|db| {
            let mut stmt = db.conn.prepare(
                "UPDATE bookmarks SET position = ?2 WHERE id = ?1 AND (folder = ?3 OR folder = ?4)",
            )?;
            for (idx, id) in ordered_ids.iter().enumerate() {
                stmt.execute(params![
                    id,
                    idx as i64,
                    FAVORITES_FOLDER,
                    LEGACY_FAVORITES_FOLDER
                ])?;
            }
            Ok(())
        })
    }
}
