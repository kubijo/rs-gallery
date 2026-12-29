//! A button whose arguments come from knobs,
//! and whose callback writes one.

use gallery::prelude::*;

scene_meta! { title: "Kotlin / Button" }

const DENSITIES: [&str; 2] = ["Cozy", "Roomy"];
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x2F, 0x6F, 0xDE);

#[scene]
fn knobs(ctx: &mut SceneCtx, ui: &mut Ui) {
    let label = ctx.text("label", "Save").get();
    let accent = ctx.color("accent", ACCENT).get();
    let enabled = ctx.toggle("enabled", true).get();
    let density = ctx.select("density", &DENSITIES, 0).get();
    let presses = ctx.slider("presses", 0.0, 0.0, 10.0, 1.0);

    let args =
        args! { label: label, accent: accent, enabled: enabled, density: DENSITIES[density] };
    let shown = ctx.compose_stage(ui, Stage::Fit, "primary-button", args);
    if shown.called("onClick") {
        action("pressed");
        presses.set(presses.get() + 1.0);
    }
    ui.label(format!("pressed {}×", presses.get()));
}

#[scene]
fn defaults(ctx: &mut SceneCtx, ui: &mut Ui) {
    let args = args! { label: "By default", accent: ACCENT };
    let _ = ctx.compose_stage(ui, Stage::Fit, "primary-button", args);
}

#[play(knobs)]
fn a_callback_writes_a_knob(p: &mut Play) -> PlayResult {
    p.click("primary-button")?;
    p.expect_action("pressed")?;
    p.click("primary-button")?;
    p.expect("pressed 2×").to_exist()
}

#[play(knobs)]
fn a_disabled_button_is_not_pressed(p: &mut Play) -> PlayResult {
    p.set_knob("enabled", false);
    p.expect("Save").to_be_disabled()?;
    p.click("Save")?;
    p.idle(5)?;
    p.expect("pressed 0×").to_exist()
}
