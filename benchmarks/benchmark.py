#!/usr/bin/env python3
"""TakeWeb memory, startup, hibernation, and DOM/JS speed benchmark suite.

Measures real Linux process-tree PSS/RSS via /proc/<pid>/smaps_rollup in isolated
XDG directories, with optional side-by-side comparison against Google Chrome.
"""

import argparse
import dataclasses
import http.server
import json
import os
import shutil
import signal
import socketserver
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple


DEFAULT_URLS_10 = [
    "https://example.com",
    "https://duckduckgo.com",
    "https://en.wikipedia.org/wiki/WebKit",
    "https://news.ycombinator.com",
    "https://www.rust-lang.org",
    "https://archlinux.org",
    "https://httpbin.org/html",
    "https://www.gnu.org",
    "https://www.ietf.org",
    "https://www.w3.org",
]

HTML_BENCH = r"""<!doctype html>
<html>
<head><meta charset="utf-8"><title>TakeWeb Perf Bench</title></head>
<body>
<div id="root"></div>
<canvas id="c2d" width="512" height="512"></canvas>
<script>
(async function() {
    await new Promise(r => setTimeout(r, 120));
    const res = {};
    const now = () => performance.now();

    // 1. Tight JS numeric throughput
    let t0 = now();
    let acc = 0;
    for (let k = 0; k < 200; k++) {
        const arr = new Float64Array(4096);
        for (let i = 0; i < 4096; i++) arr[i] = (i * 1.13 + k) % 97.3;
        let s = 0;
        for (let i = 0; i < 4096; i++) s += arr[i] * 0.991;
        acc += s;
    }
    res.js_numeric_ms = +(now() - t0).toFixed(2);

    // 2. Date constructor + timestamp coercion throughput
    t0 = now();
    let dSum = 0;
    for (let i = 0; i < 20000; i++) {
        const d = new Date(1700000000000 + i * 1000);
        dSum += d.getTime() & 255;
    }
    res.js_date_ms = +(now() - t0).toFixed(2);

    // 3. DOM create + layout thrash + ClientRects (SPA/React + anti-FP path)
    const root = document.getElementById('root');
    t0 = now();
    for (let b = 0; b < 400; b++) {
        const card = document.createElement('div');
        card.className = 'card';
        card.setAttribute('style', 'display:inline-block;padding:4px;font-family:Inter,Arial,sans-serif;');
        card.innerHTML = '<span style="font-size:13px">Item ' + b + ' content text</span>';
        root.appendChild(card);
    }
    const cards = root.children;
    let rectSum = 0;
    for (let pass = 0; pass < 15; pass++) {
        for (let i = 0; i < cards.length; i++) {
            const el = cards[i];
            rectSum += el.offsetWidth + el.offsetHeight;
            const r = el.getBoundingClientRect();
            rectSum += r.width + r.height;
        }
    }
    res.dom_layout_rects_ms = +(now() - t0).toFixed(2);

    // 4. CSS font probing + width reflow stress
    t0 = now();
    const probe = document.createElement('span');
    probe.textContent = 'mmmmmmmmmmlliWWWWWWWWWW';
    root.appendChild(probe);
    let fontAcc = 0;
    const families = ['Arial', 'Times New Roman', 'Helvetica Neue', 'Georgia', 'Roboto', 'Bookman Old Style', 'Noto Sans', 'monospace'];
    for (let i = 0; i < 500; i++) {
        probe.style.fontFamily = families[i % families.length];
        fontAcc += probe.offsetWidth;
    }
    res.style_font_probe_ms = +(now() - t0).toFixed(2);

    // 5. Canvas 2D draw + readback + snapshot export
    const c2d = document.getElementById('c2d');
    const ctx = c2d.getContext('2d');
    t0 = now();
    for (let i = 0; i < 120; i++) {
        ctx.fillStyle = `rgb(${i % 255}, ${(i * 3) % 255}, ${(i * 7) % 255})`;
        ctx.fillRect((i * 11) % 400, (i * 17) % 400, 90, 90);
        ctx.font = '16px sans-serif';
        ctx.fillText('Frame ' + i, 20, 40 + (i % 300));
    }
    const img = ctx.getImageData(0, 0, 512, 512);
    const dataUrlLen = c2d.toDataURL().length;
    res.canvas_2d_ms = +(now() - t0).toFixed(2);

    // 6. rAF scroll pacing (25 frames)
    const spacer = document.createElement('div');
    spacer.style.height = '4000px';
    root.appendChild(spacer);
    t0 = now();
    for (let f = 0; f < 25; f++) {
        await new Promise(r => requestAnimationFrame(() => {
            window.scrollTo(0, f * 120);
            r();
        }));
    }
    res.raf_25frames_ms = +(now() - t0).toFixed(2);
    res.checksum = Math.round(acc + dSum + rectSum + fontAcc + img.data.length + dataUrlLen);

    await fetch('/result', {
        method: 'POST',
        headers: {'Content-Type': 'application/json'},
        body: JSON.stringify(res)
    });
})();
</script>
</body>
</html>
"""


def make_fixture_page(idx: int) -> bytes:
    """Generates a moderately complex local HTML/DOM/Canvas fixture page for --offline tests."""
    items = "".join(
        f"<article class='card' style='margin:6px;padding:8px;border:1px solid #444'>"
        f"<h3>Article #{idx}.{i}</h3><p>Fixture content block {i} with layout text and inline links.</p>"
        f"</article>"
        for i in range(60)
    )
    return (
        f"<!doctype html><html><head><meta charset='utf-8'><title>Fixture Tab {idx}</title></head>"
        f"<body style='font-family:sans-serif'><h1>Fixture Page {idx}</h1>"
        f"<canvas id='c' width='320' height='180'></canvas><main>{items}</main>"
        f"<script>const c=document.getElementById('c').getContext('2d');"
        f"c.fillStyle='#2a7ae2';c.fillRect(0,0,320,180);c.fillStyle='#fff';c.fillText('Tab {idx}',20,40);"
        f"window.__loaded = document.querySelectorAll('.card').length;</script></body></html>"
    ).encode("utf-8")


class BenchHandler(http.server.BaseHTTPRequestHandler):
    result: Optional[Dict[str, Any]] = None
    event: Optional[threading.Event] = None

    def do_GET(self) -> None:
        if self.path == "/ping":
            payload = b"<!doctype html><script>fetch('/pong',{method:'POST',body:'{}'})</script>"
        elif self.path.startswith("/fixture/"):
            try:
                idx = int(self.path.split("/")[-1].split(".")[0])
            except ValueError:
                idx = 0
            payload = make_fixture_page(idx)
        else:
            payload = HTML_BENCH.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length).decode("utf-8")
        BenchHandler.result = json.loads(body)
        if BenchHandler.event is not None:
            BenchHandler.event.set()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"ok")

    def log_message(self, format: str, *args: Any) -> None:
        return


def _collect_descendants(root_pid: int) -> List[int]:
    """Builds process tree in one pass over /proc/<pid>/stat without spawning pgrep."""
    children: Dict[int, List[int]] = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        pid = int(entry)
        try:
            with open(f"/proc/{pid}/stat", "r", encoding="utf-8", errors="ignore") as f:
                stat = f.read()
            rparen = stat.rfind(")")
            if rparen < 0:
                continue
            fields = stat[rparen + 2 :].split()
            # fields[0] = state ('Z' for zombie), fields[1] = ppid
            if fields[0] == "Z":
                continue
            ppid = int(fields[1])
            children.setdefault(ppid, []).append(pid)
        except OSError:
            continue

    pids: List[int] = []
    queue = [root_pid]
    seen = set()
    while queue:
        cur = queue.pop(0)
        if cur in seen:
            continue
        seen.add(cur)
        if os.path.exists(f"/proc/{cur}"):
            pids.append(cur)
            queue.extend(children.get(cur, []))
    return pids


def measure_tree_memory(root_pid: int) -> Tuple[float, float, int]:
    """Returns (total_pss_mib, total_rss_mib, process_count) across root_pid and descendants."""
    pids = _collect_descendants(root_pid)
    total_pss_kb = 0
    total_rss_kb = 0
    live_count = 0
    page_size_kb = os.sysconf("SC_PAGE_SIZE") // 1024

    for pid in pids:
        pss_kb = None
        rss_kb = None
        try:
            with open(f"/proc/{pid}/smaps_rollup", "r", encoding="utf-8", errors="ignore") as f:
                for line in f:
                    if line.startswith("Pss:"):
                        pss_kb = int(line.split()[1])
                    elif line.startswith("Rss:"):
                        rss_kb = int(line.split()[1])
            live_count += 1
        except OSError:
            try:
                with open(f"/proc/{pid}/statm", "r", encoding="utf-8", errors="ignore") as f:
                    parts = f.read().split()
                rss_kb = int(parts[1]) * page_size_kb
                pss_kb = rss_kb
                live_count += 1
            except OSError:
                continue

        total_pss_kb += pss_kb or 0
        total_rss_kb += rss_kb or 0

    return round(total_pss_kb / 1024.0, 1), round(total_rss_kb / 1024.0, 1), live_count


def terminate_process_group(proc: subprocess.Popen[bytes]) -> None:
    """Terminates the entire launched browser session cleanly so children cannot leak."""
    try:
        os.killpg(proc.pid, signal.SIGTERM)
        proc.wait(timeout=4)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
    except ProcessLookupError:
        pass
    time.sleep(0.4)


def make_isolated_takeweb_env(
    xdg_root: Path,
    app_suffix: str,
    cycle: bool = False,
    cycle_ms: int = 1200,
    max_live_tabs: Optional[int] = None,
    suspend_secs: Optional[int] = None,
    hibernate_secs: Optional[int] = None,
    min_inactive_secs: Optional[int] = None,
    strict_fp: Optional[bool] = None,
) -> Dict[str, str]:
    env = os.environ.copy()
    data_dir = xdg_root / "data"
    cfg_dir = xdg_root / "config"
    cache_dir = xdg_root / "cache"
    data_dir.mkdir(parents=True, exist_ok=True)
    cfg_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    env["XDG_DATA_HOME"] = str(data_dir)
    env["XDG_CONFIG_HOME"] = str(cfg_dir)
    env["XDG_CACHE_HOME"] = str(cache_dir)
    env["TAKEWEB_APP_ID"] = f"com.takeweb.Bench.p{os.getpid()}.s{app_suffix}"
    env.setdefault("GSETTINGS_BACKEND", "memory")

    if cycle:
        env["TAKEWEB_TEST_CYCLE_TABS"] = "1"
        env["TAKEWEB_TEST_CYCLE_MS"] = str(cycle_ms)
    else:
        env.pop("TAKEWEB_TEST_CYCLE_TABS", None)

    for key, val in [
        ("TAKEWEB_MAX_LIVE_TABS", max_live_tabs),
        ("TAKEWEB_SUSPEND_TIMEOUT_SECS", suspend_secs),
        ("TAKEWEB_HIBERNATE_TIMEOUT_SECS", hibernate_secs),
        ("TAKEWEB_MIN_INACTIVE_AGE_SECS", min_inactive_secs),
    ]:
        if val is not None:
            env[key] = str(val)
        else:
            env.pop(key, None)

    if strict_fp is not None:
        db_dir = data_dir / "takeweb"
        db_dir.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(db_dir / "browser.db")
        conn.execute(
            "CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)"
        )
        conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES ('shield_strict_fingerprint', ?)",
            ("true" if strict_fp else "false",),
        )
        conn.commit()
        conn.close()

    return env


def make_isolated_librewolf_env(tmp_root: Path) -> Tuple[Dict[str, str], Path]:
    env = os.environ.copy()
    data_dir = tmp_root / "data"
    cfg_dir = tmp_root / "config"
    cache_dir = tmp_root / "cache"
    profile_dir = tmp_root / "profile"
    for d in (data_dir, cfg_dir, cache_dir, profile_dir):
        d.mkdir(parents=True, exist_ok=True)

    env["XDG_DATA_HOME"] = str(data_dir)
    env["XDG_CONFIG_HOME"] = str(cfg_dir)
    env["XDG_CACHE_HOME"] = str(cache_dir)
    env["MOZ_NO_REMOTE"] = "1"

    (profile_dir / "user.js").write_text(
        'user_pref("browser.startup.homepage_override.mstone", "ignore");\n'
        'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        'user_pref("browser.sessionstore.resume_from_crash", false);\n'
        'user_pref("datareporting.policy.firstRunURL", "");\n',
        encoding="utf-8",
    )
    return env, profile_dir


def build_librewolf_cmd(
    librewolf_bin: str, profile_dir: Path, urls: Optional[List[str]] = None
) -> List[str]:
    return [
        librewolf_bin,
        "--no-remote",
        "--new-instance",
        "--profile",
        str(profile_dir),
    ] + (urls or [])


@dataclasses.dataclass
class MemoryScenarioResult:
    browser: str
    scenario: str
    pss_mib: float
    rss_mib: float
    procs: int
    extra: str = ""


def resolve_takeweb_binary(explicit: Optional[str]) -> str:
    if explicit:
        return explicit
    repo_root = Path(__file__).resolve().parent.parent
    release_bin = repo_root / "target" / "release" / "takeweb"
    if release_bin.exists():
        return str(release_bin)
    debug_bin = repo_root / "target" / "debug" / "takeweb"
    if debug_bin.exists():
        return str(debug_bin)
    raise FileNotFoundError(
        f"TakeWeb binary not found at {release_bin} or {debug_bin}. Run `cargo build --release` first."
    )


def resolve_chrome_binary(explicit: Optional[str]) -> Optional[str]:
    if explicit:
        return explicit if shutil.which(explicit) or Path(explicit).exists() else None
    for candidate in ("/usr/bin/google-chrome", "google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(candidate)
        if found:
            return found
    return None


def resolve_librewolf_binary(explicit: Optional[str]) -> Optional[str]:
    if explicit:
        return explicit if shutil.which(explicit) or Path(explicit).exists() else None
    for candidate in ("/usr/bin/librewolf", "/usr/local/bin/librewolf", "librewolf"):
        found = shutil.which(candidate)
        if found:
            return found
    return None


def run_memory_scenario(
    browser_label: str,
    cmd: List[str],
    env: Dict[str, str],
    scenario: str,
    wait_secs: float,
    tmp_dir: Optional[Path],
) -> MemoryScenarioResult:
    print(f"  Running [{browser_label}] {scenario} ({wait_secs:.0f}s)...", flush=True)
    proc = subprocess.Popen(
        cmd,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        time.sleep(wait_secs)
        pss, rss, procs = measure_tree_memory(proc.pid)
    finally:
        terminate_process_group(proc)
        if tmp_dir is not None:
            shutil.rmtree(tmp_dir, ignore_errors=True)
    print(f"    -> PSS: {pss:.1f} MiB | RSS: {rss:.1f} MiB | Procs: {procs}", flush=True)
    return MemoryScenarioResult(browser_label, scenario, pss, rss, procs)


def run_sleep_hibernation_test(
    takeweb_bin: str, urls: List[str]
) -> Tuple[MemoryScenarioResult, MemoryScenarioResult]:
    tmp = Path(tempfile.mkdtemp(prefix="tw_bench_sleep_"))
    env = make_isolated_takeweb_env(
        tmp,
        "sleep",
        cycle=True,
        cycle_ms=900,
        max_live_tabs=len(urls),
        suspend_secs=5,
        hibernate_secs=10,
    )
    cycle_wait = 2.0 + len(urls) * 0.9 + 4.0
    print(
        f"  Running [TakeWeb Hibernation] {len(urls)} tabs cycle ({cycle_wait:.0f}s) + 22s idle sleep...",
        flush=True,
    )
    proc = subprocess.Popen(
        [takeweb_bin] + urls,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        time.sleep(cycle_wait)
        pss_before, rss_before, procs_before = measure_tree_memory(proc.pid)
        time.sleep(22.0)
        pss_after, rss_after, procs_after = measure_tree_memory(proc.pid)
    finally:
        terminate_process_group(proc)
        shutil.rmtree(tmp, ignore_errors=True)

    delta_pct = ((pss_after - pss_before) / pss_before * 100.0) if pss_before > 0 else 0.0
    delta_label = f"{delta_pct:+.1f}%"
    print(
        f"    -> Before Sleep: {pss_before:.1f} MiB ({procs_before} procs) | "
        f"After 22s Idle Hibernation: {pss_after:.1f} MiB ({procs_after} procs, {delta_label})",
        flush=True,
    )
    return (
        MemoryScenarioResult(
            "TakeWeb", "10 Tabs Active (Pre-Sleep)", pss_before, rss_before, procs_before
        ),
        MemoryScenarioResult(
            "TakeWeb",
            "10 Tabs After Idle Hibernation",
            pss_after,
            rss_after,
            procs_after,
            extra=delta_label,
        ),
    )


def _count_web_processes(root_pid: int) -> int:
    count = 0
    for pid in _collect_descendants(root_pid):
        try:
            with open(f"/proc/{pid}/comm", "r", encoding="utf-8", errors="ignore") as f:
                if f.read().strip().startswith("WebKitWebProces"):
                    count += 1
        except OSError:
            continue
    return count


def run_cross_origin_cache_test(takeweb_bin: str, hops: int = 8) -> MemoryScenarioResult:
    """Navigates a single tab across `hops` distinct loopback origins (127.0.0.1..N)
    to verify WebKitGTK's WebProcessCache does not leak zombie child processes in RAM.
    """
    ports: List[int] = []
    servers: List[socketserver.TCPServer] = []
    threads: List[threading.Thread] = []

    class HopHandler(http.server.BaseHTTPRequestHandler):
        hop_idx: int = 0

        def do_GET(self) -> None:
            idx = self.hop_idx
            next_script = ""
            if idx + 1 < hops:
                next_ip = f"127.0.0.{idx + 2}"
                next_port = ports[idx + 1]
                next_script = (
                    f"setTimeout(() => {{ window.location.href = 'http://{next_ip}:{next_port}/hop/{idx + 2}'; }}, 650);"
                )
            body = (
                f"<!doctype html><html><head><meta charset='utf-8'><title>Origin {idx + 1}</title></head>"
                f"<body><h1>Cross-Origin Hop {idx + 1}/{hops}</h1>"
                f"<script>"
                f"window.__alloc = new Uint8Array(1024 * 1024);"
                f"for (let i = 0; i < 1024; i++) window.__alloc[i * 1024] = i & 255;"
                f"{next_script}"
                f"</script></body></html>"
            ).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format: str, *args: Any) -> None:
            return

    for i in range(hops):
        ip = f"127.0.0.{i + 1}"
        handler_cls = type(f"HopHandler{i}", (HopHandler,), {"hop_idx": i})
        srv = socketserver.TCPServer((ip, 0), handler_cls)
        ports.append(srv.server_address[1])
        servers.append(srv)
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        threads.append(t)

    tmp = Path(tempfile.mkdtemp(prefix="tw_bench_xorigin_"))
    env = make_isolated_takeweb_env(tmp, "xorigin")
    start_url = f"http://127.0.0.1:{ports[0]}/hop/1"
    wait_secs = 2.0 + hops * 0.9 + 3.5
    print(
        f"  Running [TakeWeb Cross-Origin] 1 tab x {hops} origins ({wait_secs:.0f}s)...",
        flush=True,
    )
    proc = subprocess.Popen(
        [takeweb_bin, start_url],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    wp_count = 0
    try:
        time.sleep(wait_secs)
        pss, rss, procs = measure_tree_memory(proc.pid)
        wp_count = _count_web_processes(proc.pid)
    finally:
        terminate_process_group(proc)
        shutil.rmtree(tmp, ignore_errors=True)
        for srv in servers:
            srv.shutdown()
            srv.server_close()

    extra = f"{wp_count} WebProc"
    print(
        f"    -> PSS: {pss:.1f} MiB | RSS: {rss:.1f} MiB | Procs: {procs} ({extra})",
        flush=True,
    )
    return MemoryScenarioResult(
        "TakeWeb",
        f"1 Tab Cross-Origin ({hops} origins)",
        pss,
        rss,
        procs,
        extra=extra,
    )


def run_single_speed_probe(
    label: str, cmd_prefix: List[str], env: Dict[str, str], port: int, path: str = "/bench.html"
) -> Dict[str, Any]:
    BenchHandler.result = None
    BenchHandler.event = threading.Event()
    url = f"http://127.0.0.1:{port}{path}"
    start = time.monotonic()
    proc = subprocess.Popen(
        cmd_prefix + [url],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        ok = BenchHandler.event.wait(timeout=35.0)
        wall_ms = round((time.monotonic() - start) * 1000.0, 1)
        pss, rss, procs = measure_tree_memory(proc.pid)
    finally:
        terminate_process_group(proc)
    return {
        "label": label,
        "ok": ok,
        "wall_ms": wall_ms,
        "pss_mib": pss,
        "rss_mib": rss,
        "procs": procs,
        "metrics": BenchHandler.result or {},
    }


def run_speed_suite(
    takeweb_bin: str,
    chrome_bin: Optional[str],
    librewolf_bin: Optional[str] = None,
) -> List[Dict[str, Any]]:
    results: List[Dict[str, Any]] = []
    with socketserver.TCPServer(("127.0.0.1", 0), BenchHandler) as srv:
        port = srv.server_address[1]
        thread = threading.Thread(target=srv.serve_forever, daemon=True)
        thread.start()
        try:
            if chrome_bin:
                tmp_cb = Path(tempfile.mkdtemp(prefix="tw_spd_chrome_boot_"))
                chrome_boot_cmd = [
                    chrome_bin,
                    f"--user-data-dir={tmp_cb}",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-sync",
                    "--password-store=basic",
                ]
                try:
                    cold_boot = run_single_speed_probe("Google Chrome (Cold Boot)", chrome_boot_cmd, os.environ.copy(), port, "/ping")
                finally:
                    shutil.rmtree(tmp_cb, ignore_errors=True)

                tmp_c = Path(tempfile.mkdtemp(prefix="tw_spd_chrome_"))
                chrome_cmd = [
                    chrome_bin,
                    f"--user-data-dir={tmp_c}",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-sync",
                    "--password-store=basic",
                ]
                try:
                    cold = run_single_speed_probe("Google Chrome (Cold)", chrome_cmd, os.environ.copy(), port)
                    boot = run_single_speed_probe("Google Chrome (Warm Boot)", chrome_cmd, os.environ.copy(), port, "/ping")
                    warm = run_single_speed_probe("Google Chrome (Warm)", chrome_cmd, os.environ.copy(), port)
                    cold["boot_ms"] = cold_boot["wall_ms"]
                    warm["boot_ms"] = boot["wall_ms"]
                    results.extend([cold, warm])
                finally:
                    shutil.rmtree(tmp_c, ignore_errors=True)

            if librewolf_bin:
                tmp_lb = Path(tempfile.mkdtemp(prefix="tw_spd_librewolf_boot_"))
                env_lb, prof_lb = make_isolated_librewolf_env(tmp_lb)
                try:
                    cold_boot = run_single_speed_probe(
                        "LibreWolf (Cold Boot)",
                        build_librewolf_cmd(librewolf_bin, prof_lb),
                        env_lb,
                        port,
                        "/ping",
                    )
                finally:
                    shutil.rmtree(tmp_lb, ignore_errors=True)

                tmp_l = Path(tempfile.mkdtemp(prefix="tw_spd_librewolf_"))
                env_l, prof_l = make_isolated_librewolf_env(tmp_l)
                lw_cmd = build_librewolf_cmd(librewolf_bin, prof_l)
                try:
                    cold = run_single_speed_probe("LibreWolf (Cold)", lw_cmd, env_l, port)
                    boot = run_single_speed_probe("LibreWolf (Warm Boot)", lw_cmd, env_l, port, "/ping")
                    warm = run_single_speed_probe("LibreWolf (Warm)", lw_cmd, env_l, port)
                    cold["boot_ms"] = cold_boot["wall_ms"]
                    warm["boot_ms"] = boot["wall_ms"]
                    results.extend([cold, warm])
                finally:
                    shutil.rmtree(tmp_l, ignore_errors=True)

            for mode_name, strict in [("Balanced", False), ("Strict", True)]:
                tmp_tb = Path(tempfile.mkdtemp(prefix=f"tw_spd_{mode_name.lower()}_boot_"))
                env_b = make_isolated_takeweb_env(tmp_tb, f"spdb_{mode_name}", strict_fp=strict)
                try:
                    cold_boot = run_single_speed_probe(
                        f"TakeWeb {mode_name} (Cold Boot)", [takeweb_bin], env_b, port, "/ping"
                    )
                finally:
                    shutil.rmtree(tmp_tb, ignore_errors=True)

                tmp_t = Path(tempfile.mkdtemp(prefix=f"tw_spd_{mode_name.lower()}_"))
                env = make_isolated_takeweb_env(tmp_t, f"spd_{mode_name}", strict_fp=strict)
                try:
                    cold = run_single_speed_probe(
                        f"TakeWeb {mode_name} (Cold)", [takeweb_bin], env, port
                    )
                    boot = run_single_speed_probe(
                        f"TakeWeb {mode_name} (Warm Boot)", [takeweb_bin], env, port, "/ping"
                    )
                    warm = run_single_speed_probe(
                        f"TakeWeb {mode_name} (Warm)", [takeweb_bin], env, port
                    )
                    cold["boot_ms"] = cold_boot["wall_ms"]
                    warm["boot_ms"] = boot["wall_ms"]
                    results.extend([cold, warm])
                finally:
                    shutil.rmtree(tmp_t, ignore_errors=True)
        finally:
            srv.shutdown()
    return results


def print_memory_table(rows: List[MemoryScenarioResult]) -> None:
    print("\n" + "=" * 86)
    print(f"{'Browser':<14} | {'Scenario':<38} | {'PSS (MiB)':>9} | {'RSS (MiB)':>9} | {'Procs':>5}")
    print("-" * 86)
    for r in rows:
        label = f"{r.scenario} ({r.extra})" if r.extra else r.scenario
        print(f"{r.browser:<14} | {label:<38} | {r.pss_mib:>9.1f} | {r.rss_mib:>9.1f} | {r.procs:>5}")
    print("=" * 86)


def print_speed_table(rows: List[Dict[str, Any]]) -> None:
    if not rows:
        return
    print("\n" + "=" * 108)
    print(
        f"{'Browser / Mode':<28} | {'Boot ms':>9} | {'Total ms':>9} | {'JS ms':>6} | {'DOM/Rect':>8} | "
        f"{'Font ms':>7} | {'Canvas':>6} | {'rAF25':>6} | {'PSS':>6}"
    )
    print("-" * 108)
    for r in rows:
        m = r.get("metrics") or {}
        print(
            f"{r['label']:<28} | {r.get('boot_ms', r['wall_ms']):>7.1f}ms | {r['wall_ms']:>7.1f}ms | "
            f"{m.get('js_numeric_ms', -1):>6.1f} | {m.get('dom_layout_rects_ms', -1):>8.1f} | "
            f"{m.get('style_font_probe_ms', -1):>7.1f} | {m.get('canvas_2d_ms', -1):>6.1f} | "
            f"{m.get('raf_25frames_ms', -1):>6.1f} | {r['pss_mib']:>5.1f}M"
        )
    print("=" * 108)


def main() -> int:
    parser = argparse.ArgumentParser(description="TakeWeb performance and memory benchmark suite")
    parser.add_argument("--binary", help="Path to takeweb binary (defaults to target/release/takeweb)")
    parser.add_argument("--chrome-bin", help="Path to Google Chrome / Chromium binary")
    parser.add_argument("--no-chrome", action="store_true", help="Skip Google Chrome comparison")
    parser.add_argument("--librewolf-bin", help="Path to LibreWolf binary")
    parser.add_argument("--no-librewolf", action="store_true", help="Skip LibreWolf comparison")
    parser.add_argument("--quick", action="store_true", help="Run fast subset of scenarios")
    parser.add_argument("--speed", action="store_true", help="Run Startup + JS/DOM/Font/Canvas speed suite")
    parser.add_argument("--sleep-test", action="store_true", help="Run idle background hibernation test")
    parser.add_argument("--cross-origin-test", action="store_true", help="Run 8-hop cross-origin WebProcessCache test")
    parser.add_argument("--mem-only", action="store_true", help="Run only RAM scenarios")
    parser.add_argument("--offline", action="store_true", help="Serve local fixture URLs instead of live internet")
    parser.add_argument("--json", help="Optional path to write full JSON benchmark report")
    args = parser.parse_args()

    takeweb_bin = resolve_takeweb_binary(args.binary)
    chrome_bin = None if args.no_chrome else resolve_chrome_binary(args.chrome_bin)
    librewolf_bin = None if args.no_librewolf else resolve_librewolf_binary(args.librewolf_bin)

    run_speed = args.speed or (not args.mem_only and not args.sleep_test and not args.cross_origin_test)
    run_sleep = args.sleep_test or (
        not args.quick and not args.speed and not args.mem_only and not args.cross_origin_test
    )
    run_cross_origin = args.cross_origin_test or (
        not args.quick and not args.speed and not args.sleep_test
    )
    run_mem_matrix = not args.cross_origin_test and (
        args.mem_only or not (args.speed or args.sleep_test)
    )

    print(f"TakeWeb binary : {takeweb_bin}")
    print(f"Chrome binary  : {chrome_bin or 'not installed / skipped'}")
    print(f"LibreWolf bin  : {librewolf_bin or 'not installed / skipped'}")

    fixture_srv = None
    fixture_thread = None
    if args.offline:
        fixture_srv = socketserver.TCPServer(("127.0.0.1", 0), BenchHandler)
        port = fixture_srv.server_address[1]
        fixture_thread = threading.Thread(target=fixture_srv.serve_forever, daemon=True)
        fixture_thread.start()
        urls_10 = [f"http://127.0.0.1:{port}/fixture/{i}.html" for i in range(10)]
    else:
        urls_10 = DEFAULT_URLS_10
    urls_5 = urls_10[:5]

    mem_results: List[MemoryScenarioResult] = []
    speed_results: List[Dict[str, Any]] = []

    try:
        if run_mem_matrix:
            scenarios: List[Tuple[str, List[str], float, bool, Optional[int]]] = [
                ("Cold Start (about:blank)", ["about:blank"], 5.0, False, None),
                ("1 Tab (Main Page)", [urls_10[1]], 8.0, False, None),
            ]
            if not args.quick:
                scenarios.extend([
                    ("5 Tabs (1 Active, 4 Lazy)", urls_5, 9.0, False, None),
                    ("5 Tabs (Cycled, Default Limits)", urls_5, 21.0, True, None),
                    ("5 Tabs (Cycled, LRU Cap=4)", urls_5, 21.0, True, 4),
                ])
            scenarios.extend([
                ("10 Tabs (1 Active, 9 Lazy)", urls_10, 10.0, False, None),
                ("10 Tabs (Cycled, Default Limits)", urls_10, 26.0, True, None),
                ("10 Tabs (Cycled, LRU Cap=4)", urls_10, 26.0, True, 4),
            ])

            for idx, (label, sc_urls, wait_s, cycle, cap) in enumerate(scenarios):
                tmp = Path(tempfile.mkdtemp(prefix="tw_bench_mem_"))
                env = make_isolated_takeweb_env(
                    tmp, f"m{idx}", cycle=cycle, cycle_ms=1200, max_live_tabs=cap
                )
                mem_results.append(
                    run_memory_scenario("TakeWeb", [takeweb_bin] + sc_urls, env, label, wait_s, tmp)
                )

            if chrome_bin:
                chrome_scenarios = [
                    ("Cold Start (about:blank)", ["about:blank"], 5.0),
                    ("1 Tab (Main Page)", [urls_10[1]], 8.0),
                    ("10 Tabs (Loaded)", urls_10, 14.0),
                ]
                if not args.quick:
                    chrome_scenarios.insert(2, ("5 Tabs (Loaded)", urls_5, 11.0))
                for label, sc_urls, wait_s in chrome_scenarios:
                    tmp_c = Path(tempfile.mkdtemp(prefix="tw_bench_chrome_"))
                    cmd = [
                        chrome_bin,
                        f"--user-data-dir={tmp_c}",
                        "--no-first-run",
                        "--no-default-browser-check",
                        "--disable-sync",
                        "--password-store=basic",
                    ] + sc_urls
                    mem_results.append(
                        run_memory_scenario("Google Chrome", cmd, os.environ.copy(), label, wait_s, tmp_c)
                    )

            if librewolf_bin:
                librewolf_scenarios = [
                    ("Cold Start (about:blank)", ["about:blank"], 5.0),
                    ("1 Tab (Main Page)", [urls_10[1]], 8.0),
                    ("10 Tabs (Loaded)", urls_10, 14.0),
                ]
                if not args.quick:
                    librewolf_scenarios.insert(2, ("5 Tabs (Loaded)", urls_5, 11.0))
                for label, sc_urls, wait_s in librewolf_scenarios:
                    tmp_l = Path(tempfile.mkdtemp(prefix="tw_bench_librewolf_"))
                    env_l, prof_l = make_isolated_librewolf_env(tmp_l)
                    cmd = build_librewolf_cmd(librewolf_bin, prof_l, sc_urls)
                    mem_results.append(
                        run_memory_scenario("LibreWolf", cmd, env_l, label, wait_s, tmp_l)
                    )

        if run_cross_origin:
            mem_results.append(run_cross_origin_cache_test(takeweb_bin))

        if run_sleep:
            pre_res, post_res = run_sleep_hibernation_test(takeweb_bin, urls_10)
            mem_results.extend([pre_res, post_res])

        if run_speed:
            print("\nRunning Startup / JS / DOM / Font / Canvas / rAF speed suite...", flush=True)
            speed_results = run_speed_suite(takeweb_bin, chrome_bin, librewolf_bin)

    finally:
        if fixture_srv is not None:
            fixture_srv.shutdown()
            fixture_srv.server_close()

    print_memory_table(mem_results)
    print_speed_table(speed_results)

    if args.json:
        payload = {
            "takeweb_binary": takeweb_bin,
            "chrome_binary": chrome_bin,
            "librewolf_binary": librewolf_bin,
            "memory": [dataclasses.asdict(r) for r in mem_results],
            "speed": speed_results,
        }
        Path(args.json).write_text(json.dumps(payload, indent=2), encoding="utf-8")
        print(f"Saved JSON report to {args.json}")

    return 0


if __name__ == "__main__":
    sys.exit(main())
