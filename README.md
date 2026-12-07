<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

A Linux browser built with GTK4, Libadwaita, and WebKitGTK. Vertical tabs, engine-level tracker blocking, and local page translation.

[![Version](https://img.shields.io/badge/version-0.1.2--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

**English** | [Русский](README.ru.md)

</div>

## Motivation

TakeWeb is built to keep RAM usage bounded across multiple open tabs without telemetry or cloud dependencies, using a native GTK4 interface and vertical tab management.

**Status: Beta (`0.1.2-beta`).** Used daily, tested manually across five Linux setups:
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
- No telemetry. Network requests occur only on user navigation, `adblock_auto_update` (enabled by default, streamed with a 25 MB cap every 48 hours; can be disabled in Settings), manual update checks against GitHub Releases, and on-demand Bergamot model downloads.

**Local Translations**
- Page and selection translation runs locally in a WebWorker via Mozilla Bergamot (WASM). Text is not sent to external APIs. Language models download on demand to `~/.local/share/takeweb/models/bergamot/`.

**Memory Management**
- Lazy tab loading: background and restored tabs start as lightweight widgets without spawning `WebKitWebProcess` until selected.
- Tab discarding and LRU cap: inactive tabs drop their `WebView` while keeping serialized history, scroll offset, and media `currentTime`. Tabs with unsaved forms or active audio/video are spared. Default live tab cap scales with RAM (`4` on <=4 GiB, `6` on <=8 GiB, `8` on <=16 GiB, `10` on >16 GiB; halved to `(cap / 2).max(3)` under low memory, or overridden via `TAKEWEB_MAX_LIVE_TABS`).
- Cross-origin `WebProcessCache` cleanup: monitors child `WebKitWebProcess` count and RSS via `/proc` off the UI thread and reaps orphaned cached processes via `takeweb-reap-idle` in `libtakeweb_web_extension.so`.
- Allocator and caches: uses `mimalloc` in the UI process, glibc `mallopt` tuning for child processes, 2 MB SQLite cache per connection, and a 500 MB LRU-pruned HTTP disk cache.

**Storage and Localization**
- Bookmarks and history stored in SQLite (WAL mode) with FTS5 omnibox search and asynchronous writes.
- Custom URLs for start page and search engine (`%s` placeholder).
- UI and internal pages (`take://start`, `take://settings`, `take://trackers`) localized in English and Russian (`en` default fallback). Translation guide: [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Privacy Verification

Tested against EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (blocking tracking ads and invisible trackers, randomized fingerprint). This is a point-in-time test suite, not a security certification or formal audit.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="EFF Cover Your Tracks test result">
</p>

Detailed specifications are in [PRIVACY.md](PRIVACY.md), storage and process isolation in [ARCHITECTURE.md](ARCHITECTURE.md), and vulnerability reporting policy in [SECURITY.md](SECURITY.md). User profile data stays under `~/.local/share/takeweb/` outside the repository.

## Requirements

- Linux x86_64.
- **Wayland or X11.** Tested on GNOME (Wayland) with Intel HD Graphics 5500, AMD Radeon R7 360, NVIDIA RTX 3070 / RTX 4060, and on Linux Mint Cinnamon (X11) with Intel HD Graphics 4000. On NVIDIA proprietary drivers in Wayland sessions, TakeWeb defaults to native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` on GTK 4.16+ or `ngl` on GTK 4.14-4.15, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), with X11/XWayland compatibility fallback (`--x11` or `graphics_backend = x11`).
- GTK >= 4.12, Libadwaita >= 1.5, WebKitGTK 6.0 (>= 2.52), SQLite >= 3.40, GStreamer >= 1.22 (`good`, `bad`, `ugly`, `libav`). Prebuilt `.deb` packages and source builds require a distribution shipping `WebKitGTK >= 2.52`.
- Build dependencies: Rust 1.92+ and development headers for the libraries above.
- Bubblewrap (`bwrap`) for `WebKitWebProcess` sandboxing.

## Installation

Prebuilt `.deb` and `.tar.gz` packages are published on [Releases](https://github.com/dezaetterg/take-web/releases).

```bash
# Debian Sid / Testing and APT distros with WebKitGTK >= 2.52
sudo apt install ./takeweb_0.1.2_amd64.deb

# Portable archive (requires system GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.1.2-linux-x86_64.tar.gz && cd takeweb-0.1.2-linux-x86_64 && ./bin/takeweb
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
| `--test-suite` | Launch built-in WebKitGTK compatibility check suite |

## Architecture

TakeWeb separates work across three OS process tiers: the GTK4 UI process, the WebKit network process (DNS, TLS, 500 MB LRU disk cache, network content filtering), and sandboxed `WebKitWebProcess` workers under Bubblewrap. Internal `take://` and `take-bergamot://` handlers authenticate requests with per-session tokens. Full details are in [ARCHITECTURE.md](ARCHITECTURE.md).

## Testing and Benchmarks

Verification runs across three layers:
1. **CI and unit tests (`cargo test --workspace`):** 221 unit tests (`190` in `takeweb`, `26` in `takeweb-privacy`, `5` in `takeweb-web-extension`) alongside `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`. See [PRIVACY.md](PRIVACY.md) and [BENCHMARKS.md](BENCHMARKS.md) for test coverage details.
2. **Engine integration checks:** `takeweb --test-suite` verifies `backdrop-filter`, custom fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`; `benchmarks/privacy_stress_audit.py` audits live anti-fingerprinting resistance in `Balanced`, `Strict`, and HTTP Worker/CSP modes.
3. **Process-tree memory and speed benchmarks:** [`benchmarks/benchmark.py`](benchmarks/benchmark.py) spawns TakeWeb and Google Chrome in isolated temporary profiles and sums `PSS` and `RSS` from `/proc/<pid>/smaps_rollup` across all child processes.

The comparison table below was recorded on the desktop setup (**NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM, PikaOS / GNOME Wayland**, `HEAD 1a01e41`, native Wayland `GDK_BACKEND=wayland`, `GSK_RENDERER=gl`). Tested pages: `about:blank`, `--offline` local HTML+Canvas fixtures (`http://127.0.0.1/fixture/0..9.html`, 60 DOM cards + `320x180` `<canvas>`), 8 local redirect origins (`127.0.0.1..8`), and the local `/ping` server (earlier live Wikipedia/Reddit stress runs are in Section 4 of [BENCHMARKS.md](BENCHMARKS.md)):

| Scenario | TakeWeb (`HEAD 1a01e41`) | Google Chrome |
| :--- | :--- | :--- |
| Cold Start (`about:blank`, 5s) | `615.0 MiB` PSS / `1059.7 MiB` RSS (`8` procs) | `583.4 MiB` PSS / `1936.4 MiB` RSS (`18` procs) |
| 1 Tab (`--offline` fixture, 8s) | `596.9 MiB` PSS / `1050.2 MiB` RSS (`8` procs) | `612.3 MiB` PSS / `1982.2 MiB` RSS (`18` procs) |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | `592.0 MiB` PSS / `1045.3 MiB` RSS (`8` procs) | `653.1 MiB` PSS / `2462.7 MiB` RSS (`22` procs, `5 Loaded`) |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | `602.1 MiB` PSS / `1055.3 MiB` RSS (`8` procs) | `705.7 MiB` PSS / `3041.5 MiB` RSS (`27` procs, `10 Loaded`) |
| 10 Tabs Cycled (`Default Limits` / `LRU Cap=4`, 26s) | `1222.4` / `907.4 MiB` PSS (`2785.8` / `2168.5 MiB` RSS) | `705.7 MiB` PSS (`10 Loaded`) |
| 10 Tabs Idle Hibernation (15s cycle + 22s wait) | `1958.2 -> 607.8 MiB` PSS (`-69.0%`, `62 -> 8` procs) | - |
| 8 Cross-Origin Redirects (`127.0.0.1..8`, 13s) | `609.2 MiB` PSS (`1156.1 MiB` RSS, `17` procs, `2` WebProc) | - |
| Warm Startup (`/ping` local server) | `536.6 ms` (Cold `2208.5 ms`) | `261.6 ms` (Cold `263.4 ms`) |

On proprietary NVIDIA Wayland (`EGL_PLATFORM=wayland`, `WEBKIT_FORCE_DMABUF_RENDERER=1`), `libnvidia-glcore` and driver EGL/GBM/DMA-BUF buffers establish a fixed ~`600 MiB` PSS baseline across Cold Start (`615.0 MiB`), 1 Tab (`596.9 MiB`), 5/10 Lazy Tabs (`592.0`/`602.1 MiB`, only `+5.2 MiB` for 9 lazy stubs), and post-hibernation (`607.8 MiB`), whereas Intel/Mesa on native Wayland (laptop table below) starts at `192.7 MiB` PSS. Note that the 5- and 10-tab lazy rows show TakeWeb's unloaded lazy stubs alongside Chrome's eagerly loaded tabs, whereas `10 Tabs Cycled` compares all 10 tabs after loading.

RAM-only benchmarks on the laptop setup (**Intel Core i5-5300U, Intel HD Graphics 5500 on native Wayland, discrete NVIDIA GeForce 830M unused, 16 GiB DDR3, Arch Linux, GNOME 51.1, WebKitGTK 2.54.3**, `HEAD 9c29f43`, `--mem-only --offline --no-chrome` and `--sleep-test`, Chrome not installed, startup speed not re-run). Tested pages: `about:blank`, `--offline` local HTML+Canvas fixtures (`http://127.0.0.1/fixture/0..9.html`, 60 DOM cards + `320x180` `<canvas>`), and 8 local redirect origins (`127.0.0.1..8`); no external live websites:

| Scenario | TakeWeb (`HEAD 9c29f43`) | Notes |
| :--- | :--- | :--- |
| Cold Start (`about:blank`, 5s) | `192.7 MiB` PSS / `340.3 MiB` RSS (`8` procs) | Before opening pages |
| 1 Tab (`--offline` fixture, 8s) | `292.0 MiB` PSS / `490.6 MiB` RSS (`8` procs) | `takeweb` + Network + `1` WebProc |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | `292.7 MiB` PSS / `490.9 MiB` RSS (`8` procs) | `1` active WebProc + `4` lazy stubs |
| 5 Tabs Cycled (`Default` / `LRU Cap=4`, 21s) | `554.8` / `449.1 MiB` PSS (`1308.6` / `1064.4 MiB` RSS) | `32` / `26` procs (`5` / `4` live WebProc) |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | `297.4 MiB` PSS / `496.1 MiB` RSS (`8` procs) | `1` active WebProc + `9` lazy stubs |
| 10 Tabs Cycled (`Default` / `LRU Cap=4`, 26s) | `711.9` / `480.3 MiB` PSS (`1888.1` / `1098.4 MiB` RSS) | `50` / `26` procs (`8` / `4` live WebProc) |
| 1 Tab Cross-Origin (8 local origins, 13s) | `346.4 MiB` PSS / `742.6 MiB` RSS (`20` procs) | `3` WebProc after `takeweb-reap-idle` |
| 10 Tabs Active (Pre-Sleep, 15s cycle) | `866.3 MiB` PSS / `2318.7 MiB` RSS (`62` procs) | Peak before idle hibernation |
| 10 Tabs Idle Hibernation (+22s wait) | `268.5 MiB` PSS (`-69.0%`) / `471.4 MiB` RSS (`-79.7%`, `8` procs) | All background tabs discarded |

Chrome starts faster, while TakeWeb keeps lower idle/single-tab PSS/RSS and sheds inactive tab memory through lazy stubs and discarding. Full tables and caveats are in [BENCHMARKS.md](BENCHMARKS.md).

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
| `TAKEWEB_MAX_LIVE_TABS` | integer (`>=1`) | Override automatic RAM-based LRU live tab cap |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | integer | Override idle grace seconds before LRU tab eviction |
| `TAKEWEB_SUSPEND_TIMEOUT_SECS` | integer | Override inactivity seconds before `MemoryManager` background suspend (`15` default) |
| `TAKEWEB_HIBERNATE_TIMEOUT_SECS` | integer | Override inactivity seconds before idle tab hibernation (`600` default) |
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
target/release/takeweb --test-suite
python3 benchmarks/privacy_stress_audit.py
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development guidelines and [CHANGELOG.md](CHANGELOG.md) for release history.

## License

Licensed under GPL-3.0-or-later. Full text in [LICENSE](LICENSE). Third-party filter lists, translation assets, and dependency notices are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Author: [@dezaetterg](https://github.com/dezaetterg).
