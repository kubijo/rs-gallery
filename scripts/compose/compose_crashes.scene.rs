//! What becomes of a composable that never returns,
//! and of one that takes its process with it.

use gallery::prelude::*;

scene_meta! { title: "Kotlin / Crashes" }

#[scene]
fn loops(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Press the button, and the composable never returns.

        **After `hang` seconds its stage says where it was stuck.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "loops", args! {});
}

#[scene]
fn deadlocks(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Turn `now` on, and the composable waits for a lock that is never let go,
        which nothing in a JVM can interrupt.

        **The window is opened again with this scene held back.**
        ",
    );
    let now = ctx.toggle("now", false).get();
    let _ = ctx.compose_stage(ui, Stage::Fit, "deadlocks", args! { now: now });
}

#[scene]
fn crashes(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Turn `now` on, and Skia draws into memory it doesn't have.

        **The window is opened again with this scene held back.**
        ",
    );
    let now = ctx.toggle("now", false).get();
    let _ = ctx.compose_stage(ui, Stage::Fit, "crashes", args! { now: now });
}

/// Fails: it says which composable was stuck.
#[play(loops)]
fn a_loop_is_stopped(p: &mut Play) -> PlayResult {
    p.click("loops")?;
    p.idle(5)
}
