# Changelog

Notable changes to `gallery`, newest first, following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Pre-1.0,
so a minor release may carry a breaking change.

## [Unreleased]

- **A test or a capture that wgpu finds nothing to draw with** ends with the hint a window has, to look for the graphics
  driver. It said only "No adapter found".
- **The hint to look for the graphics driver** fits a terminal of 80 columns, where its link broke the frame around it.
  For a window, it also says to check that a driver which is there can show one.

## [0.18.0] - 2026-12-31

Upgrading from 0.17: [docs/MIGRATING.md](docs/MIGRATING.md#from-017).

- **Breaking: egui 0.38.** Scenes move with it, and so does a host that declares egui itself. Some plays need a change
  and references need taking again ([migrating](docs/MIGRATING.md#egui-038)).
- **Breaking: `gallery::matchers` is googletest 0.15's.** A matcher a catalog writes itself moves with it, and is handed
  what it checks by reference ([migrating](docs/MIGRATING.md#googletest-015)).
- **Breaking: a play can rest after each gesture**, by `Pace`'s new `rest_frames`, so a recording with `hold = 0` keeps
  animations going between them ([recording](docs/recording.md#a-plays-recording)). A `Pace` written out in full needs
  the field, and `Pace::showcase()` rests half a second ([migrating](docs/MIGRATING.md#the-pace-of-plays)).
- **Breaking: a play can set whether its test keeps a video**, overriding `[tests] video`:
  `#[play(light, video = "off")]` ([videos](docs/testing.md#videos)). A `PlayEntry` written out by hand needs the new
  field ([migrating](docs/MIGRATING.md#plays-registered-by-hand)).
- **Breaking: a catalog's tests draw stages without their caption**, the row with the size and the fold button, so that
  a change to it no longer fails the references of components. Images of stages need taking again, and so do
  accessibility trees with a "Collapse stage" button ([testing](docs/testing.md)).
- **Breaking: `gallery::launch!` runs the window as a child process.** A host's own code around the macro runs in both,
  and a debugger needs the new `--one-process` ([migrating](docs/MIGRATING.md#the-windows-own-process)).
- **A scene that crashes the window** no longer ends the run: the window opens again with that scene held back and a
  report in its place, on the last build that worked if the catalog no longer builds
  ([crashes](docs/window.md#crashes)).
- **Soft checks**: after `p.soft()`, an `expect`, `expect_value` or `expect_action` that fails lets the play go on, and
  the play fails at its end for all that did, `failed_shots` in the JSON report listing those after the first under
  `also_failed`. `p.softly(|p| …)` does so for every check in it, a helper's too
  ([soft checks](docs/plays.md#soft-checks)).
- **A test that takes a reference** names it in the terminal under `cargo test`, also when its play passes. nextest
  hides what a passing test says.
- **A catalog's test run waits for its threads before it exits.** It could crash after its last test, where a scene kept
  something of OpenGL's in a thread local: the driver was unloaded while that was being dropped.
- **Compose Multiplatform composables on a stage**: `ctx.compose_stage` draws one from a Gradle module of the catalog's,
  named with its JDK and Gradle in `[kotlin]`; on the GPU under glow and under wgpu on Vulkan, else on the CPU. It takes
  the pointer and the keyboard, plays and AccessKit snapshots see what is in it, and `--hot` reloads it. Behind the
  `kotlin` feature, off by default ([Kotlin](docs/kotlin.md)).
- **A `gallery.toml` that can't be read** is reported as any other bad argument is, with exit code 1, where it panicked.
  A bare `cargo build` fails on it too, where it built a catalog with no scenes.
- **`--hot` builds what is edited while it starts**, where such an edit waited for the next one. It also watches the
  `gallery.toml` that `--config` names, wherever it is, and a file of `hot_watch_paths` that turns up later.
- **A folder made in a crate under `--hot`, or moved or linked into it**, beside its `src`, is watched like the others.
  Edits in it did nothing until gallery was started again.
- **What `--hot` watches can go away and come back**, as when switching branches, by itself or with a folder it is in,
  and be replaced or linked to elsewhere. Edits in it did nothing until gallery was started again, or counted for the
  one that was moved away. On macOS, an edit in what a link led to before still starts a build.
- **`--hot` says in the window** why `gallery.toml` is refused, why rebuilt scenes can't be loaded, and what cargo said
  of a failed build beside rustc's messages. The terminal had these at best.
- **A failed build's error stays up under `--hot`** when the scenes of the build before it are loaded late, as in a
  window that was minimised. It was gone at once.
- **Closing a `--hot` window as a rebuild starts** stops that rebuild. The run went on until cargo was done. A Ctrl+C
  that a covered window doesn't answer stops one too, where cargo kept running.
- **The time beside "Reloaded" under `--hot`** includes the build, which it left out. For an edit made during another
  build, it counts from the end of that one.
- **A window that wgpu finds nothing to draw with** ends with a hint to look for the graphics driver, and a link to
  [how to set one up under Nix](docs/window.md#graphics-drivers-under-nix). There was only wgpu's `CreateSurfaceError`.
- **What JetBrains IDEs, Vim and Helix write beside the sources** starts no rebuild under `--hot`: `.idea/`, `4913` and
  `.bck` files.
- **Headless runs take textures as large as the GPU does**, as a window does. Over 2048 pixels a side, a scene's own
  texture panicked in a dev build, and a formula or a sheet's panel came out blurred.
- **A press on an image is held until its release** when a widget turns up before the image meanwhile:
  `offscreen_input`, `offscreen_input_stage` and `texture_stage` lost it, and never reported the release.
- **The shell keeps its font** when a scene is the first to use a family, as inline code in prose is with monospace. Its
  labels turned monospace.
- **The shell's tooltips, lists and dialogs** are in its own font and colours. They were in the catalog's.
- **What a catalog's style sets for everything** stays off the shell: its text sizes, a font or text colour it forces,
  the background of text fields, buttons without a frame. Larger text could crash a dev build's window.
- **A colour picker in a scene** can be switched between U8 and F in a catalog with globals. It switched straight back.
- **Scrolling stages in one scene** scroll apart: they shared one position.
- **A slider or dropdown in the Controls panel** is read out by its knob's name.
- **A link clicked in the window** opens in the browser: before, nothing happened. One a play clicks still doesn't.
- **Dependencies**: usvg and resvg 0.51, latex-rust 4, quick_cache 1, rusty_h264 1 and walkdir 3. This repository's
  toolchain is Rust 1.101.

## [0.17.2] - 2026-12-07

- **The sidebar's scene filter** has a button at its end that clears it.
- **The canvas header's buttons** have icons beside their names, and the icons on the shell's bars are drawn larger.
- **A scene wider than the canvas** gets a "Fit width" button over it, which widens the window to show it whole.
- **Knob labels in the Controls panel** are aligned right, against the controls they name.

## [0.17.1] - 2026-12-07

- **The Interactions list of plays** is widened by its edge, and a long play name wraps instead of being cut short.
- **The shell's windows mark their resize corner** with a grip, where they can be resized.
- **Bringing the Interactions section back** under the canvas docks it at the height it left at, not a bar's.
- **The bring-back button** has its own icon, the pop-out one with its arrow turned inward.
- **After a shell window is moved or resized**, hovering and its cursors work again without a click first.
- **A catalog's tests run under Rust 1.100**, whose new build layout had them build the scenes for a profile named
  `out`.

## [0.17.0] - 2026-12-03

Upgrading from 0.16: [docs/MIGRATING.md](docs/MIGRATING.md#from-016).

- **Breaking: knob accessors return a `Knob<T>` handle** to `get` and `set`; the `ctx.set_*` writers are gone and
  `gallery::Knob` is `KnobState` ([migrating](docs/MIGRATING.md#knob-handles)).
- **Breaking: `just` recipes moved into `dev`, `demo` and `release` modules**, as in `just dev::validate`
  ([migrating](docs/MIGRATING.md#just-recipes-in-modules)).
- **Plays**: `#[play(scene)]` scripts a scene's gestures, steps, waiting matchers and knobs ([plays](docs/plays.md)).
- **Captures run plays** with `play =` and `--play`, keeping a screenshot per step of a failing one; the instance
  justfile gains `just play` ([capturing](docs/plays.md#capturing-a-play)).
- **Screenshot and accessibility-tree checks** against references beside the play, budgets in `[snapshots]`
  ([screenshots](docs/snapshots.md#comparing-screenshots), [trees](docs/snapshots.md#comparing-what-a-scene-says)).
- **Recordings** of shots and plays as MP4, APNG or GIF, input and pointer drawn, defaults in `[record]`, and
  `just showcase` ([recording](docs/recording.md)).
- **Catalog tests**: `gallery::test_main!` makes every scene and play a test, with an HTML report and failing plays'
  videos ([testing](docs/testing.md), [existing instances](docs/MIGRATING.md#catalog-tests-in-an-existing-instance)).
- **Interactions panel** runs a scene's plays live on its canvas, the play's pointer drawn, at a speed slow enough to
  follow when one is picked, and to any step's end on a click ([watching](docs/plays.md#watching-a-play-in-the-window)).
- **A play's log shows as it runs**, set by `--steps`, `--log`, `GALLERY_LOG` and `[plays]`; a failed play no longer
  stops the run ([capturing](docs/plays.md#capturing-a-play)).
- **Catalog defaults**: `gallery.toml`'s `[render]` for every shot ([rendering](docs/rendering.md)).
- **Knob ranges follow the accessor**, and a recipe or `set_knob` value waits for a knob that can take it; a key stays
  on one knob ([rendering](docs/rendering.md#knobs-and-globals)).
- **Stages lay out and mask themselves**: `spec.outer_size(content)` is the checkerboard box a stage will take, so a
  layout of several never reads `PADDING`; `ctx.flow` is a row of blocks that wraps; and `.mask(Mask::Circle)` shows a
  stage as a round display would, covering the rest by `.mask_opacity(..)` ([stages](docs/scenes.md#stages)).
- **Prose between stages**: `ctx.prose(ui, "…")` draws Markdown as a block of the scene's document, with tables, lists,
  highlighted code and LaTeX formulas, wrapped at a width that reads ([prose](docs/scenes.md#prose)). Its type is scaled
  by `[render] prose_scale`, and by each reader from the title bar, which the window remembers for the catalog, named by
  its package or by `id` in `gallery.toml` ([title bar](docs/window.md#the-title-bar)).
- **The shell's own look**: panels stand apart on darker gutters, its text is set in Inter, scene and play names read as
  sentences, and gallery's title bar heads each of its windows, the popped-out Interactions one included. Scenes and
  their captures keep the catalog's look.
- **The template's Form, Checks and Keyboard scenes sit on stages** in the catalog's theme; Studio and Tasks are dark.
- **`gallery::mix`** mixes two colours in OKLCh, so a blend between hues stays as vivid as its ends.
- **Errors read as miette reports**, the source a failure points at highlighted.
- **A panicking scene fails only itself**, in the window, a capture or a test.
- **Glow captures on macOS**: `Renderer::Glow` shots, plays and recordings render through CGL, where they reported there
  was no headless glow capture; `with-software-gl` pins Apple's software renderer as it pins llvmpipe on Linux.
- **Fixed**: slider steps of `1e-5` or less snapped to whole numbers; recipes refused a reversed range; a knob sharing
  its label with a group or button was out of a recipe's reach; captures cut off windows and popups; the Actions panel
  heard nothing from a scenes dylib; an `Icon` drew its hidden paths; on Wayland, Ctrl+C left a covered window running
  until it was looked at; the Nix dev shell did not evaluate on macOS.
- **Dependencies**: usvg 0.50, notify 9, process-wrap 11, simplecss 0.2, svgtypes 0.16, gif 0.14 and quantette 0.6.

## [0.16.0] - 2026-10-26

- **Scenes can write catalog globals.** `SceneCtx::set_global(key, value)` keeps a story's own switcher and the window
  bar in sync. A `GlobalKey<T>` fixes the control's label and type at compile time. Unusable values are reported in the
  Actions panel and fail captures.

- **Breaking: global control signatures.** Choice accessors require `T: 'static`. Labels are generic `AsRef<str>`, so a
  deref-coerced label like `&Rc<String>` needs `.as_str()`, and clippy's `needless_borrows_for_generic_args` flags
  `&format!(…)` labels.

## [0.15.0] - 2026-10-25

- **Fallible SVG icon constructors.** `Icon::try_from_svg` and `Icon::try_from_svg_colored` return an `IconError` for
  bytes that are not a valid SVG, so icons read at run time can fall back instead of panicking. The parser's error is
  the `IconError`'s source. `Icon::from_svg` and `Icon::from_svg_colored` still panic on invalid input.

- **Dependency updates.** Update usvg to 0.49 and refresh the Rust dependency locks and Nix inputs. The lock moves tokio
  to 1.54.1 for RUSTSEC-2026-0384 and replaces the yanked clipboard-win 5.4.1.

## [0.14.0] - 2026-10-20

- **Rust toolchain.** Update the shared rustup/Nix toolchain pin to Rust 1.99.1.

- **Formatting and coverage tooling.** `just format` runs the formatter app without constructing the full dev shell.
  Build and test `cargo-llvm-cov` with the repository's pinned Rust toolchain so its coverage profile format matches its
  bundled LLVM tools; package tests remain enabled.

- **Headless Vulkan in the Linux dev shell.** Expose Mesa's software Vulkan driver alongside the host's drivers so wgpu
  captures can find an adapter without a window.

- **Explicit native accessibility.** Enable `eframe/accesskit` directly instead of relying only on the runtime capture
  helper's feature forwarding. Existing behavior and egui 0.36 compatibility are preserved. Document the
  AccessKit/AT-SPI migration required to remove the deprecated zbus 5 dependencies. RUSTSEC-2026-0370, RUSTSEC-2026-0371
  and RUSTSEC-2026-0372 remain unresolved, with documented per-advisory exceptions for their upstream blockers. Other
  findings still fail the audit, and obsolete exceptions are errors.

- **Dependency update policy.** Document the deferred egui upgrade in `outdated.toml`. `just outdated` accepts only that
  exact upgrade; compatible updates, other findings and obsolete exceptions still fail locally and in CI.

- **Strict Python type checking.** Replace `ty` with `basedpyright` in the dev shell and validation, check the Python
  tools and tests in strict mode, and run those checks in CI.

## [0.13.1] - 2026-09-25

- **A warning about potentially shared scene dependency rlibs.** A dependency built as both a Rust library and a
  `cdylib` has an unhashed rlib name, so builds sharing a Cargo build directory can overwrite it with other features.
  `discover_from_env()` now warns when an existing rlib has evidence of multiple builds, naming the crate and file.
  Detection is best effort: it checks direct, nonoptional path dependencies, depends on build timing and Cargo's
  internal artifact layout, and historical fingerprints do not prove the current rlib is wrong. Missing artifacts are
  not watched, so check-only builds remain fresh.

## [0.13.0] - 2026-09-20

- **Command-line control overrides.** Repeat `--global LABEL=VALUE` with `--render` or `--capture`, and
  `--knob LABEL=VALUE` with `--render`. CLI globals override both root and per-shot recipe globals; capture reports
  record the resolved globals for each shot. Values parse as TOML scalars or fall back to bare strings; quote
  assignments whose labels contain spaces.

- **Recipes at the selected state.** `--init-capture` and `--list-knobs` reflect command-line overrides. Generated
  recipes escape labels and values correctly, and keep multiline group headings as comments. When combined with
  `--init-capture`, listings and image summaries go to stderr so stdout remains valid TOML.

- **Tall captures keep their full resolution.** Sheet panel textures are downsampled before upload when they exceed
  egui's texture limit. Individual PNGs and report dimensions stay whole; the sheet retains its packed layout within the
  backend's limit, so tall catalogues can still produce large sheets.

- **Dependency updates.** Refresh the Rust dependency locks and Nix inputs.

## [0.12.0] - 2026-09-18

- **Colour SVG icons.** Icon controls can preserve solid SVG fill colours and opacity, with an optional circular crop.
  Existing monochrome icons are unchanged:

  ```rust
  let flag = Icon::from_svg_colored(include_bytes!("flag.svg")).rounded();
  ```

- **Larger click targets.** Sidebar rows are clickable across their width; checkbox labels and panel headers toggle
  their controls. Clickable gallery controls show a pointer cursor.

- **Keyboard navigation reveals scenes.** Tab and Shift+Tab expand the selected scene's parent folders.

- **Readable demo themes.** Theme-dependent text examples use matching checkerboards.

- **Dependency fixes.** Update rustls past RUSTSEC-2026-0285 and refresh compatible camino, clap, and ureq releases.

## [0.11.0] - 2026-09-13

- **Canvas containment.** Scene paint remains inside the preview. The generated demo carries the clipping regression
  scene.

- **Clean preview edges.** The canvas scroller no longer paints overflow fades against adjacent shell panels.

- **Theme-isolated previews.** Canvas and stage chrome retain gallery styling, while staged content uses the preview
  style. Existing stages keep their dark checkerboard; a consumer can select another per stage:

  ```rust
  ctx.stage(ui, Stage::Fit.on_light(), content);
  ```

- **Deterministic startup selection.** Automatic and requested selections follow sidebar order and reveal their folders.

- **Complete borderless resize handles.** The top-right corner resizes while the rest of Close retains its button
  target.

- **Responsive terminal shutdown.** Ctrl+C wakes and closes an unfocused hot gallery immediately.

## [0.10.1] - 2026-09-11

- **Dependencies are current.** The egui family moves to 0.36.2, `ureq` to 3.4.1, and the Nix inputs and compatible
  transitive Rust packages receive their latest updates.

## [0.10.0] - 2026-09-11

- **Catalog-wide typed controls.** Consumer-owned `CatalogGlobals` cross the host/dylib boundary as postcard-validated
  bytes. Scenes receive them through a typed third argument and preview hook. Gallery reuses its knob, reload, and
  capture plumbing—including root and per-shot overrides—and its size-cached SVG masks for title-bar `Icon` choices.

## [0.9.0] - 2026-09-05

- Right-clicking the main title bar opens the native window menu on Wayland and Windows. X11 and the deferred
  performance window remain unsupported.
- Focused scene widgets can consume Tab, Shift+Tab and Escape before gallery navigation, in normal and hot mode.
  Unclaimed keys retain scene cycling and filter clearing; text fields retain focus traversal and code indentation.
  Generated demos include a keyboard-ownership scene.
- The hot watcher no longer locks egui from a background thread. This prevents missed wakeups across scene dylibs from
  killing the watcher and leaving reload stuck at `Changed`.

## [0.8.1] - 2026-09-04

- **The repository vendors cleanly.** Its unexpanded demo manifest no longer looks like a Cargo package, and the shared
  cargo-deny policy accepts entries unused by an individual lockfile.

## [0.8.0] - 2026-09-04

- **Custom chrome is stable and legible.** Title bars and buttons use appropriate cursors, ignore inconsistent
  compositor focus changes during moves, and outline each decorationless window.
- **Generated demos set a window icon.** The bundled asset is ready to replace with the consumer application's icon.
- **Contact sheets obey the active renderer's texture limit.** Capture reads the wgpu or Glow capability and constrains
  both axes, including captions, gutters and padding. Individual shots retain their resolution; sheet copies scale only
  when required, and renderer failures return diagnostics instead of panicking.

## [0.7.0] - 2026-09-04

- **Scenes can declare momentary button knobs.** `ctx.button("Label", callback)` renders the supplied label and invokes
  the callback once per click without faking persistent state through a toggle.
- **Gallery windows now use consistent app-owned decorations.** Their title bars can drag, minimize, maximize, restore,
  and close; double-clicking either title bar toggles its maximized state.
- **Consumers can set the window title and icon in `Settings`.** The icon appears in native app surfaces and the custom
  title bar only when supplied; a missing or blank title defaults to `Gallery`, followed by the version number.
- **Window and signal shutdown now converge on one orderly path.** `SIGINT`, `SIGTERM`, `SIGHUP`, and GUI close first
  stop and join hot-reload work, then let eframe release its wgpu/GL resources without a concurrent forced process exit.

## [0.6.0] - 2026-09-03

- **Scenes can invalidate host-owned caches after hot reload.** `SceneCtx::scene_revision()` stays stable across frames
  and scene switches, and advances whenever the host successfully swaps in rebuilt scene code.
- **The running gallery identifies its version.** Startup prints the linked `gallery` version to the terminal, and the
  same version appears in the native window title.

## [0.5.0] - 2026-09-03

- **Hot reload follows local Rust dependencies and explicit non-Cargo inputs.** Cargo metadata supplies every transitive
  local path dependency of the gallery crate, while `hot_watch_paths` enrolls additional files or directories relative
  to `gallery.toml`. Registry and Git dependencies, Cargo output, VCS metadata and editor debris remain outside the
  watcher; `scene_globs` still controls only scene discovery.

## [0.4.0] - 2026-09-03

- **An idle hot gallery no longer rebuilds continuously on Linux.** The inotify backend reports file opens as access
  events; Cargo opens the manifest and lockfile on every build, so accepting every event made each no-op build request
  its successor. The watcher now rebuilds only for filesystem mutations.

## [0.3.0] - 2026-09-02

- **A headless capture can run beside an open hot gallery without corrupting its mapped scenes library.** Every process
  began its copied dylib names at `-hot-0`, so a capture overwrote the file already mapped by the window; the next
  symbol lookup or repaint could then segfault. Copies now take atomically unique temporary names and clean themselves
  up when a load fails, a reload replaces them, or their gallery shuts down normally.
- **Cargo and Python dependencies, and Nix inputs, are current.** `convert_case` 0.12, `libloading` 0.9, `notify` 8 and
  `process-wrap` 10 bring the direct Rust dependencies to their current majors; Typer 0.27.2 and compatible Python
  tooling packages are freshly locked too. The refresh also updates compatible Rust packages, nixpkgs, the Rust overlay
  and Python build inputs. The intentionally distinct glow 0.16 test pin stays put; `just upgrade-python` refreshes the
  Python lock independently.
- **Every non-release QA recipe is warning-clean and fails on new findings.** Rustdoc denies warnings, the audit
  verifies `sublime_fuzzy`'s Apache-2.0 file by hash without repeating its missing-SPDX metadata warning, and the
  outdated check fails on drift beyond the intentional glow pin.
- **Cutting a release leaves the changelog ready for the next one.** The pending notes move under their dated version
  while a fresh `Unreleased` section stays above them, instead of making the following tag depend on recreating that
  heading by hand.

## [0.2.0] - 2026-08-24

- **`just tag` cuts an annotated tag, carrying the release notes.** `git push --follow-tags` pushes annotated tags and
  leaves lightweight ones behind without a word — v0.1.0 reached the remote only because it was pushed by name.
- **A file type no formatter claims now fails the gate.** `on-unmatched` was reporting at a level that logs and exits 0,
  so "did we miss a file type?" was an audit question nobody was answering; at `fatal` it is an invariant, and what is
  genuinely not ours to format — binaries, lockfiles, cargo's manifests, verbatim licence text — is named in `excludes`
  rather than left to go unnoticed. That surfaced `svgo.config.js`, formatted and linted by nothing until now: biome
  covers it and the JSON beside it, so `biome.json` formats itself. `repochk` also holds that config to the biome
  nixpkgs ships, which caught the pin being a version behind on its first run.
- **The nix files are linted** — statix for anti-patterns, deadnix for dead bindings, per file like every other checker.
  Three findings on adoption: two `lib = pkgs.lib` assignments better written as `inherit`, and `inputs.*.follows` keys
  repeated where one attribute set says it once.

## [0.1.0] - 2026-08-15

- **A `--hot` run says in the window what it is doing.** A chip in the scenes panel's corner follows the cycle —
  watching, changed, building with its elapsed, swapping, reloaded — and a failed build puts a red bar over the canvas
  that opens what cargo said, each message in the colour of its level. All of it was terminal-only before, and a failure
  was worse than hidden: cargo leaves the dylib alone, so the window went on drawing the last scenes that built,
  indistinguishable from an edit that changed nothing. The chip is painted into chrome rather than laid out over the
  canvas, so nothing it reports covers a scene or shifts a control as the words change width. A run without `--hot`
  draws none of it.
- **Gallery watches, builds and opens the scenes itself; `cargo watch` and `hot-lib-reloader` are gone.** A build
  gallery starts is one it can read as it happens, through cargo's documented `--message-format=json`; the watcher it
  used to spawn kept the cycle to itself and the terminal, and was an undeclared binary besides — missing, cargo exited
  101, the spawn reported success, and `--hot` silently ran cold. The opening is its own for a different reason: a
  library a scene has drawn from can never be closed. Its widget state is a `Box<dyn Any>` whose vtable lives in the
  library that boxed it, held by egui's `Memory` as long as its `Context` — so each rebuild is opened over the last and
  none unmapped, at a mapping per rebuild. `notify` and `libloading` were already in the tree under what they replace.
  Two deliberate differences: `.gitignore` goes unhonoured (a missed edit costs more than a spare build), and an edit
  landing mid-build queues rather than restarting it, so cargo is never killed part-written.
- **The shell's own components are scenes now** — `just shell-scenes` opens a gallery of gallery: the chip in every
  phase, the failure bar at each count, the knob widgets side by side, the tree, the actions log, the frame-cost meter,
  the icons, the carets and rails. States a run reaches one at a time, some only when something breaks. They live inside
  the crate behind a feature, because the chrome they pose is `pub(crate)` — the component itself, not a copy that
  drifts — and reach the shell through `Linked`, as a host that links its own scenes does; `mod shell_scenes` is the
  sibling of `mod scaffold_scenes`. It paid for itself at once: the build report had its 80%-of-window bound baked into
  its body, so it ignored the size its caller asked for.
- **A rebuild that compiled nothing is not shown as one.** Cargo marks every artifact it did not rebuild as fresh, and a
  build of nothing but those wrote no dylib — so the chip goes back to watching instead of waiting out a swap that never
  comes. It keeps a directory of generated files from reading as a rebuild every time one lands, and is what lets the
  filter afford to err towards rebuilding.
- **A scenes crate finds its own scenes.** `build.rs` reads `gallery.toml` itself now, so a bare `cargo build` compiles
  in the scenes a launcher run does. Before, the globs reached it only through `GALLERY_SCENE_GLOBS`, which only the
  launcher sets — so any other cargo invocation built a scene-less dylib that linked and passed. It is quiet by
  construction: the tell is an `unused extern crate` warning on the `extern crate self as …` line, and a CI job
  type-checking the scenes green-lit code it had never compiled unless it restated the globs in its runner. That
  restatement was the real cost — a second place to write the glob set down, and the one thing this arrangement exists
  to avoid.
- **`GALLERY_CONFIG` replaces `GALLERY_SCENE_GLOBS`**, and carries the config's path rather than the globs it declares.
  Both sides then read one file through one function ([`gallery_build::Config`](gallery-build/src/lib.rs), moved there
  from the launcher with `resolve_glob`), so they cannot arrive at two spellings of one glob — which cargo compares as
  strings, and rebuilds on. It is set only when the config is not the one `build.rs` finds beside `CARGO_MANIFEST_DIR`,
  because `rerun-if-env-changed` puts the variable in the build script's fingerprint: one that appears and disappears as
  you alternate a launcher run with a bare build rebuilds the dylib every time, whatever the globs come to.
  `GALLERY_SCENE_GLOBS` is still honoured where something sets it, so a consumer pinned to an older gallery keeps
  working.
- **The generated scene includes are written only when they differ.** The file is `include!`d, so rewriting it with
  identical bytes still recompiles the crate — a fresh mtime is all it takes.
- **`build.rs` watches the directories the scenes are in, not the tree they were found in.** Cargo takes a watched
  directory's newest descendant, so a directory the build writes into is one the build dirties itself: watch it and
  every build makes the next one stale. That is what the static prefix of each glob was — for scenes living beside their
  components it is a repo root, holding the crate's `target/` and its `.git`, and a `git status` between two builds was
  enough to rebuild the dylib. A scene's own directory is not that, `build_output` having already dropped the matches
  under a cache tag — except where `OUT_DIR` sits beneath it, which is the scaffold's own layout with `target/` beside
  the scenes, so that one goes unwatched too. The cost is notice that a scene was *added* to such a directory; every
  scene file is still watched one by one, so editing one still rebuilds, and a `CARGO_TARGET_DIR` outside the crate or
  scenes one directory down gets the notice back.
- **The launcher drops the variables cargo set for the shell itself** before shelling out — `CARGO_MANIFEST_DIR`, the
  `CARGO_PKG_*` set, `OUT_DIR` and the rest describing the running binary. Inherited, they reach every build script
  cargo then runs and land in its fingerprint: `ring` reads `CARGO_MANIFEST_DIR`, so it saw the variable present under a
  launcher run and absent under a bare `cargo build`, rebuilt on every alternation, and took `rustls`, `ureq`, `gallery`
  and the scenes dylib with it. This was the larger half of the rebuild-churn a consumer reported; the config path being
  stable is the other. `CARGO_HOME`, `CARGO_TARGET_DIR` and the other settings are the user's and stay.

## 2026-08-14

- **A scene's egui ids are scoped by the scene.** The canvas was handed the panel's `Ui` as it stood, so every id
  derived inside a scene came off the parent and the order the widgets were called in, and nothing said which scene was
  drawing. Two scenes reaching a widget at the same point in the same shape therefore derived the *same* id and shared
  whatever egui keeps under it — scroll offsets, folded stages, collapsing headers, any `Memory`-backed widget state.
  Knobs never broke the tie, since they draw in the Controls panel rather than on the canvas, so scenes differing only
  in their knobs still arrived at their first canvas widget together. `render_canvas` pushes `scene_key` now, which is
  the identity the selection and the per-scene target caches already run on: it comes off the module path and the
  scene's name, so a hot reload that renumbers everything else leaves it alone, and both the window and the headless
  renderer go through that one function, so a capture and a window cannot disagree about it. The knob store is untouched
  — knob values are keyed by label in gallery's own state, never by an egui id.
- **A capture no longer depends on what was shot before it.** Each shot already gets a harness of its own, so egui's
  memory cannot cross between them; a scene's own cache is another matter, living in the scenes dylib that outlives
  every harness. A consumer keying one render target per stage by the id it derived found two scenes sharing an entry,
  and the retained state inside it, so the same scene at the same knobs captured differently depending on whether its
  neighbour had been shot first in that process — deterministic, and wrong. Scoping the canvas is the fix rather than
  keying that one cache, because the cache is only what noticed: everything else derived from a scene's ids was already
  crossing between scenes in a window, where the context is shared for the session and nothing gets a fresh one.
- **The canvas scroll area is inside the scope**, so each scene keeps its own place in the canvas rather than inheriting
  wherever the last one was left. Switching scenes used to land you partway down a scene you had just opened; coming
  back to one now returns you to where you were, as its knobs already did.

## 2026-08-13

- **`SceneCtx::matrix_with`** — the matrix's columns with the staging left to the caller: the callback takes
  `(&mut SceneCtx, &mut Ui, usize)`, so a cell can reach a knob, `texture_stage`, or a staging method a host has added
  to `SceneCtx` itself. `matrix` holds `&mut self` and stages every cell for you, which leaves its callback the only
  borrow there is — so a host that renders its widgets elsewhere and hands gallery the texture, staging through methods
  of its own, could not use the one reflow layout gallery ships, and its variants could only stack. `matrix` is this
  with a `stage` per cell now, so the column arithmetic exists once and no downstream reimplements it; its signature,
  its layout, and the order it claims stages in are all unchanged. Passed over: publishing the column count alone hands
  out the number but not the layout, leaving every caller to rebuild the grid and the row breaks; and a `matrix` generic
  over a staging strategy puts a type parameter on the only reflow layout there is, when the closure already is the
  strategy. The scaffold's `matrix.scene.rs` gains a scene giving each breakpoint a copy length of its own, so one size
  can be pushed past what it holds while the rest stay put.

## 2026-08-11

- **Sheets pack denser, on `binpack2d` rather than `rectangle-pack`.** A capture whose panels' aspects spread wide — a
  narrow column two and a half times the height of the rest, beside a banner twice their width — put every panel in one
  row and left a third of the page empty. That is the shortest sheet there is, since nothing stands taller than the
  tallest panel, and the score had no reason to look further: weighting area by how far the sheet sits off a screen's
  proportions cancels, because `area × (TARGET / ratio)` is `TARGET × height²`, so a tall sheet's width and all the
  slack along it came free. Reaching a better arrangement took more than scoring, though — rectangle-pack splits free
  space guillotine-style and never puts it back together, so a hole wide enough for a panel stops being one. The score
  divides by the share its panels cover now, and MaxRects keeps whole free rectangles to seat them in, every placement
  rule it offers tried and scored. The capture above packs to 84% on a sheet 876 px narrower.
  `tests/snapshots/sheet.png` is repacked to match.
- **egui 0.36.** `egui`, `eframe`, `egui_extras` and `egui_kittest` move together to 0.36.1, and a host has to move with
  them: only one egui is ever linked, so gallery's and the host's must be the same one. The MSRV is 1.95 now. Nothing in
  the shell changed shape — the reference images match what 0.35 rendered, byte for byte.
- **`gallery::egui`** — egui is re-exported, and a scaffolded instance no longer declares it: scenes reach
  `egui::Color32` through the prelude. Two egui versions in one build is the failure the rule above describes, and a
  manifest that never names egui cannot cause it. Existing instances can drop the dependency.
- **`gallery::egui_extras`, behind forwarded features** — `extras-svg` and `extras-image` turn on the loaders
  `install_image_loaders` installs, so an instance registers them without declaring egui_extras itself. Declaring it was
  the same seam as declaring egui, one crate further out: an instance on egui_extras 0.35 pulls egui 0.35 back in.
  Forgetting the feature is worth knowing about — `install_image_loaders` is not itself gated, so the call compiles and
  silently installs nothing. `extras-svg` costs a second SVG stack, resvg pinning usvg 0.45 beside the 0.48 the sidebar
  icons tessellate through; gallery's own use of egui_extras is `syntax_highlighting`, which needs no feature at all.
- **Texture uploads follow epaint's new contract.** `TestRenderer::handle_delta` takes the delta by `&mut`,
  `TexturesDelta::set` groups several `ImageDelta`s under one texture, and `Drop` asserts the delta was consumed. The
  glow capture drains the uploads and discards the frees: it runs before the paint, where `egui_glow` frees only after
  one, so acting on them there would take textures out from under output that still names them.
- **`usvg` 0.48 and `ureq` 3.** A response body is read through `body_mut().read_to_string()` now. `glow` stays at 0.16
  — it mirrors the glow the femtovg demo pulls, so it moves when femtovg does rather than tracking the latest.

## 2026-08-07

- **A stage's padding is settable** — `Stage::Fit.padding(0)`, or on a spec that already carries other settings,
  `Stage::Fill.scrollable().padding(4)`. The margin a rectangle hides behind its corners is all that shows around a
  round component, where it reads as a bezel. The alternative — staging the face at `diameter + 2×padding` and masking
  the difference — fakes the geometry and leaves the size badge reporting something the component is not. Clamped at
  zero: a negative margin would put content outside the checkerboard and hand a scrolling stage a viewport bigger than
  its own box. `PADDING` is public now, as the default it always was.
- **`SceneCtx::texture_stage`** — puts a texture the scene owns on a stage, with the chrome
  [`offscreen_stage`](src/context.rs) gives one gallery owns, and no copy: nothing crosses into a framebuffer of
  gallery's. `StageTexture::new(id, allocated)` names the texture, `.showing(size)` says how much of it to draw and
  `.interactive()` asks for the pointer; it hands back an [`ImageInput`](src/offscreen.rs) carrying the `Response` and
  the events in the image's own pixels, so content that hit-tests itself can take this path rather than staying on
  `offscreen` for the input alone. Any `TextureId` works, including one from `egui::Context::load_texture`, so this is
  not glow-only — only making one out of a GL name is.
- **A stage told to show nothing says so** — `showing([w, 0])` draws a named hint in place of the image. The bug that
  lands there is measuring a layout node that reports no extent, and a one-pixel sliver under a `×0` caption reads as
  gallery having lost the texture rather than as the measurement having failed.
- **Gallery owns the V flip and the crop.** GL textures are bottom-left origin while a stage reads top-down, so an
  adopted texture is drawn flipped, and `showing` has to crop the end the flip put the content on. Derived at a call
  site from an upside-down render, that comes out backwards — keeping the slack and cutting the content. `showing` also
  removes the auto-height round trip: allocate loosely once, render, and show the height just measured, in one frame,
  where sizing a gallery-owned target means render, measure, repaint, resize, with a frame at the wrong size in between.
  Allocating once also keeps the texture from being reallocated, which is what would leak a `TextureId`.
- **`report`** — a recipe's `report = "capture.json"` writes what the run came to beside the images: per shot its name,
  path, size, byte count, whether it `settled` and how many frames it drew, plus the sheet's path when one was gathered.
  Its own serialisable types rather than the internals, so the file is a stated format. For an unattended loop, which
  needs to tell a settled capture from one the frame ceiling landed on without reading English. It says what did *not*
  happen too — `complete`, `requested`, `failed` and `warnings` sit alongside the shots, because a reader counting
  records alone cannot tell a recipe of three from one of ten that stopped at three. A run that fails partway still
  writes it, listing what landed and what stopped the rest; a sheet asked for and skipped leaves a warning rather than a
  path. The file is removed before the first shot rather than overwritten after the last, so a run that dies leaves no
  report instead of the previous one, which a loop would take for this run's.
- **A `frames` under 2 is refused** rather than quietly raised. One frame declares a scene's knobs and the next applies
  the recipe over them, so a single frame captures the scene's own defaults whatever the recipe says — the wrong picture
  rather than a rougher one. A recipe and `--frames` are both checked; the windowed profiling run, where any count means
  something, is not.
- **`settle`** — a recipe (or a single shot) can say `settle = true`, and each scene is then captured as soon as it
  stops asking egui to redraw it, with `frames` becoming the most to draw rather than the number drawn. It replaces
  tuning a frame count by hand, where too few catches a scene mid-animation and too many makes every settled scene in
  the set wait for the slowest. A scene that animates forever is captured at the ceiling and reported **still moving**,
  so an unattended run neither hangs nor silently diffs one arbitrary frame against another. Two consecutive quiet
  frames are required, since the signal is the egui context's rather than the scene's and a one-shot repaint from
  anything on the canvas would otherwise end the wait early.
- **The offscreen colour space is written down** — the target is `SRGB8_ALPHA8` and its sampler decodes, so bytes
  written straight in come back one decode darker: mid-grey `128` reads as `54`. A 2D library handing over sRGB-encoded
  bytes (femtovg, cairo, skia) therefore looks right in its own preview and crushed here, which cost a consumer real
  time to work out from nothing. Drawing under `FRAMEBUFFER_SRGB` cancels it, to within a least-significant bit — the
  encode and the decode round independently, and a software rasteriser and a GPU disagree by one. Both halves are on
  [`Offscreen`](src/offscreen.rs) and pinned by a round-trip test; no behaviour changed.
- Captures are pinned as reproducible: two runs of one recipe write the same bytes, over a scene that reads the frame
  clock, so a capture's frame times staying fixed rather than following the wall clock is now a test rather than a happy
  accident.

## 2026-08-06

- **Sidebar folding** — `Settings::collapsed(..)` says which folders a gallery opens with folded: `true` for all of
  them, or a list of top-level names (compared without case) for those and no others. A starting state rather than a
  fixed one — opening a folder keeps it open for the session, and a filter still reaches into one that started folded. A
  name matching no root folds nothing, as does one naming a title of a single segment, which the sidebar shows as a
  scene rather than a folder.
- **Fixed** — only the first shot of a `--capture` run drew, for any scene holding a GL object between frames. Each shot
  built its own EGL context and dropped it with its harness, while the scene's cache lives in a thread-local in the
  scenes dylib that outlives every harness — so from the second shot on a scene painted with textures and framebuffers
  belonging to a context that was gone, and the image came back empty. The context is opened once now and lent to every
  shot, including the sheet. Scenes need no change, and could not have worked around it: a fresh context reissues GL
  names from 1 and a freed handle's address is commonly reused, so neither a name nor a pointer tells a scene its
  context has been replaced.
- **Breaking: a scene takes its `Ui` as an argument** — `fn(&mut SceneCtx)` becomes `fn(&mut SceneCtx, &mut Ui)`,
  `ctx.ui` is gone, and the five methods that draw take the `Ui` to draw into: `stage`, `offscreen`, `offscreen_input`,
  `offscreen_stage`, `offscreen_input_stage`. `stage!` gains a second argument, `stage!(ctx, ui, ..)`. Migrating a scene
  is three mechanical edits: add `ui: &mut Ui` to the signature, drop the `ctx.` from every `ctx.ui.…`, and pass `ui` to
  the calls above. **The knob API is untouched** — no accessor or `set_*` ever drew anything, so
  `ctx.slider("count", ..)` and friends are unchanged, as is `gallery::action`.
- **Stages go wherever widgets go** — which is the point of the above. A stage sits in `egui::Grid`, `ui.columns(..)`, a
  `Frame`, a `CollapsingHeader` or a `ScrollArea`, and anything egui adds later works without gallery knowing about it.
  One limit worth stating: a stage does **not** wrap in `ui.horizontal_wrapped(..)`. egui breaks a row on a size the
  widget declares before it draws, and a stage's size isn't known until its content has drawn, so a row of them runs off
  the pane rather than wrapping. Use `matrix` below.
- **`SceneCtx::matrix`** — one stage per size, in as many columns as the pane holds, aligned in a grid; the column count
  is measured against the widest of them, so resizing the window reflows the set (CSS's `repeat(auto-fit, ..)`). A grid
  rather than a wrapping row because the point is comparison — columns line up, where a row of differing sizes leaves
  every cell at its own offset. Nothing is packed: the order given is the order shown, a size matrix reading smallest to
  largest. The scaffold gains `matrix.scene.rs`.
- **Fixed** — a stage put the badge row and its content into the parent layout as two separate items, so in any
  horizontal layout the collapse arrow and the size caption landed beside the component instead of above it. A stage is
  one block now, whatever it is placed in. Invisible before this release, since the canvas only ever stacked them.
- **`Ui` joins the prelude**, since every scene signature names it.
- **Knob writeback** — `SceneCtx::set_slider`, `set_toggle`, `set_text`, `set_color`, `set_select`, `set_select_index`
  and `set_pad2d` write a knob back from the scene, for rendered content that does its own hit-testing. Each takes the
  first knob of its kind carrying exactly that label and returns whether one matched — an unknown label writes nothing
  and creates nothing. Values are clamped as the panel would clamp them and snapped to a slider's `step`, where a
  recipe's out-of-range value is still an error: a write overshoots by nature, a recipe states its values on purpose. A
  write lands where a panel edit would, so anything that resets a knob — the scene dropping it, or changing its label or
  kind at that position — drops the write too.
- **Capture precedence** — a recipe's overrides are re-applied before every frame and once more after the last, so a
  scene writing its own knobs cannot outlast them: the image and the store both end on the recipe, and `--list-knobs`
  and `--init-capture` therefore report what was captured. Two consequences for recipes that predate this. A key is now
  resolved afresh each frame, so a regex that only turns ambiguous once another override reveals a second matching knob
  stops the run rather than slipping through on the frame it happened to be unique. A key whose knob applied and then
  disappeared still counts as honoured, and does not fail the run.
- **Offscreen input** — `SceneCtx::offscreen_input` shows an offscreen image as `offscreen` does and reports the pointer
  that landed on it as `Pointer::{Down, Move, Up, Wheel}`, in that image's own pixels: a press captures until its
  release, so a drag off the edge keeps reporting and never leaves the content held; coordinates come off the whole
  image, so scrolling part of it out of sight doesn't shift them; and the image takes the drag and the wheel, so neither
  reaches the canvas behind it. Whatever egui reports as a pointer arrives, so a touchscreen drives it too.
- **Actions** — `gallery::action(..)` reports a line into a panel of its own, timestamped and scoped to the scene, with
  a toggle beside Perf and a Clear button. A free function, so it reaches into a callback handed to a component: the
  component keeps its own event type and never names gallery. Heard only while a scene renders, so a headless capture
  and a spawned thread both drop it.
- **Prelude** — `action` and `Pointer` join it, and the scaffold's `knobs.scene.rs` gains a `writeback` scene exercising
  all seven setters and reporting each write as an action.
- **Staged offscreen** — `SceneCtx::offscreen_stage` and `offscreen_input_stage` put a rendered frame on a stage, so GL
  content gets the checkerboard, size caption and collapse toggle egui content has always had; a scene mixing prose,
  widgets and rendered frames now reads as one document. A folded stage runs no GL at all and returns `None`, and keeps
  its target for when it opens again. `stage` itself is unchanged — the image is drawn to its texture first, leaving
  only an image for the stage to hold.
- **Fixed** — every `offscreen` call in a scene shared one framebuffer, keyed by scene alone, so each image showed
  whatever the last call drew, stretched to the size its own call had asked for — and two sizes reallocated the target
  twice a frame. Each call site now keeps its own, told apart by the order the scene makes them, as knobs are. A scene
  that stops making a call keeps that target for its return rather than freeing a `TextureId` eframe cannot release.
- **Fixed** — a capture asked for less room than its scene lays out is drawn twice, and the second pass used to run on a
  rebuilt GL context. A scene that had cached anything against the first — a femtovg canvas, a compiled shader — drew
  into nothing, so the shot came back with the egui parts and none of the GL. The canvas is resized in place now, and
  the context lives as long as the shot.

## 2026-07-31

- **Trimmed captures** — a shot's size is the canvas its scene lays out in, and the PNG is now cropped to what the scene
  actually drew, rather than padded out to that size with background. A recipe's `trim = false`, or `--no-trim`, keeps
  the whole canvas. This narrows what "Headless render" below says about the size being where the scene lays out: that
  is still what governs the layout, but no longer what the file ends up measuring.

## 2026-07-30

- **Fixed** — the canvas scrollbar sat at the right edge of the content rather than of the pane, leaving dead space
  beside it whenever a scene was narrower than the pane and taller than it.

## 2026-07-20

First public pre-release — it all lands in the initial commit, so there's nothing to migrate from yet; this log records
changes from the first tagged release on. Highlights (the [README](README.md) has the detail):

- **Discovery** — `#[scene]` / `scene_meta!` self-register via `inventory`; `build.rs` globs `*.scene.rs` from config.
  Scenes reach the shell `Linked` (compiled in) or via `HotDylib` (rebuilt and hot-swapped on `--hot`). A `**` glob from
  a crate root walks into `target/`, so a match found there is skipped as build output, and an entry that goes missing
  mid-walk — cargo writes and removes temp files as it builds — is skipped rather than failing the build.
- **Controls** — `text`, `slider`, `toggle`, `color`, `select` / `radio` / `buttons`, `pad2d`, `group`;
  declarative-by-use, with values persisted per scene across reloads.
- **Scenes read as documents** — the canvas is plain, so headings and prose drawn onto `ctx.ui` look like headings and
  prose. Each thing being demonstrated goes in a `stage!`, which carries the checkerboard, a size caption and a collapse
  toggle: a bare closure fits the content, `fill` takes the rest of the canvas, and anything else is a size —
  `(300.0, 200.0)`, `(300, 200)` or `200` for a square all convert, so a call site writes the dimensions the way it
  already holds them. A scene with several stages and prose between them is the point; a scene that is a single `fill`
  is the whole-canvas shape every scene had before stages, said out loud.
- **Shell** — tree sidebar with fuzzy filter and keyboard nav, Preview/Source and Debug toggles, collapsible panels, and
  mesh-tessellated SVG icons.
- **Performance window** — frame cost and p95 in a separate viewport on its own repaint clock, so watching the numbers
  never drives the loop being measured. Reports the cost of building a frame, not the interval between frames, and holds
  still when the shell is idle rather than manufacturing traffic to look live.
- **Profiling** — `--frames <n>`, optionally with `--scene <key>`, renders a fixed count and exits, so two recordings
  are comparable rather than however long you happened to sit there. `just profile <scene>` records one under samply
  into `reports/`, resolving its addresses to symbols on the spot — samply defers that to view time, and by the next
  build the binaries the addresses point into are gone. `gallery-perf analyze` (the uv package in `tools/`) then splits
  self time per crate — separating gallery's own cost from the component's — over the samples that were drawing rather
  than parked on the event loop, reporting how many that excluded.
- **Headless render** — `--render <path.png> --scene <pattern>` writes a scene's canvas with no window, so an agent or
  CI can look at a component instead of asking someone for a screenshot. Drawn by the same code the shell draws with, so
  the image is the canvas alone and holds still as the chrome around it changes. The size is where the scene lays itself
  out rather than a crop of it: one that comes out bigger is captured whole, at the size it turned out to need.
- **Sheets** — a recipe's root-level `sheet = "sheet.png"` also gathers that run's captures onto one captioned image, so
  a change across a whole set is one thing to look at rather than a directory to click through. `rectangle-pack` places
  the panels; the sheet size is searched over candidate widths and scored on area *and* proportions, since a column and
  a strip cover the same page and both leave every panel unreadable once scaled to a screen. The shots still write their
  own PNGs. One capture writes no sheet: a sheet of one image is the image.
- **Capture recipes** — the defaults are rarely the state worth seeing, so `--capture <file.toml>` renders a list of
  shots, each naming its scene, size and knobs. A file rather than flags: labels contain spaces that shell wrappers
  drop, and a set of states is worth committing. Knobs go by label (or a regex over them), choices by option label —
  both survive a reordering. Values are applied between frames rather than seeded, since a knob doesn't exist until the
  scene asks for it. Anything that can't be honoured stops the run: a clean render of the wrong state is worse than
  none.
- **Recipe generator** — `--init-capture` prints a recipe with every knob at the value its scene declared, so the
  starting point already renders and the first edit is the state you were after.
- **Capture follows the renderer** — under `Renderer::Glow` it paints through an OpenGL context taken off an EGL device,
  with no window and no display server, so a scene drawing with `ctx.offscreen(...)` captures its content rather than
  the hint wgpu would leave in its place. egui_kittest ships no glow renderer, so this is one of gallery's own; the
  texture a scene registers goes through `egui_glow`'s painter, since the `Frame` a test harness builds carries no glow
  hook and nothing outside eframe can give it one.
- **Reference images** — captures are diffed against committed PNGs, so a change to stage sizing, the bundled fallback
  faces, a knob override or the offscreen GL path fails a test instead of going unnoticed. They come from an ordinary
  capture recipe (`tests/reference.toml`), which makes the fixture exercise what a caller writes rather than the structs
  it parses into. `UPDATE_SNAPSHOTS=1` takes an intended change and keeps the old image beside it. Comparable between
  machines only because the tests pin llvmpipe from the pinned mesa — a GPU antialiases the same scene its own way.
- **Command line** — parsed by clap, so `--help` lists the arguments and a bad one is an error, not a panic. Failures
  that come down to a choice name the candidates in a framed list, styled through `anstream` so a pipe or `NO_COLOR`
  gets the same text plain.
- **Host overrides** — `Settings` (e.g. the Controls-panel width) and `apply_default_style`, layered under the host's
  `setup` closure.
- **Fonts** — bundled Noto fallback faces (Sans, Symbols, Symbols 2, Math; SIL OFL 1.1, in `fonts/noto/`) fill the
  arrow/math/symbol glyphs egui's defaults render as tofu. Appended to each family's fallback chain, so the default look
  is unchanged; CJK/emoji stay out (add per-consumer via `setup`).
- **Renderer** — `Settings::new(Renderer)` picks the eframe backend (`Wgpu` or `Glow`), a required choice with no
  default. Under `Glow`, a scene renders non-egui content into an offscreen framebuffer with `ctx.offscreen(...)` — or
  the raw `ctx.gl_loader()` / `ctx.register_native_texture(...)` beneath it — at its own femtovg/glow version, which
  gallery never pins. `just demo-wgpu` and `just demo-femtovg` run the two backends; the femtovg demo exercises the
  offscreen path.
- **Scaffolding** — `cargo generate … template --name <dir> --no-workspace` lays down a standalone instance crate (its
  own `[workspace]` plus a `justfile` with `just run` / `just hot` / `just update` / `just render` / `just capture` /
  `just knobs` / `just capture-init`), carrying example and knob scenes plus an animated one that drives the render loop
  for the performance window to measure, and a `capture.toml` showing the recipe format against those scenes.
- **Update check** — `just update` (`cargo run -- --check-updates`) fetches the upstream CHANGELOG over HTTPS and prints
  what's changed since the `gallery` version you're building against.
- **Docs formatting** — code fences in Markdown are formatted as code rather than left as prose: `just format` sends
  Rust fences through the rustfmt this repo already pins, Bash fences through beautysh and TOML fences through taplo, so
  the README's examples carry the same style as the source they mirror. taplo formats the `.toml` files too — bar
  `Cargo.toml`, which cargo itself writes.
