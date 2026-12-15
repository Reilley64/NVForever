//! ash 0.38 predates VK_KHR_present_id2 and VK_EXT_present_timing.
//! [documented: Khronos Vulkan-Headers, include/vulkan/vulkan_core.h,
//! VK_KHR_present_id2 rev 1 and VK_EXT_present_timing rev 3].

use ash::vk;
use core::ffi::c_void;

pub const TIMING: vk::SwapchainCreateFlagsKHR = vk::SwapchainCreateFlagsKHR::from_raw(0x200);
pub const ID2: vk::SwapchainCreateFlagsKHR = vk::SwapchainCreateFlagsKHR::from_raw(0x40);
pub const QUEUE_FULL: vk::Result = vk::Result::from_raw(-1000208000);
pub const QUEUE_END: u32 = 1;
pub const FIRST_PIXEL_OUT: u32 = 4;
pub const STAGE_LOCAL: vk::TimeDomainKHR = vk::TimeDomainKHR::from_raw(1000208000);
pub const SWAPCHAIN_LOCAL: vk::TimeDomainKHR = vk::TimeDomainKHR::from_raw(1000208001);

#[repr(C)]
#[derive(Default)]
pub struct PhysicalDevicePresentTimingFeaturesEXT {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub timing: vk::Bool32,
    pub absolute: vk::Bool32,
    pub relative: vk::Bool32,
}

#[repr(C)]
#[derive(Default)]
pub struct PhysicalDevicePresentId2FeaturesKHR {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub id2: vk::Bool32,
}

#[repr(C)]
#[derive(Default)]
pub struct PresentTimingSurfaceCapabilitiesEXT {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub timing: vk::Bool32,
    pub absolute: vk::Bool32,
    pub relative: vk::Bool32,
    pub stages: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct SurfaceCapabilitiesPresentId2KHR {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub id2: vk::Bool32,
}

#[repr(C)]
pub struct PresentId2KHR {
    pub s_type: vk::StructureType,
    pub next: *const c_void,
    pub count: u32,
    pub ids: *const u64,
}

#[repr(C)]
pub struct PresentTimingsInfoEXT {
    pub s_type: vk::StructureType,
    pub next: *const c_void,
    pub count: u32,
    pub timings: *const PresentTimingInfoEXT,
}

// SAFETY: each repr(C) node has the Vulkan chain header, and these are exactly
// the allowed structure chains for the two extensions (Vulkan registry vk.xml).
unsafe impl vk::ExtendsPhysicalDeviceFeatures2 for PhysicalDevicePresentId2FeaturesKHR {}
unsafe impl vk::ExtendsPhysicalDeviceFeatures2 for PhysicalDevicePresentTimingFeaturesEXT {}
unsafe impl vk::ExtendsDeviceCreateInfo for PhysicalDevicePresentId2FeaturesKHR {}
unsafe impl vk::ExtendsDeviceCreateInfo for PhysicalDevicePresentTimingFeaturesEXT {}
unsafe impl vk::ExtendsSurfaceCapabilities2KHR for SurfaceCapabilitiesPresentId2KHR {}
unsafe impl vk::ExtendsSurfaceCapabilities2KHR for PresentTimingSurfaceCapabilitiesEXT {}
unsafe impl vk::ExtendsPresentInfoKHR for PresentId2KHR {}
unsafe impl vk::ExtendsPresentInfoKHR for PresentTimingsInfoEXT {}

#[repr(C)]
pub struct PresentTimingInfoEXT {
    pub s_type: vk::StructureType,
    pub next: *const c_void,
    pub flags: u32,
    pub target_time: u64,
    pub domain_id: u64,
    pub stages: u32,
    pub target_stage: u32,
}

#[repr(C)]
pub struct SwapchainTimeDomainPropertiesEXT {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub count: u32,
    pub domains: *mut vk::TimeDomainKHR,
    pub ids: *mut u64,
}

#[repr(C)]
pub struct PastPresentationTimingInfoEXT {
    pub s_type: vk::StructureType,
    pub next: *const c_void,
    pub flags: u32,
    pub swapchain: vk::SwapchainKHR,
}

#[repr(C)]
#[derive(Default)]
pub struct PastPresentationTimingPropertiesEXT {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub properties_counter: u64,
    pub domains_counter: u64,
    pub count: u32,
    pub reports: *mut PastPresentationTimingEXT,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PastPresentationTimingEXT {
    pub s_type: vk::StructureType,
    pub next: *mut c_void,
    pub id: u64,
    pub target_time: u64,
    pub count: u32,
    pub stages: *mut PresentStageTimeEXT,
    pub domain: vk::TimeDomainKHR,
    pub domain_id: u64,
    pub complete: vk::Bool32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PresentStageTimeEXT {
    pub stage: u32,
    pub time: u64,
}

pub type SetQueueSize = unsafe extern "system" fn(vk::Device, vk::SwapchainKHR, u32) -> vk::Result;
pub type GetDomains = unsafe extern "system" fn(
    vk::Device,
    vk::SwapchainKHR,
    *mut SwapchainTimeDomainPropertiesEXT,
    *mut u64,
) -> vk::Result;
pub type GetPast = unsafe extern "system" fn(
    vk::Device,
    *const PastPresentationTimingInfoEXT,
    *mut PastPresentationTimingPropertiesEXT,
) -> vk::Result;
