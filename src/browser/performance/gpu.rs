use std::env;

use super::profile::{is_arm_arch, painting_threads_for};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Intel,
    Amd,
    Nvidia,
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

pub fn should_disable_dmabuf(has_render_node: bool, is_vm: bool) -> bool {
    !has_render_node || is_vm
}

pub fn vaapi_enabled(has_render_node: bool, is_vm: bool, vendor: Option<GpuVendor>) -> bool {
    has_render_node && !is_vm && matches!(vendor, Some(GpuVendor::Intel) | Some(GpuVendor::Amd))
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

pub fn is_software_rendering_forced() -> bool {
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

pub(crate) fn detect_is_vm() -> bool {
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

pub(crate) fn detect_has_render_node() -> bool {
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

pub(crate) fn detect_gpu_vendor() -> Option<GpuVendor> {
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
pub(crate) fn detect_vaapi_vendor() -> Option<GpuVendor> {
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
