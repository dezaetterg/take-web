//! Session persistence and crash recovery for TakeWeb.
//!
//! Tracks open tabs, tab order, pinned states, and active tab groups, saving state
//! atomically to disk (`~/.config/takeweb/session.json`). If the browser terminates
//! abnormally (e.g. system crash, SIGKILL, power loss), the next launch detects
//! `clean_shutdown == false` and offers one-click session restoration.

use std::fs::{self};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub title: String,
    pub url: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub tabs: Vec<SavedTab>,
    pub selected_index: Option<usize>,
    pub active_group: Option<String>,
    pub clean_shutdown: bool,
    pub saved_at: u64,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            selected_index: None,
            active_group: None,
            clean_shutdown: true,
            saved_at: 0,
        }
    }
}

pub struct SessionManager;

impl SessionManager {
    /// Returns default path: `~/.config/takeweb/session.json`
    pub fn default_session_path() -> PathBuf {
        glib::user_config_dir().join("takeweb").join("session.json")
    }

    /// Loads session state from the given JSON file.
    /// Returns `Ok(None)` if the file does not exist or cannot be parsed.
    pub fn load_session(path: &Path) -> io::Result<Option<SessionState>> {
        if !path.exists() {
            return Ok(None);
        }

        let content = fs::read_to_string(path)?;
        match serde_json::from_str::<SessionState>(&content) {
            Ok(session) => Ok(Some(session)),
            Err(err) => {
                log::warn!("Failed to parse session at {}: {err}", path.display());
                quarantine_corrupt_session(path);
                Ok(None)
            }
        }
    }

    /// Atomically writes session state using a unique `.tmp` file and rename.
    pub fn save_session(path: &Path, session: &SessionState) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }

        static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            "{}.{}.{seq}.tmp",
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("session.json"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        let json = serde_json::to_string_pretty(session)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        let write_res = (|| -> io::Result<()> {
            #[cfg(unix)]
            let mut file = {
                use std::os::unix::fs::OpenOptionsExt;
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&tmp_path)?
            };
            #[cfg(not(unix))]
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
            }
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            fs::rename(&tmp_path, path)?;
            #[cfg(unix)]
            if let Some(parent) = path.parent() {
                if let Ok(dir) = fs::File::open(parent) {
                    let _ = dir.sync_all();
                }
            }
            Ok(())
        })();
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_res
    }

    /// Deletes the session file if present.
    #[cfg(test)]
    pub fn clear_session(path: &Path) -> io::Result<()> {
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

fn quarantine_corrupt_session(path: &Path) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("session.json");
    let dst = path.with_file_name(format!("{name}.corrupt-{ts}"));
    if fs::rename(path, &dst).is_ok() {
        crate::browser::fs_util::set_private_file_mode(&dst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_serialization_roundtrip() {
        let state = SessionState {
            tabs: vec![
                SavedTab {
                    title: "TakeWeb".into(),
                    url: "take://start".into(),
                    pinned: true,
                },
                SavedTab {
                    title: "DuckDuckGo".into(),
                    url: "https://duckduckgo.com".into(),
                    pinned: false,
                },
            ],
            selected_index: Some(1),
            active_group: Some("Work".into()),
            clean_shutdown: false,
            saved_at: 1700000000,
        };

        let json = serde_json::to_string(&state).expect("serialize");
        let deserialized: SessionState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(state, deserialized);
    }

    #[test]
    fn test_atomic_save_and_load() {
        let temp_dir =
            std::env::temp_dir().join(format!("take_session_test_{}", std::process::id()));
        let session_file = temp_dir.join("session.json");

        let state = SessionState {
            tabs: vec![SavedTab {
                title: "Test".into(),
                url: "https://example.com".into(),
                pinned: false,
            }],
            selected_index: Some(0),
            active_group: None,
            clean_shutdown: false,
            saved_at: 12345678,
        };

        SessionManager::save_session(&session_file, &state).expect("save session");
        assert!(session_file.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(&session_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            let dir_mode = fs::metadata(&temp_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
        }

        let loaded = SessionManager::load_session(&session_file)
            .expect("load session")
            .expect("session present");
        assert_eq!(loaded, state);

        SessionManager::clear_session(&session_file).expect("clear session");
        assert!(!session_file.exists());

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_corrupted_file_handling() {
        let temp_dir =
            std::env::temp_dir().join(format!("take_session_corrupt_{}", std::process::id()));
        let session_file = temp_dir.join("corrupt.json");
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        fs::write(&session_file, "{ invalid json content").expect("write invalid");

        let loaded = SessionManager::load_session(&session_file).expect("load session");
        assert!(loaded.is_none());
        assert!(!session_file.exists());
        let quarantined: Vec<_> = fs::read_dir(&temp_dir)
            .expect("read temp dir")
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("corrupt.json.corrupt-")
            })
            .collect();
        assert_eq!(quarantined.len(), 1);
        assert_eq!(
            fs::read_to_string(quarantined[0].path()).unwrap(),
            "{ invalid json content"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(quarantined[0].path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_missing_file_returns_none() {
        let missing = PathBuf::from("/non/existent/path/session.json");
        let loaded = SessionManager::load_session(&missing).expect("load missing");
        assert!(loaded.is_none());
    }
}
