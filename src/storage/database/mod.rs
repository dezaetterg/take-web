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
            for suffix in ["-wal", "-shm"] {
                let aux = aux_db_path(path_ref, suffix);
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
        let wal_size = std::fs::metadata(aux_db_path(db_path, "-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
        if let Some(avail) = crate::browser::fs_util::available_disk_bytes(&backup_dir) {
            let needed = required_backup_bytes(db_size.saturating_add(wal_size));
            if avail < needed {
                log::warn!(
                    "skipping database backup: free space {avail} bytes is below required {needed} bytes"
                );
                return Ok(false);
            }
        }

        let ts = Self::now_ts();
        let target = backup_dir.join(format!("{prefix}{ts}"));
        let tmp_target = backup_dir.join(format!("{prefix}{ts}.{}.tmp", std::process::id()));
        if tmp_target.exists() {
            let _ = std::fs::remove_file(&tmp_target);
        }
        let Some(tmp_str) = tmp_target.to_str() else {
            log::warn!("skipping database backup: non-UTF-8 backup path");
            return Ok(false);
        };
        if let Err(err) = self.conn.execute("VACUUM INTO ?1", params![tmp_str]) {
            let _ = std::fs::remove_file(&tmp_target);
            return Err(err);
        }
        crate::browser::fs_util::set_private_file_mode(&tmp_target);
        if let Err(err) = std::fs::rename(&tmp_target, &target) {
            let _ = std::fs::remove_file(&tmp_target);
            log::warn!("failed to finalize database backup: {err}");
            return Ok(false);
        }
        crate::browser::fs_util::set_private_file_mode(&target);

        let updated = list_backups(&backup_dir, &prefix);
        for (old_path, _) in updated.into_iter().skip(max_backups) {
            let _ = std::fs::remove_file(old_path);
        }
        Ok(true)
    }

    pub fn open_with_recovery(path: &Path) -> (Option<Self>, DbStartupOutcome) {
        if let Err(err) = Self::apply_pending_restore_if_present(path) {
            log::error!("failed to apply staged database restore: {err}");
        }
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

    pub fn purge_backups(db_path: &Path) -> usize {
        let mut removed = 0;
        for path in Self::list_available_backups(db_path) {
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub fn list_available_backups(db_path: &Path) -> Vec<PathBuf> {
        let Some(parent) = db_path.parent() else {
            return Vec::new();
        };
        let backup_dir = parent.join("backups");
        let stem = db_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("browser.db");
        let prefix = format!("{stem}.bak-");
        list_backups(&backup_dir, &prefix)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }

    pub fn pending_restore_path(db_path: &Path) -> PathBuf {
        aux_db_path(db_path, ".pending-restore")
    }

    pub fn stage_database_restore(
        db_path: &Path,
        backup_path: &Path,
    ) -> std::result::Result<PathBuf, String> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};
        static STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

        validate_takeweb_backup(backup_path)?;

        let parent = db_path
            .parent()
            .ok_or_else(|| "Invalid database path".to_string())?;
        crate::browser::fs_util::ensure_private_dir(parent)
            .map_err(|e| format!("Cannot prepare data directory: {e}"))?;

        let backup_size = std::fs::metadata(backup_path).map(|m| m.len()).unwrap_or(0);
        if let Some(avail) = crate::browser::fs_util::available_disk_bytes(parent) {
            let needed = required_backup_bytes(backup_size);
            if avail < needed {
                return Err(format!(
                    "Not enough free disk space ({avail} < {needed} bytes)"
                ));
            }
        }

        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = aux_db_path(
            db_path,
            &format!(".pending-restore.{}.{seq}.tmp", std::process::id()),
        );
        let pending = Self::pending_restore_path(db_path);
        let copy_res = (|| -> std::io::Result<()> {
            let mut src = std::fs::File::open(backup_path)?;
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut dst = opts.open(&tmp)?;
            std::io::copy(&mut src, &mut dst)?;
            dst.flush()?;
            dst.sync_all()?;
            std::fs::rename(&tmp, &pending)?;
            crate::browser::fs_util::set_private_file_mode(&pending);
            #[cfg(unix)]
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if let Err(err) = copy_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Failed to stage backup restore: {err}"));
        }
        Ok(pending)
    }

    pub fn apply_pending_restore_if_present(
        db_path: &Path,
    ) -> std::result::Result<Option<PathBuf>, String> {
        let pending = Self::pending_restore_path(db_path);
        if !pending.exists() {
            return Ok(None);
        }
        if let Err(err) = validate_takeweb_backup(&pending) {
            log::warn!("discarding invalid staged database restore: {err}");
            let _ = std::fs::remove_file(&pending);
            return Err(err);
        }
        let parent = db_path
            .parent()
            .ok_or_else(|| "Invalid database path".to_string())?;
        let ts = Self::now_ts();
        let safety_base = aux_db_path(db_path, &format!(".pre-restore-{ts}"));
        let safety_path = if db_path.exists() {
            for suffix in ["", "-wal", "-shm"] {
                let src = aux_db_path(db_path, suffix);
                if src.exists() {
                    let dst = aux_db_path(&safety_base, suffix);
                    std::fs::copy(&src, &dst)
                        .map_err(|e| format!("Failed to save pre-restore safety copy: {e}"))?;
                    crate::browser::fs_util::set_private_file_mode(&dst);
                }
            }
            safety_base
        } else {
            db_path.to_path_buf()
        };

        for suffix in ["-wal", "-shm"] {
            let aux = aux_db_path(db_path, suffix);
            if aux.exists() {
                let _ = std::fs::remove_file(aux);
            }
        }
        std::fs::rename(&pending, db_path)
            .map_err(|e| format!("Failed to apply staged restore: {e}"))?;
        crate::browser::fs_util::set_private_file_mode(db_path);
        #[cfg(unix)]
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(Some(safety_path))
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

fn aux_db_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn validate_takeweb_backup(backup_path: &Path) -> std::result::Result<(), String> {
    if !backup_path.is_file() {
        return Err("Backup file does not exist".to_string());
    }
    let check_conn =
        Connection::open_with_flags(backup_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("Invalid backup database: {e}"))?;
    let status: String = check_conn
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(|e| format!("Backup integrity check failed: {e}"))?;
    if !status.eq_ignore_ascii_case("ok") {
        return Err("Backup failed SQLite integrity check".to_string());
    }
    let user_version: i64 = check_conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| format!("Cannot read backup schema version: {e}"))?;
    if user_version < 1 {
        return Err("Selected SQLite file is not a TakeWeb backup".to_string());
    }
    for required_table in ["bookmarks", "history", "app_settings", "reading_list"] {
        let count: i64 = check_conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                params![required_table],
                |row| row.get(0),
            )
            .map_err(|e| format!("Cannot inspect backup schema: {e}"))?;
        if count == 0 {
            return Err(format!(
                "Backup is missing required table '{required_table}'"
            ));
        }
    }
    Ok(())
}

fn remove_db_files(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let p = aux_db_path(path, suffix);
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn quarantine_corrupt_db(path: &Path) {
    let ts = BrowserDatabase::now_ts();
    let corrupt_base = aux_db_path(path, &format!(".corrupt-{ts}"));
    for suffix in ["", "-wal", "-shm"] {
        let src = aux_db_path(path, suffix);
        if src.exists() {
            let dst = aux_db_path(&corrupt_base, suffix);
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
