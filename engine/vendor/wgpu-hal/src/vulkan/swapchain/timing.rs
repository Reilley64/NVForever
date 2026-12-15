//! NVF_PRESENT_TIMING=1: measure the presentation engine, never schedule or wait.
//! [documented: Vulkan WSI, VK_EXT_present_timing and VK_KHR_present_id2;
//! https://docs.vulkan.org/spec/latest/chapters/VK_KHR_surface/wsi.html]

mod abi;
#[cfg(test)]
mod tests;

pub(super) use self::abi::QUEUE_FULL;
use self::abi::*;
use crate::vulkan::Adapter;
use alloc::vec::Vec;
use ash::{khr, vk};
use core::{ffi::CStr, mem, ptr};

const LOG: &str = "nvforever::present_timing";
const EXT: &CStr = c"VK_EXT_present_timing";
const KHR_ID2: &CStr = c"VK_KHR_present_id2";
const SLOTS: u64 = 32;
// Mesa 26.2 can discard unread completions on INCOMPLETE (Mesa f96869b1).
const BATCH: usize = SLOTS as usize;
const STAGES: u32 = QUEUE_END | FIRST_PIXEL_OUT;

pub(in crate::vulkan) fn requested() -> bool {
    std::env::var("NVF_PRESENT_TIMING").as_deref() == Ok("1")
}

#[derive(Clone, Copy)]
pub(in crate::vulkan) struct Functions {
    surface_caps: vk::PFN_vkGetPhysicalDeviceSurfaceCapabilities2KHR,
    domains: GetDomains,
    set_size: SetQueueSize,
    past: GetPast,
}

// Only devices we create with both features get this dispatch table. In particular,
// an imported device listing the extension need not have enabled its features.
pub(in crate::vulkan) unsafe fn create_device(
    adapter: &Adapter,
    supported: &[vk::ExtensionProperties],
    enabled: &mut Vec<&'static CStr>,
    info: vk::DeviceCreateInfo<'_>,
    mut create: impl FnMut(
        &vk::DeviceCreateInfo<'_>,
        &mut Vec<&'static CStr>,
    ) -> Result<ash::Device, vk::Result>,
) -> Result<(ash::Device, Option<Functions>), vk::Result> {
    if requested() {
        if let Some(result) = unsafe { try_device(adapter, supported, enabled, info, &mut create) }
        {
            return Ok(result);
        }
        log::info!(target: LOG, "present timing off: device extensions or features unavailable");
    }
    // Original extension names and pNext chain, including any creation callback.
    create(&info, enabled).map(|d| (d, None))
}

unsafe fn try_device(
    adapter: &Adapter,
    supported: &[vk::ExtensionProperties],
    enabled: &mut Vec<&'static CStr>,
    info: vk::DeviceCreateInfo<'_>,
    create: impl FnOnce(
        &vk::DeviceCreateInfo<'_>,
        &mut Vec<&'static CStr>,
    ) -> Result<ash::Device, vk::Result>,
) -> Option<(ash::Device, Option<Functions>)> {
    let instance = &adapter.instance;
    let query = instance.get_physical_device_properties.as_ref()?;
    let caps = khr::get_surface_capabilities2::NAME;
    let calibrated = khr::calibrated_timestamps::NAME;
    let supports = |name, revision| {
        supported
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(name) && e.spec_version >= revision)
    };
    if !instance.extensions.contains(&caps)
        || !enabled.contains(&khr::swapchain::NAME)
        || !supports(EXT, 3) || !supports(KHR_ID2, 1) || !supports(calibrated, 1)
        // Don't duplicate a callback's feature nodes or compete for its ID namespace.
        || enabled.contains(&EXT) || enabled.contains(&KHR_ID2)
        || enabled.contains(&ash::nv::low_latency2::NAME)
    {
        return None;
    }

    let mut id = PhysicalDevicePresentId2FeaturesKHR {
        s_type: vk::StructureType::from_raw(1000479002),
        ..Default::default()
    };
    let mut timing = PhysicalDevicePresentTimingFeaturesEXT {
        s_type: vk::StructureType::from_raw(1000208000),
        ..Default::default()
    };
    let mut features = vk::PhysicalDeviceFeatures2::default()
        .push_next(&mut id)
        .push_next(&mut timing);
    unsafe { query.get_physical_device_features2(adapter.raw, &mut features) };
    if id.id2 != vk::TRUE || timing.timing != vk::TRUE {
        return None;
    }
    // Detach the query chain and explicitly leave scheduling disabled.
    timing.next = ptr::null_mut();
    timing.absolute = vk::FALSE;
    timing.relative = vk::FALSE;
    let surface_caps = unsafe {
        instance.entry.get_instance_proc_addr(
            instance.raw.handle(),
            c"vkGetPhysicalDeviceSurfaceCapabilities2KHR".as_ptr(),
        )?
    };

    let mut extensions = enabled.clone();
    if !extensions.contains(&calibrated) {
        extensions.push(calibrated);
    }
    extensions.extend([KHR_ID2, EXT]);
    let names: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
    let timed = info
        .enabled_extension_names(&names)
        .push_next(&mut id)
        .push_next(&mut timing);
    let device = create(&timed, &mut extensions).ok()?;
    *enabled = extensions;

    // SAFETY: resolve by the exact registry names and signatures on this device.
    // Missing symbols disable collection, not the successfully created device.
    let load = |name: &CStr| unsafe {
        instance
            .raw
            .get_device_proc_addr(device.handle(), name.as_ptr())
    };
    let functions = (|| unsafe {
        Some(Functions {
            surface_caps: mem::transmute::<_, vk::PFN_vkGetPhysicalDeviceSurfaceCapabilities2KHR>(
                surface_caps,
            ),
            domains: mem::transmute::<_, GetDomains>(load(
                c"vkGetSwapchainTimeDomainPropertiesEXT",
            )?),
            set_size: mem::transmute::<_, SetQueueSize>(load(
                c"vkSetSwapchainPresentTimingQueueSizeEXT",
            )?),
            past: mem::transmute::<_, GetPast>(load(c"vkGetPastPresentationTimingEXT")?),
        })
    })();
    if functions.is_none() {
        log::info!(target: LOG, "present timing off: missing device entry points");
    }
    Some((device, functions))
}

impl Functions {
    unsafe fn supports_surface(&self, gpu: vk::PhysicalDevice, surface: vk::SurfaceKHR) -> bool {
        let mut id = SurfaceCapabilitiesPresentId2KHR {
            s_type: vk::StructureType::from_raw(1000479000),
            ..Default::default()
        };
        let mut timing = PresentTimingSurfaceCapabilitiesEXT {
            s_type: vk::StructureType::from_raw(1000208008),
            ..Default::default()
        };
        let info = vk::PhysicalDeviceSurfaceInfo2KHR::default().surface(surface);
        let mut caps = vk::SurfaceCapabilities2KHR::default()
            .push_next(&mut id)
            .push_next(&mut timing);
        let status = unsafe { (self.surface_caps)(gpu, &info, &mut caps) };
        status == vk::Result::SUCCESS
            && id.id2 == vk::TRUE
            && timing.timing == vk::TRUE
            && timing.stages & STAGES == STAGES
    }

    unsafe fn start(&self, device: vk::Device, swapchain: vk::SwapchainKHR) -> Option<Timing> {
        // VUID-VkPresentTimingInfoEXT-timeDomainId-12400: even with targetTime
        // zero an ID must come from this swapchain. Prefer a cross-stage clock.
        let mut domains = [vk::TimeDomainKHR::default(); 8];
        let mut ids = [0; 8];
        let mut props = SwapchainTimeDomainPropertiesEXT {
            s_type: vk::StructureType::from_raw(1000208002),
            next: ptr::null_mut(),
            count: ids.len() as u32,
            domains: domains.as_mut_ptr(),
            ids: ids.as_mut_ptr(),
        };
        let result = unsafe { (self.domains)(device, swapchain, &mut props, ptr::null_mut()) };
        if !matches!(result, vk::Result::SUCCESS | vk::Result::INCOMPLETE) {
            return None;
        }
        let domains = domains.get(..props.count as usize)?;
        let index = domains
            .iter()
            .position(|&d| common_clock(d))
            .or_else(|| domains.iter().position(|&d| d == STAGE_LOCAL))?;
        if unsafe { (self.set_size)(device, swapchain, SLOTS as u32) } != vk::Result::SUCCESS {
            return None;
        }
        log::info!(target: LOG, "present timing on: {swapchain:?}, clock {:?}, id {}", domains[index], ids[index]);
        Some(Timing {
            past: self.past,
            collecting: true,
            domain: domains[index],
            domain_id: ids[index],
            issued: 0,
            received: 0,
            previous: None,
            intervals: Stats::default(),
            delays: Stats::default(),
        })
    }
}

pub(super) unsafe fn create_swapchain(
    functions: Option<Functions>,
    gpu: vk::PhysicalDevice,
    device: vk::Device,
    mut info: vk::SwapchainCreateInfoKHR<'_>,
    release_old: impl FnOnce(),
    create: impl Fn(&vk::SwapchainCreateInfoKHR<'_>) -> Result<vk::SwapchainKHR, vk::Result>,
    destroy: impl FnOnce(vk::SwapchainKHR),
) -> (Result<vk::SwapchainKHR, vk::Result>, Option<Timing>) {
    if let Some(f) = functions {
        if unsafe { f.supports_surface(gpu, info.surface) } {
            match create(&info.flags(info.flags | TIMING | ID2)) {
                Ok(raw) => {
                    if let Some(timing) = unsafe { f.start(device, raw) } {
                        return (Ok(raw), Some(timing));
                    }
                    // Without a valid domain we cannot even send a zero-query
                    // timing node. No images have been acquired from raw yet.
                    destroy(raw);
                }
                Err(
                    vk::Result::ERROR_INITIALIZATION_FAILED | vk::Result::ERROR_FEATURE_NOT_PRESENT,
                ) => {}
                Err(e) => return (Err(e), None),
            }
            // Even a failed create retires oldSwapchain. Release its native
            // window association before retrying with a null handle (Vulkan WSI).
            release_old();
            info.old_swapchain = vk::SwapchainKHR::null();
        }
        log::info!(target: LOG, "present timing off: surface, swapchain, clock or results queue unavailable");
    }
    (create(&info), None)
}

fn common_clock(domain: vk::TimeDomainKHR) -> bool {
    matches!(
        domain,
        vk::TimeDomainKHR::CLOCK_MONOTONIC
            | vk::TimeDomainKHR::CLOCK_MONOTONIC_RAW
            | SWAPCHAIN_LOCAL
    )
}

#[derive(Default)]
struct Stats {
    count: u32,
    sum: u128,
    max: u64,
}

impl Stats {
    fn add(&mut self, value: u64) {
        self.count += 1;
        self.sum += u128::from(value);
        self.max = self.max.max(value);
    }

    fn mean(&self) -> Option<u128> {
        self.sum.checked_div(u128::from(self.count))
    }
}

pub(super) struct Timing {
    past: GetPast,
    collecting: bool,
    domain: vk::TimeDomainKHR,
    domain_id: u64,
    issued: u64,
    received: u64,
    previous: Option<(vk::TimeDomainKHR, u64, u64)>,
    intervals: Stats,
    delays: Stats,
}

impl Timing {
    // One bounded nonblocking read per actual present. Without PARTIAL or
    // OUT_OF_ORDER the complete reports must match our issued IDs in order.
    unsafe fn poll(&mut self, device: vk::Device, raw: vk::SwapchainKHR) -> bool {
        if self.received == self.issued {
            return true;
        }
        let info = PastPresentationTimingInfoEXT {
            s_type: vk::StructureType::from_raw(1000208005),
            next: ptr::null(),
            flags: 0,
            swapchain: raw,
        };
        let mut stages = [[PresentStageTimeEXT::default(); 2]; BATCH];
        let mut reports = [PastPresentationTimingEXT::default(); BATCH];
        for (report, times) in reports.iter_mut().zip(&mut stages) {
            report.s_type = vk::StructureType::from_raw(1000208007);
            report.count = times.len() as u32;
            report.stages = times.as_mut_ptr();
        }
        let mut props = PastPresentationTimingPropertiesEXT {
            s_type: vk::StructureType::from_raw(1000208006),
            count: BATCH as u32,
            reports: reports.as_mut_ptr(),
            ..Default::default()
        };
        let result = unsafe { (self.past)(device, &info, &mut props) };
        if !matches!(result, vk::Result::SUCCESS | vk::Result::INCOMPLETE)
            || props.count as usize > BATCH
            || u64::from(props.count) > self.issued - self.received
        {
            return false;
        }
        for (report, times) in reports.iter().zip(stages).take(props.count as usize) {
            if report.id != self.received + 1 || report.complete != vk::TRUE || report.count != 2 {
                return false;
            }
            self.received += 1;
            self.record(report.domain, report.domain_id, times);
            if self.received.is_multiple_of(120) {
                let intervals = mem::take(&mut self.intervals);
                let delays = mem::take(&mut self.delays);
                log::info!(target: LOG,
                    "{raw:?} through present {}: first_pixel_out interval_ns n={} mean={:?} max={}; queue_end_to_out_ns n={} mean={:?} max={}",
                    self.received, intervals.count, intervals.mean(), intervals.max, delays.count, delays.mean(), delays.max);
            }
        }
        true
    }

    fn record(&mut self, domain: vk::TimeDomainKHR, id: u64, stages: [PresentStageTimeEXT; 2]) {
        let time = |stage| {
            stages
                .iter()
                .find(|s| s.stage == stage)
                .map_or(0, |s| s.time)
        };
        let output = time(FIRST_PIXEL_OUT);
        // A zero result is unavailable (e.g. a replaced Mailbox image), not a
        // timestamp. Measure between observed outputs, not between submissions.
        if output == 0 || !(common_clock(domain) || domain == STAGE_LOCAL) {
            return;
        }
        let end = time(QUEUE_END);
        log::debug!(target: LOG, "present {}: clock {domain:?} id {id} first_pixel_out_ns={output} queue_end_ns={end}", self.received);
        if let Some((clock, prev_id, prev)) = self.previous {
            if (clock, prev_id) == (domain, id) && output > prev {
                self.intervals.add(output - prev);
            }
        }
        self.previous = Some((domain, id, output));
        // VkPastPresentationTimingEXT can report a fallback clock. Require the
        // exact common clock selected on this swapchain before comparing stages:
        // a stage-local selection gives no shared epoch, even if the report claims one.
        if common_clock(self.domain)
            && (domain, id) == (self.domain, self.domain_id)
            && end != 0
            && output >= end
        {
            self.delays.add(output - end);
        }
    }
}

pub(super) unsafe fn present(
    state: &mut Option<Timing>,
    device: vk::Device,
    raw: vk::SwapchainKHR,
    info: vk::PresentInfoKHR<'_>,
    submit: impl FnOnce(&vk::PresentInfoKHR<'_>) -> Result<bool, vk::Result>,
) -> Result<bool, vk::Result> {
    let Some(t) = state else { return submit(&info) };
    if t.collecting
        && (!unsafe { t.poll(device, raw) }
            || t.issued - t.received >= SLOTS
            || t.issued == u64::MAX)
    {
        log::warn!(target: LOG, "present timing off: results unavailable or queue saturated");
        t.collecting = false;
    }
    let mut id;
    let info = if t.collecting {
        t.issued += 1;
        id = PresentId2KHR {
            s_type: vk::StructureType::from_raw(1000479001),
            next: ptr::null(),
            count: 1,
            ids: &t.issued,
        };
        info.push_next(&mut id)
    } else {
        info
    };
    // Mesa 26.2 wsi_common.c expects this node on an EXT swapchain when
    // GOOGLE_display_timing is enabled too. Zero queries reserve no slots.
    let request = PresentTimingInfoEXT {
        s_type: vk::StructureType::from_raw(1000208004),
        next: ptr::null(),
        flags: 0,
        target_time: 0,
        domain_id: t.domain_id,
        stages: if t.collecting { STAGES } else { 0 },
        target_stage: 0,
    };
    let mut timings = PresentTimingsInfoEXT {
        s_type: vk::StructureType::from_raw(1000208003),
        next: ptr::null(),
        count: 1,
        timings: &request,
    };
    let result = submit(&info.push_next(&mut timings));
    if result.is_err() {
        // Never retry a present: even QUEUE_FULL enqueues the semaphore waits.
        t.collecting = false;
    }
    result
}
