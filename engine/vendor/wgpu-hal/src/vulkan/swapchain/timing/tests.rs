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
                || panic!("unexpected retry"),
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
                |_| panic!("unexpected destruction"),
            )
        };
        assert!(result.is_ok());
        assert_eq!(timing.is_some(), functions.is_some() && supported);
    }
}

#[test]
fn retry_releases_window_owners_after_rejected_flags_or_missing_clock() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    unsafe extern "system" fn no_clock(
        _: vk::Device,
        _: vk::SwapchainKHR,
        _: *mut SwapchainTimeDomainPropertiesEXT,
        _: *mut u64,
    ) -> vk::Result {
        vk::Result::ERROR_INITIALIZATION_FAILED
    }
    let info = vk::SwapchainCreateInfoKHR::default()
        .old_swapchain(vk::SwapchainKHR::from_raw(7))
        .surface(vk::SurfaceKHR::from_raw(1));
    for first in [
        Err(vk::Result::ERROR_INITIALIZATION_FAILED),
        Err(vk::Result::ERROR_FEATURE_NOT_PRESENT),
        Ok(vk::SwapchainKHR::from_raw(8)),
    ] {
        let old = Rc::new(());
        let owner = Rc::downgrade(&old);
        let destroyed = Cell::new(None);
        let (result, timing) = unsafe {
            create_swapchain(
                Some(Functions {
                    domains: no_clock,
                    ..FUNCTIONS
                }),
                vk::PhysicalDevice::null(),
                vk::Device::null(),
                info,
                || drop(old),
                |actual| {
                    if actual.flags.contains(TIMING) {
                        assert!(owner.upgrade().is_some());
                        assert_eq!(actual.old_swapchain, info.old_swapchain);
                        return first;
                    }
                    assert!(owner.upgrade().is_none());
                    assert_eq!(destroyed.get(), first.ok());
                    assert!(actual.old_swapchain.is_null());
                    assert_eq!(actual.flags, info.flags);
                    Ok(vk::SwapchainKHR::from_raw(9))
                },
                |raw| assert!(destroyed.replace(Some(raw)).is_none()),
            )
        };
        assert_eq!(result.unwrap().as_raw(), 9);
        assert!(timing.is_none());
    }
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
    timing.record(SWAPCHAIN_LOCAL, 2, stages(80)); // wrong ID
    timing.record(vk::TimeDomainKHR::CLOCK_MONOTONIC, 37, stages(90)); // wrong domain
    assert_eq!(timing.delays.count, 0);
    timing.record(SWAPCHAIN_LOCAL, 37, stages(100));
    assert_eq!(timing.intervals.count, 1);
    assert_eq!(timing.delays.mean(), Some(95));
}

#[test]
fn stage_local_selection_keeps_output_intervals_but_never_compares_stages() {
    unsafe extern "system" fn stage_only(
        _: vk::Device,
        _: vk::SwapchainKHR,
        props: *mut SwapchainTimeDomainPropertiesEXT,
        _: *mut u64,
    ) -> vk::Result {
        unsafe {
            (*props).count = 1;
            (*props).domains.write(STAGE_LOCAL);
            (*props).ids.write(0);
        }
        vk::Result::SUCCESS
    }
    let functions = Functions {
        domains: stage_only,
        ..FUNCTIONS
    };
    let mut timing =
        unsafe { functions.start(vk::Device::null(), vk::SwapchainKHR::null()) }.unwrap();
    // A receipt can claim a common clock despite unrelated stage epochs.
    for offset in [0, 16_666_875] {
        timing.record(
            SWAPCHAIN_LOCAL,
            0,
            [
                PresentStageTimeEXT {
                    stage: QUEUE_END,
                    time: 1_000_000 + offset,
                },
                PresentStageTimeEXT {
                    stage: FIRST_PIXEL_OUT,
                    time: 24_854_956_476_715 + offset,
                },
            ],
        );
    }
    assert_eq!(timing.intervals.mean(), Some(16_666_875));
    assert_eq!(timing.delays.mean(), None);
}

#[test]
fn drains_all_completed_slots_in_one_call() {
    unsafe extern "system" fn burst(
        _: vk::Device,
        _: *const PastPresentationTimingInfoEXT,
        props: *mut PastPresentationTimingPropertiesEXT,
    ) -> vk::Result {
        let props = unsafe { &mut *props };
        props.count = props.count.min(SLOTS as u32);
        for i in 0..props.count {
            let report = unsafe { &mut *props.reports.add(i as usize) };
            report.complete = vk::TRUE;
            report.id = u64::from(i) + 1;
        }
        if u64::from(props.count) < SLOTS {
            vk::Result::INCOMPLETE // Mesa 26.2 discards the remainder.
        } else {
            vk::Result::SUCCESS
        }
    }
    let mut timing = start();
    timing.past = burst;
    timing.issued = SLOTS;
    assert!(unsafe { timing.poll(vk::Device::null(), vk::SwapchainKHR::null()) });
    assert_eq!(timing.received, SLOTS);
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
    for (mut state, active) in [
        (None, false),
        (Some(full), false),
        (Some(stale), false),
        (Some(start()), true),
    ] {
        let timed = state.is_some();
        let mut google = vk::PresentTimesInfoGOOGLE::default();
        let info = vk::PresentInfoKHR::default().push_next(&mut google);
        for query in [active, false] {
            let result = unsafe {
                present(
                    &mut state,
                    vk::Device::null(),
                    vk::SwapchainKHR::null(),
                    info,
                    |actual| {
                        if timed {
                            assert_ne!(actual.p_next, info.p_next);
                            assert!(!actual.p_next.is_null());
                            let timings = &*actual.p_next.cast::<PresentTimingsInfoEXT>();
                            assert!(!timings.timings.is_null());
                            let request = &*timings.timings;
                            assert_eq!(request.domain_id, 37);
                            assert_eq!(request.stages, if query { STAGES } else { 0 });
                            assert_eq!(request.target_time, 0);
                            if !query {
                                assert_eq!(timings.next, info.p_next); // no ID node
                            }
                        } else {
                            assert_eq!(actual.p_next, info.p_next);
                        }
                        Err(vk::Result::ERROR_OUT_OF_DATE_KHR)
                    },
                )
            };
            assert_eq!(result, Err(vk::Result::ERROR_OUT_OF_DATE_KHR));
            assert!(!state.as_ref().is_some_and(|t| t.collecting));
        }
    }
}
