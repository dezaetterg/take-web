use std::env;

use super::gpu::{
    detect_gpu_vendor, detect_has_render_node, detect_is_vm, detect_vaapi_vendor,
    is_software_rendering_forced, should_disable_dmabuf, vaapi_enabled,
};
use super::profile::{detect_hardware_profile, painting_threads_for};

pub fn low_memory(ratio: f64) -> bool {
    ratio < 0.15
}

#[cfg(test)]
pub(crate) fn should_suspend_background(ratio: f64) -> bool {
    low_memory(ratio)
}

pub fn parse_meminfo_ratio(meminfo: &str) -> Option<f64> {
    let mut mem_total = None;
    let mut mem_available = None;

    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            if let Some(val_str) = rest.split_whitespace().next() {
                if let Ok(val) = val_str.parse::<u64>() {
                    mem_total = Some(val);
                }
            }
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            if let Some(val_str) = rest.split_whitespace().next() {
                if let Ok(val) = val_str.parse::<u64>() {
                    mem_available = Some(val);
                }
            }
        }
    }

    match (mem_total, mem_available) {
        (Some(total), Some(available)) if total > 0 => Some(available as f64 / total as f64),
        _ => None,
    }
}

pub fn parse_meminfo_total_mb(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            if let Some(val_str) = rest.split_whitespace().next() {
                if let Ok(val) = val_str.parse::<u64>() {
                    return Some(val / 1024);
                }
            }
        }
    }
    None
}

/// Dynamic WebKit memory pressure plan based on physical RAM and memory pressure:
/// Returns (limit_mb, conservative_threshold, strict_threshold, kill_threshold).
pub fn calculate_memory_pressure_plan(
    total_ram_mb: u64,
    is_low_mem: bool,
) -> (u32, f64, f64, f64) {
    if total_ram_mb <= 4096 || is_low_mem {
        // Systems with <= 4GB RAM or low available RAM: cap at 256 MB, trim aggressively
        (256, 0.35, 0.55, 0.85)
    } else if total_ram_mb <= 8192 {
        // Systems with <= 8GB RAM: cap at 320 MB
        (320, 0.40, 0.60, 0.88)
    } else {
        // High RAM systems (> 8GB): cap at 384 MB
        (384, 0.45, 0.65, 0.90)
    }
}

pub fn detect_memory_pressure_plan() -> (u32, f64, f64, f64) {
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total_mb = parse_meminfo_total_mb(&meminfo).unwrap_or(8192);
    let ratio = parse_meminfo_ratio(&meminfo).unwrap_or(0.5);
    let is_low = low_memory(ratio);
    calculate_memory_pressure_plan(total_mb, is_low)
}

/// WebKitWebProcess memory pressure plan (passed to `WebContextBuilder::memory_pressure_settings`):
/// triggers conservative/strict GC and image/decoded cache eviction early (~300-512 MB), while
/// giving active heavy SPAs headroom up to the hard kill threshold (691-1843 MB) so a single
/// runaway tab cannot grow to gigabytes and invoke the Linux OOM killer.
pub fn calculate_web_process_memory_pressure_plan(
    total_ram_mb: u64,
    is_low_mem: bool,
) -> (u32, f64, f64, f64) {
    if total_ram_mb <= 4096 || is_low_mem {
        (640, 0.32, 0.52, 0.88)
    } else if total_ram_mb <= 8192 {
        (1024, 0.25, 0.45, 0.88)
    } else {
        (1536, 0.20, 0.36, 0.88)
    }
}

pub fn detect_web_process_memory_pressure_plan() -> (u32, f64, f64, f64) {
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total_mb = parse_meminfo_total_mb(&meminfo).unwrap_or(8192);
    let ratio = parse_meminfo_ratio(&meminfo).unwrap_or(0.5);
    let is_low = low_memory(ratio);
    calculate_web_process_memory_pressure_plan(total_mb, is_low)
}

pub fn detect_meminfo_ratio() -> Option<f64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo_ratio(&meminfo)
}

/// Tunes glibc malloc arenas/trim thresholds for this process (UI process C allocations).
/// Env vars still configure child `WebKitWebProcess`/`WebKitNetworkProcess` before spawn.
pub fn apply_malloc_tuning() {
    #[cfg(target_os = "linux")]
    unsafe {
        extern "C" {
            fn mallopt(
                param: std::os::raw::c_int,
                value: std::os::raw::c_int,
            ) -> std::os::raw::c_int;
        }
        // M_TRIM_THRESHOLD = -1, M_ARENA_MAX = -8 in glibc <malloc.h>
        if env::var_os("MALLOC_TRIM_THRESHOLD_").is_none() {
            let _ = mallopt(-1, 65536);
        }
        if env::var_os("MALLOC_ARENA_MAX").is_none() {
            let _ = mallopt(-8, 2);
        }
    }
}

/// Discovers hardware capabilities and applies system tuning before GTK/WebKit initialization.
///
/// Returns whether the system is currently under low available memory (<15%).
pub fn apply_tuning() -> bool {
    apply_malloc_tuning();
    let cpu_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let threads = painting_threads_for(cpu_count);

    let is_vm = detect_is_vm();
    let has_render_node = detect_has_render_node();
    let vendor = detect_gpu_vendor();
    // Hybrid graphics: check for Intel/AMD iGPU for VA-API decoding independently of NVIDIA dGPU
    let vaapi_vendor = detect_vaapi_vendor().or(vendor);

    let force_software = is_software_rendering_forced();

    let dmabuf_disabled = force_software || should_disable_dmabuf(has_render_node, is_vm);
    let vaapi = vaapi_enabled(has_render_node, is_vm, vaapi_vendor);
    let low_mem = detect_meminfo_ratio().map(low_memory).unwrap_or(false);
    let profile = detect_hardware_profile();

    if std::env::var_os("MIMALLOC_PURGE_DELAY").is_none() {
        std::env::set_var("MIMALLOC_PURGE_DELAY", "100");
    }

    // Rely on WebKit MemoryPressureSettings and MIMALLOC_PURGE_DELAY to cap WebProcess RAM;
    // overriding JSC heap fractions / 250ms GC periods stalls heavy JS SPAs by several seconds.

    crate::browser::network::apply_tls_hardening();

    // Logging: must be emitted once at startup
    log::info!(
        "performance: profile={profile:?} cpu={cpu_count} threads={threads} vendor={vendor:?} vaapi_vendor={vaapi_vendor:?} dmabuf_disabled={dmabuf_disabled} vaapi={vaapi} low_mem={low_mem}"
    );

    low_mem
}

pub fn detect_total_ram_mb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| parse_meminfo_total_mb(&s))
        .unwrap_or(8192)
}

pub(crate) fn parse_proc_children(content: &str) -> Vec<u32> {
    content
        .split_whitespace()
        .filter_map(|tok| tok.parse::<u32>().ok())
        .collect()
}

pub(crate) fn parse_proc_statm_rss_pages(content: &str) -> u64 {
    content
        .split_whitespace()
        .nth(1)
        .and_then(|tok| tok.parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn page_size_bytes() -> u64 {
    unsafe {
        extern "C" {
            fn sysconf(name: std::os::raw::c_int) -> std::os::raw::c_long;
        }
        // _SC_PAGESIZE = 30 on Linux
        let sz = sysconf(30);
        if sz > 0 {
            sz as u64
        } else {
            4096
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn page_size_bytes() -> u64 {
    4096
}

fn collect_proc_children_for_pid(pid_dir: &str) -> Vec<u32> {
    let mut children = Vec::new();
    let task_dir = format!("/proc/{pid_dir}/task");
    if let Ok(entries) = std::fs::read_dir(task_dir) {
        for entry in entries.flatten() {
            let children_path = entry.path().join("children");
            if let Ok(text) = std::fs::read_to_string(children_path) {
                children.extend(parse_proc_children(&text));
            }
        }
    }
    children
}

/// Counts descendant `WebKitWebProcess` processes (including sandboxed `bwrap` children)
/// and sums their resident memory (RSS) in MiB using Linux `/proc`.
pub fn measure_child_web_process_stats() -> (usize, u64) {
    #[cfg(target_os = "linux")]
    {
        let mut visited = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::new();

        for child in collect_proc_children_for_pid("self") {
            if visited.insert(child) {
                queue.push_back((child, 0u8));
            }
        }

        let mut wp_count = 0usize;
        let mut total_rss_pages = 0u64;

        while let Some((pid, depth)) = queue.pop_front() {
            let comm_path = format!("/proc/{pid}/comm");
            if let Ok(comm) = std::fs::read_to_string(&comm_path) {
                // Linux TASK_COMM_LEN truncates process names to 15 chars ("WebKitWebProces")
                if comm.trim().starts_with("WebKitWebProces") {
                    wp_count += 1;
                    if let Ok(statm) = std::fs::read_to_string(format!("/proc/{pid}/statm")) {
                        total_rss_pages =
                            total_rss_pages.saturating_add(parse_proc_statm_rss_pages(&statm));
                    }
                    continue;
                }
            }

            if depth < 3 {
                for child in collect_proc_children_for_pid(&pid.to_string()) {
                    if visited.insert(child) {
                        queue.push_back((child, depth + 1));
                    }
                }
            }
        }

        let total_rss_mb = total_rss_pages.saturating_mul(page_size_bytes()) / (1024 * 1024);
        (wp_count, total_rss_mb)
    }
    #[cfg(not(target_os = "linux"))]
    {
        (0, 0)
    }
}

/// Determines whether WebKit/Tab memory pressure mode should be active, combining host
/// available RAM with descendant `WebKitWebProcess` process count and aggregate RSS.
/// Uses hysteresis when already active so pressure mode does not flap on borderline loads.
pub(crate) fn should_trigger_memory_pressure(
    currently_active: bool,
    mem_ratio: Option<f64>,
    total_ram_mb: u64,
    wp_count: usize,
    wp_rss_mb: u64,
    live_tabs: usize,
) -> bool {
    let host_low = mem_ratio.map(low_memory).unwrap_or(false);
    if host_low {
        return true;
    }

    let rss_budget_mb = (total_ram_mb / 6).clamp(1024, 3072);
    let max_expected_wps = live_tabs.saturating_add(4);

    if currently_active {
        let host_still_tight = mem_ratio.map(|r| r < 0.20).unwrap_or(false);
        let wp_excessive = live_tabs > 0 && wp_count > live_tabs.saturating_add(2);
        let rss_still_high = wp_rss_mb >= (rss_budget_mb * 3) / 4;
        host_still_tight || wp_excessive || rss_still_high
    } else {
        let wp_runaway = live_tabs > 0 && wp_count > max_expected_wps;
        let rss_exceeded = wp_rss_mb >= rss_budget_mb;
        wp_runaway || rss_exceeded
    }
}

pub fn evaluate_memory_pressure(
    currently_active: bool,
    mem_ratio: Option<f64>,
    wp_count: usize,
    wp_rss_mb: u64,
    live_tabs: usize,
) -> bool {
    let total_ram_mb = detect_total_ram_mb();
    should_trigger_memory_pressure(
        currently_active,
        mem_ratio,
        total_ram_mb,
        wp_count,
        wp_rss_mb,
        live_tabs,
    )
}

/// Returns whether WebKit's cross-site `WebProcessCache` should be gently evicted
/// based on live tab count and child `WebKitWebProcess` count / aggregate RSS.
pub fn should_reclaim_web_process_cache(
    total_ram_mb: u64,
    wp_count: usize,
    wp_rss_mb: u64,
    live_tabs: usize,
) -> bool {
    if live_tabs == 0 {
        return wp_count > 1;
    }
    let soft_rss_budget_mb = (total_ram_mb / 8).clamp(768, 2048);
    wp_count > live_tabs.saturating_add(2) || wp_rss_mb >= soft_rss_budget_mb
}

/// Coalesces and offloads Linux glibc `malloc_trim(0)` off the GTK UI thread to return
/// free dynamic heap arenas to the kernel without stalling event processing (P2).
pub fn trim_process_memory() {
    #[cfg(target_os = "linux")]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static PENDING: AtomicBool = AtomicBool::new(false);
        if PENDING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = std::thread::Builder::new()
                .name("takeweb-trim".into())
                .spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    PENDING.store(false, Ordering::Release);
                    unsafe {
                        extern "C" {
                            fn malloc_trim(pad: usize) -> std::os::raw::c_int;
                        }
                        malloc_trim(0);
                    }
                });
        }
    }
}
