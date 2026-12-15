use super::*;
use ash::vk::Handle;

unsafe extern "system" fn surface(
    _: vk::PhysicalDevice,
    info: *const vk::PhysicalDeviceSurfaceInfo2KHR<'_>,
    caps: *mut vk::SurfaceCapabilities2KHR<'_>,
) -> vk::Result {
    unsafe {
        let timing = &mut *(*caps).p_next.cast::<PresentTimingSurfaceCapabilitiesEXT>();
        let id = &mut *timing.next.cast::<SurfaceCapabilitiesPresentId2KHR>();
        id.id2 = vk::TRUE;
        timing.timing = vk::TRUE;
        timing.stages = if (*info).surface.is_null() {
            QUEUE_END
        } else {
            STAGES
        };
    }
    vk::Result::SUCCESS
}

unsafe extern "system" fn domains(
    _: vk::Device,
    _: vk::SwapchainKHR,
    props: *mut SwapchainTimeDomainPropertiesEXT,
    _: *mut u64,
) -> vk::Result {
    unsafe {
        (*props).count = 2;
        (*props).domains.write(STAGE_LOCAL);
        (*props).domains.add(1).write(SWAPCHAIN_LOCAL);
        (*props).ids.add(1).write(37);
    }
    vk::Result::SUCCESS
}

unsafe extern "system" fn set_size(_: vk::Device, _: vk::SwapchainKHR, size: u32) -> vk::Result {
    if u64::from(size) == SLOTS {
        vk::Result::SUCCESS
    } else {
        vk::Result::NOT_READY
    }
}

unsafe extern "system" fn past(
    _: vk::Device,
    _: *const PastPresentationTimingInfoEXT,
    props: *mut PastPresentationTimingPropertiesEXT,
) -> vk::Result {
    unsafe {
        let report = &mut *(*props).reports;
        report.complete = vk::TRUE;
        report.id = 1;
        report.domain = SWAPCHAIN_LOCAL;
        report.domain_id = 37;
        report.stages.write(PresentStageTimeEXT {
            stage: FIRST_PIXEL_OUT,
            time: 90,
        });
        report.stages.add(1).write(PresentStageTimeEXT {
            stage: QUEUE_END,
            time: 65,
        });
        (*props).count = 1;
    }
    vk::Result::INCOMPLETE
}

const FUNCTIONS: Functions = Functions {
    surface_caps: surface,
    domains,
    set_size,
    past,
};

fn start() -> Timing {
    unsafe { FUNCTIONS.start(vk::Device::null(), vk::SwapchainKHR::null()) }.unwrap()
}

#[test]
fn disabled_or_missing_pixel_out_leaves_swapchain_unchanged() {
    let flags = vk::SwapchainCreateFlagsKHR::MUTABLE_FORMAT;
    for (functions, supported) in [
        (None, true),
        (Some(FUNCTIONS), false),
        (Some(FUNCTIONS), true),
    ] {
        let info = vk::SwapchainCreateInfoKHR::default()
            .flags(flags)
            .image_color_space(vk::ColorSpaceKHR::HDR10_ST2084_EXT)
            .surface(vk::SurfaceKHR::from_raw(supported as u64));
        let (result, timing) = unsafe {
            create_swapchain(
                functions,
                vk::PhysicalDevice::null(),
                vk::Device::null(),
                info,
                |actual| {
                    assert_eq!(actual.image_color_space, info.image_color_space);
                    assert_eq!(
                        actual.flags,
                        if functions.is_some() && supported {
                            flags | TIMING | ID2
                        } else {
                            flags
                        }
                    );
                    Ok(vk::SwapchainKHR::null())
                },
            )
        };
        assert!(result.is_ok());
        assert_eq!(timing.is_some(), functions.is_some() && supported);
    }
}

#[test]
fn rejected_timing_flags_do_not_reuse_a_retired_swapchain() {
    let info = vk::SwapchainCreateInfoKHR::default()
        .old_swapchain(vk::SwapchainKHR::from_raw(7))
        .surface(vk::SurfaceKHR::from_raw(1));
    let (result, timing) = unsafe {
        create_swapchain(
            Some(FUNCTIONS),
            vk::PhysicalDevice::null(),
            vk::Device::null(),
            info,
            |actual| {
                if actual.flags.contains(TIMING) {
                    assert_eq!(actual.old_swapchain, info.old_swapchain);
                    return Err(vk::Result::ERROR_INITIALIZATION_FAILED);
                }
                assert!(actual.old_swapchain.is_null());
                assert_eq!(actual.flags, info.flags);
                Ok(vk::SwapchainKHR::from_raw(8))
            },
        )
    };
    assert!(result.is_ok() && timing.is_none());
}

#[test]
fn ordered_ids_preserve_existing_chain_and_use_real_reports() {
    let mut state = Some(start());
    let mut google = vk::PresentTimesInfoGOOGLE::default();
    let info = vk::PresentInfoKHR::default().push_next(&mut google);
    for expected in 1..=2 {
        let result = unsafe {
            present(
                &mut state,
                vk::Device::null(),
                vk::SwapchainKHR::null(),
                info,
                |chained| {
                    let timings = &*chained.p_next.cast::<PresentTimingsInfoEXT>();
                    let id = &*timings.next.cast::<PresentId2KHR>();
                    assert_eq!(id.next, info.p_next);
                    assert_eq!(*id.ids, expected);
                    let query = &*timings.timings;
                    assert_eq!(query.domain_id, 37);
                    assert_eq!(query.stages, STAGES);
                    assert_eq!((query.flags, query.target_time), (0, 0));
                    Ok(true)
                },
            )
        };
        assert_eq!(result, Ok(true));
    }
    let timing = state.unwrap();
    assert_eq!((timing.issued, timing.received), (2, 1));
    assert_eq!(timing.delays.mean(), Some(25));
    assert_eq!(timing.intervals.mean(), None);
    assert_eq!(start().issued, 0);
}

#[test]
fn zero_output_and_different_clocks_do_not_invent_samples() {
    let mut timing = start();
    let stages = |time| {
        [
            PresentStageTimeEXT {
                stage: QUEUE_END,
                time: 5,
            },
            PresentStageTimeEXT {
                stage: FIRST_PIXEL_OUT,
                time,
            },
        ]
    };
    timing.record(STAGE_LOCAL, 1, stages(10));
    timing.record(STAGE_LOCAL, 1, stages(0));
    timing.record(STAGE_LOCAL, 1, stages(40));
    timing.record(STAGE_LOCAL, 2, stages(60));
    assert_eq!(timing.intervals.mean(), Some(30));
    assert_eq!(timing.delays.count, 0);
    timing.record(SWAPCHAIN_LOCAL, 2, stages(80));
    assert_eq!(timing.intervals.count, 1);
    assert_eq!(timing.delays.mean(), Some(75));
}

#[test]
fn saturated_queue_and_bad_reports_fall_back_without_retrying() {
    unsafe extern "system" fn empty(
        _: vk::Device,
        _: *const PastPresentationTimingInfoEXT,
        props: *mut PastPresentationTimingPropertiesEXT,
    ) -> vk::Result {
        unsafe { (*props).count = 0 };
        vk::Result::SUCCESS
    }
    let mut full = start();
    full.past = empty;
    full.issued = SLOTS;
    let mut stale = start();
    stale.issued = 2;
    stale.received = 1; // mock returns ID 1 again
    for mut state in [None, Some(full), Some(stale)] {
        let result = unsafe {
            present(
                &mut state,
                vk::Device::null(),
                vk::SwapchainKHR::null(),
                vk::PresentInfoKHR::default(),
                |info| {
                    assert!(info.p_next.is_null());
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                },
            )
        };
        assert_eq!(result, Err(vk::Result::ERROR_OUT_OF_DATE_KHR));
        assert!(state.is_none());
    }
}
