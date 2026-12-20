use std::path::Path;
use std::process::Command;

#[test]
fn help_visibility_matches_build_profile() {
    let output = Command::new(env!("CARGO_BIN_EXE_takeweb"))
        .arg("--help")
        .output()
        .expect("run takeweb --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    if cfg!(debug_assertions) {
        assert!(
            stdout.contains("--test-suite"),
            "expected --test-suite in debug --help output"
        );
    } else {
        assert!(
            !stdout.contains("--test-suite"),
            "did not expect --test-suite in release --help output"
        );
    }
}

#[test]
fn test_suite_flag_exit_code_matches_build_profile() {
    let output = Command::new(env!("CARGO_BIN_EXE_takeweb"))
        .args(["--test-suite", "--set-graphics-backend=invalid"])
        .output()
        .expect("run takeweb --test-suite");
    let stderr = String::from_utf8_lossy(&output.stderr);
    if cfg!(not(debug_assertions)) {
        assert_eq!(output.status.code(), Some(2));
        assert!(
            stderr.contains("--test-suite is only available in debug builds"),
            "unexpected stderr: {stderr}"
        );
    } else {
        assert_ne!(
            output.status.code(),
            Some(2),
            "debug build must not reject --test-suite with exit 2"
        );
        assert_eq!(output.status.code(), Some(1));
    }
}

#[test]
fn release_binary_rejects_test_suite_with_exit_2() {
    let release_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/takeweb");
    if !release_bin.is_file() {
        eprintln!(
            "Skipping release binary check: {} not built",
            release_bin.display()
        );
        return;
    }
    let output = Command::new(&release_bin)
        .arg("--test-suite")
        .output()
        .expect("run release takeweb --test-suite");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--test-suite is only available in debug builds"),
        "unexpected stderr: {stderr}"
    );
}
