use std::env;

use super::gpu::*;
use super::memory::*;
use super::profile::*;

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

    let synthetic_missing_available = "MemTotal:        8000000 kB\nMemFree:          500000 kB\n";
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

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn clear_graphics_env_overrides() {
    for var in [
        "TAKEWEB_GDK_BACKEND",
        "TAKEWEB_GSK_RENDERER",
        "TAKEWEB_WEBKIT_DMABUF",
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_FORCE_DMABUF_RENDERER",
        "WEBKIT_DMABUF_RENDERER_FORCE_SHM",
        "WEBKIT_FORCE_COMPOSITING_MODE",
        "TAKEWEB_FORCE_COMPOSITING_MODE",
        "EGL_PLATFORM",
        "MALLOC_TRIM_THRESHOLD_",
        "MALLOC_ARENA_MAX",
        "__GL_SYNC_TO_VBLANK",
        "WEBKIT_LAYERS_TILE_SIZE",
        "WEBKIT_FORCE_VBLANK_TIMER",
        "TAKEWEB_FORCE_VBLANK_TIMER",
        "__NV_DISABLE_EXPLICIT_SYNC",
        "WEBKIT_SKIA_CPU_PAINTING_THREADS",
        "WEBKIT_SKIA_GPU_PAINTING_THREADS",
        "WEBKIT_GST_DISABLE_GL_SINK",
        "GST_PLUGIN_FEATURE_RANK",
        "GDK_BACKEND",
        "GSK_RENDERER",
    ] {
        std::env::remove_var(var);
    }
}

#[test]
fn test_nvidia_with_x11_requests_x11_and_gl() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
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
            (
                "WEBKIT_SKIA_CPU_PAINTING_THREADS".to_string(),
                "3".to_string(),
            ),
            (
                "WEBKIT_SKIA_GPU_PAINTING_THREADS".to_string(),
                "1".to_string(),
            ),
            ("WEBKIT_FORCE_COMPOSITING_MODE".to_string(), "1".to_string(),),
            ("WEBKIT_GST_DISABLE_GL_SINK".to_string(), "1".to_string()),
            (
                "GST_PLUGIN_FEATURE_RANK".to_string(),
                "nvh264dec:NONE,nvh265dec:NONE,nvav1dec:NONE,nvvp8dec:NONE,nvvp9dec:NONE"
                    .to_string()
            ),
        ]
    );
    assert!(!cfg.iter().any(|(k, _)| k == "WEBKIT_LAYERS_TILE_SIZE"));
}

#[test]
fn test_nvidia_explicit_wayland_uses_ngl_and_dmabuf() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();

    std::env::set_var("TAKEWEB_GDK_BACKEND", "wayland");
    let cfg = calculate_desired_graphics_config_internal(
        true,
        Some(GpuVendor::Nvidia),
        true,
        true,
        false,
        false,
        true,
        false,
        8,
    );
    std::env::remove_var("TAKEWEB_GDK_BACKEND");

    assert_eq!(
        cfg,
        vec![
            ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
            ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
            ("GDK_BACKEND".to_string(), "wayland".to_string()),
            (
                "GSK_RENDERER".to_string(),
                super::gpu::nvidia_wayland_gsk_renderer().to_string(),
            ),
            ("WEBKIT_FORCE_DMABUF_RENDERER".to_string(), "1".to_string()),
            ("EGL_PLATFORM".to_string(), "wayland".to_string()),
            ("__GL_SYNC_TO_VBLANK".to_string(), "0".to_string()),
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
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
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
fn test_intel_laptop_with_explicit_wayland_preserves_vaapi_and_native_mesa() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();

    std::env::set_var("TAKEWEB_GDK_BACKEND", "wayland");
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
    std::env::remove_var("TAKEWEB_GDK_BACKEND");

    assert_eq!(
        cfg,
        vec![
            ("MALLOC_TRIM_THRESHOLD_".to_string(), "65536".to_string()),
            ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
            ("GDK_BACKEND".to_string(), "wayland".to_string()),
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
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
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
            ("GDK_BACKEND".to_string(), "wayland".to_string()),
            (
                "GSK_RENDERER".to_string(),
                super::gpu::nvidia_wayland_gsk_renderer().to_string(),
            ),
            ("WEBKIT_FORCE_DMABUF_RENDERER".to_string(), "1".to_string()),
            ("EGL_PLATFORM".to_string(), "wayland".to_string()),
            ("__GL_SYNC_TO_VBLANK".to_string(), "0".to_string()),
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
fn test_nvidia_wayland_with_xwayland_defaults_to_native_wayland() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
    let cfg = calculate_desired_graphics_config_internal(
        true,
        Some(GpuVendor::Nvidia),
        true,
        true,
        false,
        false,
        true,
        false,
        8,
    );
    assert!(cfg.contains(&("GDK_BACKEND".into(), "wayland".into())));
    assert!(cfg.contains(&(
        "GSK_RENDERER".into(),
        super::gpu::nvidia_wayland_gsk_renderer().into(),
    )));
    assert!(cfg.contains(&("EGL_PLATFORM".into(), "wayland".into())));
    assert!(cfg.contains(&("WEBKIT_FORCE_DMABUF_RENDERER".into(), "1".into())));
}

#[test]
fn test_nvidia_wayland_gsk_renderer_matches_gtk_version() {
    use super::gpu::nvidia_wayland_gsk_renderer_for_gtk as pick;
    assert_eq!(pick(4, 12), "gl");
    assert_eq!(pick(4, 14), "ngl");
    assert_eq!(pick(4, 15), "ngl");
    assert_eq!(pick(4, 16), "gl");
    assert_eq!(pick(4, 24), "gl");
    assert_eq!(pick(5, 0), "gl");
}

#[test]
fn test_nvidia_explicit_x11_uses_xwayland_compat() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
    std::env::set_var("TAKEWEB_GDK_BACKEND", "x11");
    let cfg = calculate_desired_graphics_config_internal(
        true,
        Some(GpuVendor::Nvidia),
        true,
        true,
        true,
        false,
        true,
        false,
        8,
    );
    std::env::remove_var("TAKEWEB_GDK_BACKEND");
    assert!(cfg.contains(&("GDK_BACKEND".into(), "x11".into())));
    assert!(cfg.contains(&("GSK_RENDERER".into(), "gl".into())));
    assert!(cfg.contains(&("EGL_PLATFORM".into(), "x11".into())));
}

#[test]
fn test_nvidia_wayland_overrides_stale_egl_platform_x11() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();
    std::env::set_var("EGL_PLATFORM", "x11");
    let cfg = calculate_desired_graphics_config_internal(
        true,
        Some(GpuVendor::Nvidia),
        true,
        true,
        false,
        false,
        true,
        false,
        8,
    );
    std::env::remove_var("EGL_PLATFORM");
    assert!(cfg.contains(&("GDK_BACKEND".into(), "wayland".into())));
    assert!(cfg.contains(&("EGL_PLATFORM".into(), "wayland".into())));
}

#[test]
fn test_backend_session_availability_fallbacks() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_graphics_env_overrides();

    std::env::set_var("TAKEWEB_GDK_BACKEND", "wayland");
    let x11_only = calculate_desired_graphics_config_internal(
        false,
        Some(GpuVendor::Intel),
        true,
        false,
        false,
        false,
        true,
        false,
        8,
    );
    assert!(x11_only.contains(&("GDK_BACKEND".into(), "x11".into())));

    std::env::set_var("TAKEWEB_GDK_BACKEND", "x11");
    let wayland_only = calculate_desired_graphics_config_internal(
        false,
        Some(GpuVendor::Intel),
        false,
        true,
        true,
        false,
        true,
        false,
        8,
    );
    assert!(wayland_only.contains(&("GDK_BACKEND".into(), "wayland".into())));

    std::env::set_var("TAKEWEB_GDK_BACKEND", "auto");
    let auto_intel = calculate_desired_graphics_config_internal(
        false,
        Some(GpuVendor::Intel),
        true,
        true,
        true,
        false,
        true,
        false,
        8,
    );
    std::env::remove_var("TAKEWEB_GDK_BACKEND");
    assert!(!auto_intel.iter().any(|(k, _)| k == "GDK_BACKEND"));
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
        (768, 0.45, 0.68, 0.90)
    );
    assert_eq!(
        calculate_web_process_memory_pressure_plan(16384, true),
        (768, 0.45, 0.68, 0.90)
    );
    assert_eq!(
        calculate_web_process_memory_pressure_plan(8192, false),
        (1152, 0.45, 0.68, 0.90)
    );
    assert_eq!(
        calculate_web_process_memory_pressure_plan(16384, false),
        (1792, 0.45, 0.68, 0.90)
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

    assert!(!should_reclaim_web_process_cache(32768, 2, 500, 1));
    assert!(should_reclaim_web_process_cache(32768, 3, 500, 1));
    assert!(!should_reclaim_web_process_cache(16384, 6, 2500, 6));
    assert!(should_reclaim_web_process_cache(16384, 2, 2100, 1));
    assert!(!should_reclaim_web_process_cache(16384, 7, 1800, 6));
    assert!(should_reclaim_web_process_cache(16384, 7, 2400, 6));
}
