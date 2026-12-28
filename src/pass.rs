//! Offscreen wgpu rendering, the counterpart to [`offscreen`](crate::offscreen) for the glow
//! backend.
//!
//! Lets a scene draw into a colour texture and a depth buffer that gallery owns and shows inline.
//! The public entry point is [`SceneCtx::render_pass`](crate::SceneCtx::render_pass); this module
//! holds the cached [`PassTarget`], the [`ScenePass`] draw handle, and the wgpu deps the shell
//! wires in.
//!
//! It exists because egui's own render pass carries no depth attachment, so a solid drawn straight
//! into it through an [`egui_wgpu::Callback`] is sorted by submission order and nothing else. A
//! scene can record a pass of its own — that is all this does — but doing so per scene means
//! carrying a texture, a depth buffer, a blit and a resize rule, none of which is about the thing
//! being shown.

use std::collections::HashMap;

use eframe::egui_wgpu::{self, wgpu};

/// Each scene's cached wgpu render targets, keyed by scene identity:
/// one per [`render_pass`](crate::SceneCtx::render_pass)
/// or [`compose_stage`](crate::SceneCtx::compose_stage)
/// call site, in the order the scene makes them.
pub(crate) type PassStore = HashMap<String, Vec<PassTarget>>;

/// A scene's cached target: the colour texture egui shows, and the depth buffer that is the whole
/// reason for having a pass of one's own. Registered with egui once and re-pointed on a resize,
/// since a `TextureId` cannot be freed.
pub(crate) struct PassTarget {
    color: wgpu::TextureView,
    /// `None` for one Skia draws into.
    depth: Option<wgpu::TextureView>,
    tex_id: egui::TextureId,
    size: [u32; 2],
}

impl PassTarget {
    /// Views alone come back: a `TextureView` holds its texture, so nothing is freed
    /// when the handle created here goes out of scope.
    fn planes(
        device: &wgpu::Device,
        size: [u32; 2],
        depth: bool,
    ) -> (wgpu::TextureView, Option<wgpu::TextureView>) {
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let plane = |label, format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: ScenePass::SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let shown = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        if !depth {
            // Skia refuses a texture it can't copy from and to:
            // some of its blends read what is under them.
            let copied = wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
            let color = plane("gallery Compose stage", ScenePass::FORMAT, shown | copied);
            return (color, None);
        }
        (
            plane("gallery scene pass colour", ScenePass::FORMAT, shown),
            Some(plane(
                "gallery scene pass depth",
                ScenePass::DEPTH_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )),
        )
    }

    fn new(
        device: &wgpu::Device,
        renderer: &mut egui_wgpu::Renderer,
        size: [u32; 2],
        depth: bool,
    ) -> Self {
        let (color, depth) = Self::planes(device, size, depth);
        // Nearest, so a texture shown at its own size is the pixels
        // the scene drew rather than a filtered version of them.
        let tex_id = renderer.register_native_texture(device, &color, wgpu::FilterMode::Nearest);
        Self {
            color,
            depth,
            tex_id,
            size,
        }
    }

    /// Reallocate to `size` and point the same `TextureId` at the new colour plane, so a scene
    /// that resizes its target does not leak an id egui has no way to release.
    fn resize(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut egui_wgpu::Renderer,
        size: [u32; 2],
        depth: bool,
    ) {
        let (color, depth) = Self::planes(device, size, depth);
        renderer.update_egui_texture_from_wgpu_texture(
            device,
            &color,
            wgpu::FilterMode::Nearest,
            self.tex_id,
        );
        self.color = color;
        self.depth = depth;
        self.size = size;
    }
}

/// What a scene draws with inside [`SceneCtx::render_pass`](crate::SceneCtx::render_pass):
/// a render pass gallery has already begun on the scene's own target, cleared and carrying depth.
///
/// A pipeline drawing through it is built against [`Self::FORMAT`], [`Self::SAMPLES`]
/// and [`Self::depth_state`] — stated here rather than guessed, since the target is gallery's
/// and a mismatch is a validation error rather than a wrong picture.
pub struct ScenePass<'a> {
    pass: wgpu::RenderPass<'static>,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    size: [u32; 2],
}

impl ScenePass<'_> {
    /// The colour target a pipeline drawing here writes to.
    /// egui shows a user texture through a sampler of its own,
    /// and this is the format it documents for one.
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// The depth buffer a pipeline drawing here tests against. Depth alone, no stencil.
    pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

    /// One sample: a target this size resolves nothing, and multisampling it would need a resolve
    /// attachment the scene never asked for. Distinct from [`MSAA_SAMPLES`](crate::MSAA_SAMPLES),
    /// which is egui's own pass and no business of this one.
    pub const SAMPLES: u32 = 1;

    /// The depth state a pipeline drawing here has to declare — every one of them,
    /// including a flat fill with nothing to sort. wgpu matches a pipeline against the
    /// attachments the pass actually carries, and this pass always carries depth,
    /// so leaving it out is a validation error rather than a pipeline that ignores it.
    ///
    /// `sorted` is whether the pipeline tests and writes depth: `true` for a solid,
    /// `false` for something covering every pixel once and wanting only to be let through.
    #[must_use]
    pub fn depth_state(sorted: bool) -> wgpu::DepthStencilState {
        wgpu::DepthStencilState {
            format: Self::DEPTH_FORMAT,
            depth_write_enabled: Some(sorted),
            depth_compare: Some(if sorted {
                wgpu::CompareFunction::Less
            } else {
                wgpu::CompareFunction::Always
            }),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }
    }

    /// The pass to draw into: set a pipeline, bind, draw. Cleared to nothing,
    /// with depth at the far plane and its viewport already covering the whole target.
    pub fn pass(&mut self) -> &mut wgpu::RenderPass<'static> {
        &mut self.pass
    }

    /// For building a pipeline, a buffer, a texture — whatever the scene caches between frames.
    pub fn device(&self) -> &wgpu::Device {
        self.device
    }

    /// For writing a buffer this frame's draw reads.
    pub fn queue(&self) -> &wgpu::Queue {
        self.queue
    }

    /// The target's size in pixels, as asked for — what an aspect ratio or a pixel-sized
    /// feature is measured against.
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

/// The wgpu-backend handles a scene needs for rendering of its own: the render state the shell was
/// handed, and this scene's cached targets. Present only under [`Renderer::Wgpu`](crate::Renderer::Wgpu).
pub(crate) struct WgpuDeps<'a> {
    pub state: egui_wgpu::RenderState,
    pub targets: &'a mut Vec<PassTarget>,
}

impl WgpuDeps<'_> {
    /// Ensure the target for the call site at `at` matches `size` — creating it,
    /// or resizing it in place — then run `draw` against a pass begun on it, submit,
    /// and return the colour texture to show.
    ///
    /// `at` counts a scene's calls in the order it makes them, so each keeps its own texture
    /// and one image is never another's pixels. The store only grows: a call a scene stops
    /// making leaves its target behind and takes it up again if it returns.
    ///
    /// The pass goes on an encoder of gallery's own, submitted before this returns rather
    /// than recorded onto egui's — a scene draws in the middle of laying out a frame,
    /// long before egui has an encoder to lend, and the texture has to hold the result
    /// by the time egui paints it.
    pub(crate) fn render(
        &mut self,
        at: usize,
        size: [u32; 2],
        draw: impl FnOnce(&mut ScenePass<'_>),
    ) -> egui::TextureId {
        self.ready(at, size, true);
        let (device, queue) = (&self.state.device, &self.state.queue);
        let target = &self.targets[at];
        let depth = target.depth.as_ref().expect("BUG: readied with one");

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("gallery scene pass"),
        });
        {
            let pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gallery scene pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target.color,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Nothing, so what the scene leaves undrawn shows the canvas
                            // behind the image rather than a colour it never chose.
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations {
                            // The far plane, so the nearest surface at each pixel wins.
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                })
                .forget_lifetime();
            let mut scene = ScenePass {
                pass,
                device,
                queue,
                size,
            };
            draw(&mut scene);
        }
        queue.submit(std::iter::once(encoder.finish()));
        target.tex_id
    }

    /// [`Self::render`] for Skia, which draws on wgpu's own Vulkan device:
    /// `paint` has it clear and draw into the texture it is given,
    /// a colour attachment before and after.
    ///
    /// `paint` is not called while the target still holds
    /// what was painted into it, unless that is `stale`.
    ///
    /// # Errors
    /// `paint`'s own.
    #[cfg(feature = "kotlin")]
    pub(crate) fn render_skia<E>(
        &mut self,
        at: usize,
        size: [u32; 2],
        stale: bool,
        paint: impl FnOnce(&wgpu::Texture) -> Result<(), E>,
    ) -> Result<egui::TextureId, E> {
        let fresh = self.ready(at, size, false);
        let PassTarget { color, tex_id, .. } = &self.targets[at];
        if fresh || stale {
            self.submit(|encoder| {
                // Makes it that attachment, and tells wgpu it has content:
                // wgpu zeroes a texture it never saw written.
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gallery Compose stage"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    ..Default::default()
                });
            });
            let painted = paint(color.texture());
            self.submit(|encoder| {
                // wgpu knows nothing of what Skia submitted,
                // and could free the texture under it.
                //
                // It keeps one for as long as its own last use
                // runs, which is queued behind Skia's.
                let shown = wgpu::TextureTransition {
                    texture: color.texture(),
                    selector: None,
                    state: wgpu::TextureUses::RESOURCE,
                };
                encoder.transition_resources(std::iter::empty(), std::iter::once(shown));
            });
            painted?;
        }
        Ok(*tex_id)
    }

    #[cfg(feature = "kotlin")]
    fn submit(&self, record: impl FnOnce(&mut wgpu::CommandEncoder)) {
        let label = Some("gallery Compose stage");
        let descriptor = wgpu::CommandEncoderDescriptor { label };
        let mut encoder = self.state.device.create_command_encoder(&descriptor);
        record(&mut encoder);
        self.state.queue.submit(std::iter::once(encoder.finish()));
    }

    /// Have a target at `at` of this `size`, with
    /// or without `depth`; whether what it held is gone.
    fn ready(&mut self, at: usize, size: [u32; 2], depth: bool) -> bool {
        let device = &self.state.device;
        let mut renderer = self.state.renderer.write();
        let created = self.targets.len() <= at;
        while self.targets.len() <= at {
            let target = PassTarget::new(device, &mut renderer, size, depth);
            self.targets.push(target);
        }
        let target = &mut self.targets[at];
        let other = target.size != size || target.depth.is_some() != depth;
        if other {
            target.resize(device, &mut renderer, size, depth);
        }
        created || other
    }
}

#[cfg(all(test, feature = "kotlin"))]
mod tests {
    use egui_kittest::wgpu::{create_render_state, default_wgpu_setup};

    use super::*;

    #[test]
    fn skia_paints_only_over_what_is_gone_or_stale() {
        let options = egui_wgpu::RendererOptions::PREDICTABLE;
        let mut deps = WgpuDeps {
            state: create_render_state(default_wgpu_setup(), options),
            targets: &mut Vec::new(),
        };
        let painted = |deps: &mut WgpuDeps<'_>, side, stale| {
            let mut painted = false;
            deps.render_skia(0, [side; 2], stale, |texture| {
                assert_eq!([texture.width(), texture.height()], [side; 2]);
                painted = true;
                Ok::<_, std::convert::Infallible>(())
            })
            .expect("it can't fail");
            painted
        };
        assert!(painted(&mut deps, 8, false), "a new target holds nothing");
        assert!(!painted(&mut deps, 8, false), "it holds what was painted");
        assert!(painted(&mut deps, 8, true), "that is stale");
        assert!(painted(&mut deps, 9, false), "one resized holds nothing");
        deps.render(0, [9; 2], |_| {});
        assert!(painted(&mut deps, 9, false), "a scene drew over it");
        assert!(!painted(&mut deps, 9, false), "it is Skia's again");
    }
}
