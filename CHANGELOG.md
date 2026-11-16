# Changelog

All notable changes to TakeWeb are documented in this file.

## [0.1.2-beta] (2026-11-16)

### Added
- **Ctrl + Scroll Zoom**: Adjust page zoom (`30%`–`300%`) per domain with cached lookups and off-thread `AsyncDb` persistence.
- **Update Checker**: Asynchronous GitHub Releases API check (`releases/latest`) on startup and from Settings, showing a native toast and download link without touching system packages.
- **Granular Take Shield & Compatibility Banner**: Independent per-site toggles for Content Blocker and Anti-Fingerprinting, temporary session-only exceptions in private windows, and a dismissible `facebook.com` compatibility banner.
- **Private Window Password Lock**: Lock/unlock private browsing sessions via `Ctrl+Shift+L` (`PrivateSessionGuard`).
- **Engine Smoke Suite (`--test-suite`)**: Isolated WebKitGTK check for `backdrop-filter`, custom fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`.
- **Beta Documentation & Reproducible Offline Benchmarks**: Updated `README*`, `BENCHMARKS*`, `PRIVACY*`, and `ARCHITECTURE*` with explicit beta status, multi-hardware test setups, and `benchmarks/benchmark.py --offline` methodology.

### Changed
- **Adaptive RAM & `WebProcessCache` Management**: Scaled default live tab cap (`4/6/8/10` by host RAM), added child `WebKitWebProcess` `/proc` accounting to memory-pressure checks, disabled `enable_page_cache` by default, and evicted stale cross-origin processes via `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)`.
- **Startup & UI-Thread Latency**: Removed mandatory startup `exec()` re-exec (kept opt-in via `TAKEWEB_FORCE_GRAPHICS_REEXEC=1`), switched to `mallopt` + in-process env setup before GTK init, avoided `serde_json` parsing on content-filter cache hits, moved favicon PNG encoding off the UI thread, cached SQLite hot reads in memory, coalesced `sync_chrome`, and skipped unnecessary `evaluate_javascript` calls on normal HTTP pages.
- **TLS 1.3 Key Exchange Speedup**: Explicitly listed `GROUP-X25519`, `GROUP-SECP256R1`, and `GROUP-SECP384R1` in GnuTLS priority (`-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA`) to avoid `HelloRetryRequest` (+1 RTT) latency on initial connections.
- **Anti-Fingerprinting Alignment & Modes**: Split `Balanced` (default) and `Strict` modes, aligned User-Agent/platform cleanly to native `X11; Linux x86_64` WebKit without `Version/60.5`, removed `navigator.deviceMemory` (`WebKit` parity), standardized WebGL info and `America/New_York` timezone, and moved font protection to `FontFaceSet.prototype.check` + strict whitelist in `Strict`.
- **Theme Cleanup**: Removed the incomplete Violet/purple theme option from Settings, locales, CSS, and window actions, keeping `System`, `Dark`, and `Light`.
- **Installer & Packaging**: Updated `install.sh` (automatic `rustup` when `rustc < 1.92`) and unified `.desktop` naming in packaging scripts.

### Fixed
- **Single-Tab Cross-Origin Process Bloat**: Fixed `WebProcessCache` retaining old cross-site renderers across redirect chains (seen on Facebook and multi-origin hops).
- **GTK4 CSS & Async Test Cleanup**: Fixed CSS syntax errors in `resources/css/browser.css` and added `gio::Cancellable` tracking to cancel pending `UserContentFilterStore` saves on reload or drop.
- **Initial Navigation PSON Crash & Locale Hardcoding**: Resolved startup process-swap URL races, preserved per-site exceptions across reloads, and moved hardcoded Russian strings from `settings.js` to `en.json` / `ru.json`.

## [0.1.1] (2026-11-05)

### Added
- Microsoft `mimalloc` global allocator integration.
- Lazy tab loading and initial true tab discarding with LRU live tab cap.
- Adaptive GPU/Wayland/XWayland hardware graphics profiling.

## [0.1.0] (2026-11-04)

### Added
- Initial public beta release of TakeWeb for Linux (GTK4, Libadwaita, WebKitGTK 6.0).
- Take Shield content blocker, offline Mozilla Bergamot WASM translation, Split View, Reader Mode, and Tab Overview.
