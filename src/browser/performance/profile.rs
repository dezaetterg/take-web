use std::env;

use super::gpu::{
    detect_all_gpus, detect_has_render_node, detect_is_vm, is_nvidia, is_software_rendering_forced,
    is_wayland_session, resolve_active_gpu, DetectedGpu, GpuVendor,
};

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

pub fn is_arm_arch() -> bool {
    cfg!(target_arch = "aarch64") || cfg!(target_arch = "arm")
}

pub fn painting_threads_for(cpu_count: usize) -> u32 {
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
