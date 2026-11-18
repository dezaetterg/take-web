//! Graphics, memory heuristics, and environment tuning.
//!
//! Submodules:
//! - `gpu`: GPU vendor detection, DRM traversal, VA-API, and graphics environment configuration.
//! - `memory`: `/proc/meminfo` and `/proc` process RSS auditing, glibc tuning, and memory pressure plans.
//! - `profile`: Hardware profile categorization and CPU painting threads calculation.

pub mod gpu;
pub mod memory;
pub mod profile;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use gpu::{
    calculate_desired_graphics_config, calculate_desired_graphics_config_internal,
    calculate_graphics_config, configure_graphics_environment, detect_all_gpus, is_nvidia,
    is_software_rendering_forced, is_wayland_session, resolve_active_gpu, should_disable_dmabuf,
    vaapi_enabled, DetectedGpu, GpuVendor,
};

#[allow(unused_imports)]
pub use memory::{
    apply_malloc_tuning, apply_tuning, calculate_memory_pressure_plan,
    calculate_web_process_memory_pressure_plan, detect_meminfo_ratio, detect_memory_pressure_plan,
    detect_total_ram_mb, detect_web_process_memory_pressure_plan, evaluate_memory_pressure,
    low_memory, measure_child_web_process_stats, parse_meminfo_ratio, parse_meminfo_total_mb,
    should_reclaim_web_process_cache, trim_process_memory,
};

#[allow(unused_imports)]
pub use profile::{
    classify_hardware_profile, detect_hardware_profile, is_arm_arch, painting_threads_for,
    HardwareProfile, HardwareProfileParams,
};
