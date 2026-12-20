use rusqlite::{params, Connection, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const BACKUP_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

pub(crate) fn required_backup_bytes(db_size: u64) -> u64 {
    db_size.saturating_mul(2).saturating_add(16 * 1024 * 1024)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbStartupOutcome {
    Ok,
    RecoveredFromBackup,
    StartedFreshAfterCorruption,
    Unavailable,
}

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

    pub fn quick_check(&self) -> Result<bool> {
        let result: String = self
            .conn
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        Ok(result.eq_ignore_ascii_case("ok"))
    }

    pub fn backup_if_due(&self, db_path: &Path, max_backups: usize) -> Result<bool> {
        let Some(parent) = db_path.parent() else {
            return Ok(false);
        };
        let backup_dir = parent.join("backups");
        if let Err(err) = crate::browser::fs_util::ensure_private_dir(&backup_dir) {
            log::warn!(
                "cannot create database backup directory {}: {err}",
                backup_dir.display()
            );
            return Ok(false);
        }

        let stem = db_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("browser.db");
        let prefix = format!("{stem}.bak-");

        let existing = list_backups(&backup_dir, &prefix);
        if let Some((_, modified)) = existing.first() {
            if let Ok(elapsed) = modified.elapsed() {
                if elapsed < BACKUP_INTERVAL {
                    return Ok(false);
                }
            }
        }

        let db_size = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
        if let Some(avail) = crate::browser::fs_util::available_disk_bytes(&backup_dir) {
            let needed = required_backup_bytes(db_size);
            if avail < needed {
                log::warn!(
                    "skipping database backup: free space {avail} bytes is below required {needed} bytes"
                );
                return Ok(false);
            }
        }

        let ts = Self::now_ts();
        let target = backup_dir.join(format!("{prefix}{ts}"));
        if target.exists() {
            let _ = std::fs::remove_file(&target);
        }
        let target_str = target.to_string_lossy().into_owned();
        self.conn.execute("VACUUM INTO ?1", params![target_str])?;
        crate::browser::fs_util::set_private_file_mode(&target);

        let updated = list_backups(&backup_dir, &prefix);
        for (old_path, _) in updated.into_iter().skip(max_backups) {
            let _ = std::fs::remove_file(old_path);
        }
        Ok(true)
    }

    pub fn open_with_recovery(path: &Path) -> (Option<Self>, DbStartupOutcome) {
        let existed = path.exists();
        match Self::open(path) {
            Ok(db) => match db.quick_check() {
                Ok(true) => {
                    if let Err(err) = db.backup_if_due(path, 3) {
                        log::warn!("database backup failed: {err}");
                    }
                    return (Some(db), DbStartupOutcome::Ok);
                }
                Ok(false) => {
                    log::error!("database integrity check failed for {}", path.display());
                    drop(db);
                }
                Err(err) => {
                    log::error!("database quick_check error for {}: {err}", path.display());
                    drop(db);
                }
            },
            Err(err) => {
                log::error!("failed to open database {}: {err}", path.display());
            }
        }

        if !existed {
            return (None, DbStartupOutcome::Unavailable);
        }

        quarantine_corrupt_db(path);

        if let Some(parent) = path.parent() {
            let backup_dir = parent.join("backups");
            let stem = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("browser.db");
            let prefix = format!("{stem}.bak-");
            for (candidate, _) in list_backups(&backup_dir, &prefix) {
                remove_db_files(path);
                if std::fs::copy(&candidate, path).is_ok() {
                    crate::browser::fs_util::set_private_file_mode(path);
                    if let Ok(db) = Self::open(path) {
                        if db.quick_check().unwrap_or(false) {
                            log::warn!(
                                "restored database {} from backup {}",
                                path.display(),
                                candidate.display()
                            );
                            return (Some(db), DbStartupOutcome::RecoveredFromBackup);
                        }
                    }
                }
            }
            remove_db_files(path);
        }

        match Self::open(path) {
            Ok(db) => (Some(db), DbStartupOutcome::StartedFreshAfterCorruption),
            Err(err) => {
                log::error!(
                    "failed to recreate fresh database {}: {err}",
                    path.display()
                );
                (None, DbStartupOutcome::Unavailable)
            }
        }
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

fn list_backups(backup_dir: &Path, prefix: &str) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with(prefix) {
            continue;
        }
        let path = entry.path();
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        found.push((path, modified));
    }
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    found
}

fn remove_db_files(path: &Path) {
    let base = path.to_string_lossy();
    for suffix in ["", "-wal", "-shm"] {
        let p = PathBuf::from(format!("{base}{suffix}"));
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn quarantine_corrupt_db(path: &Path) {
    let ts = BrowserDatabase::now_ts();
    let stem = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("browser.db");
    let corrupt_base = path.with_file_name(format!("{stem}.corrupt-{ts}"));
    let base = path.to_string_lossy();
    let target_base = corrupt_base.to_string_lossy();
    for suffix in ["", "-wal", "-shm"] {
        let src = PathBuf::from(format!("{base}{suffix}"));
        if src.exists() {
            let dst = PathBuf::from(format!("{target_base}{suffix}"));
            if std::fs::rename(&src, &dst).is_ok() {
                crate::browser::fs_util::set_private_file_mode(&dst);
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
