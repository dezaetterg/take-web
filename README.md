<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

A lightweight Linux browser built with GTK4, Libadwaita, and WebKitGTK. Vertical tabs, engine-level tracker blocking, and offline translations.

[![Version](https://img.shields.io/badge/version-0.1.2--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

**English** | [Русский](README.ru.md)

</div>

## Why I Built It

I wanted a browser that could handle a dozen tabs without chewing through all available RAM and without phoning home to telemetry endpoints. Other WebKit browsers for Linux were either unmaintained or missing basic features I use daily. TakeWeb fits my workflow: vertical tabs, minimal trust in sites, and native GTK4 controls.

**Status: Beta (`0.1.2-beta`).** I use it as a daily driver, and it has been tested manually across five Linux setups:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint, Cinnamon on X11)
- Intel Core i5-5300U + Intel HD Graphics 5500, 16 GiB DDR3 RAM (Arch Linux, GNOME 51.1 on Wayland)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME on Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME on Wayland)
- NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM (PikaOS / Debian Sid, GNOME on Wayland)

Wider hardware and distro combinations are still untested. Expect bugs in page compatibility, GPU/compositor behavior, or memory usage on heavy web apps, and report issues with `RUST_LOG=info` logs.

| Light theme | Dark theme |
| :---: | :---: |
| <img src="assets/screenshots/startpage_light.png" width="420" alt="Light theme"> | <img src="assets/screenshots/startpage_dark.png" width="420" alt="Dark theme"> |

## Features

**Tabs and Window Management**
- Vertical sidebar with collapsible tab groups, reading list, and bookmarks.
- Split View (`F3` or `Ctrl+\`): view two sites side-by-side with separate navigation controls.
- Tab Overview (`Ctrl+Shift+E`): visual overview grid of normal and private tabs.
- Reader Mode (`F9`): stripped of images, ads, and tracking scripts, with dark and light theme styles.
- Web App Mode: `takeweb --app=<URL>` opens sites in standalone windows without address bars and generates desktop shortcuts.
- Media controls via MPRIS (system tray and media keys).

| Tab Overview (`Ctrl+Shift+E`) | Reader Mode (`F9`) |
| :---: | :---: |
| <img src="assets/screenshots/tab_overview.png" width="420" alt="Tab Overview"> | <img src="assets/screenshots/reader_mode.png" width="420" alt="Reader Mode"> |

**Privacy and Security**
- Ad and tracker blocking via split `adblock-rust` engines (`~179k` bundled rules: lazy `network.dat` in `libtakeweb_web_extension.so` + off-thread `cosmetic.dat` in UI) and WebKit content filtering. Take Shield lists blocked trackers per site and lets you toggle adblock and anti-fingerprinting independently, while the `Work` profile explicitly disables blocking/anti-FP.
- Built-in anti-fingerprinting (`Balanced` by default, `Strict` optional): Canvas and WebGL readback noise seeded per domain and session (`OffscreenCanvas`, cross-realm `readPixels` & WebGL2 `PIXEL_PACK_BUFFER`, `1x1`/`4x4` bursts), `copyFromChannel`-safe AudioContext masking (including `getByteTimeDomainData`), coarsened `Performance.prototype.now()`, masked WebIDL `MediaDeviceInfo`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled`, native host timezone in `Balanced` or `UTC` in `Strict`, `en-US` `.toLocaleString()` alignment, Linux WebKit User-Agent alignment, prototype-hooked `Worker`/`SharedWorker` `DOMAIN_SEED` isolation (including `srcdoc`/`about:blank` and navigated iframes), and DOM-invalidated `MutationObserver`-silent `<style>` + `FontFaceSet.check` font shielding.
- Hardened core & isolation: HTTPS-Only upgrades across redirects, forms, JS navigations, subframes, and OAuth URLs; internal IPC isolated in the `takeweb-ipc` world with CSPRNG tokens and rate limits; display-isolated `take://` (`CORP: same-origin`, bounded custom wallpapers served separately for normal/ephemeral views) and host-verified `take-bergamot://`; profile files with `0700`/`0600` permissions; `PrivateSessionGuard` (`Ctrl+Shift+L`) using 600k-iteration PBKDF2 with exponential lockout and memory zeroization.
- Per-site compatibility controls: a dismissible banner offers a one-click fingerprint exemption for `facebook.com` if a session lags or fails checks; private windows use an ephemeral in-memory context with a separate rotating session secret and RAM-only exemptions that wipe on close.
- Automatic query parameter stripping: removes `utm_*`, `fbclid`, `gclid`, `gbraid`, `wbraid`, `yclid`, `ymclid`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, and `_openstat` (among others) in O(1) time on navigation and copy.
- Third-party cookies disabled by default; HTTP `Accept-Language`, `navigator.languages`, and search engine query parameters match your configured UI language.
- No built-in telemetry. Background network connections are limited to optional streaming 25 MB-capped AdBlock filter list updates (every 48 hours when enabled in settings), manual update checks against GitHub Releases, and on-demand Bergamot translation model downloads.

**Offline Translations**
- Page and selected text translations run locally using Mozilla Bergamot (WASM). Text is not sent to external translation APIs. Language models download on demand into `~/.local/share/takeweb/models/bergamot/`.

**Memory Management**
- Lazy Tab Loading: background and restored tabs start as lightweight widget stubs without spawning a `WebKitWebProcess` until selected.
- True Tab Discarding & Dynamic LRU Cap: inactive tabs drop their WebView while keeping serialized history, scroll offset, and media `currentTime`, and tabs with unsubmitted forms or active audio/video are spared. The live tab cap scales with RAM (`4` on <=4 GiB, `6` on <=8 GiB, `8` on <=16 GiB, `10` on >16 GiB, tightened to `(cap / 2).max(3)` under low memory, or overridden via `TAKEWEB_MAX_LIVE_TABS`).
- Cross-origin `WebProcessCache` eviction: monitors child `WebKitWebProcess` count/RSS via `/proc` off the UI thread and evicts stale cached processes via `takeweb-reap-idle` in `libtakeweb_web_extension.so` without affecting active tabs.
- Global Allocator & Caches: uses `mimalloc` in the UI process, glibc `mallopt` + env tuning for WebKit processes, SQLite cache clamped to 2 MB per connection, and a 500 MB LRU-pruned HTTP disk cache.

**Storage and Customization**
- Bookmarks and history stored in SQLite with WAL mode, FTS5 full-text search directly from the address bar, and asynchronous writes off the UI thread.
- Custom URLs for the start page and default search engine (use `%s` for search query interpolation).
- UI and internal pages (`take://start`, `take://settings`, `take://trackers`) localized in English and Russian. English is the default fallback. Community translation guide: [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Privacy Verification

Tested using EFF's [Cover Your Tracks](https://coveryourtracks.eff.org): blocking tracking ads and invisible trackers, with randomized fingerprint protection. Note that this is a single online test suite, not a formal security certification or independent audit.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="EFF Cover Your Tracks test result">
</p>

For full technical specifications on fingerprint masking, WebRTC leak mitigation, and TLS hardening, see [PRIVACY.md](PRIVACY.md). For storage details and cookie isolation mechanisms, see Section 5 of [ARCHITECTURE.md](ARCHITECTURE.md). In short: user profile data is saved under `~/.local/share/takeweb/`, completely isolated from the source repository, and excluded in `.gitignore`.

## Requirements

- Linux x86_64.
- **Wayland or X11.** Tested on GNOME (Wayland) across Intel HD Graphics 5500, AMD Radeon R7 360, and NVIDIA RTX 4060 / 3070, and on Linux Mint Cinnamon (X11) with Intel HD Graphics 4000. On NVIDIA proprietary drivers in Wayland sessions, TakeWeb defaults to native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), with an explicit X11/XWayland compatibility fallback (`--x11` or `graphics_backend = x11`). Pure X11 behavior can vary depending on compositor and GPU driver.
- GTK 4.12+, Libadwaita 1.5+, WebKitGTK 6.0 (2.52+), SQLite 3.40+, GStreamer 1.22+ (plugins good, bad, ugly, and libav for video decoding).
- Build requirements: Rust 1.92+ and header files for the libraries above.
- Bubblewrap (`bwrap`) for the sandboxed WebProcess.

## Installation

Prebuilt `.deb` and `tar.gz` packages are available on the [Releases](https://github.com/dezaetterg/take-web/releases) page.

```bash
# Debian / Ubuntu / Linux Mint / Pop!_OS
sudo apt install ./takeweb_0.1.2_amd64.deb

# Portable bundle (requires system GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.1.2-linux-x86_64.tar.gz && cd takeweb-0.1.2-linux-x86_64 && ./bin/takeweb
```

From source (no root required):

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./install.sh
```

`install.sh` builds the release binary, places it in `~/.local/bin/takeweb`, and installs icons and desktop entries under `~/.local/share/`. To uninstall, run `./uninstall.sh` (or `./uninstall.sh --purge` to also delete user data and cache).

Packages can be built with `scripts/build_dist.sh` after running `cargo build --release --workspace`. Generated artifacts in `dist/` include `.deb` (when `dpkg-deb` is available), portable tarball, Arch `PKGBUILD`, and RPM spec.

## Architecture

TakeWeb runs across three separate process tiers: the native GTK4 UI process, the WebKit network process (caching, content filters, TLS), and the isolated WebProcess running inside a Bubblewrap sandbox. Internal `take://` scheme handlers authenticate via a cryptographic session token so external web pages cannot spoof internal interfaces. Detailed specifications, diagrams, and benchmarks are in [ARCHITECTURE.md](ARCHITECTURE.md).

## Testing and Benchmarks

All tests on `0.1.2-beta` run in three layers:
1. **CI and unit tests (`cargo test --workspace`):** 214 Rust unit tests (`183` in `takeweb` + `26` in `takeweb-privacy` + `5` in `takeweb-web-extension`) check URL cleaning, tracker rules, split network/cosmetic `adblock-rust` engines, `takeweb-reap-idle` rules, GnuTLS cipher strings, anti-fingerprinting script flags, SQLite/FTS5 operations, non-starving async database writes, memory pressure heuristics, `/proc` parsers, `PrivateSessionGuard` lockout/zeroize, NVIDIA Wayland/X11 config, and `en.json`/`ru.json` key parity. CI also enforces `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
2. **Engine integration suite (`takeweb --test-suite`):** launches WebKitGTK in an isolated mode and checks `backdrop-filter`, custom fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`.
3. **Isolated process-tree benchmarks and stress tests:** [`benchmarks/benchmark.py`](benchmarks/benchmark.py) spawns TakeWeb and Google Chrome in clean temporary `XDG_*` / `--user-data-dir` directories and sums `PSS` (and `RSS`) directly from `/proc/<pid>/smaps_rollup` across all child processes (`takeweb`, `WebKitNetworkProcess`, `WebKitWebProcess`, `bwrap`, `xdg-dbus-proxy`). Alongside `--offline` local HTML/Canvas fixtures, we ran adversarial stress tests covering 8-hop cross-origin redirect chains, 15 cross-origin `<iframe>` embeds, rapid `title`/`history.replaceState` storms, and live sites (Wikipedia, Reddit) on the RTX 4060 PikaOS machine:

| Scenario | TakeWeb (`0.1.2-beta`) | Google Chrome |
| :--- | :--- | :--- |
| Cold Start (`about:blank`) | `384.5 MiB` PSS / `735.8 MiB` RSS (`8` procs) | `582.3 MiB` PSS / `1836.6 MiB` RSS (`17` procs) |
| 1 Tab (`--offline` fixture) | `512.8 MiB` PSS / `890.9 MiB` RSS (`8` procs) | `594.5 MiB` PSS / `1872.6 MiB` RSS (`17` procs) |
| 10 Tabs (`1 Active, 9 Lazy`) | `544.7 MiB` PSS / `934.6 MiB` RSS (`8` procs) | `697.8 MiB` PSS / `2943.0 MiB` RSS (10 Loaded, `26` procs) |
| 10 Tabs Cycled (`Default Limits` / `LRU Cap=4`) | `1052.2 MiB` / `812.0 MiB` PSS | `697.8 MiB` PSS (`10 Loaded`) |
| 10 Tabs Idle Hibernation (22s wait) | `1648.2 -> 796.5 MiB` PSS (`-51.7%`) | — |
| 8 Cross-Origin Redirects (1 Tab) | `526.3 MiB` PSS (`8` procs) | `615.0 MiB` PSS (`17` procs) |
| Wikipedia Linux / Reddit (9s live) | `651.0` / `534.5 MiB` PSS | `676.2` / `600.4 MiB` PSS |
| Warm Startup (`/ping` local server) | `583.6 ms` (Cold `1727.7 ms`) | `294.5 ms` (Cold `314.6 ms`) |

Chrome starts faster, while TakeWeb keeps lower idle/single-tab PSS/RSS and sheds background tab memory through lazy stubs and discarding. Full tables, hardware details (including Arch Linux / GNOME 51.1 / Wayland benchmarks on Intel Core i5-5300U + HD Graphics 5500 + 16 GiB DDR3), and caveats are in [BENCHMARKS.md](BENCHMARKS.md).

## Environment Variables

These variables are intended for performance tuning and graphics diagnostics.

| Variable | Values | Description |
| :--- | :--- | :--- |
| `TAKEWEB_GFX_TUNING` | `1` (default), `0` | Set `0` to disable automatic graphics driver workarounds |
| `TAKEWEB_GDK_BACKEND` | `x11`, `wayland` | Force a specific GDK display backend |
| `TAKEWEB_GSK_RENDERER` | `gl`, `vulkan`, `cairo` | Select the GTK4 scene renderer |
| `TAKEWEB_WEBKIT_DMABUF` | `on`, `off`, `shm` | Control DMA-BUF vs shared-memory texture transport |
| `TAKEWEB_FORCE_COMPOSITING_MODE` | `1`, `0` | Override WebKit forced compositing mode |
| `TAKEWEB_DISABLE_FRAME_RATE_LIMIT` | `1`, `0` (default) | Set `1` to disable WebKit's built-in frame rate limit |
| `TAKEWEB_MAX_LIVE_TABS` | integer (`>=1`) | Override automatic RAM-based LRU live tab cap |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | integer | Override idle grace seconds before LRU tab eviction |
| `TAKEWEB_ENABLE_PAGE_CACHE` | `1`, `0` (default) | Opt in to WebKit in-memory Back/Forward PageCache |
| `TAKEWEB_FORCE_GRAPHICS_REEXEC` | `1`, `0` (default) | Opt into legacy startup process `exec()` re-apply |
| `TAKEWEB_NVIDIA` | `1`, `0` | Override automatic NVIDIA GPU detection |
| `TAKEWEB_GPU_VENDOR` | `0x10de`, `0x8086`, `0x1002` | Manually specify GPU vendor ID (NVIDIA, Intel, AMD) |
| `TAKEWEB_VAAPI_VENDOR` | `0x8086`, `0x1002` | Specify GPU vendor for hardware video decoding (VA-API) |

## Development

```bash
cargo run --release
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
target/release/takeweb --test-suite
```

The GitHub Actions workflow runs formatting, `clippy -D warnings`, and the workspace unit tests (`214` total).

## License

Licensed under GPL-3.0-or-later. Full text in [LICENSE](LICENSE). Author: [@dezaetterg](https://github.com/dezaetterg).
