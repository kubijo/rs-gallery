//! Headless capture's GL context on Apple, where there is no EGL: CGL, the platform's own GL API.
//!
//! Straight to CGL rather than through glutin, whose CGL backend is `NSOpenGLContext` and runs on
//! the main thread to detach a view: a test or a capture runs on a worker thread, with the main
//! one only waiting on it. CGL needs no window, no AppKit and no main thread.

use std::{
    ffi::{CStr, c_char, c_void},
    ptr,
    sync::Arc,
};

use super::GlowCapture;
use crate::diagnostic::Diagnostic;

type ContextObj = *mut c_void;
type PixelFormatObj = *mut c_void;
type Error = i32;

// From `CGLTypes.h` and `CGLRenderers.h`.
const PFA_COLOR_SIZE: u32 = 8;
const PFA_ALPHA_SIZE: u32 = 11;
const PFA_RENDERER_ID: u32 = 70;
const PFA_ACCELERATED: u32 = 73;
const PFA_OPENGL_PROFILE: u32 = 99;
/// A 3.2 core profile or later, as eframe asks for in a window; macOS hands out 4.1.
const OGLP_VERSION_3_2_CORE: u32 = 0x3200;
/// The Apple Software Renderer.
const RENDERER_GENERIC_FLOAT_ID: u32 = 0x0002_0400;

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(attribs: *const u32, pix: *mut PixelFormatObj, npix: *mut i32)
    -> Error;
    fn CGLDestroyPixelFormat(pix: PixelFormatObj) -> Error;
    fn CGLCreateContext(pix: PixelFormatObj, share: ContextObj, ctx: *mut ContextObj) -> Error;
    fn CGLDestroyContext(ctx: ContextObj) -> Error;
    fn CGLSetCurrentContext(ctx: ContextObj) -> Error;
    fn CGLGetCurrentContext() -> ContextObj;
    fn CGLErrorString(error: Error) -> *const c_char;
}

/// Where glow's entry points are looked up. Every GL symbol is exported from the framework itself,
/// so one handle resolves them all, as `CGLGetProcAddress` would if CGL had one.
const FRAMEWORK: &str = "/System/Library/Frameworks/OpenGL.framework/OpenGL";

/// A CGL context, current on the thread that made it until dropped.
pub(super) struct Context(ContextObj);

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context is ours, and is released only here.
        unsafe {
            if CGLGetCurrentContext() == self.0 {
                CGLSetCurrentContext(ptr::null_mut());
            }
            CGLDestroyContext(self.0);
        }
    }
}

/// The pixel formats a capture tries, in order: the GPU, then the software renderer.
/// `GALLERY_CAPTURE_RENDERER` names one when it matters which, as it does to a reference image.
pub(super) const RENDERERS: [(&str, &[u32]); 2] = [
    ("accelerated", &[PFA_ACCELERATED]),
    ("software", &[PFA_RENDERER_ID, RENDERER_GENERIC_FLOAT_ID]),
];

impl GlowCapture {
    /// Build a GL context off the first CGL renderer that yields one, and a painter over it.
    ///
    /// # Errors
    /// When no renderer produces a usable context. The message lists what was tried.
    pub(crate) fn new() -> Result<Self, Diagnostic> {
        let wanted = std::env::var("GALLERY_CAPTURE_RENDERER").ok();
        let loader = loader().map_err(|e| {
            Diagnostic::new(format!("no OpenGL framework to render with: {e}"))
                .hint("configure `Renderer::Wgpu`, whose capture needs no GL context")
        })?;
        let mut tried = Vec::new();
        for (name, renderer) in RENDERERS {
            let attempt = context(renderer)
                .and_then(|context| Self::over(context, loader.clone(), wanted.as_deref()));
            match attempt {
                Ok(capture) => return Ok(capture),
                Err(reason) => tried.push(format!("{name} — {reason}")),
            }
        }
        Err(
            Diagnostic::new("no CGL renderer could provide a headless GL context")
                .candidates(tried)
                .hint("configure `Renderer::Wgpu`, whose capture needs no GL context"),
        )
    }
}

/// A core-profile context on the renderer `choose` picks, made current on this thread.
/// It draws into framebuffers of its own, so it needs no drawable.
pub(super) fn context(choose: &[u32]) -> Result<Context, String> {
    let mut attributes = vec![
        PFA_OPENGL_PROFILE,
        OGLP_VERSION_3_2_CORE,
        PFA_COLOR_SIZE,
        24,
        PFA_ALPHA_SIZE,
        8,
    ];
    attributes.extend_from_slice(choose);
    attributes.push(0);

    let mut format: PixelFormatObj = ptr::null_mut();
    let mut formats = 0;
    // SAFETY: the attribute list is zero-terminated, and both out-pointers are live.
    check("pixel format", unsafe {
        CGLChoosePixelFormat(attributes.as_ptr(), &raw mut format, &raw mut formats)
    })?;
    if format.is_null() {
        return Err("no pixel format matches".to_owned());
    }
    let mut context: ContextObj = ptr::null_mut();
    // SAFETY: `format` is the live pixel format chosen above, released right after.
    let created = unsafe { CGLCreateContext(format, ptr::null_mut(), &raw mut context) };
    // SAFETY: as above; a context keeps what it needs of its format.
    unsafe { CGLDestroyPixelFormat(format) };
    check("context", created)?;
    let context = Context(context);
    // SAFETY: the context was just created, and is ours.
    check("make current", unsafe { CGLSetCurrentContext(context.0) })?;
    Ok(context)
}

/// GL's entry points, from the framework that exports them.
pub(super) fn loader() -> Result<crate::GlLoader, String> {
    // SAFETY: a system framework, whose initialisers are the platform's own.
    let framework = unsafe { libloading::Library::new(FRAMEWORK) }.map_err(|e| e.to_string())?;
    Ok(Arc::new(move |symbol: &CStr| {
        // SAFETY: the symbol is looked up for its address only, never called through here.
        unsafe { framework.get::<*const c_void>(symbol.to_bytes_with_nul()) }
            .map_or(ptr::null(), |found| *found)
    }))
}

fn check(what: &str, error: Error) -> Result<(), String> {
    if error == 0 {
        return Ok(());
    }
    // SAFETY: CGL returns a static string for every error code, known or not.
    let reason = unsafe { CStr::from_ptr(CGLErrorString(error)) };
    Err(format!("{what}: {} ({error})", reason.to_string_lossy()))
}
