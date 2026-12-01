**English** | [Русский](ARCHITECTURE.ru.md)

# TakeWeb Architecture

This document describes the internal architecture, process isolation model, graphics pipeline, and resource management algorithms of TakeWeb.

## 1. Process Model and Privilege Separation

TakeWeb is built on top of WebKitGTK 6.0's multi-process architecture with strict privilege separation and isolated address spaces.

```
+------------------------------------------------------------------------+
|                      UI Process (takeweb)                             |
|  - GTK4 / Libadwaita main thread                                       |
|  - Window, tab, sidebar, and omnibox orchestration                    |
|  - MemoryManager resource scheduler                                    |
|  - Dedicated asynchronous database worker (AsyncDb)                   |
+------------------------------------------------------------------------+
         |                                           |
         | IPC (Unix Domain Sockets)                 | IPC (Unix Domain Sockets)
         v                                           v
+-----------------------------+       +----------------------------------+
|   WebKitNetworkProcess      |       |      WebKitWebProcess            |
|  - Network stack, TLS       |       |  (Sandboxed via Bubblewrap/bwrap)|
|  - HTTP disk cache (LRU)    |       |  - HTML / CSS layout engine      |
|  - Cookie and HSTS storage  |       |  - JavaScriptCore engine         |
|  - WebKit Content Filter    |       |  - Skia multi-threaded rasterizer|
+-----------------------------+       +----------------------------------+
```

### 1.1. UI Process (`takeweb`)
Acts as the central coordinator of the application:
* Renders all desktop chrome using GTK4 and Libadwaita.
* Routes user inputs, keyboard shortcuts, and events between tabs.
* Manages persistent browser state via an embedded SQLite database (`browser.db`). Telemetry, settings, zoom, and history writes are offloaded from the UI thread to `AsyncDb` over a bounded `sync_channel(4096)` (`try_send` for low-priority telemetry, non-starving absolute `next_flush_at` flush deadlines, and single per-transaction `prune_tracker_stats()`), while hot UI lookups (bookmark URLs, domain zooms, tab group counts, auto-translate settings, and per-site shield exceptions) stay cached in memory. Split `adblock-rust` compilation/loading runs completely off the GTK main thread with generation cancellation (`adblock_reload_gen`), `LoadEvent::Committed` scriptlets use `scriptlet_for_url()` directly, filter updates stream-download with a `25 MB` incremental cap (`adblock_updater.rs`), and favicon PNG encoding (`<= 256x256`, `<= 512 KB`) runs on a single lazy bounded worker thread (`sync_channel(64)`).

### 1.2. Network Process (`WebKitNetworkProcess`)
Handles all protocol-level network operations separately from web document parsing:
* Manages DNS cache, TLS sessions, and HTTP disk cache.
* Enforces a hard limit of 500 MB on the HTTP disk cache with an asynchronous background LRU rotation worker.
* Executes split `adblock-rust` network blocking (`engine-*-network.dat`, lazy-loaded on first active HTTP(S) request) and O(1)/16 KB-bounded URL cleaning inside `libtakeweb_web_extension.so` (`on_send_request`), plus fallback `WebKitUserContentFilterStore` rules when the extension is absent. System extension directories (`/usr/lib/takeweb/extensions`, `/usr/local/lib/takeweb/extensions`) are prioritized ahead of user-writable directories.

### 1.3. Web Content Process (`WebKitWebProcess`)
Executes untrusted web code within a Bubblewrap (`bwrap`) Linux sandbox:
* Filesystem access is strictly restricted, exposing only necessary system read paths (fonts, icons, themes, DRI/OpenGL drivers) while loading isolated `fontconfig` rules directly inside `libtakeweb_web_extension.so` via `FcConfigParseAndLoad`/`FcConfigSetCurrent` without mutating `FONTCONFIG_FILE` in the process environment. Timezone/locale overrides apply once at process initialization via `OnceLock`.
* Navigation from remote websites to local `file://` or internal `take://` URIs is blocked across main navigation, middle-click, context menu, and `window.open("")`, and file chooser requests verify that the caller `WebView` matches the currently active tab/split pane and mode while displaying the origin host in the dialog title.
* `take://` is registered display-isolated + local with `Cross-Origin-Resource-Policy: same-origin`; custom start-page wallpapers are decoded under strict file-size/magic/IHDR pixel-bomb bounds and served via `take://start/custom_wallpaper` (`0o600` on disk, rejected in ephemeral views) and `take://start/private_custom_wallpaper` (RAM-only, ephemeral-gated). `take-bergamot://` enforces exact `take://translator` host authorization, and `take://test-suite` requires `--test-suite`.
* All internal script message handlers (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) run exclusively in the isolated `takeweb-ipc` world with CSPRNG tokens, JSON byte caps, and per-second rate limits.

---

## 2. Memory Management and Resource Lifecycle

TakeWeb implements an aggressive resource scheduling model designed to keep RAM footprint low even during prolonged browsing sessions with dozens of open tabs.

### 2.1. Global Memory Allocator (`mimalloc`)
TakeWeb designates Microsoft's `mimalloc` as the global memory allocator (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`). In multi-threaded GUI runtimes that heavily interact with C libraries (GLib, GTK4, WebKitGTK), standard `glibc` malloc suffers from memory fragmentation and unbounded per-thread arena retention. `mimalloc` enforces strict page recycling and returns free memory to the operating system promptly.

### 2.2. Lazy Tab Loading UI and Instant State Preview
When multiple URLs are opened at startup, restored from a previous session, or opened in the background from external links, TakeWeb defers `WebView` allocation. The browser constructs a lightweight `BrowserTab::new_lazy` container:
* **Visual Status and Cached Favicons**: The tab immediately resolves cached site favicons via `FaviconManager::global().get_cached(&domain)` from local disk cache. If unavailable, it displays the fallback symbolic icon. A status indicator badge (`weather-clear-night-symbolic`) and localized tooltip (`Sleeping tab`) clearly communicate dormant state without confusing the user.
* **Zero Child Process Overhead**: Zero `WebKitWebProcess` or Bubblewrap sandbox instances are spawned, keeping child process memory footprint at 0 bytes until first activation.
* **On-Demand Wakeup**: When the user selects the tab, `restore_tab` activates the loading spinner, drops the sleeping indicator, creates the `WebView`, and initiates navigation.

### 2.3. Safe Tab Discarding (Deep Hibernation)
When a background tab exceeds its idle threshold or is evicted by the LRU process cap:
1. `view.session_state()` serializes the full navigation history stack, scroll coordinates, and form state into a compact GLib boxed `WebKitWebViewSessionState`.
2. Media playback timestamp (`currentTime`) is captured from the active `HTMLMediaElement`.
3. The `WebView` widget is removed from its parent GTK container and dropped.
4. WebKitGTK terminates the associated `WebKitWebProcess` child, releasing all JIT-compiled JavaScript, Skia texture buffers, and DOM trees.
5. Tab metadata and serialized state are stored in `DiscardedTabState`.
6. The tab displays its cached domain icon alongside the sleeping cloud indicator badge.
7. Upon user selection, `restore_tab` reinstantiates the `WebView`, calls `restore_session_state`, and navigates to `list.current_item()`, preserving Back and Forward navigation history, scroll position, and media timestamp.

### 2.4. LRU Process Cap, Dirty Form Protection, and Multitasking Safeguards
To limit memory growth during multi-tab browsing while protecting active work, TakeWeb enforces an adaptive process cap in [`src/ui/window/tab_controller/lifecycle.rs`](src/ui/window/tab_controller/lifecycle.rs):
* **Adaptive Live Tab Limit:** If `TAKEWEB_MAX_LIVE_TABS` is unset, `calculate_max_live_tabs_for_ram` sets the cap to `4` (<=4 GiB), `6` (<=8 GiB), `8` (<=16 GiB), or `10` (>16 GiB), halved to `(cap / 2).max(3)` when `low_memory_mode` is active.
* **Form Protection Invariant (`has_dirty_form`):** Input in `input`, `textarea`, and `contenteditable` fields is tracked over `takeMedia` IPC. Tabs with unsaved text are spared from eviction unless host RAM is low.
* **Inactivity Grace Windows:** Idle thresholds scale by load: `5s` when an explicit cap is set or `total_live > max_live_tabs * 2`, and `10s` otherwise (overridable via `TAKEWEB_MIN_INACTIVE_AGE_SECS`).
* **Navigation State Synchronization:** In-page navigations and redirects update `requested_url` via `connect_uri_notify` and `LoadEvent::Committed`, ensuring restored tabs return to the current URL rather than the initial start page.
* **Safety Invariant:** The active selected tab and tabs currently playing audio or video (`view.is_playing_audio()`) are protected from eviction.

### 2.5. On-Demand Script Injection, Caching, and `WebProcessCache` Relief
* **Lazy Script Evaluation & Bounded Tab State:** Reader Mode (Readability) and Bergamot WASM scripts evaluate via `evaluate_javascript` only when invoked (`translator.inflight_requests` uses composite `(tab_id, request_id)` keys capped at `256` entries and purges on tab close); `LoadEvent::Finished` skips `detectPageLanguage()` unless translation has been injected; per-tab `blocked_trackers` is O(1)-deduplicated and capped at `512` domains; `MemoryManager` applies a `60s` cooldown (`discard_cooldown_until`) when hibernation skips a protected tab.
* **SQLite Cache Limits:** SQLite uses `PRAGMA cache_size = -2000` (~2 MB per connection), with `AsyncDb` offloading writes off the GTK main thread.
* **PageCache & Cross-Origin Eviction:** `enable_page_cache` defaults to `false` (opt in via `TAKEWEB_ENABLE_PAGE_CACHE=1`). Because WebKitGTK 2.52+ enables `ProcessSwapOnCrossSiteNavigation`, cross-origin redirects can accumulate swapped processes inside `WebProcessCache`. A debounced check (`1.5s` delay/cooldown, guarded by `reclaim_inflight` and skipped whenever any tab/split view `is_loading()`) inspects descendant `WebKitWebProcess` count/RSS off the UI thread, scales the RSS budget with live views (including Split View and translator views, never evicting when `wp_count <= live_tabs`), and broadcasts `takeweb-reap-idle` to `libtakeweb_web_extension.so` so orphaned cached processes exit cleanly (`_exit(0)`) without unsafe C++ symbols or interrupting active/provisional navigations.

### 2.6. WebKit Memory Pressure Calibration
On startup, `detect_memory_pressure_plan` and `detect_web_process_memory_pressure_plan` inspect `/proc/meminfo` and apply thresholds to `NetworkSession` and `WebContext`:

| System RAM / State | Network Limit (cons / strict / kill) | WebProcess Limit (cons / strict / kill, 2s poll) |
| :--- | :--- | :--- |
| Up to 4 GiB or low RAM (`<15%` free) | `256 MB` (`0.35 / 0.55 / 0.85`) | `640 MB` (`0.32 / 0.52 / 0.88`) |
| 4 GiB to 8 GiB | `320 MB` (`0.40 / 0.60 / 0.88`) | `1024 MB` (`0.25 / 0.45 / 0.88`) |
| Over 8 GiB | `384 MB` (`0.45 / 0.65 / 0.90`) | `1536 MB` (`0.20 / 0.36 / 0.88`) |

Periodic polling in `MemoryManager` also flips `CacheModel` between `DocumentBrowser` and `DocumentViewer` when host free RAM `<15%` or descendant `WebKitWebProcess` count/RSS crosses the configured budget.

---

## 3. Graphics Pipeline and Hardware Profiles

Graphics subsystem configuration is finalized prior to GTK initialization in [`src/browser/performance/`](src/browser/performance/):

```text
[takeweb startup]
       |
       v
[GPU & Hardware Detection] ---> (Sysfs DRM inspection, active display, PRIME offload)
       |
       +---> Hardware Profile Classification (11 hardware profiles)
       |
       +---> Set env vars (GDK_BACKEND, GSK_RENDERER, DMA-BUF, VA-API, MALLOC_*)
       |     + glibc mallopt(M_TRIM_THRESHOLD=-1, 65536 / M_ARENA_MAX=-8, 2)
       |
       +---> Optional execve() re-exec only if TAKEWEB_FORCE_GRAPHICS_REEXEC is set
       |
       v
[Initialize GTK4 and WebKit]
```

### 3.1. Hardware Profile Matrix

TakeWeb inspects `/sys/class/drm/card*`, identifies kernel drivers, resolves active display outputs, and maps the system to one of 11 hardware profiles:

| Hardware Profile | Target Architecture / GPU | Applied Environment Configuration |
| :--- | :--- | :--- |
| `IntelModern` | Intel Iris Xe, ARC, Gen 12+ (`xe`, `i915`) | `WEBKIT_FORCE_DMABUF_RENDERER=1`, Skia GPU multi-threading enabled |
| `IntelLegacy` | Intel Gen 7 to 9 Haswell/Skylake (`i915`) | `LIBVA_DRIVER_NAME=i965`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` to prevent EGL context stalls |
| `AmdRadeon` | AMD Radeon RDNA/GCN (`amdgpu`, `radeon`) | `WEBKIT_FORCE_DMABUF_RENDERER=1`, native Wayland/X11 zero-copy DMA-BUF, `LIBVA_DRIVER_NAME=radeonsi` |
| `NvidiaProprietaryWayland` | NVIDIA Proprietary driver on Wayland (`auto` or `--wayland`) | `GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1` |
| `NvidiaProprietaryX11Compat` | NVIDIA Proprietary driver on X11 or XWayland (`--x11` / `graphics_backend=x11`) | `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=x11`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1` |
| `NvidiaNouveau` | NVIDIA open-source driver (`nouveau`) | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` preventing Mesa gallium buffer lockups |
| `ArmModern` | Modern ARM64, Apple Silicon Asahi (`asahi`, `panfrost`) | Native DMA-BUF zero-copy acceleration, adaptive Skia worker thread scaling |
| `ArmLowPower` | Raspberry Pi Broadcom VideoCore (`v3d`, `vc4`, `<=4` cores) | `WEBKIT_DISABLE_TBS=1` to avoid scrollbar race condition crashes, Skia CPU workers clamped to 2 |
| `VirtualMachineAccelerated` | QEMU/KVM virgl, VMware vmwgfx, VirtualBox vboxvideo | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` ensuring valid backing stores without host DRM buffer allocation failures |
| `SoftwareRendering` | llvmpipe, softpipe, headless, or `--disable-gpu` | `GSK_RENDERER=cairo`, `WEBKIT_DISABLE_COMPOSITING_MODE=1`, single thread to avoid 100% CPU lockups |

### 3.2. Hybrid Graphics (Optimus / PRIME) Resolution
On laptops with hybrid graphics (Intel or AMD integrated GPU + discrete NVIDIA GPU):
1. TakeWeb inspects `/sys/class/drm/card*-*/status` to identify which GPU is physically connected to active displays (`eDP-1`, `HDMI-A-1`).
2. If internal display runs on the integrated GPU, TakeWeb keeps native Wayland mode and delegates rendering to the iGPU, conserving battery power.
3. If PRIME offload flags (`DRI_PRIME=1`, `__NV_PRIME_RENDER_OFFLOAD=1`) are detected, TakeWeb automatically selects the discrete card.

### 3.3. Upstream WebKitGTK and Compositor Workarounds
* **NVIDIA Native Wayland Default & X11 Compatibility Fallback**: On Wayland sessions with proprietary NVIDIA drivers, `auto` and `--wayland` default to native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, overriding stale `EGL_PLATFORM=x11` to `wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_FORCE_COMPOSITING_MODE=1`), falling back automatically to X11/XWayland on X11-only sessions or when `--x11` / `graphics_backend=x11` compatibility mode is explicitly selected.
* **Virtual Machine Buffer Allocation Workaround:** Accelerated VM graphics drivers (virgl, vmwgfx) fail during direct DMA-BUF export in WebKitGTK. TakeWeb sets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, retaining compositing through shared memory backing stores.
* **Low-Power ARM Threaded Bouncing Scrollbars:** Broadcom VideoCore drivers on Raspberry Pi can crash during threaded bouncing scroll calculation. Setting `WEBKIT_DISABLE_TBS=1` avoids the thread collision.

### 3.4. Rasterization Threads and Frame Limiting
* `WEBKIT_SKIA_CPU_PAINTING_THREADS`: scaled via `painting_threads_for(cpu_count)` (`1` on <=2 cores, `2` on <6, `3` on <12, `4` on >=12 cores).
* `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`: conservative single GPU upload thread to avoid EGL races on desktop GPUs (`0` under software rendering).
* `WEBKIT_LAYERS_TILE_SIZE=512`: 512px layer tile size when NVIDIA + X11/XWayland is active.
* Public `WebKitSettings` features (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, plus `UseGiantTiles` gated on `is_hardware_compositing_active()` and `ForceCompositingMode` synced with `should_force_compositing_mode()`), paired with opt-in `TAKEWEB_FORCE_VBLANK_TIMER=1`: keep scrolling smooth without enabling deprecated global env vars.
* **Raw Document Dark Theme:** WebKitGTK's synthetic wrapper for `text/plain` and `*+json` receives lightweight dark styling from `takeweb-ipc` only after `main_resource` `mime_type` confirmation in Rust and resets cleanly on live dark→light toggles (including Split View).

---

## 4. Storage Subsystem

User data is stored locally in an embedded SQLite database under `~/.local/share/takeweb/` (`0700` directory permissions, `0600` on `browser.db`, `session.json`, and reading-list exports):
* **Path:** `~/.local/share/takeweb/browser.db`.
* **Journal Mode:** WAL (Write-Ahead Logging), allowing concurrent reader connections without blocking write operations.
* **Synchronization:** `PRAGMA synchronous = NORMAL`, balancing durability against filesystem flush latency.
* **Full-Text Search:** Dedicated `omnibox_fts` virtual table using SQLite FTS5 with automated synchronization triggers for bookmarks and browsing history. Omnibox searches complete in low single-digit milliseconds without keeping history in memory.

---

## 5. Cookie Storage and Site Data Isolation

* **Physical Storage:** Cookies, `localStorage`, `IndexedDB`, and HSTS cache are isolated within `~/.local/share/takeweb/` (`0700` / `0600`) via `WebKitWebsiteDataManager`.
* **Profile Directory Separation:** User data lives strictly under the standard XDG data directory (`~/.local/share/takeweb/`), separate from the source tree and excluded in `.gitignore`.
* **Private Browsing (RAM-Only & Unlinkable):** Private tabs use an ephemeral context (`WebKitWebsiteDataManager(is_ephemeral = true)`) with a separate rotating `private_session_secret` and `private_bridge_token`, zero leakage of private site exceptions to persistent WebProcesses, and `PrivateSessionGuard` lock protection (`600,000`-iteration PBKDF2-HMAC-SHA256 in release, exponential lockout after 3 wrong passwords, `write_volatile` zeroization, and explicit screen-locker D-Bus interfaces).
* **Tracker Blocking Policy:** The browser enforces `WebKitCookieAcceptPolicy::NoThirdParty` by default, mitigating cross-site tracking (Intelligent Tracking Prevention).

---

## 6. Offline Neural Translation (Bergamot WASM)

* **Zero-Cloud:** Translation runs 100% locally on the user's machine without transmitting text to external services (Google Translate, DeepL, Yandex).
* **WebWorker Architecture:** Page translation and selected text translation execute within an isolated WebWorker running the Mozilla Bergamot WASM neural engine.
* **Model Storage:** Translation model weights are downloaded on demand to `~/.local/share/takeweb/models/bergamot/` and served locally via the registered `take://models/` custom scheme.

---

## 7. Additional Subsystems

* **Reader Mode:** Custom DOM extraction engine removes ads, navigation menus, and trackers, formatting articles into clean typography with light/dark theme support.
* **Split View (`F3` / `Ctrl+\`):** Vector workspace division using `GtkPaned` with independent web processes and tab selection controls.
* **PWA / App Mode (`--app=<URL>`):** Runs web applications in standalone chromeless windows and generates desktop entries in `~/.local/share/applications/`.
* **Localization (i18n):** Embedded `en.json` and `ru.json` translation files with compile-time parity validation via unit tests and automatic system language detection.
* **Built-in TakeWeb Icon Theme:** 64 symbolic SVG icons embedded directly into the binary and unpacked/registered for GTK4, ensuring consistent icons across desktop environments and window managers (Hyprland, Sway, KDE Plasma, i3, XFCE, GNOME).
* **MPRIS D-Bus Integration:** Standard media controls registered at `org.mpris.MediaPlayer2.takeweb`, integrating with Waybar, KDE media widgets, and `playerctl`. Media state listeners enforce `e.isTrusted`, throttled updates, query/fragment-stripped URLs (`origin + pathname`), and direct `<video>`/`<audio>` element control without page-controlled globals.
