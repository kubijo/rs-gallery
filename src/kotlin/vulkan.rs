//! What wgpu draws with, by Vulkan's own
//! handles, for Skia to draw with too.

use eframe::egui_wgpu::wgpu;

pub(super) use here::{device, handles, image, open_locked};

pub(super) fn not_on_vulkan(adapter: &wgpu::Adapter) -> String {
    let wgpu::AdapterInfo { name, backend, .. } = adapter.get_info();
    format!("wgpu picked {name} with {backend}, and Skia shares only Vulkan with it")
}

#[cfg(not(target_vendor = "apple"))]
mod here {
    use ash::vk::Handle;
    use eframe::egui_wgpu::{
        RenderState,
        wgpu::{self, hal::api::Vulkan},
    };
    use jni::objects::JValue;

    pub(crate) use super::super::queue::open_locked;
    use super::{super::queue::is_locked, not_on_vulkan};

    /// `state`'s device and its one queue,
    /// as Kotlin's `lendVulkan` takes them.
    ///
    /// # Errors
    /// With why Skia can't draw with them.
    pub(crate) fn handles(state: &RenderState) -> Result<[JValue<'static>; 7], String> {
        // SAFETY: nothing here destroys it, and who has
        // the handles keeps the device for as long.
        let device = unsafe { state.device.as_hal::<Vulkan>() };
        let device = device.ok_or_else(|| not_on_vulkan(&state.adapter))?;
        let shared = device.shared_instance();
        if !is_locked(shared.entry()) {
            return Err("wgpu was opened without gallery's lock on its queue".to_owned());
        }
        let instance = shared.raw_instance();
        let of_instance = shared.entry().static_fn().get_instance_proc_addr;
        let of_device = instance.fp_v1_0().get_device_proc_addr;
        Ok([
            JValue::Long(raw(instance.handle())),
            JValue::Long(raw(device.raw_physical_device())),
            JValue::Long(raw(device.raw_device().handle())),
            JValue::Long(raw(device.raw_queue())),
            JValue::Int(device.queue_family_index().cast_signed()),
            JValue::Long(of_instance as *const () as i64),
            JValue::Long(of_device as *const () as i64),
        ])
    }

    /// The `VkDevice` of a `device`; `None` when it is not Vulkan's.
    pub(crate) fn device(device: &wgpu::Device) -> Option<i64> {
        // SAFETY: nothing here destroys it.
        let device = unsafe { device.as_hal::<Vulkan>() }?;
        Some(raw(device.raw_device().handle()))
    }

    /// The `VkImage` of a `texture` whose device has [`handles`].
    pub(crate) fn image(texture: &wgpu::Texture) -> i64 {
        // SAFETY: nothing here destroys it.
        let texture = unsafe { texture.as_hal::<Vulkan>() };
        let texture = texture.expect("BUG: a texture of another device");
        // SAFETY: as above.
        raw(unsafe { texture.raw_handle() })
    }

    fn raw(handle: impl Handle) -> i64 {
        handle.as_raw().cast_signed()
    }
}

/// wgpu draws with Metal there.
#[cfg(target_vendor = "apple")]
mod here {
    use eframe::egui_wgpu::{RenderState, WgpuSetup, WgpuSetupExisting, wgpu};
    use jni::objects::JValue;

    use super::not_on_vulkan;

    pub(crate) fn open_locked(_: &WgpuSetup) -> Result<WgpuSetupExisting, String> {
        Err("wgpu draws with Metal, and Skia shares only Vulkan with it".to_owned())
    }

    pub(crate) fn handles(state: &RenderState) -> Result<[JValue<'static>; 7], String> {
        Err(not_on_vulkan(&state.adapter))
    }

    pub(crate) fn device(_: &wgpu::Device) -> Option<i64> {
        None
    }

    pub(crate) fn image(_: &wgpu::Texture) -> i64 {
        unreachable!("no device has `handles`")
    }
}
