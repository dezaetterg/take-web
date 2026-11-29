use rusqlite::{Connection, Result};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FAVORITES_FOLDER: &str = "Favorites";
pub const LEGACY_FAVORITES_FOLDER: &str = "Избранное";

pub fn is_favorites_folder(name: &str) -> bool {
    name == FAVORITES_FOLDER
        || name == LEGACY_FAVORITES_FOLDER
        || name.eq_ignore_ascii_case("favorites")
}

pub struct BrowserDatabase {
    pub(crate) conn: Connection,
}

impl BrowserDatabase {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            let _ = std::fs::create_dir_all(parent);
            #[cfg(unix)]
            if parent.file_name().is_some_and(|n| n == "takeweb") {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
        let conn = Connection::open(path_ref)?;
        // WAL lets the background writer and UI-thread readers use separate connections
        // without blocking each other; NORMAL sync is crash-safe under WAL.
        // PRAGMA cache_size = -2000 limits SQLite memory cache to at most ~2 MB per connection.
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 3000;
            PRAGMA cache_size = -2000;
            PRAGMA temp_store = MEMORY;
            "#,
        )?;
        let db = Self { conn };
        db.init_schema()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path_ref, std::fs::Permissions::from_mode(0o600));
            let base = path_ref.to_string_lossy();
            for suffix in ["-wal", "-shm"] {
                let aux = std::path::PathBuf::from(format!("{base}{suffix}"));
                if aux.exists() {
                    let _ = std::fs::set_permissions(&aux, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
        Ok(db)
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA cache_size = -2000;")?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub(crate) fn now_ts() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    /// Runs `f` inside a single transaction (one fsync instead of one per statement).
    pub fn in_transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(value) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(value)
            }
            Err(err) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }
}

mod bookmarks;
mod history;
mod omnibox;
mod privacy_stats;
mod reading_list;
mod schema;
mod settings;
mod tab_groups;

#[cfg(test)]
mod tests;
