//! The guides, whose Rust examples run as doctests.

macro_rules! guides {
    ($($name:ident: $path:literal),* $(,)?) => {$(
        #[doc = include_str!($path)]
        mod $name {}
    )*};
}

guides! {
    readme: "../README.md",
    contributing: "../docs/contributing.md",
    custom_rendering: "../docs/custom-rendering.md",
    globals: "../docs/globals.md",
    knobs: "../docs/knobs.md",
    migrating: "../docs/MIGRATING.md",
    plays: "../docs/plays.md",
    recording: "../docs/recording.md",
    rendering: "../docs/rendering.md",
    scenes: "../docs/scenes.md",
    snapshots: "../docs/snapshots.md",
    testing: "../docs/testing.md",
    todo: "../docs/TODO.md",
    window: "../docs/window.md",
}

#[cfg(feature = "kotlin")]
guides! {
    kotlin: "../docs/kotlin.md",
}
