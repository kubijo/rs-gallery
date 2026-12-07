# Working on gallery

The flake's dev shell has the toolchain and every tool the recipes use: `nix develop`, or direnv. Run the recipes inside
it: outside, the demos and the profiler stop for want of their tools, and so does `just dev::validate` once it reaches
its demos. A bare `just` lists the modules, and `just dev`, `just demo` and `just release` their recipes.

What is planned is in [`TODO.md`](TODO.md).

## Checks

```bash
just dev::validate
```

It formats, and fails if that changed a file, lints, runs clippy three ways, the Python tools' tests and the crates'
tests under coverage, then the demo's plays through a real scenes dylib and its recordings on both backends. Some of
those plays are meant to fail and show as failures on the way; the last line says whether the run passed. The coverage
report lands in `.tmp/coverage/`.

The tests compare renders against the images in `tests/snapshots/`, drawn by the Mesa software renderer the flake pins.
`gallery-test` is the test run on that renderer, and takes nextest's arguments. A plain `cargo nextest run` draws on the
machine's own GPU, and those images then differ. `just dev::snapshots` takes the current renders as the references; look
at them first.

`just dev::format` formats alone, `just dev::docs` builds the API docs, `just dev::audit` checks advisories and licences
against [`deny.toml`](../deny.toml), which excepts only the unmaintained crates egui 0.36's accessibility pins, and
`just dev::outdated` reports dependency updates against `outdated.toml`.

## Demos

`just demo::wgpu` and `just demo::femtovg` scaffold the template into `.tmp/demo-wgpu/` and `.tmp/demo-femtovg/` and run
it against this checkout, passing their arguments on: `just demo::wgpu --hot --scene keyboard`. Edit the scaffold's
scenes there, not the template's; running the recipe again scaffolds afresh. `just demo::plays` and
`just demo::recordings` are the two runs `validate` ends with; the recordings are the studio tour and the tour of
[`checks.scene.rs`](../template/checks.scene.rs), each in every format. `just demo::shell-scenes` browses gallery's own
chrome, every state of what it draws around a scene. The shell scenes and the components they draw reload as you edit
them; the window around them, its header, sidebar and Controls panel included, is the host's and needs a restart. The
chrome's building blocks are in `src/chrome.rs`, its look in `src/theme.rs`.

Two recipes render the shell to look at, without opening a window: `just dev::showcase [SCALE]` draws the window
mid-play into `.tmp/evidence/`, and `just dev::shell-scene [PATTERN]` the scenes whose keys match into
`.tmp/evidence/shell/`: the shell's own by default, the template's with a pattern such as `scaffold_scenes::tasks`.

## Profiling

```bash
just dev::profile orbit before
```

That records 600 frames of the scene under samply into `.tmp/reports/before/`, and prints how to view and analyse it:
`gallery-perf analyze` splits the samples by crate and by function. The frame count is fixed so that two reports
compare. samply needs `kernel.perf_event_paranoid` at 1 or lower, and the recipe says how to set it.

## Cutting a release

Write the notes under `## [Unreleased]` in [`CHANGELOG.md`](../CHANGELOG.md) as the work lands, then, from a clean
`main`:

```bash
just release::tag minor # or major, or patch
```

It bumps `[workspace.package] version` — the one place a version is written, inherited by all three crates — dates the
`## [Unreleased]` heading to it, refreshes the lockfile, and prints what it is about to do before asking. On yes it
re-reads its own edits (`just release::check v<version>`), runs `just dev::validate`, then commits and tags
`v<version>`. Pushing is yours: `git push --follow-tags`.

CI runs the same `release::check` on a tag push, along with the rest of the gate, so what is released is what passed.
