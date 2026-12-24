# TakeWeb Performance and Memory Benchmarks (`0.2.0-beta`)

[Русская версия](BENCHMARKS.ru.md)

These measurements compare `TakeWeb 0.2.0-beta` against Google Chrome and LibreWolf on GNU/Linux. Numbers come from the two test machines listed below, so RAM usage and rendering behavior can differ on other hardware, drivers, or websites.

---

## 1. Methodology

### Process-Tree Accounting (`PSS` and `RSS`)
[`benchmarks/benchmark.py`](benchmarks/benchmark.py) reads memory directly from Linux `/proc` without third-party wrappers:
1. `_collect_descendants` scans `/proc/<pid>/stat` in one pass to build the child process tree (excluding `'Z'` zombies). For TakeWeb this covers `takeweb`, `WebKitNetworkProcess`, every `WebKitWebProcess`, `bwrap`, and `xdg-dbus-proxy`. For Chrome it covers browser, GPU, network, zygote, and renderer processes. For LibreWolf it covers the main process, socket/RDD/utility processes, and Web Content workers.
2. `measure_tree_memory` sums `Pss:` and `Rss:` from `/proc/<pid>/smaps_rollup` across all PIDs in the tree in MiB.

**Why `PSS` matters alongside `RSS`:** summing raw `RSS` across 8 to 30 sandboxed processes counts shared libraries (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`) multiple times. `PSS` divides shared pages across mapping processes.

### Profile Isolation
- TakeWeb runs in fresh temporary `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `GSETTINGS_BACKEND=memory`, and a unique `TAKEWEB_APP_ID`.
- Chrome runs with a clean `--user-data-dir` and `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.
- LibreWolf runs with isolated `XDG_*` directories, `MOZ_NO_REMOTE=1`, `--no-remote --new-instance --profile <tmp>`, and a minimal `user.js` disabling first-run/crash-restore prompts while keeping LibreWolf's default privacy settings intact.

### Test Suites
1. **Unit tests (`cargo test --workspace`):** 245 tests (`214` `takeweb`, `26` `takeweb-privacy`, `5` `takeweb-web-extension`) covering URL cleaning, tracker classification, GnuTLS cipher priority, anti-FP flags, `/proc` parsers, memory-pressure heuristics, NVIDIA Wayland/X11 config, split `adblock-rust` engines, `takeweb-reap-idle`, SQLite / `AsyncDb`, hibernation logic, `PrivateSessionGuard`, plain-HTTP headers, native `WebKitFeature` toggles, and `en.json`/`ru.json` key parity (`663` keys).
2. **Engine smoke suite (`takeweb --test-suite`) and privacy audit ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):** verify CSS `backdrop-filter`, fonts, WebGL, storage, media, and anti-fingerprinting vectors in real `WebKitGTK 6`.
3. **Benchmark harness ([`benchmarks/benchmark.py`](benchmarks/benchmark.py)):** `--offline` serves deterministic pages on `127.0.0.1` (`60` styled `.card` blocks plus `<canvas>` rendering); `--speed` measures `/ping` startup and JS/DOM/Font/Canvas/rAF throughput; `--mem-only`, `--sleep-test`, and `--cross-origin-test` isolate RAM suites.

### Test Machines
- **Laptop (Section 2, December 8, 2026):** Intel Core i5-5300U @ 2.30 GHz (2 cores / 4 threads), Intel HD Graphics 5500 (rendering on iGPU under GNOME 51.1 Wayland; system also carries a discrete NVIDIA GeForce 830M), 16 GiB DDR3 RAM, Arch Linux kernel `7.3.6-arch1-2`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.4`, LibreWolf `161.0.1-1`.
- **Desktop — Experimental NVIDIA Wayland (Sections 3–4, December 8, 2026; Section 5 earlier XWayland pass):** NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB DDR4, PikaOS 4, Linux `6.18.55-pikaos`, GNOME 51.0 Wayland, NVIDIA driver `580.196.07`, GTK `4.24.0`, Libadwaita `1.10.0`, WebKitGTK `2.52.5`, Chrome `158.0.8127.88`. TakeWeb used native Wayland, GTK GL, and DMA-BUF. Section 5 records an earlier XWayland run.

---

## 2. Intel Core i5-5300U / HD Graphics 5500 Laptop Benchmarks (Arch Linux, GNOME 51.1 Wayland, WebKitGTK 2.54.4)

Measured on December 8, 2026 on the **Intel Core i5-5300U @ 2.30 GHz + Intel HD Graphics 5500** laptop (discrete NVIDIA GeForce 830M unused, rendering on iGPU under Wayland, `16 GiB DDR3`, Arch Linux kernel `7.3.6-arch1-2`, GNOME `51.1`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.4`), comparing **TakeWeb `0.2.0-beta` (`HEAD 781f32c`)** against **LibreWolf `161.0.1-1`**. Google Chrome is not installed on this machine.

### 2.1 Memory Footprint (`--offline --no-chrome`)

Tested pages: `about:blank`, local `--offline` fixtures (`http://127.0.0.1/fixture/0..9.html`, 60 DOM `.card` blocks + `320x180` `<canvas>` each), and 8 local redirect origins (`127.0.0.1..8`); no external live sites were loaded.

| Scenario | Browser | PSS (MiB) | RSS (MiB) | OS Procs | Notes |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Cold Start (`about:blank`, 5s) | TakeWeb | **261.5** | **405.5** | 8 | Before opening web pages |
| Cold Start (`about:blank`, 5s) | LibreWolf | 510.0 | 1177.6 | 16 | `librewolf` + socket/utility + content workers |
| 1 Tab (`Main Page`, 8s) | TakeWeb | **294.0** | **489.4** | 8 | `takeweb` + Network + 1 WebProc |
| 1 Tab (`Main Page`, 8s) | LibreWolf | 529.4 | 1206.4 | 16 | 1 loaded page |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | TakeWeb | **302.8** | **497.7** | 8 | 1 active WebProc + 4 lazy stubs |
| 5 Tabs (`All Loaded`, 11s) | LibreWolf | 643.5 | 1626.2 | 19 | All 5 tabs loaded at launch |
| 5 Tabs (`Cycled, Default Limits`, 21s) | TakeWeb | 548.0 | 1300.6 | 32 | All 5 tabs loaded (`5` WebProc) |
| 5 Tabs (`Cycled, LRU Cap=4`, 21s) | TakeWeb | **451.1** | **1060.8** | 26 | `4` live WebProc, 1 evicted |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | TakeWeb | **300.8** | **495.8** | 8 | 1 active WebProc + 9 lazy stubs |
| 10 Tabs (`All Loaded`, 14s) | LibreWolf | 709.0 | 1697.7 | 19 | All 10 tabs loaded at launch |
| 10 Tabs (`Cycled, Default Limits`, 26s) | TakeWeb | 712.3 | 1888.3 | 50 | `8` live WebProc cap on 16 GiB RAM |
| 10 Tabs (`Cycled, LRU Cap=4`, 26s) | TakeWeb | **471.2** | **1084.8** | 26 | `4` live WebProc, 6 evicted |
| 1 Tab Cross-Origin (8 origins, 13s) | TakeWeb | **300.5** | **576.4** | 23 | `2` WebProc after `takeweb-reap-idle` (`257.9` MiB / `1` WebProc standalone) |
| 10 Tabs Active (Pre-Sleep, 15s cycle) | TakeWeb | 867.2 | 2317.6 | 62 | Peak before idle hibernation |
| 10 Tabs After Idle Hibernation (+22s) | TakeWeb | **267.9** | **467.1** | 8 | **`-69.1%` PSS**, **`-79.8%` RSS** |

LibreWolf loads all tabs immediately at launch into shared Gecko content processes (`709.0` MiB PSS across 10 tabs). TakeWeb opens inactive tabs lazily (`300.8` MiB PSS for 10 tabs) and enforces an automatic cap of 8 live tabs on 16 GiB Intel RAM: after cycling all 10 tabs, default limits match LibreWolf closely (`712.3` vs `709.0` MiB PSS), while `LRU Cap=4` keeps 10 cycled tabs at `471.2` MiB PSS and idle hibernation drops back to `267.9` MiB PSS.

### 2.2 Startup and Engine Speed (`--offline --no-chrome --speed`)

| Browser / Mode | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LibreWolf (Cold, empty XDG) | **3580.1** | 9255.6 | 100.0 | **33.3** | **266.7** | 200.0 | 516.7 | 667.4 |
| LibreWolf (Warm) | 3031.7 | 5477.8 | 50.0 | **50.0** | **250.0** | 66.7 | 600.0 | 606.2 |
| TakeWeb Balanced (Cold, empty XDG) | 5406.3 | 7197.3 | 100.0 | 118.0 | 776.0 | 94.0 | 408.0 | 329.6 |
| TakeWeb Balanced (Warm) | **1217.1** | **2753.7** | 60.0 | 88.0 | 676.0 | **50.0** | 406.0 | **267.1** |
| TakeWeb Strict (Cold, empty XDG) | 5636.5 | **7096.9** | 100.0 | 220.0 | 860.0 | 80.0 | 440.0 | 337.1 |
| TakeWeb Strict (Warm) | 1260.5 | 2847.2 | **40.0** | 280.0 | 740.0 | 60.0 | **400.0** | 307.5 |

LibreWolf enables `privacy.resistFingerprinting` by default, which quantizes `performance.now()` to `16.67 ms` (`60 Hz`) steps, starts faster on an empty `XDG_CACHE_HOME` because WebKitGTK / Mesa compiles Intel HD 5500 shaders on cold start, and runs native C++ DOM/font layout (`33.3–50.0 ms` DOM, `250.0–266.7 ms` Font) without JS-level wrapper overhead. Once shader caches are populated, TakeWeb warms up faster (`1217.1 ms` vs `3031.7 ms` `/ping` boot; `2753.7 ms` vs `5477.8 ms` total) using less than half the memory (`267.1` vs `606.2` MiB PSS).

### 2.3 Adblock Split Cache, Idle Reaper, and Scroll Pacing

- **Split `adblock-rust` cache (`RuleTypes::NetworkOnly` + `CosmeticOnly` + lazy WebProcess load):**
  - A monolithic `8.0 MiB` `engine-*.dat` previously loaded in the UI process and eagerly in every `WebKitWebProcess`, adding `+10.2 MiB PSS / +9.8 MiB Private_Dirty` per `WebKitWebProcess`.
  - Splitting into `engine-*-cosmetic.dat` (`CosmeticOnly`, UI off-thread) and `engine-*-network.dat` (`NetworkOnly`, lazy-loaded in `libtakeweb_web_extension.so` only on the first active HTTP/HTTPS request) lowered 5-tab and 10-tab lazy PSS baselines by `81-94 MiB`.
- **Scroll frame pacing (`90` `requestAnimationFrame` frames across `1800` gradient/shadow DOM cards + `position: sticky; backdrop-filter: blur(12px)`):**
  - **Baseline** (3-run average on Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (up to `61 ms`), `3` frames `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (rejected): `34.7 FPS`, `max = 685 ms`, `8` frames `>33.3 ms` from Mesa EGL lock contention (`=1` kept).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + `WebKitSettings` features** (3 runs): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1-2` frames `>33.3 ms` (standalone `WEBKIT_FORCE_VBLANK_TIMER=1` averaged `59.2 FPS`, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Deprecated `WEBKIT_DISABLE_FRAME_RATE_LIMIT` was removed; Intel/AMD setups rely on `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, and `ForceCompositingMode` (keeping `UseGiantTiles` and `AcceleratedCompositingForFixedPosition` at upstream defaults to avoid tile eviction artifacts) plus opt-in `TAKEWEB_FORCE_VBLANK_TIMER=1`, while proprietary NVIDIA profiles continue setting `WEBKIT_FORCE_DMABUF_RENDERER=1` and `WEBKIT_FORCE_COMPOSITING_MODE=1`.

### 2.4 DoS Hardening & Anti-FP Throughput (Intel Core i5-5300U)

- **Rust URL / Adblock 100 KB DoS Micro-Benchmarks (`--release`):**
  - `UrlCleaner::clean_url` on `100 KB` query URL (`O(1)` `HashSet` + `16 KB` cap): `9.90 ms` -> **`1.94 µs`** (~5,100x faster)
  - `AdblockEngine::check_request` on `100 KB` padded tracker URL (`152,433` rules, fail-closed `16 KB` truncation): `1.263 ms` -> **`55.41 µs`** (~22.8x faster)
  - `host_matches_domain_list` (`50` domains on `100 KB` URL): `480 µs` -> **`1.53 µs`** (~314x faster)
  - `classify_tracker` (`50,000` non-matching URLs, zero-alloc suffix check): `1001.41 ms` -> **`69.61 ms`** (~14.4x faster; `100 KB` URL = **`0.74 µs`**)
- **Live WebKitGTK Privacy Audit ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):**
  - Balanced, Strict, and HTTP Worker/Strict-CSP modes passed all probes (`vulnerable: false`).
  - `getBoundingClientRect` (`10,000` calls): `312,500 ops/sec` (`32 ms`) in Balanced and `166,667 ops/sec` (`60 ms`) in Strict.

---

## 3. Memory on the RTX 4060 (Experimental NVIDIA Wayland)

Proprietary NVIDIA + WebKitGTK/DMA-BUF support is experimental and carries noticeably higher per-process baseline overhead than Intel/AMD Mesa. One measurement per scenario from `benchmarks/benchmark.py --offline` in the release build with the tab eviction and sidebar leak fixes. In the cycled scenarios, TakeWeb visits every tab in order. Chrome loads all its pages at launch. The automatic cap on this driver is four live tabs.

| Scenario | Browser | PSS (MiB) | RSS (MiB) | Processes |
| :--- | :--- | ---: | ---: | ---: |
| Cold start (about:blank, 5 s) | TakeWeb | 595.4 | 1027.2 | 8 |
| Cold start (about:blank, 5 s) | Google Chrome | 573.6 | 1784.9 | 17 |
| 1 local page (8 s) | TakeWeb | 566.4 | 1009.3 | 8 |
| 1 local page (8 s) | Google Chrome | 595.8 | 1928.8 | 18 |
| 5 tabs, 1 loaded (9 s) | TakeWeb | 563.8 | 1007.1 | 8 |
| 5 tabs, all loaded (11 s) | Google Chrome | 637.5 | 2432.7 | 22 |
| 5 tabs cycled, automatic cap (21 s) | TakeWeb | 1031.8 | 2291.6 | 26 |
| 5 tabs cycled, explicit cap of 4 (21 s) | TakeWeb | 1029.3 | 2289.5 | 26 |
| 10 tabs, 1 loaded (10 s) | TakeWeb | 565.4 | 1008.6 | 8 |
| 10 tabs, all loaded (14 s) | Google Chrome | 686.0 | 2984.8 | 27 |
| 10 tabs cycled, automatic cap (26 s) | TakeWeb | 886.0 | 2123.3 | 26 |
| 10 tabs cycled, explicit cap of 4 (26 s) | TakeWeb | 901.2 | 2138.6 | 26 |
| 1 tab after navigation across 8 loopback origins (13 s) | TakeWeb | 585.6 | 1115.4 | 17 |
| 10 tabs before hibernation (15 s) | TakeWeb | 1924.6 | 4835.6 | 62 |
| 10 tabs after hibernation (22 s later) | TakeWeb | 566.6 | 1015.0 | 8 |

The hibernation test raises the cap to ten, sets the suspend and hibernation timers to 5 and 10 seconds, and measures PSS before and after 22 seconds of idle time. PSS fell by 70.6%.

### Regression measurements

A separate test sampled PSS once per second for 28 seconds while cycling through ten local pages. The median sampled peak fell from 1,884 to 1,069 MiB, and PSS at 28 seconds fell from 1,158 to 851 MiB. The old automatic cap ran twice and the new one ran three times. Both builds counted only successful tab evictions.

In the sidebar stress test, one local page changed its title 300 times at 80 ms intervals while 39 tabs stayed unloaded. Across two runs per build, median UI PSS fell from 657 to 280 MiB and median browser PSS fell from 889 to 513 MiB. Both builds used the NVIDIA tab cap. The [GTK row lifetime test](src/ui/sidebar/mod.rs) also checks this leak.

---

## 4. Startup and Engine Speed on the RTX 4060 (Experimental NVIDIA Wayland)

Cold runs use a fresh profile. Warm runs reuse a profile. Boot measures the time until the local `/ping` page responds. Total includes startup and the work on the benchmark page.

Strict mode rounds the page timer. The JS result of 0.0 ms means both timestamps fell in the same timer interval.

| Browser / mode | Boot (ms) | Total (ms) | JS (ms) | DOM (ms) | Fonts (ms) | Canvas (ms) | 25 rAF frames (ms) | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Google Chrome (Cold) | 269.9 | 851.8 | 14.0 | 19.7 | 77.2 | 98.3 | 250.4 | 629.9 |
| Google Chrome (Warm) | 288.7 | 859.8 | 11.4 | 18.9 | 68.9 | 107.5 | 256.5 | 627.2 |
| TakeWeb Balanced (Cold) | 2114.3 | 2938.6 | 8.0 | 20.0 | 174.0 | 100.0 | 390.0 | 576.2 |
| TakeWeb Balanced (Warm) | 540.5 | 1214.7 | 6.0 | 16.0 | 172.0 | 20.0 | 362.0 | 469.6 |
| TakeWeb Strict (Cold) | 2134.2 | 3030.5 | 0.0 | 40.0 | 200.0 | 60.0 | 400.0 | 570.4 |
| TakeWeb Strict (Warm) | 564.6 | 1310.8 | 0.0 | 40.0 | 200.0 | 20.0 | 380.0 | 482.2 |

---

## 5. Stress Scenarios and Cross-Origin Memory Check (RTX 4060 Desktop, Earlier XWayland Pass)

Recorded on the earlier `GDK_BACKEND=x11` (XWayland) pass prior to the native NVIDIA Wayland default; includes heavy DOM/iframe stress pages plus live `en.wikipedia.org/wiki/Linux` and `www.reddit.com`. Earlier builds reached `~2.4 GB` on a single Facebook tab and `1062-1146.8 MiB PSS` (`11` `WebKitWebProcess` children) in a 6-origin redirect test because WebKitGTK 2.52+ enables `ProcessSwapOnCrossSiteNavigation`, retaining swapped processes in `WebProcessCache` while `triggerMemoryPressureEvent(false)` was ignored during rapid navigations. A temporary `dlsym` call to internal C++ `MemoryPressureHandler` was replaced by `takeweb-reap-idle` inside `libtakeweb_web_extension.so` (`g_object_weak_ref` on `WebKitWebPage` + child-side `_exit(0)` and `malloc_trim(0)`).

| Stress Scenario | TakeWeb (`0.2.0-beta`) | Google Chrome |
| :--- | :--- | :--- |
| 8 Cross-Origin Redirects (`127.0.0.1..8`, 1 Tab) | **526.3M** PSS (`8` procs, `1` WebProc) | 615.0M PSS (`17` procs) |
| Heavy SPA (4k DOM + fonts + Canvas + 14 Iframes) | **596.3M** PSS / **998.0M** RSS (`8` procs) | 697.9M PSS / 1967.0M RSS (`17` procs) |
| 15 Cross-Origin Iframes in 1 Tab | **577.0M** PSS / **978.0M** RSS (`8` procs) | 597.6M PSS / 1757.2M RSS (`16` procs) |
| 8 Distinct-IP Iframes + `backdrop-filter` Scroll | **565.0M** PSS | 686.8M PSS |
| 100x `title` / `replaceState` / Input Storm | `3248 ms`, `UI_CPU_ticks=244`, **562.7M** PSS | `3000 ms`, `198` ticks, 616.4M PSS |
| Live `en.wikipedia.org/wiki/Linux` (9s wait) | **651.0M** PSS / **1059.2M** RSS (`8` procs) | 676.2M PSS / 1957.1M RSS (`17` procs) |
| Live `www.reddit.com` (9s wait) | **534.5M** PSS / **939.9M** RSS (`8` procs) | 600.4M PSS / 1869.8M RSS (`17` procs) |

Note on `bwrap` helpers: under Bubblewrap sandboxing, WebKitGTK can retain lightweight (~30 MiB PSS) helper/prewarmed processes alongside the active tab process; sandbox isolation takes priority over killing prewarmed helpers directly.

---

## 6. Reproducing These Benchmarks

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Pass `--mem-only` for RAM scenarios only, `--no-chrome` / `--no-librewolf` to skip either reference browser, `--chrome-bin` / `--librewolf-bin` for custom paths, or omit `--offline` to use `DEFAULT_URLS_10` from [`benchmarks/benchmark.py`](benchmarks/benchmark.py).
