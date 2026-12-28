//! One lock around every Vulkan call that uses a queue,
//! which only one thread at a time may do.
//!
//! `wgpu` keeps to that among its own calls, but Skia submits
//! to the same queue, and so can any thread of a scene's.
//!
//! They all look their functions up through the entry
//! of wgpu's instance, so [`open_locked`] gives wgpu
//! one that hands out functions which take turns.

use std::{
    ffi::{CStr, c_char},
    sync::{Mutex, OnceLock},
};

use ash::vk;
use eframe::egui_wgpu::{
    WgpuSetup, WgpuSetupCreateNew, WgpuSetupExisting,
    wgpu::{
        self,
        hal::{api::Vulkan, vulkan},
    },
};
use pollster::block_on;

use super::{vm::locked, vulkan::not_on_vulkan};

static TURN: Mutex<()> = Mutex::new(());

static BEHIND: OnceLock<Behind> = OnceLock::new();

/// Vulkan's own functions, behind the locked ones:
/// the loader's, which find the device by its handle.
struct Behind {
    of_instance: vk::PFN_vkGetInstanceProcAddr,
    of_device: vk::PFN_vkGetDeviceProcAddr,
    device: ash::DeviceFnV1_0,
    swapchain: ash::khr::swapchain::DeviceFn,
    /// wgpu unloads Vulkan with its last instance,
    /// and these functions with it.
    _loaded: ash::Entry,
}

fn behind() -> &'static Behind {
    BEHIND.get().expect("BUG: handed out before `open_locked`")
}

/// What `setup` asks for, opened with the lock.
///
/// # Errors
/// With why it can't be, as where it is not on Vulkan.
pub(crate) fn open_locked(setup: &WgpuSetup) -> Result<WgpuSetupExisting, String> {
    let WgpuSetup::CreateNew(new) = setup else {
        return Err("wgpu was open already".to_owned());
    };
    let first = block_on(setup.new_instance());
    let chosen = chosen(&first, new).ok_or("wgpu found no GPU ahead of the window")?;
    let chosen = physical(&chosen).ok_or_else(|| not_on_vulkan(&chosen))?;
    let instance = relocked(first, new).map_err(|why| format!("open Vulkan again: {why}"))?;
    let adapters = block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    let adapter = adapters
        .into_iter()
        .find(|adapter| physical(adapter) == Some(chosen))
        .ok_or("wgpu didn't find its GPU a second time")?;
    let wanted = (new.device_descriptor)(&adapter);
    let (device, queue) = block_on(adapter.request_device(&wanted))
        .map_err(|why| format!("open {}: {why}", adapter.get_info().name))?;
    Ok(WgpuSetupExisting {
        instance,
        adapter,
        device,
        queue,
    })
}

/// Whether what `entry` hands out is locked.
pub(super) fn is_locked(entry: &ash::Entry) -> bool {
    let theirs = entry.static_fn().get_instance_proc_addr;
    std::ptr::fn_addr_eq(theirs, of_instance as vk::PFN_vkGetInstanceProcAddr)
}

/// The adapter that egui would draw with, had it no window.
fn chosen(instance: &wgpu::Instance, new: &WgpuSetupCreateNew) -> Option<wgpu::Adapter> {
    if let Some(choose) = &new.native_adapter_selector {
        let backends = new.instance_descriptor.backends;
        return choose(&block_on(instance.enumerate_adapters(backends)), None).ok();
    }
    let wanted = wgpu::RequestAdapterOptions {
        power_preference: new.power_preference,
        ..Default::default()
    };
    block_on(instance.request_adapter(&wanted)).ok()
}

/// `None` when it is not Vulkan's.
fn physical(adapter: &wgpu::Adapter) -> Option<vk::PhysicalDevice> {
    // SAFETY: nothing here destroys it.
    let adapter = unsafe { adapter.as_hal::<Vulkan>() }?;
    Some(adapter.raw_physical_device())
}

/// wgpu's `first` instance once more, with the locked
/// functions: another over the same one of Vulkan's.
///
/// # Panics
/// When it has no Vulkan.
fn relocked(
    first: wgpu::Instance,
    new: &WgpuSetupCreateNew,
) -> Result<wgpu::Instance, wgpu::hal::InstanceError> {
    // SAFETY: nothing here destroys it.
    let vulkan = unsafe { first.as_hal::<Vulkan>() };
    let shared = vulkan.expect("BUG: no Vulkan").shared_instance();
    let raw = shared.raw_instance();
    let handle = raw.handle();
    BEHIND.get_or_init(|| {
        let of_instance = shared.entry().static_fn().get_instance_proc_addr;
        let named = |name: &CStr| {
            // SAFETY: the instance is open, and the name a C string.
            let found = unsafe { of_instance(handle, name.as_ptr()) };
            found.map_or(std::ptr::null(), |found| found as *const _)
        };
        Behind {
            of_instance,
            of_device: raw.fp_v1_0().get_device_proc_addr,
            device: ash::DeviceFnV1_0::load(named),
            swapchain: ash::khr::swapchain::DeviceFn::load(named),
            _loaded: shared.entry().clone(),
        }
    });
    let ours = ash::StaticFn {
        get_instance_proc_addr: of_instance,
    };
    // SAFETY: it answers as Vulkan's own does,
    // which `BEHIND` keeps loaded.
    let entry = unsafe { ash::Entry::from_static_fn(ours.clone()) };
    // wgpu asks this too, for Intel's Mesa before 21.2:
    // https://gitlab.freedesktop.org/mesa/mesa/-/issues/4688
    // SAFETY: Vulkan is loaded.
    let layers = unsafe { entry.enumerate_instance_layer_properties() };
    let optimus = layers.is_ok_and(|layers| {
        let mut names = layers.iter().map(vk::LayerProperties::layer_name_as_c_str);
        names.any(|name| name == Ok(c"VK_LAYER_NV_optimus"))
    });
    let (version, extensions) = (shared.instance_api_version(), shared.extensions().to_vec());
    let wanted = &new.instance_descriptor;
    // `first` destroys Vulkan's instance,
    // and logs what its layers report.
    let keep = first.clone();
    // SAFETY: wgpu itself made it, with these extensions,
    // and it is open for as long as `keep` is.
    let hal = unsafe {
        vulkan::Instance::from_raw(
            entry,
            ash::Instance::load(&ours, handle),
            version,
            0,
            None,
            extensions,
            wanted.flags,
            wanted.memory_budget_thresholds,
            optimus,
            Some(Box::new(move || drop(keep))),
        )
    };
    // SAFETY: as above.
    Ok(unsafe { wgpu::Instance::from_hal::<Vulkan>(hal?) })
}

/// Ours for the function called `name`, if it needs one.
///
/// One that uses a queue and has no lock here
/// is not there at all, as if the driver were without it.
fn ours(name: &CStr) -> Option<vk::PFN_vkVoidFunction> {
    let ours = match name.to_bytes() {
        b"vkGetInstanceProcAddr" => of_instance as *const (),
        b"vkGetDeviceProcAddr" => of_device as *const (),
        b"vkQueueSubmit" => submit as *const (),
        b"vkQueueBindSparse" => bind_sparse as *const (),
        b"vkQueuePresentKHR" => present as *const (),
        b"vkQueueWaitIdle" => queue_idle as *const (),
        b"vkDeviceWaitIdle" => device_idle as *const (),
        other if other.starts_with(b"vkQueue") => return Some(None),
        _ => return None,
    };
    // SAFETY: a function, which whoever asked
    // casts back to the type that goes by its name.
    Some(unsafe { std::mem::transmute::<*const (), vk::PFN_vkVoidFunction>(ours) })
}

unsafe extern "system" fn of_instance(
    instance: vk::Instance,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    // SAFETY: Vulkan has it called with a C string.
    let ours = ours(unsafe { CStr::from_ptr(name) });
    // SAFETY: passed on as it came.
    ours.unwrap_or_else(|| unsafe { (behind().of_instance)(instance, name) })
}

unsafe extern "system" fn of_device(
    device: vk::Device,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    // SAFETY: Vulkan has it called with a C string.
    let ours = ours(unsafe { CStr::from_ptr(name) });
    // SAFETY: passed on as it came.
    ours.unwrap_or_else(|| unsafe { (behind().of_device)(device, name) })
}

unsafe extern "system" fn submit(
    queue: vk::Queue,
    count: u32,
    infos: *const vk::SubmitInfo<'_>,
    fence: vk::Fence,
) -> vk::Result {
    let _turn = locked(&TURN);
    // SAFETY: passed on as it came.
    unsafe { (behind().device.queue_submit)(queue, count, infos, fence) }
}

/// Never called: Skia only refuses a device without it.
unsafe extern "system" fn bind_sparse(
    queue: vk::Queue,
    count: u32,
    infos: *const vk::BindSparseInfo<'_>,
    fence: vk::Fence,
) -> vk::Result {
    let _turn = locked(&TURN);
    // SAFETY: passed on as it came.
    unsafe { (behind().device.queue_bind_sparse)(queue, count, infos, fence) }
}

unsafe extern "system" fn present(
    queue: vk::Queue,
    info: *const vk::PresentInfoKHR<'_>,
) -> vk::Result {
    let _turn = locked(&TURN);
    // SAFETY: passed on as it came.
    unsafe { (behind().swapchain.queue_present_khr)(queue, info) }
}

unsafe extern "system" fn queue_idle(queue: vk::Queue) -> vk::Result {
    let _turn = locked(&TURN);
    // SAFETY: passed on as it came.
    unsafe { (behind().device.queue_wait_idle)(queue) }
}

/// Uses every queue the device has.
unsafe extern "system" fn device_idle(device: vk::Device) -> vk::Result {
    let _turn = locked(&TURN);
    // SAFETY: passed on as it came.
    unsafe { (behind().device.device_wait_idle)(device) }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui_kittest::wgpu::default_wgpu_setup;

    use super::*;

    #[test]
    fn whatever_uses_wgpus_queue_goes_through_the_lock() {
        let opened = open_locked(&default_wgpu_setup()).unwrap();
        // SAFETY: nothing here destroys it.
        let device = unsafe { opened.device.as_hal::<Vulkan>() }.expect("Vulkan's");
        let instance = device.shared_instance();
        assert!(is_locked(instance.entry()), "Skia asks this one");

        let (raw, device) = (instance.raw_instance(), device.raw_device());
        let handle = device.handle();
        let theirs = device.fp_v1_0();
        let swapchain = ash::khr::swapchain::Device::new(raw, device);
        let had = [
            ("submit", theirs.queue_submit as *const ()),
            ("bind sparse", theirs.queue_bind_sparse as *const ()),
            ("present", swapchain.fp().queue_present_khr as *const ()),
            ("queue idle", theirs.queue_wait_idle as *const ()),
            ("device idle", theirs.device_wait_idle as *const ()),
        ];
        let locked = [
            ("submit", submit as *const ()),
            ("bind sparse", bind_sparse as *const ()),
            ("present", present as *const ()),
            ("queue idle", queue_idle as *const ()),
            ("device idle", device_idle as *const ()),
        ];
        assert_eq!(had, locked);
        // SAFETY: the device is open.
        let of_no_lock = unsafe { raw.get_device_proc_addr(handle, c"vkQueueSubmit2".as_ptr()) };
        assert!(of_no_lock.is_none(), "nothing gets past it");
    }

    #[test]
    fn a_gpu_that_is_not_on_vulkan_is_named() {
        let mut setup = default_wgpu_setup();
        let WgpuSetup::CreateNew(new) = &mut setup else {
            panic!("it is not open yet");
        };
        new.instance_descriptor.backends = wgpu::Backends::GL;
        let why = open_locked(&setup).map(drop).unwrap_err();
        assert!(why.starts_with("wgpu picked llvmpipe"), "{why}");
        assert!(why.contains(" with gl, "), "{why}");
    }

    #[test]
    fn a_gpu_that_is_not_opened_says_why() {
        let mut setup = default_wgpu_setup();
        let WgpuSetup::CreateNew(new) = &mut setup else {
            panic!("it is not open yet");
        };
        new.device_descriptor = Arc::new(|_| wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_bind_groups: u32::MAX,
                ..Default::default()
            },
            ..Default::default()
        });
        let why = open_locked(&setup).map(drop).unwrap_err();
        assert!(why.starts_with("open llvmpipe"), "{why}");
        assert!(why.contains("max_bind_groups"), "{why}");
    }
}
