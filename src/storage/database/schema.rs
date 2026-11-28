use rusqlite::{params, Result};

use super::{BrowserDatabase, FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER};

pub(crate) const DEFAULT_FAVORITES: [(&str, &str); 4] = [
    ("Wikipedia", "https://en.wikipedia.org"),
    ("Google", "https://google.com"),
    ("GitHub", "https://github.com"),
    ("DuckDuckGo", "https://duckduckgo.com"),
];

impl BrowserDatabase {
    pub(crate) fn init_schema(&self) -> Result<()> {
        // SQLite ignores ON DELETE CASCADE unless foreign keys are enabled per connection.
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                favicon_url TEXT,
                folder TEXT,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                visit_time INTEGER NOT NULL,
                visit_count INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS reading_list (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                url TEXT NOT NULL UNIQUE,
                domain TEXT NOT NULL,
                preview_text TEXT,
                is_read INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL,
                offline_path TEXT
            );

            CREATE TABLE IF NOT EXISTS tracker_stats (
                domain TEXT PRIMARY KEY,
                tracker_rule TEXT NOT NULL,
                blocked_count INTEGER NOT NULL DEFAULT 1,
                last_blocked_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_tracker_stats_last_blocked ON tracker_stats(last_blocked_at DESC);

            CREATE TABLE IF NOT EXISTS fingerprint_stats (
                vector TEXT PRIMARY KEY,
                defended_count INTEGER NOT NULL DEFAULT 0,
                last_defended_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tab_groups (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                icon TEXT,
                color TEXT,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tab_group_tabs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                group_id TEXT NOT NULL,
                title TEXT NOT NULL,
                url TEXT NOT NULL,
                position INTEGER NOT NULL,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (group_id) REFERENCES tab_groups(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS site_permissions (
                origin TEXT NOT NULL,
                permission_type TEXT NOT NULL,
                state TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (origin, permission_type)
            );

            CREATE TABLE IF NOT EXISTS protection_exceptions (
                domain TEXT PRIMARY KEY,
                created_at INTEGER NOT NULL,
                disable_adblock INTEGER NOT NULL DEFAULT 1,
                disable_fingerprint INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS domain_zoom (
                domain TEXT PRIMARY KEY,
                zoom REAL NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_history_visit_time ON history(visit_time DESC);
            CREATE INDEX IF NOT EXISTS idx_reading_added_at ON reading_list(added_at DESC);
            CREATE INDEX IF NOT EXISTS idx_group_tabs ON tab_group_tabs(group_id, position ASC);
            CREATE INDEX IF NOT EXISTS idx_site_permissions_origin ON site_permissions(origin);

            -- FTS5 Full-Text Search for Omnibox autocomplete
            CREATE VIRTUAL TABLE IF NOT EXISTS omnibox_fts USING fts5(
                title,
                url,
                item_type UNINDEXED,
                tokenize='unicode61 remove_diacritics 2'
            );

            CREATE TRIGGER IF NOT EXISTS trg_bookmarks_ai AFTER INSERT ON bookmarks BEGIN
                DELETE FROM omnibox_fts WHERE url = new.url AND item_type = 'bookmark';
                INSERT INTO omnibox_fts(title, url, item_type) VALUES (new.title, new.url, 'bookmark');
            END;

            CREATE TRIGGER IF NOT EXISTS trg_bookmarks_au AFTER UPDATE ON bookmarks BEGIN
                DELETE FROM omnibox_fts WHERE url = old.url AND item_type = 'bookmark';
                INSERT INTO omnibox_fts(title, url, item_type) VALUES (new.title, new.url, 'bookmark');
            END;

            CREATE TRIGGER IF NOT EXISTS trg_bookmarks_ad AFTER DELETE ON bookmarks BEGIN
                DELETE FROM omnibox_fts WHERE url = old.url AND item_type = 'bookmark';
            END;

            CREATE TRIGGER IF NOT EXISTS trg_history_ai AFTER INSERT ON history BEGIN
                DELETE FROM omnibox_fts WHERE url = new.url AND item_type = 'history';
                INSERT INTO omnibox_fts(title, url, item_type) VALUES (new.title, new.url, 'history');
            END;

            CREATE TRIGGER IF NOT EXISTS trg_history_au AFTER UPDATE ON history BEGIN
                DELETE FROM omnibox_fts WHERE url = old.url AND item_type = 'history';
                INSERT INTO omnibox_fts(title, url, item_type) VALUES (new.title, new.url, 'history');
            END;

            CREATE TRIGGER IF NOT EXISTS trg_history_ad AFTER DELETE ON history BEGIN
                DELETE FROM omnibox_fts WHERE url = old.url AND item_type = 'history';
            END;

            INSERT INTO omnibox_fts(title, url, item_type)
            SELECT title, url, 'bookmark' FROM bookmarks
            WHERE NOT EXISTS (SELECT 1 FROM omnibox_fts WHERE item_type = 'bookmark');

            INSERT INTO omnibox_fts(title, url, item_type)
            SELECT title, url, 'history' FROM history
            WHERE NOT EXISTS (SELECT 1 FROM omnibox_fts WHERE item_type = 'history');
            "#,
        )?;

        // Migration: ensure offline_path column exists in reading_list
        let _ = self
            .conn
            .execute("ALTER TABLE reading_list ADD COLUMN offline_path TEXT;", []);

        // Migration: ensure granular columns exist in protection_exceptions
        let _ = self.conn.execute(
            "ALTER TABLE protection_exceptions ADD COLUMN disable_adblock INTEGER NOT NULL DEFAULT 1;",
            [],
        );
        let _ = self.conn.execute(
            "ALTER TABLE protection_exceptions ADD COLUMN disable_fingerprint INTEGER NOT NULL DEFAULT 1;",
            [],
        );

        // Migration: canonicalize legacy favorites folder name
        let _ = self.conn.execute(
            "UPDATE bookmarks SET folder = ?1 WHERE folder = ?2;",
            params![FAVORITES_FOLDER, LEGACY_FAVORITES_FOLDER],
        );

        // Migration: purge any bookmarks with dangerous non-HTTP(S) schemes (e.g. javascript:, data:, file:)
        let _ = self.conn.execute(
            "DELETE FROM bookmarks WHERE url NOT LIKE 'http://%' AND url NOT LIKE 'https://%';",
            [],
        );

        Ok(())
    }

    /// Fills the favorites folder and default OAuth site exceptions once per database.
    /// `user_version` keeps defaults from reappearing after the user deletes them.
    pub fn seed_defaults_once(&self) -> Result<()> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == 0 {
            for (title, url) in DEFAULT_FAVORITES {
                self.add_bookmark(title, url, Some(FAVORITES_FOLDER))?;
            }
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO protection_exceptions (domain, created_at, disable_adblock, disable_fingerprint) VALUES ('accounts.google.com', strftime('%s', 'now'), 0, 1);",
                [],
            );
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO protection_exceptions (domain, created_at, disable_adblock, disable_fingerprint) VALUES ('appleid.apple.com', strftime('%s', 'now'), 0, 1);",
                [],
            );
            self.conn.execute_batch("PRAGMA user_version = 2;")?;
        } else if version == 1 {
            // One-time upgrade for v1 databases; subsequent launches will not re-insert deleted entries.
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO protection_exceptions (domain, created_at, disable_adblock, disable_fingerprint) VALUES ('accounts.google.com', strftime('%s', 'now'), 0, 1);",
                [],
            );
            let _ = self.conn.execute(
                "INSERT OR IGNORE INTO protection_exceptions (domain, created_at, disable_adblock, disable_fingerprint) VALUES ('appleid.apple.com', strftime('%s', 'now'), 0, 1);",
                [],
            );
            self.conn.execute_batch("PRAGMA user_version = 2;")?;
        }

        Ok(())
    }
}
