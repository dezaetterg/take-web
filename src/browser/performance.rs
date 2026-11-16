//! Graphics and environment tuning that must happen *before* GTK and WebKit start.
//!
//! On Linux systems with NVIDIA proprietary drivers under Wayland compositors (GNOME/Mutter),
//! WebKitGTK Wayland surface buffer exchanges trigger sync fence stalls capping frame rates at
//! ~20 FPS. Routing GTK through X11 (or Xwayland) with the GL renderer completely bypasses these
//! fence stalls and delivers solid 60+ FPS scrolling.

use std::env;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Intel,
    Amd,
    Nvidia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareProfile {
    /// NVIDIA proprietary driver under Wayland with XWayland available (DISPLAY set).
    NvidiaProprietaryWaylandX11,
    /// NVIDIA proprietary driver under pure Wayland without XWayland.
    NvidiaProprietaryPureWayland,
    /// NVIDIA proprietary driver under native X11.
    NvidiaProprietaryX11,
    /// Open-source NVIDIA driver (Nouveau or NVK Vulkan).
    NvidiaNouveau,
    /// Modern Intel graphics (Gen 11+, Iris Xe, Arc discrete, driver xe or modern i915).
    IntelModern,
    /// Legacy Intel graphics (Gen 7-9, Crocus / legacy i965).
    IntelLegacy,
    /// AMD Radeon graphics (amdgpu, radeonsi, radv).
    AmdRadeon,
    /// Hardware-accelerated virtual machine (virgl, vmwgfx, vboxvideo).
    VirtualMachineAccelerated,
    /// Pure software rendering (llvmpipe, softpipe, no DRM render node, or forced software).
    SoftwareRendering,
    /// Low-power ARM single-board computer (Raspberry Pi vc4/v3d, low core count).
    ArmLowPower,
    /// Modern ARM device (Apple Silicon via Asahi Linux, modern Mali Panfrost).
    ArmModern,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetectedGpu {
    pub card_name: String,
    pub vendor: Option<GpuVendor>,
    pub driver_name: Option<String>,
    pub device_id: Option<String>,
    pub is_boot_vga: bool,
    pub has_connected_display: bool,
}

pub fn is_arm_arch() -> bool {
    cfg!(target_arch = "aarch64") || cfg!(target_arch = "arm")
}

// ============================================================================
// Layer 1: Pure decision functions (no I/O, no env reads, fully testable)
// ============================================================================

pub(crate) fn painting_threads_for(cpu_count: usize) -> u32 {
    if cpu_count <= 2 {
        1
    } else if cpu_count < 6 {
        2
    } else if cpu_count < 12 {
        3
    } else {
        4
    }
}

pub(crate) fn should_disable_dmabuf(has_render_node: bool, is_vm: bool) -> bool {
    !has_render_node || is_vm
}

pub(crate) fn vaapi_enabled(has_render_node: bool, is_vm: bool, vendor: Option<GpuVendor>) -> bool {
    has_render_node && !is_vm && matches!(vendor, Some(GpuVendor::Intel) | Some(GpuVendor::Amd))
}

pub(crate) fn low_memory(ratio: f64) -> bool {
    ratio < 0.15
}

#[cfg(test)]
pub(crate) fn should_suspend_background(ratio: f64) -> bool {
    low_memory(ratio)
}

pub(crate) fn parse_meminfo_ratio(meminfo: &str) -> Option<f64> {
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

pub(crate) fn parse_meminfo_total_mb(meminfo: &str) -> Option<u64> {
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
pub(crate) fn calculate_memory_pressure_plan(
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
pub(crate) fn calculate_web_process_memory_pressure_plan(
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

pub(crate) fn vendor_from_id(id: &str) -> Option<GpuVendor> {
    let trimmed = id.trim().to_lowercase();
    match trimmed.as_str() {
        "0x8086" => Some(GpuVendor::Intel),
        "0x1002" => Some(GpuVendor::Amd),
        "0x10de" => Some(GpuVendor::Nvidia),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) fn vaapi_vendor_from_ids<I, S>(vendor_ids: I) -> Option<GpuVendor>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for id in vendor_ids {
        if let Some(v) = vendor_from_id(id.as_ref()) {
            if matches!(v, GpuVendor::Intel | GpuVendor::Amd) {
                return Some(v);
            }
        }
    }
    None
}

pub(crate) fn is_vm_string(haystack: &str) -> bool {
    let lower = haystack.to_lowercase();
    const VM_KEYWORDS: &[&str] = &[
        "virtualbox",
        "vmware",
        "qemu",
        "kvm",
        "innotek",
        "parallels",
        "hypervisor",
    ];
    VM_KEYWORDS.iter().any(|&keyword| lower.contains(keyword))
}

pub(crate) fn is_software_rendering_forced() -> bool {
    env::var("LIBGL_ALWAYS_SOFTWARE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
        || env::var("GALLIUM_DRIVER")
            .map(|v| v.eq_ignore_ascii_case("llvmpipe") || v.eq_ignore_ascii_case("softpipe"))
            .unwrap_or(false)
        || env::var("TAKEWEB_SOFTWARE_RENDERING")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
}

pub fn resolve_active_gpu(gpus: &[DetectedGpu]) -> Option<DetectedGpu> {
    if gpus.is_empty() {
        return None;
    }
    // 1. Explicit user offload via environment variables
    if env::var("__NV_PRIME_RENDER_OFFLOAD")
        .map(|v| v == "1")
        .unwrap_or(false)
        || env::var("__GLX_VENDOR_LIBRARY_NAME")
            .map(|v| v.eq_ignore_ascii_case("nvidia"))
            .unwrap_or(false)
    {
        if let Some(gpu) = gpus.iter().find(|g| g.vendor == Some(GpuVendor::Nvidia)) {
            return Some(gpu.clone());
        }
    }
    if env::var("DRI_PRIME").map(|v| v == "1").unwrap_or(false) {
        if let Some(gpu) = gpus.iter().find(|g| !g.is_boot_vga) {
            return Some(gpu.clone());
        }
    }

    // 2. Card with an actively connected display
    if let Some(gpu) = gpus.iter().find(|g| g.has_connected_display) {
        return Some(gpu.clone());
    }

    // 3. Primary boot VGA card
    if let Some(gpu) = gpus.iter().find(|g| g.is_boot_vga) {
        return Some(gpu.clone());
    }

    // 4. First detected card
    gpus.first().cloned()
}

#[derive(Debug, Clone)]
pub struct HardwareProfileParams<'a> {
    pub active_gpu: Option<&'a DetectedGpu>,
    pub has_nvidia_proprietary_driver: bool,
    pub has_x: bool,
    pub is_wayland: bool,
    pub is_vm: bool,
    pub has_render_node: bool,
    pub force_software: bool,
    pub is_arm: bool,
    pub cpu_count: usize,
}

impl<'a> Default for HardwareProfileParams<'a> {
    fn default() -> Self {
        Self {
            active_gpu: None,
            has_nvidia_proprietary_driver: false,
            has_x: true,
            is_wayland: true,
            is_vm: false,
            has_render_node: true,
            force_software: false,
            is_arm: false,
            cpu_count: 8,
        }
    }
}

pub fn classify_hardware_profile(params: &HardwareProfileParams<'_>) -> HardwareProfile {
    if params.force_software || (params.is_vm && !params.has_render_node) || !params.has_render_node
    {
        return HardwareProfile::SoftwareRendering;
    }

    let driver = params
        .active_gpu
        .and_then(|g| g.driver_name.as_deref())
        .unwrap_or("");

    // Virtual machines with accelerated 3D
    if params.is_vm
        || matches!(
            driver,
            "virtio_gpu" | "virtio-gpu" | "vmwgfx" | "vboxvideo" | "bochs-drm" | "qxl"
        )
    {
        return HardwareProfile::VirtualMachineAccelerated;
    }

    let vendor = params.active_gpu.and_then(|g| g.vendor);

    // NVIDIA
    if vendor == Some(GpuVendor::Nvidia) || params.has_nvidia_proprietary_driver {
        if driver == "nouveau" {
            return HardwareProfile::NvidiaNouveau;
        }
        if params.has_nvidia_proprietary_driver || driver == "nvidia" {
            if params.is_wayland && params.has_x {
                return HardwareProfile::NvidiaProprietaryWaylandX11;
            } else if params.is_wayland && !params.has_x {
                return HardwareProfile::NvidiaProprietaryPureWayland;
            } else {
                return HardwareProfile::NvidiaProprietaryX11;
            }
        }
    }

    // ARM devices
    if params.is_arm || matches!(driver, "v3d" | "vc4" | "asahi" | "panfrost" | "lima") {
        if matches!(driver, "v3d" | "vc4") || params.cpu_count <= 4 {
            return HardwareProfile::ArmLowPower;
        } else {
            return HardwareProfile::ArmModern;
        }
    }

    // AMD Radeon
    if vendor == Some(GpuVendor::Amd) || matches!(driver, "amdgpu" | "radeon") {
        return HardwareProfile::AmdRadeon;
    }

    // Intel
    if vendor == Some(GpuVendor::Intel) || matches!(driver, "i915" | "xe") {
        if driver == "xe" {
            return HardwareProfile::IntelModern;
        }
        if let Some(dev_id) = params.active_gpu.and_then(|g| g.device_id.as_deref()) {
            let id_num =
                u32::from_str_radix(dev_id.trim().trim_start_matches("0x"), 16).unwrap_or(0);
            let gen_prefix = id_num >> 8;
            if gen_prefix == 0x01
                || gen_prefix == 0x04
                || gen_prefix == 0x0a
                || gen_prefix == 0x0d
                || gen_prefix == 0x16
            {
                return HardwareProfile::IntelLegacy;
            }
        }
        return HardwareProfile::IntelModern;
    }

    if params.is_arm {
        HardwareProfile::ArmModern
    } else {
        HardwareProfile::IntelModern
    }
}

// ============================================================================
// Layer 2: System inspection & apply_tuning()
// ============================================================================

fn detect_is_vm() -> bool {
    // Primary path: /proc/cpuinfo containing hypervisor flag
    if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
        if is_vm_string(&cpuinfo) {
            return true;
        }
    }

    // Secondary path: DMI product_name and sys_vendor
    let dmi_product = std::fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default();
    if is_vm_string(&dmi_product) {
        return true;
    }

    let dmi_vendor = std::fs::read_to_string("/sys/class/dmi/id/sys_vendor").unwrap_or_default();
    if is_vm_string(&dmi_vendor) {
        return true;
    }

    // Tertiary path: WSL environment
    if let Ok(version) = std::fs::read_to_string("/proc/version") {
        let lower = version.to_lowercase();
        if lower.contains("microsoft") || lower.contains("wsl") {
            return true;
        }
    }

    false
}

fn detect_has_render_node() -> bool {
    if let Ok(entries) = std::fs::read_dir("/dev/dri") {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
    } else {
        false
    }
}

pub fn detect_all_gpus() -> Vec<DetectedGpu> {
    let mut gpus = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return gpus;
    };

    let mut card_entries = Vec::new();
    let mut connector_statuses: std::collections::HashMap<String, bool> =
        std::collections::HashMap::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy().to_string();
        if name.starts_with("card") {
            if name.contains('-') {
                if let Ok(status) = std::fs::read_to_string(entry.path().join("status")) {
                    if status.trim() == "connected" {
                        if let Some(card_prefix) = name.split('-').next() {
                            connector_statuses.insert(card_prefix.to_string(), true);
                        }
                    }
                }
            } else {
                card_entries.push(entry);
            }
        }
    }

    for entry in card_entries {
        let card_name = entry.file_name().to_string_lossy().to_string();
        let dev_path = entry.path().join("device");
        let vendor = std::fs::read_to_string(dev_path.join("vendor"))
            .ok()
            .and_then(|s| vendor_from_id(&s));
        let device_id = std::fs::read_to_string(dev_path.join("device"))
            .ok()
            .map(|s| s.trim().to_lowercase());
        let is_boot_vga = std::fs::read_to_string(dev_path.join("boot_vga"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        let driver_name = std::fs::read_link(dev_path.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string()));
        let has_connected_display = connector_statuses.get(&card_name).copied().unwrap_or(false);

        gpus.push(DetectedGpu {
            card_name,
            vendor,
            driver_name,
            device_id,
            is_boot_vga,
            has_connected_display,
        });
    }

    gpus
}

fn detect_gpu_vendor() -> Option<GpuVendor> {
    if let Ok(v) = env::var("TAKEWEB_GPU_VENDOR") {
        return vendor_from_id(&v);
    }

    let all_gpus = detect_all_gpus();
    if let Some(active) = resolve_active_gpu(&all_gpus) {
        if let Some(vendor) = active.vendor {
            return Some(vendor);
        }
    }

    if is_nvidia() {
        return Some(GpuVendor::Nvidia);
    }

    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut fallback = None;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("card") && !name_str.contains('-') {
                let dev_path = entry.path().join("device");
                if let Ok(vendor_str) = std::fs::read_to_string(dev_path.join("vendor")) {
                    if let Some(vendor) = vendor_from_id(&vendor_str) {
                        let boot_vga = std::fs::read_to_string(dev_path.join("boot_vga"))
                            .map(|s| s.trim() == "1")
                            .unwrap_or(false);
                        if boot_vga {
                            return Some(vendor);
                        }
                        if fallback.is_none() {
                            fallback = Some(vendor);
                        }
                    }
                }
            }
        }
        if fallback.is_some() {
            return fallback;
        }
    }

    None
}

/// Specifically searches DRM devices for Intel (0x8086) or AMD (0x1002) GPUs
/// capable of hardware VA-API video decoding, independent of whether NVIDIA
/// is present (e.g. hybrid laptops with Intel/AMD iGPU + NVIDIA dGPU).
fn detect_vaapi_vendor() -> Option<GpuVendor> {
    if let Ok(v) = env::var("TAKEWEB_VAAPI_VENDOR") {
        return vendor_from_id(&v);
    }

    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("card") && !name_str.contains('-') {
                let dev_path = entry.path().join("device");
                if let Ok(vendor_str) = std::fs::read_to_string(dev_path.join("vendor")) {
                    if let Some(vendor) = vendor_from_id(&vendor_str) {
                        if matches!(vendor, GpuVendor::Intel | GpuVendor::Amd) {
                            return Some(vendor);
                        }
                    }
                }
            }
        }
    }

    None
}

pub fn detect_meminfo_ratio() -> Option<f64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo_ratio(&meminfo)
}

pub fn detect_hardware_profile() -> HardwareProfile {
    let all_gpus = detect_all_gpus();
    let active_gpu = resolve_active_gpu(&all_gpus);
    let has_nvidia_drv = is_nvidia();
    let has_x = env::var_os("DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    let is_wayland = is_wayland_session();
    let is_vm = detect_is_vm();
    let has_render_node = detect_has_render_node();
    let force_software = is_software_rendering_forced();
    let is_arm = is_arm_arch();
    let cpu_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    classify_hardware_profile(&HardwareProfileParams {
        active_gpu: active_gpu.as_ref(),
        has_nvidia_proprietary_driver: has_nvidia_drv,
        has_x,
        is_wayland,
        is_vm,
        has_render_node,
        force_software,
        is_arm,
        cpu_count,
    })
}

/// Tunes glibc malloc arenas/trim thresholds for this process (UI process C allocations).
/// Env vars still configure child `WebKitWebProcess`/`WebKitNetworkProcess` before spawn.
fn apply_malloc_tuning() {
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

pub fn is_nvidia() -> bool {
    if let Ok(v) = env::var("TAKEWEB_NVIDIA") {
        return v == "1" || v.eq_ignore_ascii_case("true");
    }

    if !std::path::Path::new("/proc/driver/nvidia/version").exists() {
        return false;
    }

    // If explicit prime offloading is requested, NVIDIA is the active renderer.
    if env::var("__NV_PRIME_RENDER_OFFLOAD")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return true;
    }

    // Check DRM sysfs to detect hybrid Optimus laptops where Intel/AMD iGPU is the primary boot display.
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut non_nvidia_boot_vga = false;
        let mut nvidia_found = false;

        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with("card") && !name.contains('-') {
                let dev_path = entry.path().join("device");
                let vendor = std::fs::read_to_string(dev_path.join("vendor"))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                let boot_vga = std::fs::read_to_string(dev_path.join("boot_vga"))
                    .unwrap_or_default()
                    .trim()
                    == "1";

                if vendor == "0x10de" {
                    nvidia_found = true;
                    if boot_vga {
                        return true;
                    }
                } else if boot_vga {
                    non_nvidia_boot_vga = true;
                }
            }
        }

        // On hybrid Optimus systems where Intel/AMD drives the display and NVIDIA offload isn't set:
        if non_nvidia_boot_vga && nvidia_found {
            return false;
        }
    }

    true
}

pub fn is_wayland_session() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some()
        || env::var("XDG_SESSION_TYPE")
            .map(|s| s.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false)
}

/// Computes the desired graphics configuration for the current hardware and session.
pub fn calculate_desired_graphics_config() -> Vec<(String, String)> {
    if env::var("TAKEWEB_GFX_TUNING")
        .map(|v| v == "0")
        .unwrap_or(false)
    {
        return Vec::new();
    }

    let all_gpus = detect_all_gpus();
    let active_gpu = resolve_active_gpu(&all_gpus);
    let is_nvidia = active_gpu
        .as_ref()
        .map(|g| g.vendor == Some(GpuVendor::Nvidia))
        .unwrap_or_else(is_nvidia);
    let vendor = active_gpu
        .as_ref()
        .and_then(|g| g.vendor)
        .or_else(detect_gpu_vendor);
    let has_x = env::var_os("DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    let is_wayland = is_wayland_session();
    let egl_is_wayland =
        env::var_os("EGL_PLATFORM").as_deref() == Some(std::ffi::OsStr::new("wayland"));
    let is_vm = detect_is_vm();
    let has_render_node = detect_has_render_node();
    let force_software = is_software_rendering_forced();
    let cpu_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    calculate_desired_graphics_config_internal(
        is_nvidia,
        vendor,
        has_x,
        is_wayland,
        egl_is_wayland,
        is_vm,
        has_render_node,
        force_software,
        cpu_count,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn calculate_desired_graphics_config_internal(
    is_nvidia: bool,
    vendor: Option<GpuVendor>,
    has_x: bool,
    is_wayland: bool,
    egl_is_wayland: bool,
    is_vm: bool,
    has_render_node: bool,
    force_software: bool,
    cpu_count: usize,
) -> Vec<(String, String)> {
    let mut config = Vec::new();

    // 0. Glibc Memory Reclamation:
    // Promptly release unmapped memory arenas back to the Linux kernel via madvise(MADV_DONTNEED)
    if env::var_os("MALLOC_TRIM_THRESHOLD_").is_none() {
        config.push(("MALLOC_TRIM_THRESHOLD_".into(), "65536".into()));
    }
    // Limit glibc memory arena proliferation across WebKit worker threads to eliminate heap bloat
    if env::var_os("MALLOC_ARENA_MAX").is_none() {
        config.push(("MALLOC_ARENA_MAX".into(), "2".into()));
    }

    let effective_nvidia = is_nvidia && !force_software;
    let is_software_mode = force_software || (is_vm && !has_render_node);

    // 1. GDK Backend:
    // User override takes highest priority.
    // On NVIDIA hardware with X11 / Xwayland present, route through x11 for buttery-smooth
    // 120-144 FPS scrolling and to bypass Wayland presentation stutter and jitter.
    if let Ok(backend) = env::var("TAKEWEB_GDK_BACKEND") {
        config.push(("GDK_BACKEND".into(), backend));
    } else if effective_nvidia && has_x {
        config.push(("GDK_BACKEND".into(), "x11".into()));
    }

    // 2. GSK Renderer:
    // When running under software rendering (LIBGL_ALWAYS_SOFTWARE=1 / llvmpipe / non-accelerated VMs),
    // force 'cairo' 2D CPU renderer. This completely avoids llvmpipe software OpenGL overhead,
    // which otherwise drops frame rates to ~20 FPS and locks up during window maximize/resize.
    // On NVIDIA + native X11 hardware, 'gl' is the stable default.
    // On native Wayland, allow GTK4 to use its optimal native renderer.
    if let Ok(renderer) = env::var("TAKEWEB_GSK_RENDERER") {
        config.push(("GSK_RENDERER".into(), renderer));
    } else if is_software_mode {
        config.push(("GSK_RENDERER".into(), "cairo".into()));
    } else if effective_nvidia && has_x {
        config.push(("GSK_RENDERER".into(), "gl".into()));
    }

    // 3. WebKit DMA-BUF:
    // On NVIDIA + X11/XWayland (has_x), zero-copy DMA-BUF is required for smooth fullscreen
    // scrolling; forcing SHM saturates CPU and stutters on NVIDIA (e.g. RTX 4060).
    // On pure Wayland (!has_x), default to safe SHM transport unless explicitly opted into DMA-BUF.
    let dmabuf_opt_in = env::var("TAKEWEB_WEBKIT_DMABUF")
        .map(|v| v == "on" || v == "1")
        .unwrap_or(false);
    let dmabuf_force_shm = env::var("TAKEWEB_WEBKIT_DMABUF")
        .map(|v| v == "shm")
        .unwrap_or(false);
    let dmabuf_disabled = force_software || should_disable_dmabuf(has_render_node, is_vm);
    if env::var("TAKEWEB_WEBKIT_DMABUF")
        .map(|v| v == "off")
        .unwrap_or(false)
        || dmabuf_disabled
        || env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some()
    {
        config.push(("WEBKIT_DISABLE_DMABUF_RENDERER".into(), "1".into()));
    } else if effective_nvidia
        && dmabuf_force_shm
        && env::var_os("WEBKIT_FORCE_DMABUF_RENDERER").is_none()
        && env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        config.push(("WEBKIT_DMABUF_RENDERER_FORCE_SHM".into(), "1".into()));
    } else if effective_nvidia
        && has_x
        && env::var_os("WEBKIT_FORCE_DMABUF_RENDERER").is_none()
        && env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        config.push(("WEBKIT_FORCE_DMABUF_RENDERER".into(), "1".into()));
    } else if effective_nvidia
        && !has_x
        && !dmabuf_opt_in
        && env::var_os("WEBKIT_FORCE_DMABUF_RENDERER").is_none()
        && env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        config.push(("WEBKIT_DMABUF_RENDERER_FORCE_SHM".into(), "1".into()));
    }

    // 4. NVIDIA VSync, EGL alignment & Layer Tiling:
    if effective_nvidia && has_x {
        if egl_is_wayland {
            config.push(("EGL_PLATFORM".into(), "x11".into()));
        }
        if env::var_os("__GL_SYNC_TO_VBLANK").is_none() {
            config.push(("__GL_SYNC_TO_VBLANK".into(), "0".into()));
        }
        if env::var_os("WEBKIT_LAYERS_TILE_SIZE").is_none() {
            config.push(("WEBKIT_LAYERS_TILE_SIZE".into(), "512".into()));
        }
    } else if effective_nvidia && is_wayland {
        // Pure Wayland without XWayland on modern NVIDIA:
        // Explicit sync protocol fallback to prevent syncobj acquisition crashes
        if env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
            config.push(("__NV_DISABLE_EXPLICIT_SYNC".into(), "1".into()));
        }
    }

    // 4b. Accelerated Virtual Machine buffer fallback (virgl / vmwgfx / vboxvideo)
    if is_vm
        && has_render_node
        && !force_software
        && env::var_os("WEBKIT_DMABUF_RENDERER_FORCE_SHM").is_none()
    {
        config.push(("WEBKIT_DMABUF_RENDERER_FORCE_SHM".into(), "1".into()));
    }

    // 4c. Low-power ARM SBC threaded scrollbar workaround (Raspberry Pi vc4/v3d)
    if is_arm_arch() && cpu_count <= 4 && env::var_os("WEBKIT_DISABLE_TBS").is_none() {
        config.push(("WEBKIT_DISABLE_TBS".into(), "1".into()));
    }

    // 5. Skia Multithreaded Painting and Layer Compositing:
    let cpu_threads = painting_threads_for(cpu_count);
    if env::var_os("WEBKIT_SKIA_CPU_PAINTING_THREADS").is_none() {
        config.push((
            "WEBKIT_SKIA_CPU_PAINTING_THREADS".into(),
            cpu_threads.to_string(),
        ));
    }

    if is_software_mode || !has_render_node {
        if env::var_os("WEBKIT_SKIA_GPU_PAINTING_THREADS").is_none() {
            config.push(("WEBKIT_SKIA_GPU_PAINTING_THREADS".into(), "0".into()));
        }
        if env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
            config.push(("WEBKIT_DISABLE_COMPOSITING_MODE".into(), "1".into()));
        }
    } else if effective_nvidia && has_x {
        // NVIDIA + X11/XWayland: keep GPU painting conservative (1 thread) to avoid libnvidia-eglcore
        // races while enabling accelerated compositing so fullscreen scrolling stays fluid.
        if env::var_os("WEBKIT_SKIA_GPU_PAINTING_THREADS").is_none() {
            config.push(("WEBKIT_SKIA_GPU_PAINTING_THREADS".into(), "1".into()));
        }
        if env::var_os("WEBKIT_FORCE_COMPOSITING_MODE").is_none()
            && !env::var("TAKEWEB_FORCE_COMPOSITING_MODE")
                .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
                .unwrap_or(false)
        {
            config.push(("WEBKIT_FORCE_COMPOSITING_MODE".into(), "1".into()));
        }
    } else if effective_nvidia {
        // NVIDIA on pure Wayland without XWayland: paint Skia tiles on CPU threads with SHM
        // buffer transport to avoid Wayland explicit-sync/EGL blanking issues.
        if env::var_os("WEBKIT_SKIA_GPU_PAINTING_THREADS").is_none() {
            config.push(("WEBKIT_SKIA_GPU_PAINTING_THREADS".into(), "0".into()));
        }
    } else if env::var_os("WEBKIT_SKIA_GPU_PAINTING_THREADS").is_none() {
        // Keep GPU painting threads conservative (1) on Intel/AMD to prevent Mesa EGL races,
        // and let WebKit enter compositing mode on demand rather than forcing AC layers everywhere
        // (mitigates WebKitGTK 2.52 Skia backdrop-filter compositing memory bloat).
        config.push(("WEBKIT_SKIA_GPU_PAINTING_THREADS".into(), "1".into()));
    }
    if !(effective_nvidia && has_x && !is_software_mode && has_render_node)
        && env::var("TAKEWEB_FORCE_COMPOSITING_MODE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
        && env::var_os("WEBKIT_FORCE_COMPOSITING_MODE").is_none()
    {
        config.push(("WEBKIT_FORCE_COMPOSITING_MODE".into(), "1".into()));
    }

    // High-refresh-rate displays: allow explicit uncap via TAKEWEB_DISABLE_FRAME_RATE_LIMIT=1.
    // Leaving it unset allows WebKitGTK to pace frames to monitor refresh rate, preventing
    // GPU queue saturation and compositor stuttering during fullscreen unredirection.
    if let Ok(v) = env::var("TAKEWEB_DISABLE_FRAME_RATE_LIMIT") {
        if v == "1" || v.eq_ignore_ascii_case("true") {
            config.push(("WEBKIT_DISABLE_FRAME_RATE_LIMIT".into(), "1".into()));
        }
    }

    // 6. GStreamer Media Sink & Codec Ranking:
    if effective_nvidia {
        if env::var_os("WEBKIT_GST_DISABLE_GL_SINK").is_none() {
            config.push(("WEBKIT_GST_DISABLE_GL_SINK".into(), "1".into()));
        }
        if env::var_os("GST_PLUGIN_FEATURE_RANK").is_none() {
            config.push((
                "GST_PLUGIN_FEATURE_RANK".into(),
                "nvh264dec:NONE,nvh265dec:NONE,nvav1dec:NONE,nvvp8dec:NONE,nvvp9dec:NONE".into(),
            ));
        }
    } else if !force_software
        && vaapi_enabled(has_render_node, is_vm, vendor)
        && env::var_os("GST_PLUGIN_FEATURE_RANK").is_none()
    {
        let vaapi_ranks = "vah264dec:MAX,vaapih264dec:MAX,vavp9dec:MAX,vaapivp9dec:MAX,vaav1dec:MAX,vaapidecodebin:MAX";
        config.push(("GST_PLUGIN_FEATURE_RANK".into(), vaapi_ranks.into()));
    }

    config
}

/// Returns the subset of desired variables that are not already active in the current process.
/// If any variable differs, `main()` must re-exec so GTK reads them at initialization.
pub fn calculate_graphics_config() -> Vec<(String, String)> {
    let desired = calculate_desired_graphics_config();
    let mut needed_changes = Vec::new();

    for (key, target) in desired {
        let current = env::var(&key).ok();
        if current.as_deref() != Some(&target) {
            needed_changes.push((key, target));
        }
    }

    needed_changes
}

/// Must be called from `main()` before any GTK/WebKit call.
pub fn configure_graphics_environment() {
    if env::var("TAKEWEB_GFX_TUNING")
        .map(|v| v == "0")
        .unwrap_or(false)
    {
        log::info!("perf: graphics tuning disabled via TAKEWEB_GFX_TUNING=0");
        return;
    }

    let desired = calculate_desired_graphics_config();
    for (key, value) in desired {
        log::info!("perf: active {key}={value}");
        unsafe {
            env::set_var(key, value);
        }
    }

    if is_nvidia()
        && !is_software_rendering_forced()
        && env::var_os("__GL_SHADER_DISK_CACHE").is_none()
    {
        log::info!("perf: __GL_SHADER_DISK_CACHE=1");
        unsafe {
            env::set_var("__GL_SHADER_DISK_CACHE", "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_painting_threads_for() {
        assert_eq!(painting_threads_for(1), 1);
        assert_eq!(painting_threads_for(2), 1);
        assert_eq!(painting_threads_for(3), 2);
        assert_eq!(painting_threads_for(4), 2);
        assert_eq!(painting_threads_for(5), 2);
        assert_eq!(painting_threads_for(6), 3);
        assert_eq!(painting_threads_for(8), 3);
        assert_eq!(painting_threads_for(12), 4);
        assert_eq!(painting_threads_for(16), 4);
    }

    #[test]
    fn test_should_disable_dmabuf() {
        // All 4 combinations of (has_render_node, is_vm):
        assert!(!should_disable_dmabuf(true, false));
        assert!(should_disable_dmabuf(true, true));
        assert!(should_disable_dmabuf(false, false));
        assert!(should_disable_dmabuf(false, true));
    }

    #[test]
    fn test_vaapi_enabled() {
        // Intel/AMD/Nvidia/None x VM/non-VM:
        // 1. Intel
        assert!(vaapi_enabled(true, false, Some(GpuVendor::Intel)));
        assert!(!vaapi_enabled(true, true, Some(GpuVendor::Intel)));

        // 2. AMD
        assert!(vaapi_enabled(true, false, Some(GpuVendor::Amd)));
        assert!(!vaapi_enabled(true, true, Some(GpuVendor::Amd)));

        // 3. Nvidia
        assert!(!vaapi_enabled(true, false, Some(GpuVendor::Nvidia)));
        assert!(!vaapi_enabled(true, true, Some(GpuVendor::Nvidia)));

        // 4. None
        assert!(!vaapi_enabled(true, false, None));
        assert!(!vaapi_enabled(true, true, None));

        // 5. Without render node
        assert!(!vaapi_enabled(false, false, Some(GpuVendor::Intel)));
        assert!(!vaapi_enabled(false, false, Some(GpuVendor::Amd)));
    }

    #[test]
    fn test_vendor_from_id() {
        assert_eq!(vendor_from_id("0x8086\n"), Some(GpuVendor::Intel));
        assert_eq!(vendor_from_id("0x1002\n"), Some(GpuVendor::Amd));
        assert_eq!(vendor_from_id("0x10de\n"), Some(GpuVendor::Nvidia));
        assert_eq!(vendor_from_id("0x9999\n"), None);
        assert_eq!(vendor_from_id(""), None);
    }

    #[test]
    fn test_is_vm_string() {
        assert!(is_vm_string("Oracle VirtualBox Guest"));
        assert!(is_vm_string("VMware Virtual Platform"));
        assert!(is_vm_string("QEMU Standard PC (Q35 + ICH9, 2009)"));
        assert!(is_vm_string("Common KVM Processor"));
        assert!(is_vm_string("innotek GmbH"));
        assert!(is_vm_string("Parallels Virtual Platform"));
        assert!(is_vm_string("flags: fpu vme de pse hypervisor"));
        assert!(!is_vm_string("ASUSTeK COMPUTER INC."));
    }

    #[test]
    fn test_parse_meminfo_ratio() {
        let synthetic_ok =
            "MemTotal:        8000000 kB\nMemFree:          500000 kB\nMemAvailable:    1000000 kB\n";
        let ratio = parse_meminfo_ratio(synthetic_ok).expect("valid ratio");
        assert!((ratio - 0.125).abs() < f64::EPSILON);

        let synthetic_missing_available =
            "MemTotal:        8000000 kB\nMemFree:          500000 kB\n";
        assert_eq!(parse_meminfo_ratio(synthetic_missing_available), None);

        let synthetic_zero_total = "MemTotal:              0 kB\nMemAvailable:    1000000 kB\n";
        assert_eq!(parse_meminfo_ratio(synthetic_zero_total), None);
    }

    #[test]
    fn test_low_memory_and_suspend_background() {
        assert!(low_memory(0.149));
        assert!(!low_memory(0.150));
        assert!(!low_memory(0.151));

        assert!(should_suspend_background(0.149));
        assert!(!should_suspend_background(0.150));
        assert!(!should_suspend_background(0.151));
    }

    #[test]
    fn test_nvidia_with_x11_requests_x11_and_gl() {
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
        std::env::remove_var("MALLOC_TRIM_THRESHOLD_");
        std::env::remove_var("MALLOC_ARENA_MAX");
        std::env::remove_var("WEBKIT_DISABLE_FRAME_RATE_LIMIT");
        let cfg = calculate_desired_graphics_config_internal(
            true,
            Some(GpuVendor::Nvidia),
            true,
            false,
            true,
            false,
            true,
            false,
            8,
        );
        assert_eq!(
            cfg,
            vec![
                ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
                ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
                ("GDK_BACKEND".to_string(), "x11".to_string()),
                ("GSK_RENDERER".to_string(), "gl".to_string()),
                ("WEBKIT_FORCE_DMABUF_RENDERER".to_string(), "1".to_string()),
                ("EGL_PLATFORM".to_string(), "x11".to_string()),
                ("__GL_SYNC_TO_VBLANK".to_string(), "0".to_string()),
                ("WEBKIT_LAYERS_TILE_SIZE".to_string(), "512".to_string()),
                (
                    "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                    "3".to_string(),
                ),
                (
                    "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                    "1".to_string(),
                ),
                ("WEBKIT_FORCE_COMPOSITING_MODE".to_string(), "1".to_string()),
                ("WEBKIT_GST_DISABLE_GL_SINK".to_string(), "1".to_string()),
                (
                    "GST_PLUGIN_FEATURE_RANK".to_string(),
                    "nvh264dec:NONE,nvh265dec:NONE,nvav1dec:NONE,nvvp8dec:NONE,nvvp9dec:NONE"
                        .to_string()
                ),
            ]
        );
    }

    #[test]
    fn test_non_nvidia_preserves_native_backend() {
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
        std::env::remove_var("MALLOC_TRIM_THRESHOLD_");
        std::env::remove_var("MALLOC_ARENA_MAX");
        std::env::remove_var("GST_PLUGIN_FEATURE_RANK");
        let cfg = calculate_desired_graphics_config_internal(
            false,
            Some(GpuVendor::Intel),
            true,
            true,
            false,
            false,
            true,
            false,
            8,
        );
        assert_eq!(
            cfg,
            vec![
                ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
                ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
                (
                    "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                    "3".to_string(),
                ),
                (
                    "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                    "1".to_string(),
                ),
                (
                    "GST_PLUGIN_FEATURE_RANK".to_string(),
                    "vah264dec:MAX,vaapih264dec:MAX,vavp9dec:MAX,vaapivp9dec:MAX,vaav1dec:MAX,vaapidecodebin:MAX".to_string()
                ),
            ]
        );
    }

    #[test]
    fn test_vm_software_rendering() {
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
        std::env::remove_var("MALLOC_TRIM_THRESHOLD_");
        std::env::remove_var("MALLOC_ARENA_MAX");
        std::env::remove_var("WEBKIT_DISABLE_COMPOSITING_MODE");
        std::env::remove_var("GSK_RENDERER");
        let cfg = calculate_desired_graphics_config_internal(
            false, None, true, false, false, true, false, false, 4,
        );
        assert_eq!(
            cfg,
            vec![
                ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
                ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
                ("GSK_RENDERER".to_string(), "cairo".to_string()),
                (
                    "WEBKIT_DISABLE_DMABUF_RENDERER".to_string(),
                    "1".to_string()
                ),
                (
                    "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                    "2".to_string(),
                ),
                (
                    "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                    "0".to_string(),
                ),
                (
                    "WEBKIT_DISABLE_COMPOSITING_MODE".to_string(),
                    "1".to_string()
                ),
            ]
        );
    }

    #[test]
    fn test_force_software_overrides_nvidia() {
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
        std::env::remove_var("MALLOC_TRIM_THRESHOLD_");
        std::env::remove_var("MALLOC_ARENA_MAX");
        std::env::remove_var("WEBKIT_DISABLE_COMPOSITING_MODE");
        std::env::remove_var("GSK_RENDERER");
        std::env::remove_var("GDK_BACKEND");
        std::env::remove_var("WEBKIT_DISABLE_FRAME_RATE_LIMIT");
        // System has NVIDIA GPU with X11, but LIBGL_ALWAYS_SOFTWARE=1 (force_software = true)
        let cfg = calculate_desired_graphics_config_internal(
            true,
            Some(GpuVendor::Nvidia),
            true,
            false,
            false,
            false,
            true,
            true,
            8,
        );
        assert_eq!(
            cfg,
            vec![
                ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
                ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
                ("GSK_RENDERER".to_string(), "cairo".to_string()),
                (
                    "WEBKIT_DISABLE_DMABUF_RENDERER".to_string(),
                    "1".to_string()
                ),
                (
                    "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                    "3".to_string(),
                ),
                (
                    "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                    "0".to_string(),
                ),
                (
                    "WEBKIT_DISABLE_COMPOSITING_MODE".to_string(),
                    "1".to_string()
                ),
            ]
        );
    }

    #[test]
    fn test_nvidia_without_x_preserves_wayland() {
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
        std::env::remove_var("MALLOC_TRIM_THRESHOLD_");
        std::env::remove_var("MALLOC_ARENA_MAX");
        std::env::remove_var("WEBKIT_DISABLE_FRAME_RATE_LIMIT");
        std::env::remove_var("__NV_DISABLE_EXPLICIT_SYNC");
        std::env::remove_var("WEBKIT_DMABUF_RENDERER_FORCE_SHM");
        let cfg = calculate_desired_graphics_config_internal(
            true,
            Some(GpuVendor::Nvidia),
            false,
            true,
            false,
            false,
            true,
            false,
            8,
        );
        assert_eq!(
            cfg,
            vec![
                ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
                ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
                (
                    "WEBKIT_DMABUF_RENDERER_FORCE_SHM".to_string(),
                    "1".to_string()
                ),
                ("__NV_DISABLE_EXPLICIT_SYNC".to_string(), "1".to_string()),
                (
                    "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                    "3".to_string(),
                ),
                (
                    "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                    "0".to_string(),
                ),
                ("WEBKIT_GST_DISABLE_GL_SINK".to_string(), "1".to_string()),
                (
                    "GST_PLUGIN_FEATURE_RANK".to_string(),
                    "nvh264dec:NONE,nvh265dec:NONE,nvav1dec:NONE,nvvp8dec:NONE,nvvp9dec:NONE"
                        .to_string()
                ),
            ]
        );
    }

    #[test]
    fn test_classify_hardware_profiles_all_variants() {
        // 1. Software rendering forced
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                force_software: true,
                ..Default::default()
            }),
            HardwareProfile::SoftwareRendering
        );
        // 2. VM without render node -> Software rendering
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                is_vm: true,
                has_render_node: false,
                ..Default::default()
            }),
            HardwareProfile::SoftwareRendering
        );
        // 3. VM with render node -> Accelerated VM
        let vm_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: None,
            driver_name: Some("virtio-gpu".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&vm_gpu),
                is_vm: true,
                ..Default::default()
            }),
            HardwareProfile::VirtualMachineAccelerated
        );

        // 4. NVIDIA Proprietary on Wayland with XWayland
        let nvidia_gpu = DetectedGpu {
            card_name: "card1".into(),
            vendor: Some(GpuVendor::Nvidia),
            driver_name: Some("nvidia".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&nvidia_gpu),
                has_nvidia_proprietary_driver: true,
                has_x: true,
                is_wayland: true,
                ..Default::default()
            }),
            HardwareProfile::NvidiaProprietaryWaylandX11
        );

        // 5. NVIDIA Proprietary on Pure Wayland
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&nvidia_gpu),
                has_nvidia_proprietary_driver: true,
                has_x: false,
                is_wayland: true,
                ..Default::default()
            }),
            HardwareProfile::NvidiaProprietaryPureWayland
        );

        // 6. NVIDIA Proprietary on native X11
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&nvidia_gpu),
                has_nvidia_proprietary_driver: true,
                has_x: true,
                is_wayland: false,
                ..Default::default()
            }),
            HardwareProfile::NvidiaProprietaryX11
        );

        // 7. NVIDIA Nouveau
        let nouveau_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: Some(GpuVendor::Nvidia),
            driver_name: Some("nouveau".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&nouveau_gpu),
                ..Default::default()
            }),
            HardwareProfile::NvidiaNouveau
        );

        // 8. AMD Radeon
        let amd_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: Some(GpuVendor::Amd),
            driver_name: Some("amdgpu".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&amd_gpu),
                ..Default::default()
            }),
            HardwareProfile::AmdRadeon
        );

        // 9. Intel Modern (Xe)
        let intel_xe_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: Some(GpuVendor::Intel),
            driver_name: Some("xe".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&intel_xe_gpu),
                ..Default::default()
            }),
            HardwareProfile::IntelModern
        );

        // 10. Intel Legacy (Haswell 0x0412)
        let intel_legacy_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: Some(GpuVendor::Intel),
            driver_name: Some("i915".into()),
            device_id: Some("0x0412".into()),
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&intel_legacy_gpu),
                ..Default::default()
            }),
            HardwareProfile::IntelLegacy
        );

        // 11. ARM Low Power (Raspberry Pi v3d)
        let rpi_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: None,
            driver_name: Some("v3d".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&rpi_gpu),
                is_arm: true,
                cpu_count: 4,
                ..Default::default()
            }),
            HardwareProfile::ArmLowPower
        );

        // 12. ARM Modern (Apple Silicon Asahi)
        let asahi_gpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: None,
            driver_name: Some("asahi".into()),
            device_id: None,
            is_boot_vga: true,
            has_connected_display: true,
        };
        assert_eq!(
            classify_hardware_profile(&HardwareProfileParams {
                active_gpu: Some(&asahi_gpu),
                is_arm: true,
                cpu_count: 8,
                ..Default::default()
            }),
            HardwareProfile::ArmModern
        );
    }

    #[test]
    fn test_resolve_active_gpu_optimus_prime() {
        let intel_igpu = DetectedGpu {
            card_name: "card0".into(),
            vendor: Some(GpuVendor::Intel),
            driver_name: Some("i915".into()),
            device_id: Some("0x9bc4".into()),
            is_boot_vga: true,
            has_connected_display: true,
        };
        let nvidia_dgpu = DetectedGpu {
            card_name: "card1".into(),
            vendor: Some(GpuVendor::Nvidia),
            driver_name: Some("nvidia".into()),
            device_id: Some("0x2860".into()),
            is_boot_vga: false,
            has_connected_display: false,
        };
        let gpus = vec![intel_igpu.clone(), nvidia_dgpu.clone()];

        // 1. By default, card with connected display (Intel) is resolved
        env::remove_var("__NV_PRIME_RENDER_OFFLOAD");
        env::remove_var("__GLX_VENDOR_LIBRARY_NAME");
        env::remove_var("DRI_PRIME");
        let active = resolve_active_gpu(&gpus).expect("active gpu");
        assert_eq!(active.card_name, "card0");
        assert_eq!(active.vendor, Some(GpuVendor::Intel));

        // 2. With __NV_PRIME_RENDER_OFFLOAD=1, NVIDIA dGPU is resolved
        env::set_var("__NV_PRIME_RENDER_OFFLOAD", "1");
        let offloaded = resolve_active_gpu(&gpus).expect("offloaded gpu");
        assert_eq!(offloaded.card_name, "card1");
        assert_eq!(offloaded.vendor, Some(GpuVendor::Nvidia));
        env::remove_var("__NV_PRIME_RENDER_OFFLOAD");

        // 3. With DRI_PRIME=1, secondary GPU is resolved
        env::set_var("DRI_PRIME", "1");
        let dri_prime = resolve_active_gpu(&gpus).expect("dri prime gpu");
        assert_eq!(dri_prime.card_name, "card1");
        env::remove_var("DRI_PRIME");
    }

    #[test]
    fn test_is_nvidia_override() {
        env::set_var("TAKEWEB_NVIDIA", "0");
        assert!(!is_nvidia());
        env::set_var("TAKEWEB_NVIDIA", "1");
        assert!(is_nvidia());
        env::remove_var("TAKEWEB_NVIDIA");
    }

    #[test]
    fn test_vaapi_vendor_from_ids_hybrid() {
        // Hybrid Intel + NVIDIA: finds Intel regardless of order
        assert_eq!(
            vaapi_vendor_from_ids(["0x10de", "0x8086"]),
            Some(GpuVendor::Intel)
        );
        assert_eq!(
            vaapi_vendor_from_ids(["0x8086", "0x10de"]),
            Some(GpuVendor::Intel)
        );

        // Hybrid AMD + NVIDIA: finds AMD regardless of order
        assert_eq!(
            vaapi_vendor_from_ids(["0x10de", "0x1002"]),
            Some(GpuVendor::Amd)
        );
        assert_eq!(
            vaapi_vendor_from_ids(["0x1002", "0x10de"]),
            Some(GpuVendor::Amd)
        );

        // Standalone NVIDIA: no VA-API vendor found
        assert_eq!(vaapi_vendor_from_ids(["0x10de"]), None);

        // Empty or unknown
        assert_eq!(vaapi_vendor_from_ids(["0x1234"]), None);
        assert_eq!(vaapi_vendor_from_ids([] as [&str; 0]), None);
    }

    #[test]
    fn test_hybrid_graphics_vaapi_enabled() {
        let hybrid_intel = vaapi_vendor_from_ids(["0x10de", "0x8086"]);
        assert!(vaapi_enabled(true, false, hybrid_intel));

        let hybrid_amd = vaapi_vendor_from_ids(["0x10de", "0x1002"]);
        assert!(vaapi_enabled(true, false, hybrid_amd));

        let pure_nvidia = vaapi_vendor_from_ids(["0x10de"]);
        assert!(!vaapi_enabled(true, false, pure_nvidia));

        // When render node is missing or running in VM, VA-API is disabled even on hybrid
        assert!(!vaapi_enabled(false, false, hybrid_intel));
        assert!(!vaapi_enabled(true, true, hybrid_intel));
    }

    #[test]
    fn test_parse_meminfo_total_mb() {
        let meminfo = "MemTotal:       16384000 kB\nMemFree:         1000000 kB\n";
        assert_eq!(parse_meminfo_total_mb(meminfo), Some(16000));
        assert_eq!(parse_meminfo_total_mb("NoMemHere: 123 kB"), None);
    }

    #[test]
    fn test_calculate_memory_pressure_plan() {
        // <= 4GB RAM or low memory: 256 MB
        assert_eq!(
            calculate_memory_pressure_plan(4096, false),
            (256, 0.35, 0.55, 0.85)
        );
        assert_eq!(
            calculate_memory_pressure_plan(16384, true),
            (256, 0.35, 0.55, 0.85)
        );

        // <= 8GB RAM: 320 MB
        assert_eq!(
            calculate_memory_pressure_plan(8192, false),
            (320, 0.40, 0.60, 0.88)
        );

        // > 8GB RAM: 384 MB
        assert_eq!(
            calculate_memory_pressure_plan(16384, false),
            (384, 0.45, 0.65, 0.90)
        );
    }

    #[test]
    fn test_calculate_web_process_memory_pressure_plan() {
        assert_eq!(
            calculate_web_process_memory_pressure_plan(4096, false),
            (640, 0.32, 0.52, 0.88)
        );
        assert_eq!(
            calculate_web_process_memory_pressure_plan(16384, true),
            (640, 0.32, 0.52, 0.88)
        );
        assert_eq!(
            calculate_web_process_memory_pressure_plan(8192, false),
            (1024, 0.25, 0.45, 0.88)
        );
        assert_eq!(
            calculate_web_process_memory_pressure_plan(16384, false),
            (1536, 0.20, 0.36, 0.88)
        );
    }

    #[test]
    fn test_proc_parsers_and_memory_pressure_evaluation() {
        assert_eq!(parse_proc_children("101 202\n303 "), vec![101, 202, 303]);
        assert!(parse_proc_children("").is_empty());

        assert_eq!(
            parse_proc_statm_rss_pages("123456 65536 12000 1 0 9000 0"),
            65536
        );
        assert_eq!(parse_proc_statm_rss_pages(""), 0);

        // Normal healthy desktop: 32GB host, 40% free, 2 live tabs, 3 WebProcesses, 600MB RSS
        assert!(!should_trigger_memory_pressure(
            false,
            Some(0.40),
            32768,
            3,
            600,
            2,
        ));

        // Runaway PSON/PageCache process retention: 1 live tab holding 11 WebProcesses
        assert!(should_trigger_memory_pressure(
            false,
            Some(0.60),
            32768,
            11,
            900,
            1,
        ));

        // Aggregate WebProcess RSS exceeds 3072MB cap on >=18GB host even with ample free host RAM
        assert!(should_trigger_memory_pressure(
            false,
            Some(0.55),
            32768,
            4,
            3100,
            4,
        ));

        // Hysteresis keeps pressure mode active until RSS drops below 75% of budget
        assert!(should_trigger_memory_pressure(
            true,
            Some(0.55),
            32768,
            4,
            2500,
            4,
        ));
        assert!(!should_trigger_memory_pressure(
            true,
            Some(0.55),
            32768,
            3,
            1800,
            2,
        ));

        // WebProcessCache reclaim triggers gently before full low-memory mode
        assert!(!should_reclaim_web_process_cache(32768, 3, 500, 1));
        assert!(should_reclaim_web_process_cache(32768, 4, 500, 1));
        assert!(should_reclaim_web_process_cache(16384, 3, 2100, 1));
    }
}
