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
1. **CI and unit tests (`cargo test --workspace`):** 214 unit tests (`183` in `takeweb` + `26` in `takeweb-privacy` + `5` in `takeweb-web-extension`) verify URL normalization and tracker stripping, GnuTLS cipher strings, anti-fingerprinting script generation, `/proc` parsers, memory-pressure heuristics, NVIDIA Wayland/X11 session config, split network/cosmetic `adblock-rust` engines, `takeweb-reap-idle` lifecycle predicates, SQLite + non-starving `AsyncDb` queues, hibernation state logic, session lockout/zeroization, plain-HTTP header scoping, and translation parity between `en.json` and `ru.json` (`632` keys).
2. **Engine smoke check (`takeweb --test-suite`):** opens WebKitGTK in isolated test mode and runs live DOM checks for CSS `backdrop-filter`, custom web fonts, WebGL, `localStorage`, `IndexedDB`, `audio`, and `video`.
3. **Offline fixture suite (`benchmarks/benchmark.py --offline`) + adversarial stress tests:**
   - `--offline` serves deterministic local pages on `127.0.0.1` (`60` styled `.card` blocks plus a `<canvas>` text render) so CDN variance, third-party ads, and network latency do not skew comparisons.
   - `run_speed_suite` serves `/ping` (for Cold Boot and Warm Boot wall times) and a local compute page covering tight Float64Array loops, `Date` coercion, `400`-node layout/bounding-rect passes, `500`-iteration CSS font-family reflow checks, 120 Canvas 2D draws + `getImageData` + `toDataURL`, and `25` scrolled `requestAnimationFrame` frames.
   - Extra adversarial runs on `0.1.2` tested single-tab cross-origin redirect chains (`127.0.0.1..8`), `15` cross-origin `<iframe>` embeds, a `4000`-node `document.title` + `history.replaceState` storm, `8` CLI tabs in normal and private mode, `100 KB` DoS URL inputs in Rust, live WebKit attack probes (`benchmarks/privacy_stress_audit.py`), and `9s` live loads of `en.wikipedia.org/wiki/Linux` and `www.reddit.com`.

### Benchmark Machines & Tested Desktop Setups
TakeWeb has been tested manually across five machines:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint Cinnamon, X11)
- Intel Core i5-5300U @ 2.30GHz (2 cores / 4 threads) + Intel HD Graphics 5500, 16 GiB DDR3 RAM (Arch Linux, kernel `7.3.6-arch1-1`, GNOME `51.1` on Wayland, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.3`)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME on Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME on Wayland)
- NVIDIA RTX 4060, AMD Ryzen 5 5600, 32 GiB DDR4 RAM (PikaOS / Debian Sid base, Linux 6.18.55 x86_64, GNOME on Wayland via XWayland bridge `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, GTK 4.14.5, Libadwaita 1.5.0, WebKitGTK 2.52+)

Tables in Sections 2–4 below were recorded on the **RTX 4060 / PikaOS** desktop (`0.1.2-beta`); Section 5 records full post-optimization benchmarks (`PSS`, `RSS`, Speed, Cross-Origin Reaper, Split Adblock, Scroll Pacing, and Wave 3 DoS micro-benchmarks) on the **Intel Core i5-5300U / HD Graphics 5500 / Arch Linux (GNOME Wayland)** laptop.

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

## 4. Stress Scenarios and Bug Regression Checks (`0.1.2-beta` Desktop, RTX 4060)

During testing, an earlier build consumed `~2.4 GB` on a single Facebook tab and `1062–1146.8 MiB PSS` (`11` `WebKitWebProcess` children) in a 6-origin redirect test. Because WebKitGTK 2.52+ enables `ProcessSwapOnCrossSiteNavigation`, each cross-origin redirect stayed in `WebProcessCache` even with `enable_page_cache = false`, and `triggerMemoryPressureEvent(false)` was ignored by WebKit's internal hold-off timer on repeat navigations.

In `0.1.2-beta`, TakeWeb briefly triggered `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)` via `dlsym` inside the UI process. That unexported C++ call risked invalidating GTK/WebKit render-tree state (`SEGV`, especially on proprietary NVIDIA drivers) and was later replaced with `takeweb-reap-idle` inside `libtakeweb_web_extension.so` (`g_object_weak_ref` on `WebKitWebPage` + child-side `_exit(0)` and `malloc_trim(0)`). See Section 5 for verified post-replacement numbers.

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

## 5. Intel Core i5-5300U / HD Graphics 5500 Laptop Benchmarks (Arch Linux, GNOME 51.1 on Wayland, WebKitGTK 2.54.3)

Measured on the **Intel Core i5-5300U + Intel HD Graphics 5500, 16 GiB DDR3 RAM** laptop (Arch Linux `7.3.6-arch1-1`, GNOME `51.1` on Wayland, Mesa `26.3.1`, GTK `4.24.2`, WebKitGTK `2.54.3`) using `benchmarks/benchmark.py --offline --no-chrome`. Google Chrome is not installed on this machine, so no Chrome column is shown.

### 5.1 Memory Footprint (`PSS` and `RSS`)

| Scenario | Browser | PSS (MiB) | RSS (MiB) | OS Procs | Notes |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Cold Start (`about:blank`, 5s) | TakeWeb | **260.5** | **409.0** | 8 | Before opening web content |
| 1 Tab (`Main Page`, 8s) | TakeWeb | **288.5** | **487.6** | 8 | `takeweb` + Network + 1 WebProc |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | TakeWeb | **294.4** | **496.0** | 8 | Down from `388.3` MiB via lazy split adblock |
| 5 Tabs (`Cycled, Default Limits`, 21s) | TakeWeb | 541.0 | 1285.6 | 32 | All 5 tabs active (`5` WebProc) |
| 5 Tabs (`Cycled, LRU Cap=4`, 21s) | TakeWeb | **440.3** | **1047.9** | 26 | `4` live WebProc, 1 discarded |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | TakeWeb | **359.2** | **558.1** | 8 | `--quick` post-Wave-3 run (1 active WebProc + 9 stubs) |
| 10 Tabs (`Cycled, Default Limits`, 26s) | TakeWeb | 707.5 | 1894.2 | 53 | `8` live WebProc cap on 16 GiB RAM |
| 10 Tabs (`Cycled, LRU Cap=4`, 26s) | TakeWeb | **540.8** | **1179.5** | 26 | `4` live WebProc, 6 discarded |
| 10 Tabs Active (Pre-Sleep, 15s) | TakeWeb | 723.7 | 1870.1 | 50 | Peak before idle hibernation |
| 10 Tabs After Idle Hibernation (+22s) | TakeWeb | **263.8** | **468.8** | 8 | **`-63.5%` PSS**, **`-74.9%` RSS** |
| 1 Tab Cross-Origin (8 origins, cold XDG `@13s`) | TakeWeb | 583.1 | 1523.4 | 44 | Cold shader compile delays hop #8 to `~12.5s` (`7` WebProc at `12.7s`, drops to `2` WebProc at `14s`) |
| 1 Tab Cross-Origin (8 origins, warm cache `@9s -> @13s`) | TakeWeb | 662.0 -> **265.9** | 1872.5 -> **526.2** | 56 -> **14** | `takeweb-reap-idle`: `9` -> **`2` WebProc** (`-59.8%` PSS / `-71.9%` RSS) |

### 5.2 Startup and Engine Speed (`--offline` Speed Suite)

| Browser / Mode | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TakeWeb Balanced (Cold, empty XDG) | 6029.4 | 7901.6 | 68.0 | 126.0 | 938.0 | 90.0 | 436.0 | 309.3 |
| TakeWeb Balanced (Warm) | **1301.8** | **3032.7** | **48.0** | **106.0** | 874.0 | 54.0 | **422.0** | **261.5** |
| TakeWeb Strict (Cold, empty XDG) | 5845.9 | 8088.7 | 60.0 | 260.0 | **700.0** | 120.0 | 780.0 | 312.9 |
| TakeWeb Strict (Warm) | 1423.9 | **2951.2** | 100.0 | 300.0 | **740.0** | **40.0** | 480.0 | 272.5 |

Moving `adblock-rust` engine loading completely off the GTK main thread cut Cold Boot on empty `XDG_CACHE_HOME` from `~8.0 s` (`6.7–7.3 s` earlier) down to **`5.8–6.0 s`** and improved Warm Boot to **`1.30–1.42 s`**. Remaining Cold Boot time in isolated `--offline` runs comes from Mesa `26.3.1` compiling Intel HD 5500 shaders into `mesa_shader_cache/` from scratch.

### 5.3 Adblock Split Cache, Idle Reaper, and Scroll Pacing

- **Split `adblock-rust` cache (`RuleTypes::NetworkOnly` + `CosmeticOnly` + lazy WebProcess load):**
  - Previously, a monolithic `8.0 MiB` `engine-*.dat` (`~179.9k` rules) was deserialized inside the UI process AND eagerly inside every spawned `WebKitWebProcess`, adding **+10.2 MiB PSS / +9.8 MiB Private_Dirty per `WebKitWebProcess`** (5 cycled tabs: `541.0 MiB` with adblock vs `490.0 MiB` with adblock off).
  - Splitting into `engine-*-cosmetic.dat` (`CosmeticOnly`, UI process only, loaded off-thread) and `engine-*-network.dat` (`NetworkOnly`, lazy-loaded in `libtakeweb_web_extension.so` only on the first active `http/https` request, `0` bytes in prewarmed helpers and `take://`) reduced 5-tab and 10-tab lazy baseline PSS by **81–94 MiB** (`388.3 -> 294.4 MiB` and `371.2 -> 290.2 MiB`).
- **Scroll frame pacing (`90` continuous `requestAnimationFrame` frames across `1800` gradient/shadow DOM cards + `position: sticky; backdrop-filter: blur(12px)`):**
  - **Before optimization** (3-run average on Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (up to `61 ms`), `3` severe frames `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (tested & rejected): dropped to **`34.7 FPS`**, `max = 685 ms`, `8` severe frames `>33.3 ms` due to Mesa EGL lock contention (`=1` kept).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + `WebKitFeature` scroll/compositing flags** (final build, 3 runs): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1–2` severe frames `>33.3 ms` (standalone `WEBKIT_FORCE_VBLANK_TIMER=1` averaged **`59.2 FPS`**, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Dead env vars ignored by WebKitGTK 2.54 (`WEBKIT_FORCE_DMABUF_RENDERER`, `WEBKIT_FORCE_COMPOSITING_MODE`, `WEBKIT_DISABLE_FRAME_RATE_LIMIT`) were removed in favor of `WEBKIT_FORCE_VBLANK_TIMER=1` and the public `WebKitSettings` feature API (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, and `ForceCompositingMode` when enabled).

### 5.4 Wave 3 DoS Hardening & Anti-FP Throughput (Intel Core i5-5300U)

- **Rust URL / Adblock 100 KB DoS Micro-Benchmarks (`--release`):**
  - `UrlCleaner::clean_url` on `100 KB` query URL (`O(1)` `HashSet` + `16 KB` cap): `9.90 ms` -> **`1.94 µs`** (~5,100× faster)
  - `AdblockEngine::check_request` on `100 KB` padded tracker URL (`152,433` rules, fail-closed `16 KB` truncation): `1.263 ms` -> **`55.41 µs`** (~22.8× faster)
  - `host_matches_domain_list` (`50` domains on `100 KB` URL): `480 µs` -> **`1.53 µs`** (~314× faster)
  - `classify_tracker` (`50,000` non-matching URLs, zero-alloc suffix check): `1001.41 ms` -> **`69.61 ms`** (~14.4× faster; `100 KB` URL = **`0.74 µs`**)
- **Live WebKitGTK Privacy Audit (`benchmarks/privacy_stress_audit.py`):**
  - Balanced, Strict, and HTTP Worker/Strict-CSP suites all passed every stealth/leak/regression vector (`vulnerable: false`, including `getByteTimeDomainData`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled`, cross-realm `readPixels` & `2x2` WebP noise, `MediaDeviceInfo.toJSON`, same-tick Font Shield DOM invalidation, and navigated `srcdoc`/HTTP iframe `toString()` sync).
  - `getBoundingClientRect` (`10,000` iterations): **312,500 ops/sec** (`32 ms`) in Balanced and **166,667 ops/sec** (`60 ms`) in Strict (per-epoch computed-font cache with DOM/CSS invalidation).

---

## 6. Reproducing These Benchmarks

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Run without `--offline` to benchmark against live URLs (`DEFAULT_URLS_10` in [`benchmarks/benchmark.py`](benchmarks/benchmark.py)), or pass `--no-chrome` if Google Chrome is not installed.
