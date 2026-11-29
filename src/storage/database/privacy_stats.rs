use rusqlite::{params, Result};

use super::super::models::{FingerprintStat, PrivacySummary, TrackerStat};
use super::BrowserDatabase;

impl BrowserDatabase {
    pub fn record_tracker_blocked(&self, domain: &str, rule: &str) -> Result<()> {
        self.record_tracker_blocked_n(domain, rule, 1)?;
        self.prune_tracker_stats()
    }

    pub fn prune_tracker_stats(&self) -> Result<()> {
        self.conn.execute(
            r#"
            DELETE FROM tracker_stats WHERE domain IN (
                SELECT domain FROM tracker_stats
                ORDER BY last_blocked_at DESC
                LIMIT -1 OFFSET 5000
            )
            "#,
            [],
        )?;
        Ok(())
    }

    /// Adds `count` blocked requests for `domain` in one statement (used for batched writes).
    pub fn record_tracker_blocked_n(&self, domain: &str, rule: &str, count: u64) -> Result<()> {
        let now = Self::now_ts();
        self.conn.execute(
            r#"
            INSERT INTO tracker_stats (domain, tracker_rule, blocked_count, last_blocked_at)
            VALUES (?1, ?2, ?4, ?3)
            ON CONFLICT(domain) DO UPDATE SET
                blocked_count = tracker_stats.blocked_count + ?4,
                last_blocked_at = excluded.last_blocked_at
            "#,
            params![domain, rule, now, count as i64],
        )?;
        Ok(())
    }

    pub fn get_privacy_summary(&self, days: u32) -> Result<PrivacySummary> {
        let since_ts = Self::now_ts() - (days as i64 * 86400);

        let total_blocked: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(blocked_count), 0) FROM tracker_stats WHERE last_blocked_at >= ?1",
            params![since_ts],
            |row| row.get(0),
        )?;

        let unique_count: i64 = self.conn.query_row(
            "SELECT COUNT(domain) FROM tracker_stats WHERE last_blocked_at >= ?1",
            params![since_ts],
            |row| row.get(0),
        )?;

        let mut stmt = self.conn.prepare(
            "SELECT domain, blocked_count FROM tracker_stats WHERE last_blocked_at >= ?1 ORDER BY blocked_count DESC LIMIT 5",
        )?;
        let top_blocked = stmt
            .query_map(params![since_ts], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
            })?
            .collect::<Result<Vec<_>>>()?;

        Ok(PrivacySummary {
            total_trackers_blocked: total_blocked as u64,
            unique_trackers_count: unique_count as usize,
            days_period: days,
            top_blocked_domains: top_blocked,
        })
    }

    pub fn get_all_tracker_stats(&self) -> Result<Vec<TrackerStat>> {
        let mut stmt = self.conn.prepare(
            "SELECT domain, tracker_rule, blocked_count, last_blocked_at FROM tracker_stats ORDER BY blocked_count DESC, last_blocked_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TrackerStat {
                domain: row.get(0)?,
                tracker_rule: row.get(1)?,
                blocked_count: row.get::<_, i64>(2)? as u64,
                last_blocked_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn clear_tracker_stats(&self) -> Result<()> {
        self.conn.execute("DELETE FROM tracker_stats", [])?;
        self.conn.execute("DELETE FROM fingerprint_stats", [])?;
        let _ = self.set_setting("stats_cleared_by_user", "true");
        Ok(())
    }

    #[cfg(test)]
    pub fn record_fingerprint_defended(&self, vector: &str) -> Result<()> {
        self.record_fingerprint_defended_n(vector, 1)
    }

    pub fn record_fingerprint_defended_n(&self, vector: &str, count: u64) -> Result<()> {
        let now = Self::now_ts();
        self.conn.execute(
            r#"
            INSERT INTO fingerprint_stats (vector, defended_count, last_defended_at)
            VALUES (?1, ?3, ?2)
            ON CONFLICT(vector) DO UPDATE SET
                defended_count = fingerprint_stats.defended_count + ?3,
                last_defended_at = excluded.last_defended_at
            "#,
            params![vector, now, count as i64],
        )?;
        Ok(())
    }

    pub fn get_fingerprint_stats(&self) -> Result<Vec<FingerprintStat>> {
        let mut stmt = self.conn.prepare(
            "SELECT vector, defended_count, last_defended_at FROM fingerprint_stats ORDER BY defended_count DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(FingerprintStat {
                vector: row.get(0)?,
                defended_count: row.get::<_, i64>(1)? as u64,
                last_defended_at: row.get(2)?,
            })
        })?;
        rows.collect()
    }
}
