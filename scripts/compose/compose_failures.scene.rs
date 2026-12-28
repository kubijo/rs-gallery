//! What a stage and a play say of a composable that fails.
//!
//! A scene or play whose comment starts `Fails:`
//! is meant to: `just demo::embeds` counts on it.

use gallery::prelude::*;

scene_meta! { title: "Kotlin / Failures" }

/// Fails: it throws when first composed.
#[scene]
fn throws_first(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        This composable throws as soon as it is composed.

        **Its stage shows the exception, and the rest of the scene is there.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "throws-first", args! {});
    ui.label("the rest of the scene goes on");
}

#[scene]
fn throws_later(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Press the button, and the composable throws.

        **The exception takes the button's place.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "throws-later", args! {});
}

#[scene]
fn throws_drawing(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Press the square, and the composable throws with half of itself drawn.

        **The exception takes the square's place.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "throws-drawing", args! {});
}

/// Fails: the composable takes a `Boolean`.
#[scene]
fn wrong_argument(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        The composable takes a `Boolean`, and gets a `String`.

        **The stage says which argument is wrong, and its right type.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "bar", args! { wide: "very" });
}

/// Fails: what a recomposition threw ends its play.
#[play(throws_later)]
fn a_press_breaks_it(p: &mut Play) -> PlayResult {
    p.click("throws-later")?;
    p.idle(5)
}

/// Fails: what was thrown while drawing ends its play too.
#[play(throws_drawing)]
fn a_press_breaks_its_drawing(p: &mut Play) -> PlayResult {
    p.click("throws-drawing")?;
    p.idle(5)
}
