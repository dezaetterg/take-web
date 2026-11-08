# Changelog

All notable changes to TakeWeb are documented in this file.

## [0.1.2] (2026-11-08)

### Added
- **Ctrl + Scroll Zoom**: Hold `Ctrl` and scroll the mouse wheel on any tab to adjust page zoom (`30%` to `300%`) with per-domain SQLite persistence and live menu synchronization.
- **Update Checker**: Asynchronous GitHub Releases API check (`releases/latest`) on startup and from Settings, displaying a native GTK toast notification and download link without modifying local package files.
- **Safe Tab Discarding & Sleeping Tab UI**: Full preservation of `WebKitWebViewSessionState` (back/forward history and scroll position), HTML5 media `currentTime` restoration, unsubmitted form input protection (`form_state` IPC guard), and sleeping cloud badge with cached domain favicons.
- **Privacy Documentation**: Detailed technical specifications in `PRIVACY.md` and `PRIVACY.ru.md`.

### Changed
- **TLS 1.3 Key Exchange Speedup**: Explicitly enabled `GROUP-X25519`, `GROUP-SECP256R1`, and `GROUP-SECP384R1` in GnuTLS priority string alongside `KX-ALL` to eliminate `HelloRetryRequest` (+1 RTT) latency on initial connections.
- **Rendering & Memory Balance**: Scaled `WEBKIT_SKIA_CPU_PAINTING_THREADS` dynamically (`4` threads on 6+ cores, `2` on lower-core CPUs), set `MIMALLOC_PURGE_DELAY=250`, and tuned memory monitor polling to `15s`.
- **Lightweight Anti-Fingerprinting**: Removed layout-thrashing DOM geometry (`offsetWidth`/`getBoundingClientRect`) and `CSSStyleDeclaration.fontFamily` property traps in favor of `document.fonts.check` filtering while retaining Canvas, WebGL, AudioContext, and `performance.now()` protections.
- **Debian 13 / Ubuntu Installer (`install.sh`)**: Removed outdated distribution `cargo`/`rustc` packages from `apt` and added automatic `rustup` installation when `rustc < 1.92`.

### Fixed
- **Initial Navigation PSON Crash**: Eliminated GPU/EGL context swap race during process-swap-on-navigation from `take://start` to external HTTPS sites, fixed `requested_url` overwrite race, and added automatic one-shot recovery for transient WebProcess terminations and socket drops.
- **Site Exceptions**: Preserved per-site shield exceptions across navigations and reloads.

## [0.1.1] (2026-11-05)

### Added
- Microsoft `mimalloc` global allocator integration.
- Lazy tab loading and initial true tab discarding with LRU live tab cap.
- Adaptive GPU/Wayland/XWayland hardware graphics profiling.

## [0.1.0] (2026-11-04)

### Added
- Initial public beta release of TakeWeb for Linux (GTK4, Libadwaita, WebKitGTK 6.0).
- Take Shield content blocker, offline Mozilla Bergamot WASM translation, Split View, Reader Mode, and Tab Overview.
