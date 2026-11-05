# TakeWeb Performance and Memory Benchmarks

[Русская версия](BENCHMARKS.ru.md)

This document provides transparent, reproducible memory benchmarks for TakeWeb compared against Google Chrome and Cactus Browser. All data reflects actual physical memory utilization recorded across complete process trees under Linux.

---

## 1. Methodology

### Metric: PSS (Proportional Set Size)
Memory consumption is measured using **Proportional Set Size (PSS)** parsed directly from `/proc/<pid>/smaps_rollup`, accompanied by total **Resident Set Size (RSS)**:
* **PSS** accurately accounts for shared memory (e.g., dynamically linked shared libraries such as GTK4, WebKitGTK, Mesa, and GLib) by dividing the shared memory proportional to the number of processes sharing it. This eliminates double-counting across multi-process browser architectures.
* **Process Tree Traversal:** The benchmark recursively inspects every child and descendant PID. This includes:
  1. The native GTK4/Libadwaita UI process (`takeweb`).
  2. The network coordination process (`WebKitNetworkProcess`).
  3. All web rendering processes (`WebKitWebProcess`).
  4. Bubblewrap sandbox supervisor instances (`bwrap` and `xdg-dbus-proxy`).

### Hardware and Software Environment
Measurements were recorded on a physical desktop test machine:
* **CPU:** AMD Ryzen 5 5600 6-Core Processor (12 threads, 3.5 GHz base, 4.4 GHz boost)
* **GPU:** NVIDIA GeForce RTX 4060 (8 GB VRAM, AD107 rev a1, Proprietary Driver 560.x)
* **Memory:** 32 GiB DDR4 RAM
* **OS:** Linux (Kernel 6.18.55-pikaos x86_64)
* **Display Server:** Wayland with XWayland bridge (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`)
* **WebKitGTK Version:** 6.0 (WebKit 2.52+)
* **GTK Version:** GTK 4.14.5, Libadwaita 1.5.0

---

## 2. Test Workload (10 Benchmark URLs)

The test suite evaluates 10 real-world websites spanning static content, dynamic web applications, and heavy single-page applications:

1. `https://example.com` — Minimal static HTML document.
2. `https://duckduckgo.com` — Production search engine interface.
3. `https://en.wikipedia.org/wiki/Rust_(programming_language)` — Content-dense media page with tables, references, and SVG diagrams.
4. `https://github.com` — Complex dynamic web application with heavy CSS and JavaScript.
5. `https://archlinux.org` — Standard community distribution portal.
6. `https://news.ycombinator.com` — Text-heavy discussion forum.
7. `https://kernel.org` — Linux kernel portal and announcement feed.
8. `https://crates.io` — Client-side rendered single-page application (Ember/Rust registry).
9. `https://reddit.com` — Heavy SPA with client-side React hydration, continuous feeds, and dynamic media.
10. `https://developer.mozilla.org` — MDN web documentation with syntax highlighting and interactive examples.

---

## 3. Results

All values represent total memory across all browser processes after full page loading and pipeline stabilization.

| Test Scenario | TakeWeb (Current) PSS | TakeWeb (Current) RSS | TakeWeb (Unoptimized) PSS | Google Chrome 130 PSS | Cactus Browser 0.1 PSS |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Cold Start (`about:blank`)** | **422.0 MiB** | 1143.9 MiB | 502.4 MiB | 398.8 MiB | 322.2 MiB |
| **1 Tab (`DuckDuckGo`)** | **512.6 MiB** | 1239.5 MiB | 653.0 MiB | 569.8 MiB | 462.6 MiB |
| **5 Tabs (1 Active, 4 Lazy)** | **304.9 MiB** | 1008.7 MiB | 1336.8 MiB | 1118.0 MiB | 1140.9 MiB |
| **5 Tabs (All Cycled, Max 4 Live via LRU)** | **1063.4 MiB** | 3018.2 MiB | 1336.8 MiB | 1118.0 MiB | 1140.9 MiB |
| **10 Tabs (1 Active, 9 Lazy)** | **361.1 MiB** | 1074.7 MiB | 2600+ MiB | ~2100 MiB | ~2200 MiB |
| **10 Tabs (All Cycled, Max 4 Live via LRU)** | **793.4 MiB** | 2431.7 MiB | 2600+ MiB | ~2100 MiB | ~2200 MiB |

---

## 4. Technical Analysis

### Why TakeWeb Excels in Multi-Tab and Background Workloads

1. **Lazy Tab Loading (Firefox-style):**
   When multiple URLs are opened from the command line, links are opened in background tabs, or session tabs are restored, TakeWeb instantiates a lightweight widget stub (`BrowserTab::new_lazy`) rather than allocating a `WebKitWebView`. No Bubblewrap sandbox, `WebKitWebProcess`, or JavaScriptCore heap is spawned until the user explicitly selects the tab.
2. **True Tab Discarding:**
   Unlike conventional suspension mechanisms that simply hide views or run garbage collection while keeping DOM trees in memory, TakeWeb's deep hibernation removes the `WebView` from the widget container and releases its reference. This causes WebKitGTK to terminate the underlying `WebKitWebProcess` child, reclaiming all page DOM, JIT-compiled bytecode, and texture allocations.
3. **LRU Process Cap (`MAX_LIVE_TABS = 4`):**
   Even after a user actively visits 10 or more tabs during a browsing session, TakeWeb enforces a hard cap of 4 active rendering processes. When an additional tab is activated, the least recently used inactive tab is discarded back into a stub. Invariant: tabs actively playing audio or video (`is_playing_audio()`) and the currently selected tab are protected from eviction.
4. **Global Allocator (`mimalloc`):**
   TakeWeb replaces the system `glibc` malloc with Microsoft's `mimalloc`. This eliminates heap fragmentation and reduces virtual memory retention in long-lived browser sessions.
5. **On-Demand Script Injection:**
   Reader Mode (Readability) and local machine translation (Bergamot WASM) scripts are no longer injected indiscriminately into every web frame. They are evaluated on-demand via `evaluate_javascript` only when the user invokes those specific features.
6. **Thread and Cache Tuning:**
   * Skia rasterization threads are bounded to 2 CPU worker threads and 1 GPU thread, reducing per-process thread stack and TLS arena overhead.
   * SQLite memory cache is clamped to `PRAGMA cache_size = -2000` (max 2 MB per connection).

### Baseline Overhead on Active Pages

When multiple pages are actively rendered simultaneously:
* **Bubblewrap Sandbox Overhead:** Each active tab runs inside an isolated namespace with its own IPC channels, file descriptor table, and dynamic loader state.
* **JavaScriptCore Heap Baseline:** Modern JavaScript engines allocate dedicated heap spaces per context.
* **Skia Graphics State:** Hardware-accelerated compositing maintains EGL textures and surface allocations for active viewports.

Because WebKitGTK prioritizes strict process-level security isolation, running all 5 tabs in an active, unevicted state uses approximately 1.1–1.2 GB PSS, matching the footprint of Chrome and Cactus Browser. TakeWeb's advantage lies in proactive lifecycle scheduling: idle tabs drop to 0 MB WebProcess memory, maintaining an active session budget well below 500 MB PSS.

---

## 5. Reproducing These Results

You can independently verify and reproduce these measurements on any Linux installation with GTK4 and WebKitGTK 6.0:

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh
```

The script builds the project with `--release`, provisions isolated test application IDs to avoid collisions with any existing desktop session, and outputs the exact PSS and RSS figures directly to the console.
