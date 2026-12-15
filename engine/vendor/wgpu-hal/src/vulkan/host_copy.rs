//! NVForever: opt-in RADV upload of a complete, new BC image. No host
//! access to an image once it has entered wgpu's resource trackers.

use alloc::vec::Vec;
use ash::{ext, vk};
use core::ffi::CStr;
use gpu_allocator::{vulkan::Allocation, MemoryLocation};
use wgt::{TextureDimension, TextureFormat, TextureUsages, TextureUses};

use super::{conv, Adapter, Device, Texture, TextureMemory};

const INITIAL: TextureUses = TextureUses::COPY_SRC.union(TextureUses::RESOURCE);

type Descriptor<'a> = wgt::TextureDescriptor<Option<&'a str>, &'a [TextureFormat]>;

impl Adapter {
    // Safety: same requirements as creating a device from the unmodified info.
    pub(super) unsafe fn try_open_host_copy(
        &self,
        info: &vk::DeviceCreateInfo<'_>,
        extensions: &[&CStr],
        features: wgt::Features,
    ) -> Option<ash::Device> {
        let caps = &self.phd_capabilities;
        let name = ext::host_image_copy::NAME;
        if !Device::host_image_copy_requested()
            || !features.contains(wgt::Features::TEXTURE_COMPRESSION_BC)
            || !caps.is_driver(vk::DriverId::MESA_RADV)
            || self.instance.instance_api_version < vk::API_VERSION_1_3
            || caps.properties().api_version < vk::API_VERSION_1_3
            || !caps.supports_extension(name)
            || extensions.contains(&name)
        {
            return None;
        }

        let mut host = vk::PhysicalDeviceHostImageCopyFeaturesEXT::default();
        let mut query = vk::PhysicalDeviceFeatures2::default().push_next(&mut host);
        unsafe {
            self.instance
                .raw
                .get_physical_device_features2(self.raw, &mut query)
        };
        if host.host_image_copy != vk::TRUE {
            return None;
        }
        // Prepend to a copy, keeping all callback features and the original
        // create info intact for the normal open if the driver refuses this.
        let mut names: Vec<_> = extensions.iter().map(|s| s.as_ptr()).collect();
        names.push(name.as_ptr());
        let info = info.enabled_extension_names(&names).push_next(&mut host);
        let device = unsafe { self.instance.raw.create_device(self.raw, &info, None) }
            .inspect_err(|e| {
                log::warn!("NVF host image copy unavailable ({e:?}); retrying without it")
            })
            .ok()?;
        // ash substitutes panicking stubs for missing extension commands.
        // This device has no children yet and hasn't escaped to the caller.
        for command in [c"vkTransitionImageLayoutEXT", c"vkCopyMemoryToImageEXT"] {
            if unsafe {
                self.instance
                    .raw
                    .get_device_proc_addr(device.handle(), command.as_ptr())
            }
            .is_none()
            {
                unsafe { device.destroy_device(None) };
                return None;
            }
        }
        Some(device)
    }
}

// One layer makes the two wgpu TextureDataOrder variants identical. Vulkan
// wants logical edge extents, but the CPU slice includes whole edge blocks.
fn regions<'a>(
    desc: &Descriptor<'_>,
    mut bytes: &'a [u8],
) -> Option<Vec<vk::MemoryToImageCopyEXT<'a>>> {
    let size = desc.size;
    let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    if desc.usage != usage
        || !desc.view_formats.is_empty()
        || desc.sample_count != 1
        || desc.dimension != TextureDimension::D2
        || size.depth_or_array_layers != 1
        || !desc.format.is_bcn()
        || size.width == 0
        || size.height == 0
        || !size.width.is_multiple_of(4)
        || !size.height.is_multiple_of(4)
        || desc.mip_level_count == 0
        || desc.mip_level_count > size.max_mips(desc.dimension).min(crate::MAX_MIP_LEVELS)
    {
        return None;
    }

    let block = desc.format.block_copy_size(None)? as usize;
    let mut regions = Vec::with_capacity(desc.mip_level_count as usize);
    for mip in 0..desc.mip_level_count {
        let level = desc.mip_level_size(mip)?;
        let len = (level.width.div_ceil(4) as usize)
            .checked_mul(level.height.div_ceil(4) as usize)?
            .checked_mul(block)?;
        let (data, rest) = bytes.split_at_checked(len)?;
        bytes = rest;
        regions.push(
            vk::MemoryToImageCopyEXT::default()
                .host_pointer(data.as_ptr().cast())
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(mip)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: level.width,
                    height: level.height,
                    depth: 1,
                }),
        );
    }
    bytes.is_empty().then_some(regions)
}

impl Device {
    /// NVForever experiment. Read once, before device creation.
    pub fn host_image_copy_requested() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| std::env::var("NVF_HOST_IMAGE_COPY").as_deref() == Ok("1"))
    }

    /// Return an initialized image and the matching initial tracker state,
    /// or None to keep the ordinary create_texture_with_data path.
    ///
    /// # Safety
    /// The caller must respect its wgpu device limits and transfer ownership
    /// to that same device with the original descriptor and returned state.
    pub unsafe fn try_upload_bc(
        &self,
        desc: &Descriptor<'_>,
        data: &[u8],
    ) -> Option<(Texture, TextureUses)> {
        let host = self.host_copy.as_ref()?;
        let regions = regions(desc, data)?;
        // VK_EXT_host_image_copy mandates GENERAL as a destination layout.
        // These two compatible read uses map to GENERAL in this HAL. wgpu
        // owns all transitions from that state, including first sampling.
        let state = INITIAL;
        let layout = conv::derive_image_layout(state, desc.format);
        if layout != vk::ImageLayout::GENERAL {
            return None;
        }
        let hal = crate::TextureDescriptor {
            label: desc.label,
            size: desc.size,
            mip_level_count: desc.mip_level_count,
            sample_count: desc.sample_count,
            dimension: desc.dimension,
            format: desc.format,
            usage: state | TextureUses::COPY_DST,
            memory_flags: crate::MemoryFlags::empty(),
            view_formats: Vec::new(),
        };
        let image = self.new_host_image(&hal)?;
        let raw = &self.shared.raw;
        let Some(allocation) = self.host_allocation(image, desc.label) else {
            unsafe { raw.destroy_image(image, None) };
            return None;
        };

        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(desc.mip_level_count)
            .layer_count(1);
        let transition = vk::HostImageLayoutTransitionInfoEXT::default()
            .image(image)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(layout)
            .subresource_range(range);
        // No MEMCPY flag: these are packed BC blocks, NOT GPU-tiled bytes.
        let copy = vk::CopyMemoryToImageInfoEXT::default()
            .dst_image(image)
            .dst_image_layout(layout)
            .regions(&regions);
        // SAFETY: fresh private image; every region is bounded by data and
        // covers its whole mip. Both host calls finish before import. Vulkan
        // vkCopyMemoryToImage: the subsequent queue submission makes the
        // writes visible to the device without an extra host barrier.
        let result = unsafe {
            raw.bind_image_memory(image, allocation.memory(), allocation.offset())
                .and_then(|_| host.transition_image_layout(&[transition]))
                .and_then(|_| host.copy_memory_to_image(&copy))
        };
        if let Err(err) = result {
            log::warn!("NVF host image copy failed ({err:?}); using staging");
            unsafe { raw.destroy_image(image, None) };
            if let Err(e) = self.mem_allocator.lock().free(allocation) {
                log::warn!("Failed to free texture allocation: {e}");
            }
            return None;
        }

        self.counters.texture_memory.add(allocation.size() as isize);
        // add_raw_texture at wgpu import accounts for the texture itself.
        let texture = unsafe {
            self.texture_from_raw(image, &hal, None, TextureMemory::Allocation(allocation))
        };
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| {
            log::info!(target: "nvf_host_image_copy", "RADV: first direct BC upload succeeded")
        });
        log::debug!(
            target: "nvf_host_image_copy",
            "NVF host image copy: {:?}, {} mips, {} bytes",
            desc.format,
            regions.len(),
            data.len()
        );
        Some((texture, state))
    }

    fn new_host_image(&self, desc: &crate::TextureDescriptor<'_>) -> Option<vk::Image> {
        let instance = &self.shared.instance.raw;
        let physical = self.shared.physical_device;
        let format = self.shared.private_caps.map_texture_format(desc.format);
        let mut flags = vk::FormatProperties3::default();
        let mut formats = vk::FormatProperties2::default().push_next(&mut flags);
        unsafe { instance.get_physical_device_format_properties2(physical, format, &mut formats) };
        if !flags
            .optimal_tiling_features
            .contains(vk::FormatFeatureFlags2::HOST_IMAGE_TRANSFER_EXT)
        {
            return None;
        }
        let usage = conv::map_texture_usage(desc.usage) | vk::ImageUsageFlags::HOST_TRANSFER_EXT;
        let query = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage);
        let mut perf = vk::HostImageCopyDevicePerformanceQueryEXT::default();
        let mut props = vk::ImageFormatProperties2::default().push_next(&mut perf);
        unsafe {
            instance.get_physical_device_image_format_properties2(physical, &query, &mut props)
        }
        .ok()?;
        let limits = props.image_format_properties;
        let extent = conv::map_copy_extent(&desc.copy_extent());
        if perf.optimal_device_access != vk::TRUE
            || extent.width > limits.max_extent.width
            || extent.height > limits.max_extent.height
            || desc.mip_level_count > limits.max_mip_levels
            || !limits.sample_counts.contains(vk::SampleCountFlags::TYPE_1)
        {
            return None;
        }

        let info = vk::ImageCreateInfo::default()
            .image_type(query.ty)
            .format(format)
            .tiling(query.tiling)
            .usage(usage)
            .extent(extent)
            .array_layers(1)
            .mip_levels(desc.mip_level_count)
            .samples(vk::SampleCountFlags::TYPE_1)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        unsafe { self.shared.raw.create_image(&info, None) }.ok()
    }

    // The HOST_TRANSFER image need not have the same memory types, size or
    // alignment as a regular one. Use only this image's requirements.
    fn host_allocation(&self, image: vk::Image, label: Option<&str>) -> Option<Allocation> {
        let info = vk::ImageMemoryRequirementsInfo2::default().image(image);
        let mut dedicated = vk::MemoryDedicatedRequirements::default();
        let mut req = vk::MemoryRequirements2::default().push_next(&mut dedicated);
        unsafe {
            self.shared
                .raw
                .get_image_memory_requirements2(&info, &mut req)
        };
        let mut requirements = req.memory_requirements;
        if dedicated.requires_dedicated_allocation != vk::FALSE {
            return None;
        }
        requirements.memory_type_bits &= self.valid_ash_memory_types;
        if requirements.memory_type_bits == 0 {
            return None;
        }
        requirements.memory_type_bits = self
            .budgeted_resource_memory_type_bits(MemoryLocation::GpuOnly, &requirements)
            .ok()?;
        self.mem_allocator
            .lock()
            .allocate(&gpu_allocator::vulkan::AllocationCreateDesc {
                name: label.unwrap_or("NVF host BC texture"),
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: gpu_allocator::vulkan::AllocationScheme::GpuAllocatorManaged,
            })
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor() -> Descriptor<'static> {
        Descriptor {
            size: wgt::Extent3d {
                width: 12,
                height: 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 4,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Bc1RgbaUnormSrgb,
            usage: TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST,
            view_formats: &[],
            label: None,
        }
    }

    #[test]
    fn imported_state_is_inclusive_and_matches_the_host_layout() {
        assert!(TextureUses::INCLUSIVE.contains(INITIAL));
        assert_eq!(
            conv::derive_image_layout(INITIAL, descriptor().format),
            vk::ImageLayout::GENERAL
        );
        let usage = conv::map_texture_usage(INITIAL | TextureUses::COPY_DST)
            | vk::ImageUsageFlags::HOST_TRANSFER_EXT;
        assert_eq!(usage.as_raw(), 0x400007);
    }

    #[test]
    fn offsets_follow_packed_blocks_but_extents_stop_at_mip_edges() {
        for (format, block) in [
            (TextureFormat::Bc1RgbaUnormSrgb, 8),
            (TextureFormat::Bc4RSnorm, 8),
            (TextureFormat::Bc5RgUnorm, 16),
            (TextureFormat::Bc7RgbaUnormSrgb, 16),
        ] {
            let desc = Descriptor {
                format,
                ..descriptor()
            };
            let bytes = alloc::vec![0; 10 * block];
            let copies = regions(&desc, &bytes).unwrap();
            assert_eq!(copies.len(), 4);
            for (mip, (width, height, offset)) in [(12, 8, 0), (6, 4, 6), (3, 2, 8), (1, 1, 9)]
                .into_iter()
                .enumerate()
            {
                let region = &copies[mip];
                assert_eq!(
                    region.p_host_pointer,
                    bytes[offset * block..].as_ptr().cast()
                );
                assert_eq!(region.image_subresource.mip_level, mip as u32);
                assert_eq!(region.image_subresource.layer_count, 1);
                assert_eq!(
                    (region.image_extent.width, region.image_extent.height),
                    (width, height)
                );
                assert_eq!(
                    (region.memory_row_length, region.memory_image_height),
                    (0, 0)
                );
            }
        }
    }

    #[test]
    fn every_declared_mip_and_only_those_mips_must_be_present() {
        let mut desc = descriptor();
        assert!(regions(&desc, &[0; 79]).is_none());
        assert!(regions(&desc, &[0; 81]).is_none());
        desc.mip_level_count = 2;
        assert!(regions(&desc, &[0; 64]).is_some());
        assert!(regions(&desc, &[0; 80]).is_none());
        desc.mip_level_count = 5;
        assert!(regions(&desc, &[0; 88]).is_none());
        desc.mip_level_count = 0;
        assert!(regions(&desc, &[]).is_none());
    }

    #[test]
    fn reject_incompatible_shapes_and_usages_even_when_lengths_match() {
        let mut desc = descriptor();
        desc.size.width = 11;
        assert!(regions(&desc, &[0; 80]).is_none());
        desc = descriptor();
        desc.size.depth_or_array_layers = 6;
        assert!(regions(&desc, &[0; 80]).is_none());
        desc = descriptor();
        desc.usage |= TextureUsages::RENDER_ATTACHMENT;
        assert!(regions(&desc, &[0; 80]).is_none());
        desc = descriptor();
        desc.view_formats = &[TextureFormat::Bc1RgbaUnorm];
        assert!(regions(&desc, &[0; 80]).is_none());
        desc = descriptor();
        desc.format = TextureFormat::Etc2Rgb8Unorm;
        assert!(regions(&desc, &[0; 80]).is_none());
    }
}
