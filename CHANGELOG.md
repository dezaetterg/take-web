# Changelog

All notable changes to TakeWeb are documented in this file.

## [0.2.0-beta] - 2026-12-08

### Added
- Split `adblock-rust` filtering across `network.dat` (lazy-loaded inside `libtakeweb_web_extension.so`) and `cosmetic.dat` (compiled/loaded off the GTK main thread in the UI process), plus `scriptlet_for_url()` injection on `LoadEvent::Committed`.
- Safe cross-origin `WebProcessCache` cleanup (`takeweb-reap-idle`) via `libtakeweb_web_extension.so` weak references and child-side `_exit(0)`, scaled to live view count and skipped while pages are loading.
- Native Wayland backend default on NVIDIA proprietary Wayland sessions (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` on GTK 4.16+ or `ngl` on GTK 4.14-4.15, `EGL_PLATFORM=wayland`), with explicit X11/XWayland compatibility fallback via `--x11`, `--set-graphics-backend`, `install.sh`, and `take://settings`.
- CLI flags: `-h`/`--help`, `-v`/`--version`, `-p`/`--private`, `--new-window`, `--wayland`, `--x11`, `--set-graphics-backend=<auto|wayland|x11>`.
- Separate custom start-page wallpaper endpoints (`take://start/custom_wallpaper` with `0o600` disk permissions and RAM-only `take://start/private_custom_wallpaper`) with magic-byte, size, and pixel-bound validation.
- Dual light and dark CSS palette architecture across chrome, popovers, overlays, and raw `text/plain` / `*+json` views.
- Built-in bundled `adblock` filter list updates (`adblock_updater.rs`) with streaming 25 MB cap and 48-hour cooldown.
- Workspace `cargo test --workspace` coverage expanded to 245 tests plus `benchmarks/privacy_stress_audit.py` live WebKitGTK audit suite.
- Dedicated shortcuts for Web Inspector (`F12`, `Ctrl+Shift+I`), Private Mode (`Ctrl+Shift+P`), Private Session Lock (`Ctrl+Shift+L`), and Tab Overview (`Ctrl+Shift+O`, `Ctrl+Shift+E`, `F10`), plus a top-right `+` new-tab button in Tab Overview and clearer two-state sidebar toggle icons.
- Drag-and-drop reordering for Start Page favorites (1:1 Pointer Events clone ghost) and vertical sidebar tabs, groups, reading list items, and bookmarks.

### Changed
- Tightened WebProcess MemoryPressure plans (`768 / 1152 / 1792 MB`, `0.45 / 0.68 / 0.90`, `4s` poll) and `MemoryManager` RSS budgets.
- Removed deprecated `WEBKIT_DISABLE_FRAME_RATE_LIMIT` and `WEBKIT_LAYERS_TILE_SIZE`, switching scroll and compositing configuration to `WebKitSettings` features and opt-in `TAKEWEB_FORCE_VBLANK_TIMER=1`.
- Replaced Settings profile selection with four presets (`Basic`, `Balanced`, `Strict`, `Maximum` plus `Custom`) and removed the standalone `Work` profile.
- Moved `AsyncDb` queue handling to non-starving `next_flush_at` deadlines with bounded channels and consolidated tracker pruning.
- Hardened URL cleaner, domain list matching, and tracker classifier against 100 KB input DoS stalls with 16 KB caps and O(1) lookups.
- Updated `takeweb.desktop` to English defaults with `[ru]` localization, and added `pkg-config --atleast-version` checks (`GTK >= 4.12`, `Libadwaita >= 1.5`, `WebKitGTK >= 2.52`) to `install.sh`.
- Completed English i18n coverage across Settings search engine descriptions, downloads Save File dialog, translator byte units and selection button, Start Page wallpaper/reading-list strings, and Yandex display/monogram localization.

### Fixed
- Retained secondary `BrowserWindow` instances in a thread-local window registry with destroy cleanup, MPRIS active-window handoff, and session persistence guards so secondary, private, or `--app` windows cannot drop prematurely or overwrite the main session.
- Switched primary/secondary CLI dispatch to `ApplicationFlags::HANDLES_COMMAND_LINE` (`connect_command_line`) so `--private <url>` and `--new-window` forward into the running process instead of opening private links in normal windows.
- Enabled Web Inspector (`developer_extras`) for web views in release builds while isolating and closing DevTools on internal `take://` pages and locked private sessions.
- Enforced 500 MB LRU HTTP cache pruning strictly before `NetworkSession::new` in release builds while skipping symlinks safely.
- Offloaded 600k-iteration `PrivateSessionGuard` PBKDF2 key derivation and verification to background worker threads via `gio::spawn_blocking` using RustCrypto (`pbkdf2`, `sha2`, `subtle`, `zeroize`) with generation invalidation.
- Anti-fingerprinting isolation and WebIDL conformance across `plugins`, `mimeTypes`, `pdfViewerEnabled`, `MediaDeviceInfo.toJSON`, `RTCStatsReport` in `getStats()`, AudioContext `copyFromChannel` / `getByteTimeDomainData`, WebGL `readPixels` / PBO, tiny `<= 2x2` WebP Canvas exports, `Worker` / `SharedWorker` `DOMAIN_SEED` contexts, navigated `srcdoc` / `about:blank` / HTTP iframes, and Strict Font Shield DOM cache invalidation (`DOMTokenList`, `dataset`, `className`/`id`, `CSSStyleDeclaration.removeProperty`, `StyleSheet.disabled`).
- Security boundaries: isolated `takeweb-ipc` world with CSPRNG tokens and rate limits, `display_isolated` `take://` (`Cross-Origin-Resource-Policy: same-origin`), strict `take://translator` host check for `take-bergamot://`, HTTPS-Only enforcement on redirects/forms/OAuth/subframes, `PrivateSessionGuard` 600k-iteration release RustCrypto PBKDF2 UI screen-lock with lockout backoff and `zeroize` wiping, non-blocking `FONTCONFIG_FILE`-free font isolation with Noto CJK/Unicode fallbacks, and removal of `setenv`/`unsetenv` calls in `libtakeweb_web_extension.so`.
- UI regressions: Split View live dark/light theme synchronization, live tracker count routing by `page_id`, file chooser validation by active view/mode, banner hit-testing, and YouTube Shorts non-passive wheel scoping.
- UI & Settings fixes: enabled `custom_search_engine_url` and `custom_start_page_url` validation/persistence, replaced `window.prompt()` downloads folder selection with native `gtk4::FileDialog`, auto-hid the top `AdwTabBar` when the vertical sidebar is open, kept internal icons on `take://` tabs, fixed normal-session persistent cookies and OAuth `window.open()` popups, and moved HTTP cache pruning and adblock filter list writes off the GTK main thread.
- Packaging: bundled `libtakeweb_web_extension.so` and PNG icon sizes across `.deb`, tarball, Arch `PKGBUILD`, and RPM `.spec`; switched `.deb` release CI builds to Debian Sid; dropped AppImage target.

## [0.1.1] - 2026-11-05

### Added
- Global `mimalloc` allocator in UI process and `mallopt` heap tuning for WebKit processes.
- Lazy tab initialization (`BrowserTab::new_lazy`) avoiding `WebKitWebProcess` startup until tab selection.
- Idle tab discarding (`discard_tab` / `restore_tab`) preserving navigation history, scroll coordinates, and media timestamps with dirty-form and active-audio protection.

## [0.1.0] - 2026-11-04

### Added
- Initial release of TakeWeb built with Rust, GTK4, Libadwaita, WebKitGTK 6.0, SQLite FTS5, Bubblewrap sandboxing, Reader Mode, Split View, App Mode, MPRIS controls, local Mozilla Bergamot WASM translation, and initial anti-fingerprinting and adblocking.
