//! Composables of `ui/catalog`, staged
//! from Rust, and plays that drive them.
//! Those that share a concern are in the files beside this one.

use gallery::prelude::*;

scene_meta! { title: "Kotlin" }

#[scene]
fn setting(ctx: &mut SceneCtx, ui: &mut Ui) {
    let on = ctx.toggle("on", false);
    let args = args! { title: "Wi-Fi", on: on.get() };
    let shown = ctx.compose_stage(ui, Stage::Fit, "setting", args);
    if let Some(changed) = shown.event("onChange") {
        on.set(changed);
    }
    ui.label(if on.get() { "it is on" } else { "it is off" });
}

#[scene]
fn text(ctx: &mut SceneCtx, ui: &mut Ui) {
    let _ = ctx.compose_stage(ui, Stage::Fit, "text", args! {});
    let _ = ctx.compose_stage(ui, Stage::Fit, "text", args! { width: 160 });
}

/// Opens in the browser when you click it, and not when a play does.
#[scene]
fn link(ctx: &mut SceneCtx, ui: &mut Ui) {
    let _ = ctx.compose_stage(ui, Stage::Fit, "link", args! {});
}

/// Taller than its stage, so it scrolls inside it.
#[scene]
fn list(ctx: &mut SceneCtx, ui: &mut Ui) {
    let count = ctx.slider("rows", 40.0, 1.0, 200.0, 1.0).get() as i32;
    let shown = ctx.compose_stage(ui, (260, 220), "list", args! { count: count });
    for (row, half) in shown.events::<(i32, f32)>("onRow") {
        action(format!("row {row}, half of it {half}"));
    }
}

#[play(setting)]
fn a_knob_goes_round_through_kotlin(p: &mut Play) -> PlayResult {
    p.click("setting")?;
    p.expect("it is on").to_exist()?;
    p.expect("Wi-Fi").to_be_checked()?;
    p.click("Wi-Fi")?;
    p.expect("it is off").to_exist()
}

/// The JVM has no desktop to open a link on, and throws if asked.
#[play(link)]
fn a_click_on_a_link_breaks_nothing(p: &mut Play) -> PlayResult {
    p.click("rs-gallery")?;
    p.idle(5)
}

/// To its end, as how far Compose goes for a notch
/// depends on the platform.
#[play(list)]
fn a_list_scrolls_under_the_pointer(p: &mut Play) -> PlayResult {
    p.scroll("list", [0.0, -20_000.0])?;
    p.idle(30)?;
    p.click("list")?;
    p.expect_action("row 37, half of it 18.5")
}
