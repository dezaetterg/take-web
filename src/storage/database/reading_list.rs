use rusqlite::{params, OptionalExtension, Result};

use super::super::models::ReadingItem;
use super::BrowserDatabase;

impl BrowserDatabase {
    pub fn add_reading_item(
        &self,
        title: &str,
        url: &str,
        domain: &str,
        preview: Option<&str>,
    ) -> Result<i64> {
        let valid_url = Self::validate_http_url(url).ok_or_else(|| {
            rusqlite::Error::InvalidParameterName(
                "Reading list URL must have a valid http:// or https:// scheme".to_string(),
            )
        })?;
        let next_pos: i64 = self.conn.query_row(
            "SELECT COALESCE(MIN(position), 1) - 1 FROM reading_list",
            [],
            |row| row.get(0),
        )?;
        self.conn.execute(
            r#"
            INSERT INTO reading_list (title, url, domain, preview_text, is_read, added_at, position)
            VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                preview_text = excluded.preview_text
            "#,
            params![title, valid_url, domain, preview, Self::now_ts(), next_pos],
        )?;
        self.conn.query_row(
            "SELECT id FROM reading_list WHERE url = ?1",
            params![valid_url],
            |row| row.get(0),
        )
    }

    pub fn get_reading_list(&self, unread_only: bool) -> Result<Vec<ReadingItem>> {
        let sql = if unread_only {
            "SELECT id, title, url, domain, preview_text, is_read, added_at, offline_path FROM reading_list WHERE is_read = 0 ORDER BY position ASC, added_at DESC, id DESC"
        } else {
            "SELECT id, title, url, domain, preview_text, is_read, added_at, offline_path FROM reading_list ORDER BY position ASC, added_at DESC, id DESC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| {
            Ok(ReadingItem {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                domain: row.get(3)?,
                preview_text: row.get(4)?,
                is_read: row.get::<_, i64>(5)? != 0,
                added_at: row.get(6)?,
                offline_path: row.get(7)?,
            })
        })?;
        rows.collect()
    }

    pub fn set_reading_item_offline_path(&self, id: i64, path: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE reading_list SET offline_path = ?2 WHERE id = ?1",
            params![id, path],
        )?;
        Ok(())
    }

    pub fn mark_reading_item_read(&self, id: i64, is_read: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE reading_list SET is_read = ?2 WHERE id = ?1",
            params![id, is_read as i64],
        )?;
        Ok(())
    }

    pub fn get_reading_item_by_id(&self, id: i64) -> Result<Option<ReadingItem>> {
        self.conn
            .query_row(
                "SELECT id, title, url, domain, preview_text, is_read, added_at, offline_path FROM reading_list WHERE id = ?1",
                params![id],
                |row| {
                    Ok(ReadingItem {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        url: row.get(2)?,
                        domain: row.get(3)?,
                        preview_text: row.get(4)?,
                        is_read: row.get::<_, i64>(5)? != 0,
                        added_at: row.get(6)?,
                        offline_path: row.get(7)?,
                    })
                },
            )
            .optional()
    }

    pub fn delete_reading_item(&self, id: i64) -> Result<Option<String>> {
        let offline_path: Option<String> = self
            .conn
            .query_row(
                "SELECT offline_path FROM reading_list WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();

        self.conn
            .execute("DELETE FROM reading_list WHERE id = ?1", params![id])?;
        Ok(offline_path)
    }

    pub fn reorder_reading_list(&self, ordered_ids: &[i64]) -> Result<()> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        self.in_transaction(|db| {
            let mut stmt = db
                .conn
                .prepare("UPDATE reading_list SET position = ?2 WHERE id = ?1")?;
            for (idx, id) in ordered_ids.iter().enumerate() {
                stmt.execute(params![id, idx as i64])?;
            }
            Ok(())
        })
    }
}
