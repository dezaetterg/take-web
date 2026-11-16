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
* Manages persistent browser state via an embedded SQLite database. Database writes and privacy hit counters are offloaded from the UI thread to the `AsyncDb` background thread over `std::sync::mpsc`, while hot UI lookups (bookmark URLs, domain zooms, tab group counts, auto-translate settings, and per-site shield exceptions) stay cached in memory. Precompiled `UserContentFilter` signatures are checked without parsing `default_rules.json` on cache hits, and favicon PNG encoding runs on a background thread.

### 1.2. Network Process (`WebKitNetworkProcess`)
Handles all protocol-level network operations separately from web document parsing:
* Manages DNS cache, TLS sessions, and HTTP disk cache.
* Enforces a hard limit of 500 MB on the HTTP disk cache with an asynchronous background LRU rotation worker.
* Executes compiled tracker- and ad-blocking bytecode rules (`WebKitUserContentFilterStore`). Network filtering occurs before response payloads reach the rendering pipeline.

### 1.3. Web Content Process (`WebKitWebProcess`)
Executes untrusted web code within a Bubblewrap (`bwrap`) Linux sandbox:
* Filesystem access is strictly restricted. The sandbox only exposes necessary system read paths (system fonts, icons, themes, DRI/OpenGL drivers).
* Direct navigation from remote websites to local `file://` URIs is rejected by the engine.
* Internal browser protocol requests (`take://*`) require a cryptographically secure session token, preventing spoofing of internal UI and settings pages by external scripts.

---

## 2. Memory Management and Resource Lifecycle

TakeWeb implements an aggressive resource scheduling model designed to keep RAM footprint low even during prolonged browsing sessions with dozens of open tabs.

### 2.1. Global Memory Allocator (`mimalloc`)
TakeWeb designates Microsoft's `mimalloc` as the global memory allocator (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`). In multi-threaded GUI runtimes that heavily interact with C libraries (GLib, GTK4, WebKitGTK), standard `glibc` malloc suffers from memory fragmentation and unbounded per-thread arena retention. `mimalloc` enforces strict page recycling and returns free memory to the operating system promptly.

### 2.2. Lazy Tab Loading UI and Instant State Preview
When multiple URLs are opened at startup, restored from a previous session, or opened in the background from external links, TakeWeb defers `WebView` allocation. The browser constructs a lightweight `BrowserTab::new_lazy` container:
* **Visual Status and Cached Favicons**: The tab immediately resolves cached site favicons via `FaviconManager::global().get_cached(&domain)` from local disk cache. If unavailable, it displays the fallback symbolic icon. A status indicator badge (`weather-few-clouds-symbolic`) and localized tooltip (`Sleeping tab`) clearly communicate dormant state without confusing the user.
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
To limit memory growth during multi-tab browsing while protecting active work, TakeWeb enforces an adaptive process cap in [`src/ui/window/tab_controller.rs`](src/ui/window/tab_controller.rs):
* **Adaptive Live Tab Limit:** If `TAKEWEB_MAX_LIVE_TABS` is unset, `calculate_max_live_tabs_for_ram` sets the cap to `4` (<=4 GiB), `6` (<=8 GiB), `8` (<=16 GiB), or `10` (>16 GiB), halved to `(cap / 2).max(3)` when `low_memory_mode` is active.
* **Form Protection Invariant (`has_dirty_form`):** Input in `input`, `textarea`, and `contenteditable` fields is tracked over `takeMedia` IPC. Tabs with unsaved text are spared from eviction unless host RAM is low.
* **Inactivity Grace Windows:** Idle thresholds scale by load: `5s` when an explicit cap is set or `total_live > max_live_tabs * 2`, `10s` under `low_memory_mode` or `total_live > max_live_tabs`, and `45s` otherwise (overridable via `TAKEWEB_MIN_INACTIVE_AGE_SECS`).
* **Navigation State Synchronization:** In-page navigations and redirects update `requested_url` via `connect_uri_notify` and `LoadEvent::Committed`, ensuring restored tabs return to the current URL rather than the initial start page.
* **Safety Invariant:** The active selected tab and tabs currently playing audio or video (`view.is_playing_audio()`) are protected from eviction.

### 2.5. On-Demand Script Injection, Caching, and `WebProcessCache` Relief
* **Lazy Script Evaluation:** Reader Mode (Readability) and Bergamot WASM scripts are evaluated via `evaluate_javascript` only when invoked; `LoadEvent::Finished` skips `detectPageLanguage()` unless translation has been injected on the tab.
* **SQLite & Disk Cache Limits:** SQLite uses `PRAGMA cache_size = -2000` (~2 MB per connection); the HTTP disk cache caps at 500 MB with background LRU pruning.
* **PageCache & Cross-Origin Eviction:** `enable_page_cache` defaults to `false` (opt in via `TAKEWEB_ENABLE_PAGE_CACHE=1`). Because WebKitGTK 2.52 enables `ProcessSwapOnCrossSiteNavigation`, cross-origin redirects can accumulate swapped processes inside `WebProcessCache`. A debounced check (`1.5s` delay, `3s` cooldown) measures child `WebKitWebProcess` count and RSS under `bwrap` and calls `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)` to clear stale cached processes without reloading active tabs.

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

Graphics subsystem configuration is finalized prior to GTK initialization in [`src/browser/performance.rs`](src/browser/performance.rs):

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
| `NvidiaProprietaryWaylandX11` | NVIDIA Proprietary driver on Wayland with XWayland | `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `__GL_SYNC_TO_VBLANK=0` |
| `NvidiaProprietaryPureWayland` | NVIDIA Proprietary driver on Wayland without XWayland | `__NV_DISABLE_EXPLICIT_SYNC=1`, `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` to prevent Wayland Protocol Error 71 crashes |
| `NvidiaProprietaryX11` | NVIDIA Proprietary driver on native X11 | `GSK_RENDERER=gl`, `WEBKIT_FORCE_DMABUF_RENDERER=1` |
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
* **NVIDIA Wayland Explicit Sync Mitigation**: On Wayland sessions using proprietary NVIDIA drivers, buffer synchronization via `linux-drm-syncobj-v1` can trigger `Protocol error: explicit sync is used, but no acquire point is set`. TakeWeb applies `__NV_DISABLE_EXPLICIT_SYNC=1` and `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` under pure Wayland, preventing compositor aborts.
* **Mutter Synchronization Bypass:** In hybrid Wayland sessions with XWayland available on NVIDIA proprietary drivers, TakeWeb routes the window through XWayland (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`) and disables client-side GL vblank blocking (`__GL_SYNC_TO_VBLANK=0`) to avoid ~20 FPS fence stuttering under Mutter.
* **Virtual Machine Buffer Allocation Workaround:** Accelerated VM graphics drivers (virgl, vmwgfx) fail during direct DMA-BUF export in WebKitGTK. TakeWeb sets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, retaining compositing through shared memory backing stores.
* **Low-Power ARM Threaded Bouncing Scrollbars:** Broadcom VideoCore drivers on Raspberry Pi can crash during threaded bouncing scroll calculation. Setting `WEBKIT_DISABLE_TBS=1` avoids the thread collision.

### 3.4. Rasterization Threads and Frame Limiting
* `WEBKIT_SKIA_CPU_PAINTING_THREADS`: scaled via `painting_threads_for(cpu_count)` (`1` on <=2 cores, `2` on <6, `3` on <12, `4` on >=12 cores).
* `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`: conservative single GPU upload thread to avoid EGL races on desktop GPUs (`0` under software rendering or NVIDIA pure Wayland without XWayland).
* `WEBKIT_LAYERS_TILE_SIZE=512`: 512px layer tile size when NVIDIA + X11/XWayland is active.
* `WEBKIT_DISABLE_FRAME_RATE_LIMIT`: disabled by default to avoid saturating GPU queues; set `TAKEWEB_DISABLE_FRAME_RATE_LIMIT=1` to disable WebKit's built-in frame rate limit.

---

## 4. Storage Subsystem

User data is stored locally in an embedded SQLite database:
* **Path:** `~/.local/share/takeweb/browser.db`.
* **Journal Mode:** WAL (Write-Ahead Logging), allowing concurrent reader connections without blocking write operations.
* **Synchronization:** `PRAGMA synchronous = NORMAL`, balancing durability against filesystem flush latency.
* **Full-Text Search:** Dedicated `omnibox_fts` virtual table using SQLite FTS5 with automated synchronization triggers for bookmarks and browsing history. Omnibox searches complete in low single-digit milliseconds without keeping history in memory.

---

## 5. Cookie Storage and Site Data Isolation

* **Physical Storage:** Cookies, `localStorage`, `IndexedDB`, and HSTS cache are isolated within `~/.local/share/takeweb/` (in `cookies.db`) via `WebKitWebsiteDataManager`.
* **Zero-Repo Isolation:** User data lives strictly under the standard XDG data directory, never inside the source repository. Database files, caches, and session dumps are excluded in `.gitignore`.
* **Private Browsing (RAM-Only):** Private tabs use an ephemeral context (`WebKitWebsiteDataManager(is_ephemeral = true)`). State resides entirely in memory and is discarded upon tab closure.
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
* **Built-in TakeWeb Icon Theme:** 63 symbolic SVG icons embedded directly into the binary and automatically unpacked/registered for GTK4, ensuring identical, crisp icons across any desktop environment or window manager (Hyprland, Sway, KDE Plasma, i3, XFCE, GNOME).
* **MPRIS D-Bus Integration:** Standard media controls registered at `org.mpris.MediaPlayer2.takeweb`, integrating with Waybar, KDE media widgets, and `playerctl`.
