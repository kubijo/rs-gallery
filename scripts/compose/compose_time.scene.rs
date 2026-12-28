//! Animations and delays, which run on the scene's clock.

use gallery::{matchers::contains_substring, prelude::*};

scene_meta! { title: "Kotlin / Time" }

#[scene]
fn bar(ctx: &mut SceneCtx, ui: &mut Ui) {
    let wide = ctx.toggle("wide", false).get();
    ctx.prose(
        ui,
        "
        The `wide` knob makes the bar grow or shrink, animated by Compose.

        **It reports an action when it comes to rest.**
        ",
    );
    let shown = ctx.compose_stage(ui, Stage::Fit, "bar", args! { wide: wide });
    if shown.called("onRest") {
        action("came to rest");
    }
}

#[scene]
fn spinner(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        An animation without an end: Compose asks egui for each next frame.

        **It keeps turning while the pointer is still.**
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "spinner", args! {});
}

#[scene]
fn later(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        A coroutine waits 400 ms on the scene's clock, then changes the text.

        **The action says how long it took.**
        ",
    );
    let id = ui.make_persistent_id("shown-at");
    let shown = ctx.compose_stage(ui, Stage::Fit, "later", args! { millis: 400_i64 });
    let now = ui.input(|input| input.time);
    let since = ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || now));
    if let Some(millis) = shown.event::<i64>("onShown") {
        action(format!(
            "asked for {millis} ms, got {:.0}",
            (now - since) * 1e3
        ));
    }
}

#[play(bar)]
fn an_animation_comes_to_rest(p: &mut Play) -> PlayResult {
    p.idle(2)?;
    p.set_knob("wide", true);
    p.expect_action("came to rest")
}

#[play(later)]
fn a_delay_runs_on_the_scenes_clock(p: &mut Play) -> PlayResult {
    p.expect_action(contains_substring("asked for 400 ms, got 4"))
}
