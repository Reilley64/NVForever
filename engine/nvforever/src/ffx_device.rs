//! The Vulkan device FSR 4 needs [design: references/fsr4-linux-research.md, route a1].
//!
//! A FidelityFX SDK 2.x library (AMD's `amd_fidelityfx_loader_vk.dll` on Windows, or the
//! `amd_fidelityfx_upscaler_vk.so` fsr4up-vk builds on Linux) runs FSR 4 where the GPU can:
//! its network's shaders use cooperative matrices, 8-bit floats, 8- and 16-bit integers, the
//! Vulkan memory model and variable pointers [observed 2026-12-13: the SPIR-V capabilities
//! of the 27 shaders fsr4up-vk's harness dumped on an RX 9070 XT, RADV Mesa 26.2]. Vulkan
//! cannot turn features on after the device is made, and the library can only see what
//! the GPU supports, so the device is made with them when such a library is beside the
//! executable ([`crate::ffx_api::sdk2_beside`]) and the GPU offers both
//! `VK_KHR_cooperative_matrix` and `VK_EXT_shader_float8` with float8 cooperative matrices.
//! Each feature is turned on only where the device reports it. wgpu's own feature
//! structures take the bits ([`wgpu::hal::vulkan::PhysicalDeviceFeatures::enable_ml_upscaler`]);
//! the float8 and variable-pointer structures, which wgpu does not chain, are added here.

use std::ffi::CStr;

use ash::vk;
use bevy::log::info;
use bevy::prelude::*;
use bevy::render::renderer::raw_vulkan_init::RawVulkanInitSettings;

const COOPERATIVE_MATRIX: &CStr = c"VK_KHR_cooperative_matrix";
const FLOAT8: &CStr = c"VK_EXT_shader_float8";

/// `VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES_EXT` [documented: Vulkan-Headers
/// 1.4.371 vulkan_core.h]; ash 0.38 predates the extension.
const PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES: vk::StructureType = vk::StructureType::from_raw(1_000_567_000);

/// `VkPhysicalDeviceShaderFloat8FeaturesEXT`.
#[repr(C)]
struct PhysicalDeviceShaderFloat8Features {
    s_type: vk::StructureType,
    p_next: *mut std::ffi::c_void,
    shader_float8: vk::Bool32,
    shader_float8_cooperative_matrix: vk::Bool32,
}

/// Asks for the features when Bevy creates the Vulkan device. Added before `DefaultPlugins`.
pub struct FfxDeviceInitPlugin;

impl Plugin for FfxDeviceInitPlugin {
    fn build(&self, app: &mut App) {
        if !crate::ffx_api::sdk2_beside() {
            return;
        }
        let mut settings = app.world_mut().get_resource_or_init::<RawVulkanInitSettings>();
        // SAFETY: the callback turns on only features and extensions the adapter reports, and
        // turns nothing off.
        unsafe {
            settings.add_create_device_callback(|args, adapter, _features| {
                let Some(found) = supported(adapter) else { return };
                args.device_features.enable_ml_upscaler(&found.wgpu);
                for extension in [COOPERATIVE_MATRIX, FLOAT8] {
                    if !args.extensions.contains(&extension) {
                        args.extensions.push(extension);
                    }
                }
                // Must outlive the device's creation: one small allocation per device made, as
                // for anti_lag.rs.
                let float8 = Box::leak(Box::new(PhysicalDeviceShaderFloat8Features {
                    s_type: PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES,
                    p_next: args.create_info.p_next.cast_mut(),
                    shader_float8: vk::TRUE,
                    shader_float8_cooperative_matrix: vk::TRUE,
                }));
                args.create_info.p_next = std::ptr::from_ref(float8).cast();
                if found.variable_pointers_storage_buffer {
                    let pointers = Box::leak(Box::new(vk::PhysicalDeviceVariablePointersFeatures {
                        p_next: args.create_info.p_next.cast_mut(),
                        variable_pointers_storage_buffer: vk::TRUE,
                        variable_pointers: if found.variable_pointers { vk::TRUE } else { vk::FALSE },
                        ..Default::default()
                    }));
                    args.create_info.p_next = std::ptr::from_ref(pointers).cast();
                }
                info!("FSR: the device is made with cooperative matrices and 8-bit floats for a FidelityFX SDK 2.x library (FSR 4): {:?}", found.wgpu);
            });
        }
    }
}

/// What the device offers of FSR 4's needs; `None` without cooperative matrices or float8
/// cooperative matrices (no FP8 network there, so the device is left as wgpu makes it).
struct Supported {
    wgpu: wgpu::hal::vulkan::MlUpscalerFeatures,
    variable_pointers_storage_buffer: bool,
    variable_pointers: bool,
}

fn supported(adapter: &wgpu::hal::vulkan::Adapter) -> Option<Supported> {
    let caps = adapter.physical_device_capabilities();
    if !caps.supports_extension(COOPERATIVE_MATRIX) || !caps.supports_extension(FLOAT8) {
        info!("FSR: the GPU offers no cooperative matrices or 8-bit floats: the device is made without FSR 4's features");
        return None;
    }
    let mut float8 = PhysicalDeviceShaderFloat8Features { s_type: PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES, p_next: std::ptr::null_mut(), shader_float8: vk::FALSE, shader_float8_cooperative_matrix: vk::FALSE };
    let mut cooperative = vk::PhysicalDeviceCooperativeMatrixFeaturesKHR { p_next: std::ptr::from_mut(&mut float8).cast(), ..Default::default() };
    let mut f16i8 = vk::PhysicalDeviceShaderFloat16Int8Features { p_next: std::ptr::from_mut(&mut cooperative).cast(), ..Default::default() };
    let mut storage16 = vk::PhysicalDevice16BitStorageFeatures { p_next: std::ptr::from_mut(&mut f16i8).cast(), ..Default::default() };
    let mut memory_model = vk::PhysicalDeviceVulkanMemoryModelFeatures { p_next: std::ptr::from_mut(&mut storage16).cast(), ..Default::default() };
    let mut subgroup = vk::PhysicalDeviceSubgroupSizeControlFeatures { p_next: std::ptr::from_mut(&mut memory_model).cast(), ..Default::default() };
    let mut pointers = vk::PhysicalDeviceVariablePointersFeatures { p_next: std::ptr::from_mut(&mut subgroup).cast(), ..Default::default() };
    let mut features = vk::PhysicalDeviceFeatures2 { p_next: std::ptr::from_mut(&mut pointers).cast(), ..Default::default() };
    // SAFETY: every structure in the chain is of an extension the device offers or of core
    // Vulkan 1.1-1.3 (the device is 1.3 or newer where it offers these extensions).
    unsafe { adapter.shared_instance().raw_instance().get_physical_device_features2(adapter.raw_physical_device(), &mut features) };
    if cooperative.cooperative_matrix != vk::TRUE || float8.shader_float8_cooperative_matrix != vk::TRUE {
        info!("FSR: the GPU's cooperative matrices take no 8-bit floats: the device is made without FSR 4's features");
        return None;
    }
    let on = |b: vk::Bool32| b == vk::TRUE;
    let core = features.features;
    Some(Supported {
        wgpu: wgpu::hal::vulkan::MlUpscalerFeatures {
            int8: on(f16i8.shader_int8),
            float16: on(f16i8.shader_float16),
            int16: on(core.shader_int16),
            storage16: on(storage16.storage_buffer16_bit_access),
            uniform_storage16: on(storage16.uniform_and_storage_buffer16_bit_access),
            memory_model: on(memory_model.vulkan_memory_model),
            memory_model_device_scope: on(memory_model.vulkan_memory_model_device_scope),
            cooperative_matrix: true,
            subgroup_size_control: on(subgroup.subgroup_size_control),
            compute_full_subgroups: on(subgroup.compute_full_subgroups),
            image_write_without_format: on(core.shader_storage_image_write_without_format),
            image_extended_formats: on(core.shader_storage_image_extended_formats),
        },
        variable_pointers_storage_buffer: on(pointers.variable_pointers_storage_buffer),
        variable_pointers: on(pointers.variable_pointers),
    })
}
