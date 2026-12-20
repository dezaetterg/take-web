use std::fs;
use std::path::Path;

pub fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    set_private_dir_mode(path);
    Ok(())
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
    use super::{available_disk_bytes, ensure_private_dir, set_private_file_mode};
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
}
