# TODO

## Perf

### Frame-cost meter

The perf window (`gallery · perf`) shows what a frame costs the CPU to build.

- [ ] GPU paint cost via wgpu `TIMESTAMP_QUERY` (async readback, N frames later) as a second reading.

### Per-scene profiling

`just dev::profile <scene>` records a fixed number of frames of one scene under samply, and `gallery-perf analyze`
splits its samples by crate and by function. What is left is in the analysis:

- [ ] `gallery-perf compare`: two reports side by side, by crate and by function, with the change in each. The fixed
  frame count already makes two recordings comparable.
- [ ] A scene-versus-shell headline in `analyze`, `gallery N% · scene N% · epaint N% · wgpu N%`, from the sampled
  stacks: a sample has the scene's entry function on its stack or it doesn't. Tessellation and GPU submission stay
  unsplit, as egui does both once a frame for every shape together.
