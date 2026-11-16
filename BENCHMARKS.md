# TakeWeb Performance and Memory Benchmarks (`0.1.2-beta`)

[Русская версия](BENCHMARKS.ru.md)

These measurements compare `TakeWeb 0.1.2-beta` against Google Chrome on Linux. TakeWeb is a beta project and numbers come from a single benchmark machine, so real-world memory usage and rendering performance can differ on other hardware, drivers, or heavy web apps.

---

## 1. How Tests and Measurements Work

### Process-Tree Accounting (`PSS` and `RSS`)
[`benchmarks/benchmark.py`](benchmarks/benchmark.py) collects memory directly from Linux `/proc` without third-party wrappers:
1. `_collect_descendants` scans `/proc/<pid>/stat` in one pass to build the live child tree (ignoring `'Z'` zombie tasks). For TakeWeb this covers the GTK4 UI process (`takeweb`), `WebKitNetworkProcess`, every `WebKitWebProcess`, Bubblewrap (`bwrap`), and `xdg-dbus-proxy`. For Chrome it covers the main browser, GPU, network, zygote, and renderer processes.
2. `measure_tree_memory` reads `Pss:` and `Rss:` from `/proc/<pid>/smaps_rollup` across every PID in that tree and sums them in MiB.

**Why `PSS` matters alongside `RSS`:** adding raw `RSS` across 8 to 30 sandboxed processes counts shared libraries (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`) multiple times. `PSS` (Proportional Set Size) divides shared pages across the processes mapping them, giving a realistic picture of physical RAM cost.

### Profile Isolation
Each test case runs inside a clean temporary directory:
- TakeWeb uses fresh `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `GSETTINGS_BACKEND=memory`, and a unique `TAKEWEB_APP_ID` so running desktop sessions, caches, SQLite history, and existing D-Bus instances cannot interfere.
- Chrome runs with a clean `--user-data-dir` and `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.

### Three Test Layers
1. **CI and unit tests (`cargo test`):** 144 unit tests verify URL normalization and tracker stripping, GnuTLS cipher strings, anti-fingerprinting script generation, `/proc` parsers, memory-pressure heuristics, SQLite + `AsyncDb` queues, hibernation state logic, and translation parity between `en.json` and `ru.json`.
2. **Engine smoke check (`takeweb --test-suite`):** opens WebKitGTK in isolated test mode and runs live DOM checks for CSS `backdrop-filter`, custom web fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`.
3. **Offline fixture suite (`benchmarks/benchmark.py --offline`) + adversarial stress tests:**
   - `--offline` serves deterministic local pages on `127.0.0.1` (`60` styled `.card` blocks plus a `<canvas>` text render) so CDN variance, third-party ads, and network latency do not skew comparisons.
   - `run_speed_suite` serves `/ping` (for Cold Boot and Warm Boot wall times) and a local compute page covering tight Float64Array loops, `Date` coercion, `400`-node layout/bounding-rect passes, `500`-iteration CSS font-family reflow checks, 120 Canvas 2D draws + `getImageData` + `toDataURL`, and `25` scrolled `requestAnimationFrame` frames.
   - Extra adversarial runs on `0.1.2` tested single-tab cross-origin redirect chains (`127.0.0.1..8`), `15` cross-origin `<iframe>` embeds, a `4000`-node `document.title` + `history.replaceState` storm, `8` CLI tabs in normal and private mode, and `9s` live loads of `en.wikipedia.org/wiki/Linux` and `www.reddit.com`.

### Benchmark Machine & Tested Desktop Setups
TakeWeb has been tested manually across four machines:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint Cinnamon, X11)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME on Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME on Wayland)
- NVIDIA RTX 4060, AMD Ryzen 5 5600, 32 GiB DDR4 RAM (PikaOS / Debian Sid base, Linux 6.18.55 x86_64, GNOME on Wayland via XWayland bridge `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, GTK 4.14.5, Libadwaita 1.5.0, WebKitGTK 2.52+)

All numbers in the tables below were recorded on the RTX 4060 PikaOS machine.

---

## 2. Memory Results (`benchmarks/benchmark.py --offline`)

| Scenario | Browser | PSS (MiB) | RSS (MiB) | OS Procs |
| :--- | :--- | ---: | ---: | ---: |
| Cold Start (`about:blank`, 5s) | TakeWeb | **384.5** | **735.8** | 8 |
| Cold Start (`about:blank`, 5s) | Google Chrome | 582.3 | 1836.6 | 17 |
| 1 Tab (`Main Page`, 8s) | TakeWeb | **512.8** | **890.9** | 8 |
| 1 Tab (`Main Page`, 8s) | Google Chrome | 594.5 | 1872.6 | 17 |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | TakeWeb | **538.8** | **927.0** | 8 |
| 5 Tabs (`All Loaded`, 11s) | Google Chrome | 633.3 | 2326.7 | 21 |
| 5 Tabs (`Cycled, Default Limits`, 21s) | TakeWeb | 1042.9 | 2373.8 | 32 |
| 5 Tabs (`Cycled, LRU Cap=4`, 21s) | TakeWeb | 895.1 | 1988.2 | 26 |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | TakeWeb | **544.7** | **934.6** | 8 |
| 10 Tabs (`All Loaded`, 14s) | Google Chrome | 697.8 | 2943.0 | 26 |
| 10 Tabs (`Cycled, Default Limits`, 26s) | TakeWeb | 1052.2 | 2399.3 | 32 |
| 10 Tabs (`Cycled, LRU Cap=4`, 26s) | TakeWeb | 812.0 | 1903.8 | 26 |
| 10 Tabs Idle Hibernation (15s cycle + 22s wait) | TakeWeb | 1648.2 -> **796.5** (`-51.7%`) | 4290.4 -> **1694.1** | 62 -> 20 |

When all 10 tabs are actively cycled in a short burst without waiting for full idle timers, Chrome still uses less `PSS` (`697.8 MiB` vs `812.0`–`1052.2 MiB`) because each sandboxed WebKitGTK process carries a larger per-process runtime baseline than Chrome's shared renderer model. TakeWeb's memory savings come from lazy stubs, LRU eviction, and discarding inactive tabs back to 0 MiB WebProcess cost.

---

## 3. Startup and Engine Speed (`--offline` Speed Suite)

| Browser / Mode | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 frames | PSS |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Google Chrome (Cold) | **314.6** | **790.2** | 20.5 | **21.9** | **85.1** | 122.2 | **110.5** | 615.9M |
| Google Chrome (Warm) | **294.5** | **771.8** | 12.8 | 26.1 | **86.3** | 130.4 | **110.1** | 598.0M |
| TakeWeb Balanced (Cold) | 1727.7 | 2573.4 | **8.0** | 22.0 | 192.0 | **86.0** | 398.0 | **552.9M** |
| TakeWeb Balanced (Warm) | 583.6 | 1375.6 | **8.0** | **26.0** | 192.0 | **24.0** | 378.0 | **428.5M** |
| TakeWeb Strict (Cold) | 1750.6 | 2574.2 | 20.0 | 40.0 | 220.0 | 80.0 | 380.0 | 562.5M |
| TakeWeb Strict (Warm) | 628.5 | 1375.9 | 20.0 | 40.0 | 220.0 | 20.0 | 380.0 | 437.1M |

Honest tradeoffs shown by the table:
- **Cold and Warm startup:** Chrome starts noticeably faster (`314.6 ms / 294.5 ms` vs `1727.7 ms / 583.6 ms`) due to WebKitGTK, GTK4, and Bubblewrap initialization on cold start. Removing startup self-re-exec in `0.1.2` cut warm boot latency compared to earlier ~720–790 ms runs.
- **Balanced vs Strict anti-FP:** `Strict` slows `DOM/Rect` (`40.0 ms` vs `26.0 ms`) and font checks (`220.0 ms` vs `192.0 ms`), so `Balanced` stays the default.

---

## 4. Stress Scenarios and Bug Regression Checks (`0.1.2-beta`)

During testing, an earlier build consumed `~2.4 GB` on a single Facebook tab and `1062–1146.8 MiB PSS` (`11` `WebKitWebProcess` children) in a 6-origin redirect test. Because WebKitGTK 2.52 enables `ProcessSwapOnCrossSiteNavigation`, each cross-origin redirect stayed in `WebProcessCache` even with `enable_page_cache = false`, and `triggerMemoryPressureEvent(false)` was ignored by WebKit's internal hold-off timer on repeat navigations. Triggering `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)` after navigation settles (`1.5s` debounce, `3s` cooldown) clears those stale cached processes without reloading open tabs.

| Stress Scenario | TakeWeb (`0.1.2-beta`) | Google Chrome |
| :--- | :--- | :--- |
| 8 Cross-Origin Redirects (`127.0.0.1..8`, 1 Tab) | **526.3M** PSS (`8` procs, `1` WebProc) | 615.0M PSS (`17` procs) |
| Heavy SPA (4k DOM + fonts + Canvas + 14 Iframes) | **596.3M** PSS / **998.0M** RSS (`8` procs) | 697.9M PSS / 1967.0M RSS (`17` procs) |
| 15 Cross-Origin Iframes in 1 Tab | **577.0M** PSS / **978.0M** RSS (`8` procs) | 597.6M PSS / 1757.2M RSS (`16` procs) |
| 8 Distinct-IP Iframes + `backdrop-filter` Scroll | **565.0M** PSS | 686.8M PSS |
| 100x `title` / `replaceState` / Input Storm | `3248 ms`, `UI_CPU_ticks=244`, **562.7M** PSS | `3000 ms`, `198` ticks, 616.4M PSS |
| Live `en.wikipedia.org/wiki/Linux` (9s wait) | **651.0M** PSS / **1059.2M** RSS (`8` procs) | 676.2M PSS / 1957.1M RSS (`17` procs) |
| Live `www.reddit.com` (9s wait) | **534.5M** PSS / **939.9M** RSS (`8` procs) | 600.4M PSS / 1869.8M RSS (`17` procs) |

Note on `bwrap` spares: under Bubblewrap sandboxing, WebKitGTK can still retain up to ~4 lightweight (`~30 MiB PSS`) prewarm/helper processes alongside the active tab process; keeping the `bwrap` sandbox enabled takes priority over killing prewarmed helpers directly.

---

## 5. Reproducing These Benchmarks

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Run without `--offline` to benchmark against live URLs (`DEFAULT_URLS_10` in [`benchmarks/benchmark.py`](benchmarks/benchmark.py)), or pass `--no-chrome` if Google Chrome is not installed.
