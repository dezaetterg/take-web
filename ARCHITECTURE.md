**English** | [Русский](ARCHITECTURE.ru.md)

# TakeWeb Architecture

This document describes the process model, memory management, graphics configuration, storage subsystem, and auxiliary components of TakeWeb (`0.2.0-beta`).

## 1. Process Model and Privilege Separation

TakeWeb uses WebKitGTK 6.0's multi-process architecture with separate OS processes for UI, networking, and sandboxed web content.

```text
+------------------------------------------------------------------------+
|                      UI Process (takeweb)                              |
|  - GTK4 / Libadwaita main thread                                       |
|  - Window, tab, sidebar, and omnibox management                        |
|  - MemoryManager tab lifecycle controller                              |
|  - Asynchronous SQLite worker thread (AsyncDb)                         |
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
Acts as the coordinator of the browser:
* Renders windows, tabs, and popovers using GTK4 and Libadwaita.
* Routes user input, keyboard shortcuts, and tab events.
* Persists browser state in SQLite (`browser.db`). Telemetry, settings, zoom, and history writes offload from the GTK main thread to `AsyncDb` over a bounded `sync_channel(4096)` (with non-blocking `try_send` for low-priority tracker counts, bounded `next_flush_at` flush deadlines, and single per-transaction `prune_tracker_stats()`).
* Keeps hot UI lookups cached in memory (bookmark URLs, domain zoom levels, tab group counts, auto-translate settings, per-site shield exceptions).
* Compiles and reloads split `adblock-rust` engines off the GTK main thread using generation cancellation (`adblock_reload_gen`), invokes lightweight `scriptlet_for_url()` on `LoadEvent::Committed`, stream-downloads filter list updates under a 25 MB incremental cap (`adblock_updater.rs`), and encodes favicons (`<= 256x256`, `<= 512 KB`) on a single bounded worker thread (`sync_channel(64)`).

### 1.2. Network Process (`WebKitNetworkProcess`)
Handles network transport separately from document parsing:
* Manages DNS caching, TLS sessions, and HTTP disk cache.
* Caps the HTTP disk cache at 500 MB via symlink-safe startup LRU pruning before `NetworkSession` initialization.
* Runs split `adblock-rust` network blocking (`engine-*-network.dat`, lazy-loaded on first active HTTP/HTTPS request) and O(1), 16 KB-bounded URL query cleaning inside `libtakeweb_web_extension.so` (`on_send_request`), with `WebKitUserContentFilterStore` fallback when the extension is unavailable. Extension resolution checks `TAKEWEB_WEB_EXTENSION_DIR`, binary-adjacent / staged paths, `/usr/lib/takeweb/extensions`, `/usr/local/lib/takeweb/extensions`, and then `~/.local/share/takeweb/extensions` (so system `.deb` installs resolve `/usr/lib/takeweb/extensions` ahead of user data directories).

### 1.3. Web Content Process (`WebKitWebProcess`)
Executes untrusted web content inside a Bubblewrap (`bwrap`) Linux sandbox:
* Restricts filesystem access to required system read-only paths (fonts, icons, themes, DRI/OpenGL drivers). Inside `libtakeweb_web_extension.so`, isolated fontconfig rules load directly via `FcConfigParseAndLoad`/`FcConfigSetCurrent` without setting `FONTCONFIG_FILE` in the process environment, while timezone and locale overrides stay in JS/WebKit APIs rather than calling `setenv` inside a multithreaded `WebKitWebProcess`.
* Blocks navigation from remote pages to `file://` and `take://` across main-frame navigation, middle-click, context menu actions, and `window.open("")`. File chooser requests verify that the caller `WebView` matches the active tab or split pane and mode, and display the origin host in the dialog title.
* Registers `take://` as `display_isolated` + `local` with `Cross-Origin-Resource-Policy: same-origin`. Custom start-page wallpapers are decoded under strict size, magic-byte, and IHDR pixel bounds and served separately via `take://start/custom_wallpaper` (`0o600` on disk, rejected in ephemeral views) and `take://start/private_custom_wallpaper` (RAM-only, ephemeral-gated). `take-bergamot://` enforces exact `take://translator` host authorization, and `take://test-suite` is enabled only under `--test-suite` in debug builds.
* Isolates internal script message handlers (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) in the `takeweb-ipc` script world with CSPRNG tokens, payload caps, and rate limits.

---

## 2. Memory Management and Resource Lifecycle

TakeWeb limits RAM usage from background and idle tabs via lazy initialization, adaptive live-tab caps, and tab discarding.

### 2.1. Global Memory Allocator (`mimalloc`)
TakeWeb uses `mimalloc` as the UI process global allocator (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`). Compared to default `glibc` arenas under multi-threaded GLib/GTK4/WebKitGTK allocations, `mimalloc` reduces heap fragmentation and returns unused pages to the OS earlier.

### 2.2. Lazy Tab Loading
When multiple URLs open at startup, on session restore, or in the background, TakeWeb defers `WebView` allocation and creates a lightweight `BrowserTab::new_lazy` container:
* **Visual status and cached favicons:** Resolves cached domain favicons via `FaviconManager::global().get_cached(&domain)` from disk (falling back to a symbolic icon) and shows a sleeping indicator badge (`weather-clear-night-symbolic`, with `weather-few-clouds-symbolic` fallback) and tooltip.
* **No child process allocation:** No `WebKitWebProcess` or Bubblewrap sandbox is spawned until the user selects the tab.
* **On-demand activation:** When selected, `restore_tab` shows the loading spinner, clears the sleeping indicator, allocates the `WebView`, and starts navigation.

### 2.3. Tab Discarding
When a background tab exceeds its idle timeout or is evicted by the LRU cap:
1. `view.session_state()` serializes navigation history, scroll offset, and form state into `WebKitWebViewSessionState`.
2. Active `HTMLMediaElement` playback timestamp (`currentTime`) is recorded.
3. The `WebView` is removed from its GTK container and dropped (`discard_tab`).
4. WebKitGTK terminates the backing `WebKitWebProcess`, releasing DOM, JavaScript JIT, and Skia allocations.
5. Serialized state and metadata remain in `DiscardedTabState`, and the tab retains its cached favicon plus sleeping indicator.
6. Selecting the tab triggers `restore_tab`, which creates a new `WebView`, calls `restore_session_state`, and navigates back to `list.current_item()`.

### 2.4. LRU Process Cap and Eviction Guards
The adaptive live-tab controller in [`src/ui/window/tab_controller/lifecycle.rs`](src/ui/window/tab_controller/lifecycle.rs) enforces the following rules:
* **Adaptive live-tab limit:** Unless `TAKEWEB_MAX_LIVE_TABS` is set, the base cap is `4` (<=4 GiB), `6` (<=8 GiB), `8` (<=16 GiB), or `10` (>16 GiB). With the proprietary NVIDIA driver the base cap is at most `4`. Low memory mode reduces the automatic cap to `(cap / 2).max(3)`.
* **Dirty form protection (`has_dirty_form`):** Input in `input`, `textarea`, and `contenteditable` fields is reported over `takeMedia` IPC. Tabs with unsubmitted form data are skipped during normal eviction; when eviction skips a protected tab, `MemoryManager` applies a `60s` cooldown (`discard_cooldown_until`).
* **Inactivity thresholds:** Minimum idle age before eviction is `5s` with the NVIDIA cap, when an explicit cap is configured, or `total_live > max_live_tabs * 2`, and `10s` otherwise (overridable via `TAKEWEB_MIN_INACTIVE_AGE_SECS`). Background suspend and deep hibernate timers default to `180s` (`TAKEWEB_SUSPEND_TIMEOUT_SECS`, `60s` under low memory or >6 background tabs) and `900s` (`TAKEWEB_HIBERNATE_TIMEOUT_SECS`, `300s` under low memory or >6 background tabs).
* **Navigation URL sync:** In-page navigations and redirects update `requested_url` via `connect_uri_notify` and `LoadEvent::Committed` so restored tabs reopen the current URL rather than the initial URL.
* **Active and audio safeguards:** The currently selected tab and any tab playing audio (`view.is_playing_audio()`) are excluded from eviction.

### 2.5. On-Demand Scripts, Caches, and `WebProcessCache` Reclaim
* **On-demand scripts and bounded collections:** Reader Mode (`reader_mode.js`) and Bergamot WASM translation inject and evaluate via `evaluate_javascript` only on invocation (`translator.inflight_requests` uses composite `(tab_id, request_id)` keys capped at `256` entries and cleans up on tab close). `LoadEvent::Finished` skips `detectPageLanguage()` unless translation has been injected. Per-tab `blocked_trackers` deduplicates via `HashSet` and caps at `512` domains.
* **SQLite and HTTP caches:** SQLite sets `PRAGMA cache_size = -2000` (~2 MB per connection) with `AsyncDb` offloading writes; the HTTP disk cache enforces a 500 MB LRU cap.
* **PageCache and cross-origin eviction:** `enable_page_cache` defaults to `false` (enable with `TAKEWEB_ENABLE_PAGE_CACHE=1`). Because WebKitGTK 2.52+ enables `ProcessSwapOnCrossSiteNavigation`, cross-origin redirects can leave swapped processes idle inside `WebProcessCache`. A debounced off-thread check (`1.5s` delay/cooldown, guarded by `reclaim_inflight` and skipped while any tab or split view `is_loading()`) reads child `WebKitWebProcess` count and RSS from `/proc`, scales the RSS budget by live views (including Split View and translator views, never evicting when `wp_count <= live_tabs`), and broadcasts `takeweb-reap-idle` to `libtakeweb_web_extension.so` so unattached cached processes exit via `_exit(0)`.

### 2.6. WebKit Memory Pressure Calibration
At startup, `detect_memory_pressure_plan` and `detect_web_process_memory_pressure_plan` in [`src/browser/performance/memory.rs`](src/browser/performance/memory.rs) inspect `/proc/meminfo` and configure limits for `NetworkSession` and `WebContext` (4s poll interval):

| System RAM / State | NetworkSession Limit (cons / strict / kill) | WebKitWebProcess Limit (cons / strict / kill, 4s poll) |
| :--- | :--- | :--- |
| Up to 4 GiB or low RAM (`<15%` free) | `256 MB` (`0.35 / 0.55 / 0.85`) | `768 MB` (`0.45 / 0.68 / 0.90`) |
| 4 GiB to 8 GiB | `320 MB` (`0.40 / 0.60 / 0.88`) | `1152 MB` (`0.45 / 0.68 / 0.90`) |
| Over 8 GiB | `384 MB` (`0.45 / 0.65 / 0.90`) | `1792 MB` (`0.45 / 0.68 / 0.90`) |

Periodic checks in `MemoryManager` also switch `CacheModel` between `DocumentBrowser` and `DocumentViewer` when host free RAM drops below `15%` or descendant `WebKitWebProcess` count/RSS exceeds budget.

---

## 3. Graphics Pipeline and Hardware Profiles

Graphics configuration is computed prior to GTK initialization in [`src/browser/performance/`](src/browser/performance/):

```text
[takeweb startup]
       |
       v
[GPU & Session Detection] ---> (sysfs /sys/class/drm, connected outputs, PRIME env)
       |
       +---> HardwareProfile Classification (11 variants)
       |
       +---> Apply env vars (GDK_BACKEND, GSK_RENDERER, DMA-BUF, GStreamer, MALLOC_*)
       |     + glibc mallopt(M_TRIM_THRESHOLD=-1, 65536 / M_ARENA_MAX=-8, 2)
       |
       +---> Optional execve() re-exec only if TAKEWEB_FORCE_GRAPHICS_REEXEC is set
       |
       v
[Initialize GTK4 and WebKit]
```

### 3.1. Hardware Profile Classification
`classify_hardware_profile` in [`src/browser/performance/profile.rs`](src/browser/performance/profile.rs) maps `/sys/class/drm/card*`, kernel drivers, session type, and `DISPLAY`/`WAYLAND_DISPLAY` to one of 11 `HardwareProfile` variants, while [`src/browser/performance/gpu.rs`](src/browser/performance/gpu.rs) sets the startup environment variables:

| HardwareProfile Variant | Condition / Hardware | Effective Configuration in `gpu.rs` |
| :--- | :--- | :--- |
| `NvidiaProprietaryWaylandX11` | NVIDIA proprietary driver on Wayland with `DISPLAY` set | Defaults to native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` on GTK 4.16+ or `ngl` on 4.14-4.15, `EGL_PLATFORM=wayland`), or XWayland when `--x11` / `graphics_backend=x11` (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11`); sets `WEBKIT_FORCE_DMABUF_RENDERER=1`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1`, `WEBKIT_GST_DISABLE_GL_SINK=1`, disables `nv*dec` in `GST_PLUGIN_FEATURE_RANK`, `__GL_SHADER_DISK_CACHE=1` |
| `NvidiaProprietaryPureWayland` | NVIDIA proprietary driver on pure Wayland (no `DISPLAY`) | Native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` on GTK 4.16+ or `ngl` on 4.14-4.15, `EGL_PLATFORM=wayland`) plus the NVIDIA DMA-BUF, VBlank, compositing, shader disk cache, and GStreamer flags above |
| `NvidiaProprietaryX11` | NVIDIA proprietary driver on X11 session | `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11` (overrides stale `wayland`) plus the NVIDIA DMA-BUF, VBlank, compositing, shader disk cache, and GStreamer flags above |
| `NvidiaNouveau` | Open-source `nouveau` driver | Treated under `gpu.rs` hardware defaults (`WEBKIT_SKIA_GPU_PAINTING_THREADS=0` when active as NVIDIA without proprietary/selected override; VA-API boost skipped) |
| `IntelModern` | Intel Gen 11+, Iris Xe, Arc (`xe` or modern `i915` with high device ID) | Default GDK/GSK backend, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, VA-API codec prioritization (`GST_PLUGIN_FEATURE_RANK`) |
| `IntelLegacy` | Intel Gen 7-9 Haswell/Skylake (`i915` legacy IDs) | Default GDK/GSK backend, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, VA-API codec prioritization (`GST_PLUGIN_FEATURE_RANK`) |
| `AmdRadeon` | AMD Radeon (`amdgpu`, `radeon`) | Default GDK/GSK backend, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, VA-API codec prioritization (`GST_PLUGIN_FEATURE_RANK`) |
| `VirtualMachineAccelerated` | VM with `/dev/dri/renderD*` (`virtio_gpu`, `vmwgfx`, `vboxvideo`, `bochs-drm`, `qxl`, or hypervisor DMI/CPU) | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` |
| `SoftwareRendering` | `TAKEWEB_SOFTWARE_RENDERING=1`, `LIBGL_ALWAYS_SOFTWARE=1`, `GALLIUM_DRIVER=llvmpipe`/`softpipe`, or missing `/dev/dri/renderD*` | `GSK_RENDERER=cairo`, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, `WEBKIT_DISABLE_COMPOSITING_MODE=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=0` |
| `ArmLowPower` | ARM SBC (`v3d`, `vc4`, or `<=4` cores) | `WEBKIT_DISABLE_TBS=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` |
| `ArmModern` | Modern ARM64 (`asahi`, `panfrost`, `lima`, >4 cores) | `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, plus `WEBKIT_DISABLE_TBS=1` when `<=4` cores |

All hardware profiles also set `MALLOC_TRIM_THRESHOLD_=65536`, `MALLOC_ARENA_MAX=2` (paired with `mallopt` in `memory.rs`), and `WEBKIT_SKIA_CPU_PAINTING_THREADS` (`1..=4` via `painting_threads_for`). VA-API detection scans `/sys/class/drm` for Intel (`0x8086`) or AMD (`0x1002`) GPUs independently of discrete NVIDIA cards so `GST_PLUGIN_FEATURE_RANK` prioritizes `vah264dec`, `vaapih264dec`, `vavp9dec`, `vaapivp9dec`, `vaav1dec`, and `vaapidecodebin`.

### 3.2. Hybrid Graphics (Optimus / PRIME)
On laptops with Intel or AMD integrated graphics plus a discrete NVIDIA GPU:
1. `scan_all_gpus` checks `/sys/class/drm/card*-*/status` for physically connected displays (`eDP-1`, `HDMI-A-1`).
2. When the connected boot VGA display runs on the iGPU, `resolve_active_gpu` selects the iGPU unless PRIME offload variables (`__NV_PRIME_RENDER_OFFLOAD=1`, `__GLX_VENDOR_LIBRARY_NAME=nvidia`, `DRI_PRIME=1`) or `TAKEWEB_NVIDIA=1` / `TAKEWEB_GPU_VENDOR` are set.

### 3.3. Compositor and WebKitGTK Workarounds
* **NVIDIA Wayland default and X11 fallback:** On Wayland sessions with proprietary NVIDIA drivers, `auto` and `--wayland` select native Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_FORCE_COMPOSITING_MODE=1`), while `--x11` or `graphics_backend=x11` (and X11-only sessions) select X11/XWayland compatibility (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11`).
* **VM backing store stability:** Virtualized GPUs (`virgl`, `vmwgfx`, `vboxvideo`) use `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` to avoid DMA-BUF export failures.
* **Low-power ARM scrolling:** Systems with ARM architectures and `<=4` CPU cores set `WEBKIT_DISABLE_TBS=1` to avoid threaded bouncing-scrollbar races.

### 3.4. Rasterization Threads, `WebKitSettings`, and Raw-Document Dark Theme
* `WEBKIT_SKIA_CPU_PAINTING_THREADS`: `1` (<=2 cores), `2` (<6), `3` (<12), `4` (>=12 cores).
* `WEBKIT_SKIA_GPU_PAINTING_THREADS`: `1` on hardware GPUs (`0` on software rendering or fallback NVIDIA without active Wayland/X11 branch).
* `WebKitSettings` features: enables `AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, `UseGiantTiles` (when `is_hardware_compositing_active()` is true), and `ForceCompositingMode` (when `should_force_compositing_mode()` is true), paired with opt-in `TAKEWEB_FORCE_VBLANK_TIMER=1`.
* **Raw document dark theme:** Dark CSS styling for WebKitGTK's synthetic wrapper on `text/plain` and `*+json` responses applies from `takeweb-ipc` only after `main_resource` `mime_type` verification in Rust and clears on live `dark -> light` switches (including Split View).

---

## 4. Storage Subsystem

User data is stored locally in SQLite under `~/.local/share/takeweb/` (`0700` directory permissions, `0600` on `browser.db`, `session.json`, and reading-list exports):
* **Database path:** `~/.local/share/takeweb/browser.db`.
* **Journal mode:** WAL (`Write-Ahead Logging`) allowing concurrent reads without blocking background writes.
* **Synchronization:** `PRAGMA synchronous = NORMAL`.
* **Full-text search:** `omnibox_fts` SQLite FTS5 virtual table kept in sync via database triggers for bookmarks and history.

---

## 5. Cookie Storage and Site Data Isolation

* **Persistent storage:** Cookies, `localStorage`, `IndexedDB`, and HSTS state live in `~/.local/share/takeweb/` (`0700` / `0600`) managed by `WebKitWebsiteDataManager`.
* **Separation from source tree:** Profile data resides strictly in standard XDG data directories (`~/.local/share/takeweb/`), separate from the repository working tree and excluded by `.gitignore`.
* **Private browsing isolation:** Private windows use an ephemeral context (`WebKitWebsiteDataManager(is_ephemeral = true)`) with separate rotating `private_session_secret` and `private_bridge_token`, RAM-only domain exceptions, and `PrivateSessionGuard` (an in-memory UI screen-lock using `600,000`-iteration RustCrypto PBKDF2-HMAC-SHA256 in release builds, exponential backoff after 3 failed attempts, `zeroize` secret wiping, and D-Bus screen-locker interfaces; does not encrypt `WebKitWebProcess` RAM).
* **Third-party cookie policy:** Enforces `WebKitCookieAcceptPolicy::NoThirdParty` with WebKit ITP enabled by default.

---

## 6. Local Translation (Bergamot WASM)

* **Local execution:** Page and selection translations run locally inside an isolated WebWorker using Mozilla Bergamot compiled to WASM. No document text leaves the machine.
* **Model storage and scheme serving:** Language model weights download on demand into `~/.local/share/takeweb/models/bergamot/` and are served to `take://translator` via the allowlisted `take-bergamot://models/<pair>/<file>` and `take-bergamot://wasm/<file>` scheme handler ([`src/browser/scheme_handler.rs`](src/browser/scheme_handler.rs)).

---

## 7. Additional Subsystems

* **Reader Mode:** DOM extraction script (`reader_mode.js`) strips ads, menus, and tracking scripts, rendering clean typography with light and dark theme styles.
* **Split View (`F3` / `Ctrl+\`):** Side-by-side workspace split using `GtkPaned` with independent `WebView` instances and tab pickers.
* **App Mode (`--app=<URL>`):** Standalone chromeless window mode with `.desktop` launcher generation in `~/.local/share/applications/`.
* **Localization (`i18n`):** Embedded `en.json` and `ru.json` translation maps validated for key parity by unit tests, with `en` fallback and system locale detection.
* **Bundled Icon Theme:** 64 symbolic SVG icons compiled into the binary and registered with GTK4 so UI icons render across desktop environments and window managers (GNOME, KDE, Hyprland, Sway, i3, XFCE).
* **MPRIS Integration:** Exposes `org.mpris.MediaPlayer2.takeweb` over D-Bus (Waybar, KDE media widgets, `playerctl`). Page media reporting enforces `e.isTrusted`, throttled updates, and query/fragment stripping (`origin + pathname`).
