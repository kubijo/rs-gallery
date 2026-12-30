# TODO

## Perf

### Frame-cost meter

The perf window (`Performance`) shows what a frame costs the CPU to build.

- [ ] GPU paint cost via wgpu `TIMESTAMP_QUERY` (async readback, N frames later) as a second reading.

### Per-scene profiling

`just dev::profile <scene>` records a fixed number of frames of one scene under samply, and `gallery-perf analyze`
splits its samples by crate and by function. What is left is in the analysis:

- [ ] `gallery-perf compare`: two reports side by side, by crate and by function, with the change in each. The fixed
  frame count already makes two recordings comparable.
- [ ] A scene-versus-shell headline in `analyze`, `gallery N% · scene N% · epaint N% · wgpu N%`, from the sampled
  stacks: a sample has the scene's entry function on its stack or it doesn't. Tessellation and GPU submission stay
  unsplit, as egui does both once a frame for every shape together.

## Window

### A run with `--frames` that never ended

Seen once by a consumer, on GNOME under Wayland: the window used almost no CPU until it was stopped after a minute.

- [ ] Find out whether a covered or minimised window is asked for no more frames there, and end such a run or say why it
  waits.

### Stages larger than the canvas

- [ ] A stage that scales down to fit the canvas, for a whole phone screen of 412×915. `.scrollable()` keeps its size.

## Plays

### References while a later repaint is due

A canvas counts as settled once it asks for no repaint, however far off. So a screen that locks itself after ten
seconds, by a `delay` in Compose or `request_repaint_after` in egui, never gets a reference.

- [ ] Count it as settled when the repaint is due only after the frames the check may wait.

### The end of a recording

- [ ] Hold the last frame, as after a gesture: what a play's last check waited for is up for one frame only.

## Tooling

### Gradle's outdated versions in nix-tools

`just dev::outdated` asks Gradle by hand what [nix-tools](https://github.com/kubijo/nix-tools) could offer every
repository.

- [ ] Extend nix-tools, with the prompt below.
- [ ] Use it here: drop `scripts/compose/outdated/` and the Gradle half of `tools/src/gallery_release/outdated.py`.

```text
Extend nix-tools with an `outdated` provider for Gradle version catalogs (`gradle/libs.versions.toml`), libraries and
plugins both. Propose the options' names and shape first, and wait for approval before implementing. Gradle and the JDK
come from the consumer, as `nodejs` does. rs-gallery asks Gradle itself, so that the project's repositories and
credentials apply (scripts/compose/outdated/build.gradle.kts). Cover every option in the tests, the coverage audit, the
reference and the changelog, as the existing ones are.
```
