use rusqlite::{params, Result};

use super::super::models::HistoryEntry;
use super::BrowserDatabase;

impl BrowserDatabase {
    pub fn record_history_visit(&self, title: &str, url: &str) -> Result<()> {
        let now = Self::now_ts();
        self.conn.execute(
            r#"
            INSERT INTO history (title, url, visit_time, visit_count)
            VALUES (?1, ?2, ?3, 1)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                visit_time = excluded.visit_time,
                visit_count = history.visit_count + 1
            "#,
            params![title, url, now],
        )?;
        Ok(())
    }

    pub fn get_recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, url, visit_time, visit_count FROM history ORDER BY visit_time DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                visit_time: row.get(3)?,
                visit_count: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        self.conn
            .execute("DELETE FROM omnibox_fts WHERE item_type = 'history'", [])?;
        Ok(())
    }

    pub fn search_history(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        let q = query.trim();
        if q.is_empty() {
            return self.get_recent_history(limit);
        }
        let pattern = format!("%{q}%");
        let mut stmt = self.conn.prepare(
            "SELECT id, title, url, visit_time, visit_count FROM history
             WHERE title LIKE ?1 OR url LIKE ?1
             ORDER BY visit_time DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                url: row.get(2)?,
                visit_time: row.get(3)?,
                visit_count: row.get(4)?,
            })
        })?;
        rows.collect()
    }
}
