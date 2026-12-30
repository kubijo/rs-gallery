# Working on gallery

The flake's dev shell has the toolchain and every tool the recipes use: `nix develop`, or direnv. Run the recipes inside
it: outside, most of them start it anew each time. A bare `just` lists the modules, and `just dev`, `just demo` and
`just release` their recipes.

The Python tools in `tools/`, `gallery-demo` among them, are built into the shell from the files git tracks: after
editing one, enter the shell again, or run `direnv reload`. The shell also links their environment into `.tmp/venvs/`,
where Zed's basedpyright finds their libraries.

What is planned is in [`TODO.md`](TODO.md).

## Checks

```bash
just dev::validate
```

It formats, and fails if that changed a file, lints, runs clippy three ways, the Python tools' tests, the doctests and
the crates' tests under coverage, then the demo's plays through a real scenes dylib and its recordings and composables
on both backends. Some of those plays are meant to fail and show as failures on the way; the last line says whether the
run passed. The coverage report lands in `.tmp/coverage/`.

The tests compare renders against the images in `tests/snapshots/`, drawn by the Mesa software renderer the flake pins.
`gallery-test` is the test run on that renderer, and takes nextest's arguments. A plain `cargo nextest run` draws on the
machine's own GPU where its drivers load, and those images then differ. `just dev::snapshots` takes the current renders
as the references; look at them first.

The Rust examples in the README, the guides and the API docs are doctests, so write each one complete, its imports
included. A new guide goes in `src/guides.rs`.

`just dev::format` formats alone, `just dev::docs` builds the API docs, `just dev::audit` checks advisories and licences
against [`deny.toml`](../deny.toml), which excepts only zbus 5 and its crates, pinned by egui's accessibility, and
`just dev::outdated` reports dependency updates against `outdated.toml`.

CI runs all of this on Linux. What `--hot` watches differs on macOS, so its tests also run there, in a workflow of their
own that starts only when that code or a dependency changes.

## Demos

`just demo::wgpu` and `just demo::femtovg` scaffold the template into `.tmp/demo-wgpu/` and `.tmp/demo-femtovg/` and run
it against this checkout, passing their arguments on: `just demo::wgpu --hot --scene keyboard`. Edit the scaffold's
scenes there, not the template's; running the recipe again scaffolds afresh.

Outside NixOS, a program built in the dev shell can't load the machine's graphics drivers. These demos and
`just dev::profile` therefore run with the folder those are in at the end of `LD_LIBRARY_PATH`. `just demo::with-kotlin`
goes without, and says so, if the machine's glibc is newer than Nix's: its JVM might not start. `just dev::upgrade-nix`
may bring a newer one.

`just demo::plays`, `just demo::recordings` and `just demo::embeds` are the runs `validate` ends with, each a check in
`tools/src/gallery_check/`. They scaffold into `.tmp/demo-check-*`, so they leave a demo you are running alone. The
recordings are the studio tour and the tour of [`checks.scene.rs`](../template/checks.scene.rs), each in every format.

`just demo::shell-scenes` browses gallery's own chrome, every state of what it draws around a scene. The shell scenes
and the components they draw reload as you edit them; the window around them, its header, sidebar and Controls panel
included, is the host's and needs a restart. The chrome's building blocks are in `src/chrome.rs`, its look in
`src/theme.rs`.

Two recipes render the shell to look at, without opening a window: `just dev::showcase [SCALE]` draws the window
mid-play into `.tmp/evidence/`, and `just dev::shell-scene [PATTERN]` the scenes whose keys match into
`.tmp/evidence/shell/`: the shell's own by default, the template's with a pattern such as `scaffold_scenes::tasks`.

## The Kotlin side

`kotlin/runtime/` is what draws [composables](kotlin.md) and `kotlin/gallery.gradle.kts` the script that compiles it
into a catalog's module. Neither is built on its own: `scripts/compose/ui/` is the demo's module, and
`just demo::with-kotlin` opens its scenes beside a few of the template's, and leaves Gradle's daemon running for ten
minutes. `just demo::embeds`, a check that the list of recipes leaves out, draws them headlessly on both renderers, runs
the runtime's own tests, and edits a composable to see it reload. `just demo::embeds reload` does only the last, and
`with-kotlin`, `with-kotlin-wgpu` and `kotlin-tests` the others. The dev shell has the JDK and Gradle for it. What
Gradle downloads is kept in `.tmp/gradle/`, unless `GRADLE_USER_HOME` is set.

`src/kotlin.rs` is gallery's half, built only with the `kotlin` feature: without it `src/kotlin/absent.rs` is in its
place. `gallery-test` runs with the feature, and clippy both with and without it.

After changing a message in `src/kotlin/wire.rs`, run `just dev::wire`; the lint fails until its Kotlin half matches.

## Profiling

```bash
just dev::profile orbit before
```

That records 600 frames of the scene under samply into `.tmp/reports/before/`, and prints how to view and analyse it:
`gallery-perf analyze` splits the samples by crate and by function. The frame count is fixed so that two reports
compare. samply needs `kernel.perf_event_paranoid` at 1 or lower, and the recipe says how to set it if it isn't.

## Cutting a release

Write the notes under `## [Unreleased]` in [`CHANGELOG.md`](../CHANGELOG.md) as the work lands, then, from a clean
`main`:

```bash
just release::tag minor # or major, or patch
```

It bumps `[workspace.package] version` — the one place a version is written, inherited by all three crates — dates the
`## [Unreleased]` heading to it, refreshes the lockfile, and prints what it is about to do before asking. On yes it
re-reads its own edits (`just release::check v<version>`), runs `just dev::validate`, `dev::audit` and `dev::outdated`,
then commits and tags `v<version>`. Pushing is yours: `git push --follow-tags`.

CI runs the same `release::check` on a tag push, along with the rest of the gate, so what is released is what passed.
