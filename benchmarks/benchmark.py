#!/usr/bin/env python3
"""
TakeWeb Reproducible Memory Benchmark Harness
Measures accurate PSS (Proportional Set Size) and RSS (Resident Set Size)
across the entire process tree using /proc/<pid>/smaps_rollup.
"""

import os
import sys
import time
import subprocess
import signal

URLS_5 = [
    "https://example.com",
    "https://duckduckgo.com",
    "https://en.wikipedia.org/wiki/Rust_(programming_language)",
    "https://github.com",
    "https://archlinux.org",
]

URLS_10 = [
    "https://example.com",
    "https://duckduckgo.com",
    "https://en.wikipedia.org/wiki/Rust_(programming_language)",
    "https://github.com",
    "https://archlinux.org",
    "https://news.ycombinator.com",
    "https://kernel.org",
    "https://crates.io",
    "https://reddit.com",
    "https://developer.mozilla.org",
]

def get_process_tree(pid):
    pids = [pid]
    try:
        children_str = subprocess.check_output(["pgrep", "-P", str(pid)]).decode()
        for child in children_str.strip().split():
            if child.isdigit():
                pids.extend(get_process_tree(int(child)))
    except (subprocess.CalledProcessError, FileNotFoundError):
        pass
    return pids

def get_memory_stats(pids):
    total_rss_kb = 0
    total_pss_kb = 0
    alive_pids = []
    
    for p in set(pids):
        smaps_rollup = f"/proc/{p}/smaps_rollup"
        if os.path.exists(smaps_rollup):
            alive_pids.append(p)
            try:
                with open(smaps_rollup, "r") as f:
                    for line in f:
                        if line.startswith("Rss:"):
                            total_rss_kb += int(line.split()[1])
                        elif line.startswith("Pss:"):
                            total_pss_kb += int(line.split()[1])
            except Exception:
                pass

    return {
        "pids": alive_pids,
        "rss_mib": total_rss_kb / 1024.0,
        "pss_mib": total_pss_kb / 1024.0,
    }

def terminate_tree(pids):
    for p in pids:
        try:
            os.kill(p, signal.SIGTERM)
        except OSError:
            pass
    time.sleep(0.5)
    for p in pids:
        try:
            os.kill(p, signal.SIGKILL)
        except OSError:
            pass

def run_test(label, urls, wait_secs=10, cycle=False):
    root_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    bin_path = os.path.join(root_dir, "target", "release", "takeweb")
    if not os.path.exists(bin_path):
        print(f"Error: Binary not found at {bin_path}. Run 'cargo build --release' first.")
        sys.exit(1)
        
    env = os.environ.copy()
    env["TAKEWEB_APP_ID"] = f"io.github.dezaetterg.TakeWeb.bench.{int(time.time() * 1000) % 100000}"
    env["TAKEWEB_SUSPEND_TIMEOUT_SECS"] = "300"
    env["TAKEWEB_HIBERNATE_TIMEOUT_SECS"] = "300"
    env["TAKEWEB_MAX_LIVE_TABS"] = "4"
    if cycle:
        env["TAKEWEB_TEST_CYCLE_TABS"] = "1"
    
    proc = subprocess.Popen([bin_path] + urls, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(wait_secs)
    
    pids = get_process_tree(proc.pid)
    stats = get_memory_stats(pids)
    
    terminate_tree(pids)
    try:
        proc.wait(timeout=2)
    except subprocess.TimeoutExpired:
        proc.kill()
        
    print(f"| {label:42} | {stats['pss_mib']:7.1f} MiB | {stats['rss_mib']:7.1f} MiB | {len(stats['pids']):5d} |")
    return stats

def main():
    print("\n" + "=" * 74)
    print(" TakeWeb Memory Benchmark Suite")
    print("=" * 74)
    print(f"| {'Scenario':42} | {'PSS':11} | {'RSS':11} | {'Procs':5} |")
    print("|" + "-" * 44 + "|" + "-" * 13 + "|" + "-" * 13 + "|" + "-" * 7 + "|")
    
    run_test("Cold Start (about:blank)", ["about:blank"], wait_secs=6)
    run_test("1 Tab (DuckDuckGo)", ["https://duckduckgo.com"], wait_secs=10)
    run_test("5 Tabs (1 Active, 4 Lazy)", URLS_5, wait_secs=12, cycle=False)
    run_test("5 Tabs (All Cycled, Max 4 Live via LRU)", URLS_5, wait_secs=18, cycle=True)
    run_test("10 Tabs (1 Active, 9 Lazy)", URLS_10, wait_secs=15, cycle=False)
    run_test("10 Tabs (All Cycled, Max 4 Live via LRU)", URLS_10, wait_secs=25, cycle=True)
    print("=" * 74 + "\n")

if __name__ == "__main__":
    main()
