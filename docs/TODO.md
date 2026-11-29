# TODO

## Perf: honest measurement, profiling, scene snapshots

The shape to aim for, borrowed from a wasm runtime's own harness: samply CPU sampling plus per-frame and per-section
timing, an A/B comparison ledger, and a capture/verify visual-regression suite. Most of that translates; a
fuel/instruction-count layer does not, being particular to a wasm interpreter — the native analogue is wall-clock spans.
Ordered by value: honest meter → profiler → snapshots.

### Tier 3 — honest frame-cost meter in its own viewport

Separate observer from observed by construction: a deferred egui viewport (`gallery · perf`) with its own repaint clock,
so its liveness never drives the main loop and its own draw cost lands in its own budget. The main window stays
reactive; idle → it holds the last real frame's numbers.

- [ ] GPU paint cost via wgpu `TIMESTAMP_QUERY` (async readback, N frames later) as a second layer.
- [ ] An explicit continuous/benchmark mode that deliberately drives the loop, for when a steady-state rate *is* what
  you want to read.
- [ ] Multi-viewport is native-only; if a web target ever appears, fall back to an inline reactive panel.

### Tier 2 — per-scene profiling with automatic gallery-vs-their-code attribution

`just dev::profile <scene>`: a fixed-frame headless pump of one scene at default knobs, under samply, with an A/B
ledger. The framework-vs-component attribution the profile must make obvious comes from stacking four layers, three of
them automatic:

- [ ] **Crate attribution (free):** samply symbolication → per-crate breakdown (`gallery` / component crate / egui /
  epaint / wgpu). An analyse + compare pair needs only samply's Firefox-Profiler format, so both port cleanly, as does
  the colour-Δ comparison table.
- [ ] **`#[scene]` auto-span:** the `gallery-macros` proc-macro injects `profile_scope!("scene::<module_path>")` into
  the generated wrapper — per-scene names for free, no manual annotation. Gated behind a `profiling` feature (a no-op
  otherwise).
- [ ] **Gallery boundary spans:** bracket `gallery::shell` / `gallery::knobs` / `gallery::offscreen` so the egui/wgpu
  time crate attribution can't split (chrome vs scene) becomes attributable. Headline line:
  `gallery N% · scene::<name> N% · epaint N% · wgpu N%`.
- [ ] **Opt-in fine spans:** re-export `gallery::profile_scope!("label")` for component authors; nests under the scene
  span.
- [ ] Backend: puffin (egui-native scopes + `puffin_egui` in-app flamegraph, feature-gated) for the live/semantic view;
  samply for the external CPU + A/B view. The same spans feed the Tier-3 perf window.

### Tier 1 — scene snapshots (landed; what remains is scale and a second target)

Rendering a scene headlessly and diffing it against a committed reference both landed. What is left is the shape needed
past a handful of images, and a structural target beside the pixel one.

- [ ] It scales to a handful of images, not hundreds. Past that, the shape that works is a persistent differ fed image
  pairs over a pipe (`odiff --server`) rather than a process per image, and an HTML report putting before/after/diff
  side by side — reviewing a wall of failures in a browser beats opening `*.diff.png` by hand. Worth porting when the
  reference count justifies it, not before.
- [ ] Structural snapshots of a scene's `Shape` list, beside the AccessKit tree plays compare
  (`to_match_accesskit_snapshot`): what is drawn, text-diffable in a PR, with no GPU or antialiasing to pin.
- [ ] The wgpu path has no equivalent pin, so only glow captures are reference-tested. Lavapipe via `VK_ICD_FILENAMES`
  would give wgpu a deterministic rasteriser too, if a wgpu-rendered reference is ever wanted.
- [ ] Storage location: default to **co-located with the file of origin**, derived by the `snapshot!` macro itself from
  `file!()` + `module_path!()` + its label, so a path is never written by hand. Overriding the *root* is then the only
  config needed, and it should be strongly-typed Rust in the snapshot harness — the harness is a test binary, so its
  config is just code — rather than a new `gallery.toml` key. Either way it is test-time config, so it stays off the
  runtime `Settings` passed to `launch!`.
- [ ] Key the name on `<file-stem>` + scene/`module_path` + label, not file + label alone: two scenes in one file can
  reuse a label. Keep the base name backend-agnostic so a pixel (`.png`) and a structural (`.snap`) snapshot of the same
  point coexist. Prefer a co-located `__snapshots__/`-style subdir (jest's convention) — still travels with the file and
  reviews next to the code, without filling scene dirs with artefacts.

## Later

- [ ] The first build of a `--hot` run reports only to the terminal — `build_lib` blocks before the window exists, so
  the compile you wait longest for has nowhere to show. Little stands in the way: the loader tolerates a missing dylib
  and the header draws with no scenes, so the window could open first and the watcher's first build fill it. Against it:
  you are looking at the terminal when you launch, and the blocking build stays anyway for headless runs and for
  `--scene`, which resolves against the manifest before the window opens. Revisit for a gallery launched from an
  editor's task runner, where no terminal is visible.
- [ ] Auto-re-sync an instance's scaffolded files (`justfile` / `build.rs` / `main.rs`) from upstream as the template
  evolves. Hard to do safely — it must not clobber consumer edits — so `just update`'s "you're behind, here's what
  changed" is the lightweight stand-in for now.
- [ ] A panic in gallery's own host code under a dylib play, e.g. inside egui_kittest's `step`, aborts the process after
  printing its message. A panic is only catchable by the `std` that raised it, and catching on the host would also catch
  the scene's panics, raised by the dylib's `std`, and abort on those instead.
- [ ] A play's pointer gesture aims at a widget covered by a window or popup over it as at one in plain sight, and lands
  on whatever covers it. Catching it needs a hit test against the layers above the widget's.
- [ ] The first frame after a live play starts lets the user's clicks onto the canvas: the canvas is not known until the
  window draws it. The same holds on a frame that draws no canvas, such as the catalog-globals error.
- [ ] The Interactions panel caches a reference image by its path for the session, so one re-recorded meanwhile still
  shows the old image.
- [ ] A live play stopped mid-drag lets go after moving its pointer past egui's click distance and back, so no click
  lands and the widget ends where it was; a scene reading raw `PointerMoved` events still sees that move.
- [ ] The frame a live play draws on resuming from a pause bypasses `Play::frame`, so the run's frame count is one short
  for each resume.
- [ ] A live play whose gesture fails between a press and its release, the failure then ignored, still counts the button
  as held, and so never pauses again that run.
- [ ] A live play loses the focus of a scene widget scrolled out of the canvas, so its typing goes nowhere, unlike
  headless: focus outside the canvas is dropped by the widget's rect. Telling the scene's widgets from the shell's by
  where they were made would keep it.
- [ ] A key a live play kept from the window drops the text right after its repeat, but a few presses type nothing yet
  look like ones that do: a dead key egui-winit names by where it sits, such as `=` on a Czech layout, or Numpad 5 with
  NumLock off. Text from a key egui has no name for, right behind one of them in the same frame, is dropped with it.
- [ ] Ctrl+V pressed during a live play with the clipboard empty reaches gallery as nothing at all, so V held past the
  play's end, Ctrl let go of, repeats as a fresh press and types "v".
- [ ] A clipboard chord a live play took is let go of by a release of any key that makes it, as egui-winit's Cut, Copy
  and Paste events don't say which key did. Ctrl+C held past the play's end, Ctrl let go of and Insert tapped (on
  Windows; a dedicated Copy key elsewhere) lets C's next repeat type "c".
- [ ] `Interactions::has_plays` formats every play's scene key each frame; a set of keys built on reload would do.
- [ ] Soft checks, Playwright's `expect.soft`: a failed check that lets the play go on and fails it at its end, so one
  run reports every check that failed. The log already keeps every check; what is missing is a play that outlives one.
