use std::fs;
use std::io::Write;
use std::path::Path;

pub fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    set_private_dir_mode(path);
    Ok(())
}

/// Ensures `path` exists as a real directory (not a symlink), is owned by the
/// current effective UID on Unix, and has permissions `0700`.
pub fn ensure_owned_private_dir(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.file_type().is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "path is not a real directory",
                ));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path)?;
        }
        Err(e) => return Err(e),
    }

    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "path is not a real directory",
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        extern "C" {
            fn geteuid() -> u32;
        }
        let euid = unsafe { geteuid() };
        if meta.uid() != euid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "directory is not owned by the current user",
            ));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export");
    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut tmp_path = None;
    let mut file = None;
    for attempt in 0..32u32 {
        let candidate = parent.join(format!(".{file_name}.tmp-{pid}-{nonce}-{attempt}"));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(f) => {
                tmp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }

    let (tmp_path, mut file) = match (tmp_path, file) {
        (Some(p), Some(f)) => (p, f),
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not allocate unique temp file",
            ));
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

pub fn set_private_dir_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub fn set_private_file_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub fn available_disk_bytes(path: &Path) -> Option<u64> {
    use gtk4::gio::prelude::FileExt;
    let existing = path.ancestors().find(|p| p.exists())?;
    let file = gtk4::gio::File::for_path(existing);
    let info = file
        .query_filesystem_info("filesystem::free", gtk4::gio::Cancellable::NONE)
        .ok()?;
    if info.has_attribute("filesystem::free") {
        Some(info.attribute_uint64("filesystem::free"))
    } else {
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{
        available_disk_bytes, ensure_owned_private_dir, ensure_private_dir, set_private_file_mode,
        write_private_file_atomic,
    };
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn available_disk_bytes_reports_positive_space_for_temp_dir() {
        let non_existent = std::env::temp_dir().join("takeweb_nonexistent_subdir_check/nested");
        let bytes = available_disk_bytes(&non_existent);
        assert!(bytes.is_some_and(|b| b > 0));
    }

    #[test]
    fn private_dir_and_file_modes_are_restricted() {
        let base = std::env::temp_dir().join(format!("takeweb_fs_util_{}", std::process::id()));
        let nested = base.join("sub");
        let _ = std::fs::remove_dir_all(&base);

        ensure_private_dir(&nested).unwrap();
        let dir_mode = std::fs::metadata(&nested).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);

        let file = nested.join("secret.dat");
        std::fs::write(&file, b"ok").unwrap();
        set_private_file_mode(&file);
        let file_mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_owned_private_dir_rejects_symlinks_and_enforces_mode() {
        let base =
            std::env::temp_dir().join(format!("takeweb_fs_owned_dir_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("real");
        let link = base.join("link");

        ensure_owned_private_dir(&real).unwrap();
        let mode = std::fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);

        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(ensure_owned_private_dir(&link).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn write_private_file_atomic_creates_0600_file() {
        let base = std::env::temp_dir().join(format!("takeweb_fs_atomic_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        ensure_private_dir(&base).unwrap();
        let target = base.join("out.json");
        write_private_file_atomic(&target, br#"{"ok":true}"#).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), br#"{"ok":true}"#);
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&base);
    }
}
