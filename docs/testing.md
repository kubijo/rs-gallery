# Testing a catalog

`tests/scenes.rs`, declared with `harness = false`, turns every scene and play into a test:

```rust,no_run
gallery::test_main!(gallery::Renderer::Wgpu);
```

```bash
just test        # or `cargo test --test scenes`
just test play:: # only the plays; `--list` lists them all
```

`smoke::<scene>` draws a scene at its defaults until it settles and fails on an error or a panic;
`play::<scene>::<name>` runs a play and fails as the play does. The scenes come from the same dylib the window loads, so
a test crosses the boundary the window does. A panic is caught where the scene raised it, so it fails only that scene's
test and names the scene's own line; in the window, the canvas shows it in place of the scene. nextest runs the same
binary.

A panic in a paint callback of the scene's (`egui_wgpu::Callback`, `egui_glow::CallbackFn`) is only its own to catch: it
is raised while the frame is rendered, not drawn, and the dylib's `std` and the host's can't catch each other's panics.
It ends the process, a capture's or the window's too, after its message and a line naming the scene.

A play's [snapshots](snapshots.md) are compared here, and nowhere else. Stages are drawn without their caption, the row
above each with its size and the button that folds it, so that no reference depends on how gallery draws that. Tab still
stops at the button, but no play can click it, and a reference of the accessibility tree leaves it out.

## The report

Every run of a test leaves an HTML report of them all, `index.html` in the tests' output, with each play's log,
snapshots and video; the test binary ends with its path, unless it is quiet or nextest's. A minimap jumps to a scene or
a play, the buttons show only what failed, a log line's time seeks the play's video, if that is kept, to it, and an
image opens to be zoomed into and flickered between the reference and what was seen. It links only to files in the
output and reads without JavaScript, so CI can upload it as it is:

```yaml
- uses: actions/upload-artifact@v7
  if: ${{ !cancelled() }}
  with:
    name: catalog-tests
    path: target/gallery
```

A test that was not run keeps its last result, marked with when it ran, until gallery's version changes; one that ends
its process is shown unfinished; one that is gone is dropped, but for its play's files. Several crates' tests, or both
renderers', share a report when they share an output: a crate that is gone is left out, the results of a renderer no
longer tested stay until its `results-<renderer>` in there is deleted, and a crate's test binaries on one renderer write
over each other's. So do two projects whose crates have one name, as with a target directory they share: give each an
`output` of its own. A report that can't be written, or has less than all results, is warned of and fails nothing; on a
file system without locks, processes at it together may leave one that is behind.

## Videos

A play that fails leaves a video of itself, which its report points at. `gallery.toml` says which are kept, and where:

```toml
[tests]
video = "failing" # the default; or "off", "always"
# Of the report and the videos, relative to this file; `gallery/` in cargo's target directory unless set.
output = "target/tests"
```

A play can set `video` itself, in the same words, and outranks the catalog. One that only compares stills has nothing
worth filming, and with "off" its report opens with its pictures:

```rust
use gallery::prelude::*;

#[scene]
fn light(ctx: &mut SceneCtx, ui: &mut Ui) {
    let brightness = ctx.slider("brightness", 100.0, 0.0, 100.0, 1.0).get();
    let dark = egui::Color32::from_gray(40);
    let glow = gallery::mix(dark, egui::Color32::YELLOW, brightness / 100.0);
    stage!(ctx, ui, 120, |ui| {
        ui.painter()
            .circle_filled(ui.max_rect().center(), 50.0, glow);
    });
}

#[play(light, video = "off")]
fn at_half_brightness(p: &mut Play) -> PlayResult {
    p.set_knob("brightness", 50);
    p.expect(Canvas).to_match_screenshot("half")
}
```

It is then not recorded at all, and an earlier run's video of it is removed. A capture still [records](recording.md) it
if its shot asks. A play that compares several stills can do it with [soft checks](plays.md#soft-checks), so that its
report has the pictures of every one that failed, not only of the first.

A video is an MP4 at `<catalog's crate>/<module>/<play>/video.<renderer>.mp4` in there, the crate's dashes as
underscores; a play of another crate has an `extern-<crate>` before its module. It shows every frame the play drew at 15
a second, a pause on each step's last, the pointer, and the keys and mouse where `[record]`'s `input` puts them. Where a
check grows the canvas, the video grows with it, up to the 3840×2160 an MP4 can be. `failing` and `always` record a play
alike, and differ in what they keep. Each test replaces its own video alone, so one whose play is gone stays until it's
deleted. A directory gallery makes for them is ignored by git and by hot reload. Until a video is known to be kept it is
in `gallery-recordings/` in cargo's target directory.

The test keeps its own time and no animations, and trouble with a video fails nothing. Filming does render frames a test
would not, which a scene can tell in two ways: its paint callbacks run, so a panic in one ends the process and every
other test in it, and frames take longer, so what a scene does on a thread or by the wall clock gets further within the
same frames.

A frame painted as the last was is held rather than rendered, unless it has a paint callback or a texture of the scene's
own. Each one rendered costs a dev build some 40 ms, or 10 ms with the crates that read frames back and encode them
optimised, as the template's `Cargo.toml` has them; in a workspace, its `[profile.dev.package]` goes in the root's.
