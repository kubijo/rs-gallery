# gallery

An **egui-shelled component catalog** for Rust with **Storybook-style scene discovery** — browse your UI components in
isolation, one state at a time. Scenes live next to the components they exercise and are discovered from a config; the
shell finds them, with no central list.

> **Status: pre-release**, not on crates.io. Until 1.0 a minor release may carry a breaking change; the
> [changelog](CHANGELOG.md) names each. See [Status & roadmap](#status--roadmap).

## How it looks to a consumer

An instance is one flat crate plus a config — nothing else. Scaffold one into a sub-directory of your choosing with

```bash
cargo generate --git kubijo/rs-gallery template --name my-gallery --no-workspace
```

`--name` picks the directory; `--no-workspace` stops cargo-generate splicing the instance into an enclosing workspace,
so it is safe to run inside one — the instance carries its own `[workspace]`. It prompts for the gallery git URL, scene
glob and title, or copy [`template/`](template), rename `Cargo.toml.liquid` to `Cargo.toml`, and fill the `{{ … }}`
markers by hand. It ships a runnable `example.scene.rs` and a standalone `justfile`, so the first `just run` already
shows something.

The scaffolded dependency tracks the default branch. Add `tag = "v0.1.0"` beside the `git` key — in both `gallery` and
`gallery-build` — to hold a release instead; `just update` then reports what has landed since it.

`just run` opens the window; `just hot` rebuilds and hot-swaps scenes and
[Kotlin composables](docs/kotlin.md#hot-reload) as you edit them. (Both wrap `cargo run`, so plain `cargo run` /
`cargo run -- --hot` work too.) Without a window at all, `just render` and `just capture` write scenes to PNGs — see
[Rendering scenes to images](docs/rendering.md). `cargo run -- --help` explains every flag, and the scaffolded
[`gallery.toml`](template/gallery.toml) lists every setting with its default.

> The instance package must not be named `gallery` — its scenes dylib would clash with the framework crate at link time
> (the binary and directory still can). The scaffold names it `app-gallery`; that field is a plain literal rather than a
> placeholder, so rename it by hand.

A scene is a function next to the component it shows:

```rust
// src/button.scene.rs
use gallery::prelude::*;

scene_meta! { title: "Components / Button" }

#[scene("enabled")]
fn enabled(ctx: &mut SceneCtx, ui: &mut Ui) {
    stage!(ctx, ui, |ui| {
        ui.button("Save");
    });
}
```

## Documentation

Writing scenes:

- [Authoring scenes](docs/scenes.md): scene files, prose, stages and their sizes, the sidebar tree, keyboard ownership.
- [Knobs and actions](docs/knobs.md): a scene's controls, read and written, and what it reports to the Actions panel.
- [Catalog globals](docs/globals.md): controls every scene shares, such as a theme or a language, and SVG icons.
- [Drawing with your own renderer](docs/custom-rendering.md): femtovg and raw glow, wgpu pipelines, textures of your
  own.
- [Composables from Kotlin](docs/kotlin.md): Compose Multiplatform on a stage, from a Gradle module of your own.

Driving and checking them:

- [Driving a scene with plays](docs/plays.md): scripted gestures and checks, in a capture or live in the window.
- [Snapshots](docs/snapshots.md): a play's screenshots and accessibility trees compared against references.
- [Testing a catalog](docs/testing.md): every scene and play as a test, with an HTML report and videos.

Using the tool:

- [The window](docs/window.md): its panels, toggles and shortcuts, the performance window, hot reload.
- [Rendering scenes to images](docs/rendering.md): PNGs with no window, capture recipes, knobs and globals from the
  command line.
- [Recording](docs/recording.md): MP4, APNG and GIF of a scene or a play.

The project itself:

- [Migrating](docs/MIGRATING.md) between releases, and the [changelog](CHANGELOG.md).
- [Working on gallery](docs/contributing.md): the dev shell, checks, demos, profiling, cutting a release.

## How it works

`#[scene]` self-registers through [`inventory`]; `build.rs` reads `gallery.toml` and compiles in the scene files its
globs match; `launch!` reads the same file, builds them into the crate's dylib and runs the shell. The globs are written
down once and both go to them, so a bare `cargo build` — a CI type-check, an editor — finds the scenes a run finds. The
dylib is what `--hot` swaps without restarting — still one crate.

Three crates: `gallery` (shell and framework), `gallery-macros` (the `#[scene]` and `#[play]` proc-macros),
`gallery-build` (the `build.rs` helper).

## Dependency compatibility

Gallery and scenes use compatible egui 0.38 dependencies. Native accessibility uses `eframe/accesskit`, and runtime
capture uses `egui_kittest`. `gallery-build` has no accessibility stack.

## Status & roadmap

On either renderer: discovery, the tree, hot reload, knobs read and written from the scene, catalog globals, the source
view, SVG icons, headless captures, plays with their checks, snapshots and recordings, the catalog's tests with their
report, and plays run live in the window. What is planned is in [`docs/TODO.md`](docs/TODO.md).

## License

Code: [Unlicense](UNLICENSE) — public domain, no rights reserved.

Bundled fonts: the shell sets its own text in Inter (`fonts/inter/` — Regular and SemiBold), and ships four Noto
fallback faces (`fonts/noto/` — Sans, Symbols, Symbols 2, Math) so arrows, math, and symbol glyphs render instead of
tofu. Both are SIL OFL 1.1 ([Inter](fonts/inter/OFL.txt), [Noto](fonts/noto/OFL.txt)), which permits embedding and
redistribution. Scenes keep egui's own faces, which have emoji in one colour. CJK and colour emoji aren't bundled (each
is multi-megabyte); a catalog that needs them adds its own font in the host `setup` closure. A colour emoji font goes
right before egui's `NotoEmoji-Regular` in a family's list, and needs epaint's `color_fonts` feature, or its emoji are
blank.

[`inventory`]: https://docs.rs/inventory
