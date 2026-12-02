# TakeWeb Performance and Memory Benchmarks (`0.1.2-beta`)

[Русская версия](BENCHMARKS.ru.md)

These measurements compare `TakeWeb 0.1.2-beta` against Google Chrome on Linux. Numbers come from the two test machines listed below, so RAM usage and rendering behavior can differ on other hardware, drivers, or websites.

---

## 1. Methodology

### Process-Tree Accounting (`PSS` and `RSS`)
[`benchmarks/benchmark.py`](benchmarks/benchmark.py) reads memory directly from Linux `/proc` without third-party wrappers:
1. `_collect_descendants` scans `/proc/<pid>/stat` in one pass to build the child process tree (excluding `'Z'` zombies). For TakeWeb this covers `takeweb`, `WebKitNetworkProcess`, every `WebKitWebProcess`, `bwrap`, and `xdg-dbus-proxy`. For Chrome it covers browser, GPU, network, zygote, and renderer processes.
2. `measure_tree_memory` sums `Pss:` and `Rss:` from `/proc/<pid>/smaps_rollup` across all PIDs in the tree in MiB.

**Why `PSS` matters alongside `RSS`:** summing raw `RSS` across 8 to 30 sandboxed processes counts shared libraries (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`) multiple times. `PSS` divides shared pages across mapping processes.

### Profile Isolation
- TakeWeb runs in fresh temporary `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `GSETTINGS_BACKEND=memory`, and a unique `TAKEWEB_APP_ID`.
- Chrome runs with a clean `--user-data-dir` and `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.

### Test Suites
1. **Unit tests (`cargo test --workspace`):** 215 tests (`184` `takeweb`, `26` `takeweb-privacy`, `5` `takeweb-web-extension`) covering URL cleaning, tracker classification, GnuTLS cipher priority, anti-FP flags, `/proc` parsers, memory-pressure heuristics, NVIDIA Wayland/X11 config, split `adblock-rust` engines, `takeweb-reap-idle`, SQLite / `AsyncDb`, hibernation logic, `PrivateSessionGuard`, plain-HTTP headers, and `en.json`/`ru.json` key parity (`632` keys).
2. **Engine smoke suite (`takeweb --test-suite`) and privacy audit ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):** verify CSS `backdrop-filter`, fonts, WebGL, storage, media, and anti-fingerprinting vectors in real `WebKitGTK 6`.
3. **Benchmark harness ([`benchmarks/benchmark.py`](benchmarks/benchmark.py)):** `--offline` serves deterministic pages on `127.0.0.1` (`60` styled `.card` blocks plus `<canvas>` rendering); `--speed` measures `/ping` startup and JS/DOM/Font/Canvas/rAF throughput; `--mem-only`, `--sleep-test`, and `--cross-origin-test` isolate RAM suites.

### Test Machines
- **Desktop (Sections 2-4):** NVIDIA RTX 4060, AMD Ryzen 5 5600, 32 GiB DDR4 RAM (PikaOS / Debian Sid base, Linux 6.18.55 x86_64, GNOME on Wayland via XWayland `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, GTK 4.14.5, Libadwaita 1.5.0, WebKitGTK 2.52+).
- **Laptop (Section 5):** Intel Core i5-5300U @ 2.30 GHz (2 cores / 4 threads), Intel HD Graphics 5500 (rendering on iGPU under GNOME 51.1 Wayland; system also carries a discrete NVIDIA GeForce 830M), 16 GiB DDR3 RAM (Arch Linux, kernel `7.3.6-arch1-1`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.3`).

---

## 2. Memory Results (`benchmarks/benchmark.py --offline`, RTX 4060 Desktop)

Tested pages: `about:blank` and deterministic `--offline` local fixtures (`http://127.0.0.1/fixture/0..9.html`, 60 DOM `.card` blocks + `320x180` `<canvas>` each).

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

When all 10 tabs are cycled rapidly without waiting for idle timers, Chrome uses less `PSS` (`697.8 MiB` vs `812.0`-`1052.2 MiB`) because each sandboxed WebKitGTK process has a higher per-process baseline than Chrome's renderer model. TakeWeb saves memory through lazy stubs, LRU eviction, and discarding inactive tabs back to 0 MiB WebProcess cost.

---

## 3. Startup and Engine Speed (`--offline` Speed Suite, RTX 4060 Desktop)

| Browser / Mode | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 frames | PSS |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Google Chrome (Cold) | **314.6** | **790.2** | 20.5 | **21.9** | **85.1** | 122.2 | **110.5** | 615.9M |
| Google Chrome (Warm) | **294.5** | **771.8** | 12.8 | 26.1 | **86.3** | 130.4 | **110.1** | 598.0M |
| TakeWeb Balanced (Cold) | 1727.7 | 2573.4 | **8.0** | 22.0 | 192.0 | **86.0** | 398.0 | **552.9M** |
| TakeWeb Balanced (Warm) | 583.6 | 1375.6 | **8.0** | **26.0** | 192.0 | **24.0** | 378.0 | **428.5M** |
| TakeWeb Strict (Cold) | 1750.6 | 2574.2 | 20.0 | 40.0 | 220.0 | 80.0 | 380.0 | 562.5M |
| TakeWeb Strict (Warm) | 628.5 | 1375.9 | 20.0 | 40.0 | 220.0 | 20.0 | 380.0 | 437.1M |

Tradeoffs observed:
- **Startup:** Chrome starts faster (`314.6 ms / 294.5 ms` vs `1727.7 ms / 583.6 ms`) due to cold GTK4, WebKitGTK, and Bubblewrap initialization. Removing default startup re-exec in `0.1.2` lowered warm boot latency compared to earlier ~720-790 ms runs.
- **Balanced vs Strict anti-FP:** `Strict` adds overhead to `DOM/Rect` (`40.0 ms` vs `26.0 ms`) and font probes (`220.0 ms` vs `192.0 ms`), so `Balanced` remains the default.

---

## 4. Stress Scenarios and Cross-Origin Memory Check (RTX 4060 Desktop)

Earlier builds reached `~2.4 GB` on a single Facebook tab and `1062-1146.8 MiB PSS` (`11` `WebKitWebProcess` children) in a 6-origin redirect test because WebKitGTK 2.52+ enables `ProcessSwapOnCrossSiteNavigation`, retaining swapped processes in `WebProcessCache` while `triggerMemoryPressureEvent(false)` was ignored during rapid navigations. A temporary `dlsym` call to internal C++ `MemoryPressureHandler` was replaced by `takeweb-reap-idle` inside `libtakeweb_web_extension.so` (`g_object_weak_ref` on `WebKitWebPage` + child-side `_exit(0)` and `malloc_trim(0)`).

| Stress Scenario | TakeWeb (`0.1.2-beta`) | Google Chrome |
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

## 5. Intel Core i5-5300U / HD Graphics 5500 Laptop Benchmarks (Arch Linux, GNOME 51.1 Wayland, WebKitGTK 2.54.3)

Measured on the **Intel Core i5-5300U @ 2.30 GHz + Intel HD Graphics 5500** laptop (with discrete NVIDIA GeForce 830M present, rendering on iGPU under Wayland, `16 GiB DDR3`, Arch Linux `7.3.6-arch1-1`, GNOME `51.1`, Mesa `26.3.1`, GTK `4.24.2`, WebKitGTK `2.54.3`). Google Chrome is not installed on this machine.

### 5.1 Memory Footprint (`HEAD 9c29f43`, `--mem-only --offline --no-chrome` & `--sleep-test`)

Tested pages: `about:blank`, local `--offline` fixtures (`http://127.0.0.1/fixture/0..9.html`, 60 DOM `.card` blocks + `320x180` `<canvas>` each), and 8 local redirect origins (`127.0.0.1..8`); no external live sites were loaded.

| Scenario | Browser | PSS (MiB) | RSS (MiB) | OS Procs | Notes |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Cold Start (`about:blank`, 5s) | TakeWeb | **192.7** | **340.3** | 8 | Before opening web pages |
| 1 Tab (`Main Page`, 8s) | TakeWeb | **292.0** | **490.6** | 8 | `takeweb` + Network + 1 WebProc |
| 5 Tabs (`1 Active, 4 Lazy`, 9s) | TakeWeb | **292.7** | **490.9** | 8 | 1 active WebProc + 4 lazy stubs |
| 5 Tabs (`Cycled, Default Limits`, 21s) | TakeWeb | 554.8 | 1308.6 | 32 | All 5 tabs loaded (`5` WebProc) |
| 5 Tabs (`Cycled, LRU Cap=4`, 21s) | TakeWeb | **449.1** | **1064.4** | 26 | `4` live WebProc, 1 discarded |
| 10 Tabs (`1 Active, 9 Lazy`, 10s) | TakeWeb | **297.4** | **496.1** | 8 | 1 active WebProc + 9 lazy stubs |
| 10 Tabs (`Cycled, Default Limits`, 26s) | TakeWeb | 711.9 | 1888.1 | 50 | `8` live WebProc cap on 16 GiB RAM |
| 10 Tabs (`Cycled, LRU Cap=4`, 26s) | TakeWeb | **480.3** | **1098.4** | 26 | `4` live WebProc, 6 discarded |
| 1 Tab Cross-Origin (8 origins, 13s) | TakeWeb | **346.4** | **742.6** | 20 | `3` WebProc remaining after `takeweb-reap-idle` |
| 10 Tabs Active (Pre-Sleep, 15s cycle) | TakeWeb | 866.3 | 2318.7 | 62 | Peak before idle hibernation |
| 10 Tabs After Idle Hibernation (+22s) | TakeWeb | **268.5** | **471.4** | 8 | **`-69.0%` PSS**, **`-79.7%` RSS** |

### 5.2 Startup and Engine Speed (`--offline` Speed Suite)

| Browser / Mode | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TakeWeb Balanced (Cold, empty XDG) | 6029.4 | 7901.6 | 68.0 | 126.0 | 938.0 | 90.0 | 436.0 | 309.3 |
| TakeWeb Balanced (Warm) | **1301.8** | **3032.7** | **48.0** | **106.0** | 874.0 | 54.0 | **422.0** | **261.5** |
| TakeWeb Strict (Cold, empty XDG) | 5845.9 | 8088.7 | 60.0 | 260.0 | **700.0** | 120.0 | 780.0 | 312.9 |
| TakeWeb Strict (Warm) | 1423.9 | **2951.2** | 100.0 | 300.0 | **740.0** | **40.0** | 480.0 | 272.5 |

Moving `adblock-rust` loading off the GTK main thread reduced Cold Boot on empty `XDG_CACHE_HOME` from `~8.0 s` (`6.7-7.3 s` earlier) to `5.8-6.0 s` and Warm Boot to `1.30-1.42 s`. Remaining Cold Boot time in empty temporary profiles comes from Mesa `26.3.1` compiling Intel HD 5500 shaders into `mesa_shader_cache/`.

### 5.3 Adblock Split Cache, Idle Reaper, and Scroll Pacing

- **Split `adblock-rust` cache (`RuleTypes::NetworkOnly` + `CosmeticOnly` + lazy WebProcess load):**
  - A monolithic `8.0 MiB` `engine-*.dat` previously loaded in the UI process and eagerly in every `WebKitWebProcess`, adding `+10.2 MiB PSS / +9.8 MiB Private_Dirty` per `WebKitWebProcess`.
  - Splitting into `engine-*-cosmetic.dat` (`CosmeticOnly`, UI off-thread) and `engine-*-network.dat` (`NetworkOnly`, lazy-loaded in `libtakeweb_web_extension.so` only on the first active HTTP/HTTPS request) lowered 5-tab and 10-tab lazy PSS baselines by `81-94 MiB`.
- **Scroll frame pacing (`90` `requestAnimationFrame` frames across `1800` gradient/shadow DOM cards + `position: sticky; backdrop-filter: blur(12px)`):**
  - **Baseline** (3-run average on Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (up to `61 ms`), `3` frames `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (rejected): `34.7 FPS`, `max = 685 ms`, `8` frames `>33.3 ms` from Mesa EGL lock contention (`=1` kept).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + `WebKitSettings` features** (3 runs): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1-2` frames `>33.3 ms` (standalone `WEBKIT_FORCE_VBLANK_TIMER=1` averaged `59.2 FPS`, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Deprecated `WEBKIT_DISABLE_FRAME_RATE_LIMIT` was removed; Intel/AMD setups rely on the public `WebKitSettings` feature API (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, `UseGiantTiles`, `ForceCompositingMode`) plus opt-in `TAKEWEB_FORCE_VBLANK_TIMER=1`, while proprietary NVIDIA profiles continue setting `WEBKIT_FORCE_DMABUF_RENDERER=1` and `WEBKIT_FORCE_COMPOSITING_MODE=1`.

### 5.4 DoS Hardening & Anti-FP Throughput (Intel Core i5-5300U)

- **Rust URL / Adblock 100 KB DoS Micro-Benchmarks (`--release`):**
  - `UrlCleaner::clean_url` on `100 KB` query URL (`O(1)` `HashSet` + `16 KB` cap): `9.90 ms` -> **`1.94 µs`** (~5,100x faster)
  - `AdblockEngine::check_request` on `100 KB` padded tracker URL (`152,433` rules, fail-closed `16 KB` truncation): `1.263 ms` -> **`55.41 µs`** (~22.8x faster)
  - `host_matches_domain_list` (`50` domains on `100 KB` URL): `480 µs` -> **`1.53 µs`** (~314x faster)
  - `classify_tracker` (`50,000` non-matching URLs, zero-alloc suffix check): `1001.41 ms` -> **`69.61 ms`** (~14.4x faster; `100 KB` URL = **`0.74 µs`**)
- **Live WebKitGTK Privacy Audit ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):**
  - Balanced, Strict, and HTTP Worker/Strict-CSP modes passed all probes (`vulnerable: false`).
  - `getBoundingClientRect` (`10,000` calls): `312,500 ops/sec` (`32 ms`) in Balanced and `166,667 ops/sec` (`60 ms`) in Strict.

---

## 6. Reproducing These Benchmarks

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Pass `--mem-only` for RAM scenarios only, `--no-chrome` if Google Chrome is not installed, or omit `--offline` to use `DEFAULT_URLS_10` from [`benchmarks/benchmark.py`](benchmarks/benchmark.py).
