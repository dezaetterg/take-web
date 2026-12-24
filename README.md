<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

A GNU/Linux browser built with GTK4, Libadwaita, and WebKitGTK. Vertical tabs, engine-level tracker blocking, and local page translation.

[![Version](https://img.shields.io/badge/version-0.2.1--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

**English** | [Русский](README.ru.md)

</div>

## Motivation

TakeWeb is a native GTK4/Libadwaita browser for GNU/Linux with zero telemetry or cloud dependencies, vertical tab management, engine-level tracker blocking, offline Bergamot page translation, and lazy tab loading / hibernation to bound RAM across many open tabs (especially on integrated GPUs and constrained laptops). On proprietary NVIDIA drivers, WebKitGTK carries higher baseline VRAM/RAM overhead than Chromium, as shown in the benchmarks below.

**Status: Beta (`0.2.1-beta`).** Used daily, tested manually across five GNU/Linux setups:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint, Cinnamon on X11)
- Intel Core i5-5300U + Intel HD Graphics 5500, 16 GiB DDR3 RAM (Arch Linux, GNOME 51.1 on Wayland)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME on Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME on Wayland)
- NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM (PikaOS / Debian Sid, GNOME on Wayland)

Other hardware and compositor setups are untested. Expect bugs in site compatibility, GPU compositing, or memory usage on heavy web apps. Report issues with `RUST_LOG=info` logs using [the bug report template](.github/ISSUE_TEMPLATE/bug_report.md).

| Light theme | Dark theme |
| :---: | :---: |
| <img src="assets/screenshots/startpage_light.png" width="420" alt="Light theme"> | <img src="assets/screenshots/startpage_dark.png" width="420" alt="Dark theme"> |

## Features

**Tabs and Window Management**
- Vertical sidebar with collapsible tab groups, reading list, and bookmarks.
- Split View (`F3` or `Ctrl+\`): two sites side-by-side with separate navigation controls.
- Tab Overview (`Ctrl+Shift+O`, `Ctrl+Shift+E`, or `F10`): grid view of open normal and private tabs.
- Reader Mode (`F9`): strips images, ads, and tracking scripts, with light and dark themes.
- Web Inspector / DevTools (`F12` or `Ctrl+Shift+I`): available on web pages in release builds (blocked on internal `take://` pages and while the private session is locked).
- Web App Mode (`takeweb --app=<URL>`): opens a site in a standalone window without address bars and generates `.desktop` shortcuts.
- Media controls via MPRIS (`org.mpris.MediaPlayer2.takeweb`) for system trays and media keys.

| Tab Overview (`Ctrl+Shift+O` / `Ctrl+Shift+E` / `F10`) | Reader Mode (`F9`) |
| :---: | :---: |
| <img src="assets/screenshots/tab_overview.png" width="420" alt="Tab Overview"> | <img src="assets/screenshots/reader_mode.png" width="420" alt="Reader Mode"> |

**Privacy and Security**
- Ad and tracker blocking via split `adblock-rust` engines (bundled filter lists plus WebKit content filters). Settings provide four presets (`Basic`, `Balanced`, `Strict`, `Maximum` plus `Custom`), while Take Shield toggles adblock and anti-fingerprinting independently per site.
- Built-in anti-fingerprinting (`Balanced` by default, `Strict` optional): per-domain and per-session noise on Canvas and WebGL readbacks, `AudioContext` output masking, coarsened `Performance.prototype.now()`, WebIDL-aligned plugins and `MediaDeviceInfo` masking, native timezone in `Balanced` or `UTC` in `Strict`, `en-US` formatting alignment, Linux WebKit User-Agent alignment, isolated `Worker` / `SharedWorker` contexts, and font probe shielding.
- Hardened core and isolation: HTTPS-Only upgrades across navigation, redirects, forms, and subframes; isolated `takeweb-ipc` message world with per-session tokens and rate limits; display-isolated `take://` and allowlisted `take-bergamot://` schemes; `0700`/`0600` profile permissions; Private Mode (`Ctrl+Shift+P`) and `PrivateSessionGuard` (`Ctrl+Shift+L`) with background-threaded PBKDF2-HMAC-SHA256 locking and failed-attempt backoff.
- Per-site compatibility controls: a dismissible banner offers a one-click fingerprint exemption on `facebook.com`. Private windows use an ephemeral in-memory context with separate rotating session keys and RAM-only exemptions cleared on close.
- Automatic query parameter stripping: removes `utm_*`, `fbclid`, `gclid`, `gbraid`, `wbraid`, `yclid`, `ymclid`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_openstat`, and related click IDs on navigation and copy.
- Third-party cookies disabled by default; HTTP `Accept-Language`, `navigator.languages`, and search queries match the active UI language.
- No telemetry. Network requests occur only on user navigation, optional `adblock_auto_update` (disabled by default; when enabled in Settings, streamed with a 25 MB cap every 48 hours), manual update checks against GitHub Releases, and on-demand Bergamot model downloads.

**Local Translations**
- Page and selection translation runs locally in a WebWorker via Mozilla Bergamot (WASM). Text is not sent to external APIs. Language models download on demand to `~/.local/share/takeweb/models/bergamot/`.

**Memory Management**
- Lazy tab loading: background and restored tabs start as lightweight widgets without spawning `WebKitWebProcess` until selected.
- Tab discarding and LRU cap: inactive tabs drop their `WebView` while keeping serialized history, scroll offset, and media `currentTime`. Tabs with unsaved forms or active audio/video are spared. Default live tab cap scales with RAM (`4` on <=4 GiB, `6` on <=8 GiB, `8` on <=16 GiB, `10` on >16 GiB; capped at `4` with the proprietary NVIDIA driver; halved to `(cap / 2).max(3)` under low memory, or overridden via `TAKEWEB_MAX_LIVE_TABS`).
- Cross-origin `WebProcessCache` cleanup: monitors child `WebKitWebProcess` count and RSS via `/proc` off the UI thread and reaps orphaned cached processes via `takeweb-reap-idle` in `libtakeweb_web_extension.so`.
- Allocator and caches: uses `mimalloc` in the UI process, glibc `mallopt` tuning for child processes, 2 MB SQLite cache per connection, and a 500 MB LRU-pruned HTTP disk cache.

**Storage and Localization**
- Bookmarks and history stored in SQLite (WAL mode) with FTS5 omnibox search and asynchronous writes.
- Custom URLs for start page and search engine (`%s` placeholder).
- UI (including native GTK4 Settings) and internal pages (`take://start`, `take://trackers`, `take://welcome`) localized in English and Russian (`en` default fallback). Translation guide: [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Privacy Verification

Tested against EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (blocking tracking ads and invisible trackers, randomized fingerprint). This is a point-in-time test suite, not a security certification or formal audit.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="EFF Cover Your Tracks test result">
</p>

Detailed specifications are in [PRIVACY.md](PRIVACY.md), storage and process isolation in [ARCHITECTURE.md](ARCHITECTURE.md), and vulnerability reporting policy in [SECURITY.md](SECURITY.md). User profile data stays under `~/.local/share/takeweb/` outside the repository.

## Requirements

- GNU/Linux x86_64.
- **Wayland or X11.** Tested on GNOME (Wayland) with Intel HD Graphics 5500, AMD Radeon R7 360, NVIDIA RTX 3070 / RTX 4060, and on Linux Mint Cinnamon (X11) with Intel HD Graphics 4000. On NVIDIA proprietary drivers in Wayland sessions, TakeWeb defaults to native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` on GTK 4.16+ or `ngl` on GTK 4.14-4.15, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), with X11/XWayland compatibility fallback (`--x11` or `graphics_backend = x11`).
- GTK >= 4.12, Libadwaita >= 1.5, WebKitGTK 6.0 (>= 2.52), SQLite >= 3.40, GStreamer >= 1.22 (`good`, `bad`, `ugly`, `libav`). Prebuilt `.deb` packages and source builds require a distribution shipping `WebKitGTK >= 2.52`.
- Build dependencies: Rust 1.92+ and development headers for the libraries above.
- Bubblewrap (`bwrap`) for `WebKitWebProcess` sandboxing.

## Installation

Prebuilt `.deb`, `.rpm`, `.pkg.tar.zst`, `.flatpak`, and `.tar.gz` packages are published on [Releases](https://github.com/dezaetterg/take-web/releases).

```bash
# Debian Sid / Testing and APT distros with WebKitGTK >= 2.52
sudo apt install ./takeweb_0.2.1_amd64.deb

# Portable archive (requires system GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.2.1-linux-x86_64.tar.gz && cd takeweb-0.2.1-linux-x86_64 && ./bin/takeweb
```

Build and install from source (no root required):

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./install.sh
```

`install.sh` supports `-y` / `--yes` (non-interactive), `--wayland`, and `--x11` (persists backend preference in `~/.local/share/takeweb/browser.db`). It installs the release binary to `~/.local/bin/takeweb` and desktop assets to `~/.local/share/`. Uninstall with `./uninstall.sh` (add `--purge` to remove profile data and caches).

Distribution packages can be built with `scripts/build_dist.sh` after `cargo build --release --workspace` (outputs `.deb`, `.tar.gz`, Arch `PKGBUILD`, and RPM `.spec` into `dist/`).

## CLI Options

```text
takeweb [OPTIONS] [URL...]
```

| Option | Description |
| :--- | :--- |
| `-h`, `--help` | Show help message and exit |
| `-v`, `--version` | Print package version and exit |
| `-p`, `--private` | Open URLs directly in an ephemeral private window |
| `--new-window` | Open a new browser window |
| `--app=<URL>` | Run URL in standalone window without browser chrome |
| `--wayland` | Force native Wayland backend on Wayland sessions |
| `--x11` | Force X11 / XWayland compatibility backend |
| `--set-graphics-backend=<val>` | Save backend preference (`auto`, `wayland`, `x11`) to database |
| `--test-suite` | Launch built-in WebKitGTK compatibility check suite (debug builds only) |

## Architecture

TakeWeb separates work across three OS process tiers: the GTK4 UI process, the WebKit network process (DNS, TLS, 500 MB LRU disk cache, network content filtering), and sandboxed `WebKitWebProcess` workers under Bubblewrap. Internal `take://` and `take-bergamot://` handlers authenticate requests with per-session tokens. Full details are in [ARCHITECTURE.md](ARCHITECTURE.md).

## Testing and Benchmarks

Verification runs across three layers:
1. **CI and unit tests (`cargo test --workspace`):** 331 tests (`286` unit + `3` CLI integration in `takeweb`, `34` in `takeweb-privacy`, `8` in `takeweb-web-extension`) alongside `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`. See [PRIVACY.md](PRIVACY.md) and [BENCHMARKS.md](BENCHMARKS.md) for test coverage details.
2. **Engine integration checks:** `cargo run -- --test-suite` (debug builds only) verifies `backdrop-filter`, custom fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`; `scripts/verify_privacy.sh` runs JS syntax checks and `benchmarks/privacy_stress_audit.py` to verify anti-fingerprinting resistance (including Strict `UTC` isolation in Workers) in `Balanced`, `Strict`, and HTTP Worker/CSP modes.
3. **Process-tree memory and speed benchmarks:** [`benchmarks/benchmark.py`](benchmarks/benchmark.py) spawns TakeWeb, Google Chrome, and LibreWolf in isolated temporary profiles and sums `PSS` and `RSS` from `/proc/<pid>/smaps_rollup` across all child processes.

Measured on December 8, 2026 on an **Intel Core i5-5300U, Intel HD Graphics 5500 (Wayland, discrete GeForce 830M unused), 16 GiB RAM, Arch Linux / GNOME 51.1, WebKitGTK 2.54.4** against **LibreWolf 161.0.1-1** (`--offline` local fixtures, Chrome not installed). Memory figures are PSS for the whole process tree. [Laptop details](BENCHMARKS.md#2-intel-core-i5-5300u--hd-graphics-5500-laptop-benchmarks-arch-linux-gnome-511-wayland-webkitgtk-2544)

| Scenario | TakeWeb | LibreWolf |
| :--- | ---: | ---: |
| Cold start (about:blank, 5 s) | 261.5 MiB | 510.0 MiB |
| 1 local page (8 s) | 294.0 MiB | 529.4 MiB |
| 5 tabs, 1 loaded in TakeWeb and all 5 in LibreWolf | 302.8 MiB | 643.5 MiB |
| After cycling 5 tabs in TakeWeb (default / cap 4) vs LibreWolf all 5 | 548.0 / 451.1 MiB | 643.5 MiB |
| 10 tabs, 1 loaded in TakeWeb and all 10 in LibreWolf | 300.8 MiB | 709.0 MiB |
| After cycling 10 tabs in TakeWeb (default cap 8 / cap 4) vs LibreWolf all 10 | 712.3 / 471.2 MiB | 709.0 MiB |
| 10 tabs with accelerated hibernation timers | 867.2 → 267.9 MiB | — |
| Warm startup (local /ping) | 1217.1 ms | 3031.7 ms |

TakeWeb defaults to eight live tabs on 16 GiB Intel hardware and loads inactive tabs lazily; LibreWolf loads all tabs at launch.

**Experimental NVIDIA WebKitGTK (proprietary driver):** Measured on December 8, 2026 on an **RTX 4060, Ryzen 5 5600, 32 GiB RAM, PikaOS 4 / GNOME Wayland**. Memory figures are PSS for the whole browser process tree. [NVIDIA desktop details](BENCHMARKS.md#3-memory-on-the-rtx-4060-experimental-nvidia-wayland)

| Scenario | TakeWeb | Google Chrome |
| :--- | ---: | ---: |
| Cold start (about:blank, 5 s) | 595.4 MiB | 573.6 MiB |
| 1 local page (8 s) | 566.4 MiB | 595.8 MiB |
| 10 tabs, 1 loaded in TakeWeb and all 10 in Chrome | 565.4 MiB | 686.0 MiB |
| After cycling 10 tabs in TakeWeb (26 s), Chrome loads all 10 at launch (14 s) | 886.0 MiB | 686.0 MiB |
| 10 tabs with accelerated hibernation timers | 1924.6 → 566.6 MiB | — |
| Warm startup (local /ping) | 540.5 ms | 288.7 ms |

TakeWeb defaults to four live tabs on proprietary NVIDIA drivers (where WebKitGTK + DMA-BUF carries a higher per-process baseline than Chrome). The hibernation test temporarily raises the cap to ten.

## Environment Variables

Optional environment overrides for graphics debugging, memory limits, and testing:

| Variable | Values | Description |
| :--- | :--- | :--- |
| `TAKEWEB_GFX_TUNING` | `1` (default), `0` | Set `0` to disable automatic graphics environment tuning |
| `TAKEWEB_GDK_BACKEND` | `auto` (default), `wayland`, `x11` | Override GDK display backend |
| `TAKEWEB_GSK_RENDERER` | `ngl`, `gl`, `vulkan`, `cairo` | Override GTK4 scene renderer |
| `TAKEWEB_WEBKIT_DMABUF` | `on`, `off`, `shm` | Control DMA-BUF vs shared-memory texture transport |
| `TAKEWEB_FORCE_COMPOSITING_MODE` | `1`, `0` | Override WebKit forced compositing mode |
| `TAKEWEB_FORCE_VBLANK_TIMER` | `1`, `0` (default) | Enable monotonic VBlank compositor timer (`WEBKIT_FORCE_VBLANK_TIMER=1`) |
| `TAKEWEB_SOFTWARE_RENDERING` | `1`, `0` (default) | Force Cairo software rendering and disable DMA-BUF/compositing |
| `TAKEWEB_MAX_LIVE_TABS` | integer (`>=1`) | Override the automatic limit on live tabs |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | integer | Override idle grace seconds before LRU tab eviction |
| `TAKEWEB_SUSPEND_TIMEOUT_SECS` | integer | Override inactivity seconds before `MemoryManager` background suspend (`180` default, `60` under low memory / >6 background tabs) |
| `TAKEWEB_HIBERNATE_TIMEOUT_SECS` | integer | Override inactivity seconds before idle tab hibernation (`900` default, `300` under low memory / >6 background tabs) |
| `TAKEWEB_ENABLE_PAGE_CACHE` | `1`, `0` (default) | Enable WebKit in-memory Back/Forward PageCache |
| `TAKEWEB_FORCE_GRAPHICS_REEXEC` | `1`, `0` (default) | Opt into startup `exec()` re-apply when environment differs |
| `TAKEWEB_NVIDIA` | `1`, `0` | Override automatic NVIDIA driver detection |
| `TAKEWEB_GPU_VENDOR` | `0x10de`, `0x8086`, `0x1002` | Override active GPU vendor ID (NVIDIA, Intel, AMD) |
| `TAKEWEB_VAAPI_VENDOR` | `0x8086`, `0x1002` | Override GPU vendor ID for VA-API video decoding |
| `TAKEWEB_WEB_EXTENSION_DIR` | path | Prepend custom directory to search for `libtakeweb_web_extension.so` |
| `TAKEWEB_APP_ID` | string | Override D-Bus application ID (default `io.github.dezaetterg.TakeWeb`) |

## Known Limitations

- Browser extensions (WebExtensions API) are not supported.
- Widevine DRM protected playback is not supported.

## Development

```bash
cargo run --release
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo run -- --test-suite
python3 benchmarks/privacy_stress_audit.py
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development guidelines and [CHANGELOG.md](CHANGELOG.md) for release history.

## License

Licensed under GPL-3.0-or-later. Full text in [LICENSE](LICENSE). Third-party filter lists, translation assets, and dependency notices are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Author: [@dezaetterg](https://github.com/dezaetterg).
