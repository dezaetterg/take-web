# Contributing to TakeWeb

## Prerequisites

Make sure the system dependencies listed in [README.md](README.md#requirements) are installed (`rust` 1.92+, `gtk4`, `libadwaita`, `webkitgtk-6.0`, `sqlite3`, `gstreamer`, `bwrap`).

For localization changes, read [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Development Workflow

Build and run locally:
```bash
cargo build --workspace
cargo run --bin takeweb
```

When modifying `crates/takeweb-web-extension`, build the release or debug workspace so the `.so` extension matches the binary (`TAKEWEB_WEB_EXTENSION_DIR=target/debug` or `target/release`).

## Required Checks Before Opening a PR

All pull requests must pass the same checks enforced by CI (`.github/workflows/ci.yml`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Under headless or software-GL environments, run tests with:
```bash
env LIBGL_ALWAYS_SOFTWARE=1 MESA_LOADER_DRIVER_OVERRIDE=llvmpipe cargo test --workspace
```

If your changes touch anti-fingerprinting, adblocking, scheme handlers, or WebProcess behavior, also run the live WebKitGTK audit and verify `--test-suite`:
```bash
cargo build --release --workspace
target/release/takeweb --test-suite
python3 benchmarks/privacy_stress_audit.py
```

If you change shell scripts or locale files:
```bash
bash -n install.sh uninstall.sh scripts/build_dist.sh
cargo test --bin takeweb test_locale_json_parity
```

## Guidelines

- Keep changes scoped to the issue being fixed.
- Add unit tests for new Rust logic or privacy/security invariants, and add live probes to `benchmarks/privacy_stress_audit.py` when fixing anti-fingerprinting regressions.
- Avoid introducing `unsafe` outside FFI/env-initialization boundaries that require it, and document safety invariants clearly.
- Keep documentation free of marketing fluff, emojis, and non-ASCII dashes (`-` only).
