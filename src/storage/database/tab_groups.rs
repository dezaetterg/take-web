use rusqlite::{params, Result};

use super::super::models::{GroupTabEntry, TabGroup};
use super::BrowserDatabase;

impl BrowserDatabase {
    pub fn create_tab_group(
        &self,
        id: &str,
        name: &str,
        icon: Option<&str>,
        color: Option<&str>,
    ) -> Result<()> {
        let next_pos: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM tab_groups",
            [],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO tab_groups (id, name, icon, color, created_at, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, icon, color, Self::now_ts(), next_pos],
        )?;
        Ok(())
    }

    pub fn rename_tab_group(&self, id: &str, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tab_groups SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    pub fn get_tab_groups(&self) -> Result<Vec<TabGroup>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, icon, color, created_at FROM tab_groups ORDER BY position ASC, created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TabGroup {
                id: row.get(0)?,
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_tab_group_counts(&self) -> Result<Vec<(String, String, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.name, COUNT(t.id)
             FROM tab_groups g
             LEFT JOIN tab_group_tabs t ON t.group_id = g.id
             GROUP BY g.id, g.name
             ORDER BY g.position ASC, g.created_at ASC, g.rowid ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let count: i64 = row.get(2)?;
            Ok((row.get(0)?, row.get(1)?, count.max(0) as usize))
        })?;
        rows.collect()
    }

    pub fn delete_tab_group(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM tab_groups WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn reorder_tab_groups(&self, ordered_ids: &[String]) -> Result<()> {
        if ordered_ids.is_empty() {
            return Ok(());
        }
        self.in_transaction(|db| {
            let mut stmt = db
                .conn
                .prepare("UPDATE tab_groups SET position = ?2 WHERE id = ?1")?;
            for (idx, id) in ordered_ids.iter().enumerate() {
                stmt.execute(params![id, idx as i64])?;
            }
            Ok(())
        })
    }

    /// Replaces the stored tab set of a group. Each tuple is `(title, url, is_pinned)`.
    pub fn save_group_tabs(&self, group_id: &str, tabs: &[(String, String, bool)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM tab_group_tabs WHERE group_id = ?1",
            params![group_id],
        )?;
        for (position, (title, url, pinned)) in tabs.iter().enumerate() {
            tx.execute(
                "INSERT INTO tab_group_tabs (group_id, title, url, position, is_pinned) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![group_id, title, url, position as i64, *pinned as i64],
            )?;
        }
        tx.commit()
    }

    pub fn get_group_tabs(&self, group_id: &str) -> Result<Vec<GroupTabEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, group_id, title, url, position, is_pinned FROM tab_group_tabs WHERE group_id = ?1 ORDER BY position ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| {
            Ok(GroupTabEntry {
                id: row.get(0)?,
                group_id: row.get(1)?,
                title: row.get(2)?,
                url: row.get(3)?,
                position: row.get(4)?,
                is_pinned: row.get::<_, i64>(5)? != 0,
            })
        })?;
        rows.collect()
    }

    #[cfg(test)]
    pub fn add_tab_to_group(
        &self,
        group_id: &str,
        title: &str,
        url: &str,
        is_pinned: bool,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO tab_group_tabs (group_id, title, url, position, is_pinned)
             VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), -1) + 1 FROM tab_group_tabs WHERE group_id = ?1), ?4)",
            params![group_id, title, url, is_pinned as i64],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    #[cfg(test)]
    pub fn delete_tab_from_group(&self, tab_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM tab_group_tabs WHERE id = ?1", params![tab_id])?;
        Ok(())
    }
}
