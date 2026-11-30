# Drawing with your own renderer

## Under glow

Under the glow renderer, `ctx.offscreen(...)` renders non-egui content (femtovg, raw glow) into a framebuffer gallery
owns and shows inline. `ctx.offscreen_input(...)` shows it the same way and hands back the pointer input that landed on
it — press, move, release and wheel, in the image's own pixels — so content with its own hit-testing is as live in the
gallery as it is on the device.

## Under wgpu

Under the wgpu renderer, `ctx.render_state()` hands the scene egui's own `RenderState` — the device, the queue, and the
target format a render pipeline has to be built against. A scene builds its pipeline on first draw, caches it in the
renderer's `callback_resources`, and draws through an `egui_wgpu::Callback` inside egui's render pass. The state reaches
a headless capture as well as a window, so a shader-drawn scene renders the same pixels into a PNG as on screen. It is
`None` under glow, where a scene falls back to ordinary egui drawing.

That callback draws into egui's own render pass, which carries no depth attachment — so a solid drawn through one is
sorted by the order its triangles were submitted and nothing else. `ctx.render_pass(ui, size, |target| ...)` is the
other route: gallery owns a colour texture and a depth buffer (one per call site, resized in place, registered once),
begins a cleared pass on them, and shows the result inline. It is the wgpu counterpart to `ctx.offscreen` under glow,
and what anything three-dimensional wants. A pipeline drawing through it is built against `ScenePass::FORMAT`,
`ScenePass::SAMPLES` and `ScenePass::depth_state(..)` — all three, since wgpu matches a pipeline against everything the
pass carries, including a depth buffer it never means to test.

[`wgpu.scene.rs`](../template/wgpu.scene.rs) is a group of scenes over both: a gradient backdrop taking its colours
through a uniform buffer, a shader measuring in device pixels (which a window and a capture do not agree on), a callback
egui scissors inside a scrolling stage, one colour drawn three ways to show the routes agree on it, a clock-driven one
that never settles, and a cube drawn twice side by side — through egui's pass, where its far faces land on the near
ones, and through a pass of its own, where it comes out a cube.

## A texture of your own

A renderer that cannot be pointed at a foreign framebuffer goes the other way round: draw into a texture of your own,
register it once, and hand it to `ctx.texture_stage(ui, stage, StageTexture::new(id, size))` for the stage chrome with
no copy. `.showing(..)` draws part of a loosely-allocated texture, which is how a content-sized stage settles its height
in the frame it measured it; `.interactive()` asks for the pointer.

A stage with a [mask](scenes.md#stages), such as `Stage::Fit.mask(Mask::Circle).padding(0)` for a round display, shows
the texture in that shape. The pointer events it hands back leave out a press, a scroll or an uncaptured move that lands
outside the shape; a drag begun inside still reports past it and releases. The shape is the one painted, inscribed in
the stage's content, which under `Stage::Fit` is the image. The hint gallery draws where it has no image to show is
never masked.

## Cached output and hot reload

`ctx.scene_revision()` changes after a successful hot reload. A scene can store it beside host-owned cached GPU output
and replace that output when the revision differs; it remains stable across ordinary frames and scene switches.
