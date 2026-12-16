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

#[cfg(all(test, unix))]
mod tests {
    use super::{ensure_private_dir, set_private_file_mode};
    use std::os::unix::fs::PermissionsExt;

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
