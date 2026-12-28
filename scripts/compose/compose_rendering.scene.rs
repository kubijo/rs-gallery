//! Composables among what egui and the scene draw.

use gallery::{
    eframe::glow::{self, HasContext as _},
    prelude::*,
};

scene_meta! { title: "Kotlin / Rendering" }

#[scene]
fn grey(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Compose draws the middle square, and egui the two beside it.

        **All three are the same grey.**

        Mid-grey is what a mix-up of colour spaces changes most.
        ",
    );
    let own = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(64.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_gray(0x80));
    };
    ui.horizontal(|ui| {
        ctx.stage(ui, Stage::Fit, own);
        let _ = ctx.compose_stage(ui, Stage::Fit, "grey", args! {});
        ctx.stage(ui, Stage::Fit, own);
    });
}

#[scene]
fn between_widgets(ctx: &mut SceneCtx, ui: &mut Ui) {
    let on = ctx.toggle("on", true);
    ctx.prose(
        ui,
        "
        egui draws before, between and after two composables.

        **Its text and checkbox stay sharp, and the grey square is a circle.**

        The checkbox and the switch turn together.
        ",
    );
    ui.heading("Before");
    let _ = ctx.compose_stage(
        ui,
        Stage::Fit,
        "setting",
        args! { title: "Between", on: on.get() },
    );
    let mut checked = on.get();
    if ui.checkbox(&mut checked, "After").changed() {
        on.set(checked);
    }
    let _ = ctx.compose_stage(ui, Stage::Fit.mask(Mask::Circle), "grey", args! {});
    ui.label("After the circle");
}

#[scene("Own GL")]
fn own_gl(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Compose draws the first square, and the scene's own OpenGL the second.

        **The second is blue.** Black would mean Compose left depth writes off.

        Under wgpu there is no OpenGL, and a hint stands in its place.
        ",
    );
    let _ = ctx.compose_stage(ui, Stage::Fit, "grey", args! {});
    ctx.offscreen(ui, [64_u32, 64], |target| {
        let loader = target.gl_loader();
        // SAFETY: gallery's context is current, with the target's
        // framebuffer bound, for as long as this closure runs.
        unsafe {
            let gl = glow::Context::from_loader_function_cstr(|symbol| loader(symbol));
            let writes = gl.get_parameter_bool(glow::DEPTH_WRITEMASK);
            gl.clear_color(0.0, 0.0, f32::from(writes), 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    });
}

#[scene]
fn replaced(ctx: &mut SceneCtx, ui: &mut Ui) {
    let blank = ctx.toggle("blank", false).get();
    ctx.prose(
        ui,
        "
        The `blank` knob swaps the square for a composable that draws nothing.

        **Only the checkerboard is left then.**
        ",
    );
    let embed = if blank { "blank" } else { "grey" };
    let _ = ctx.compose_stage(ui, Stage::Fit, embed, args! {});
}

#[play(grey)]
fn a_colour_is_the_one_asked_for(p: &mut Play) -> PlayResult {
    p.expect(Canvas).to_match_screenshot("all alike")
}

#[play(between_widgets)]
fn egui_draws_on_after_a_composable(p: &mut Play) -> PlayResult {
    p.click("After")?;
    p.expect("After").not().to_be_checked()?;
    p.expect(Canvas).to_match_screenshot("off")
}

#[play(own_gl)]
fn a_scene_draws_its_own_gl_after_a_composable(p: &mut Play) -> PlayResult {
    p.expect(Canvas).to_match_screenshot("own gl")
}

#[play(replaced)]
fn a_composable_shows_nothing_of_the_one_before_it(p: &mut Play) -> PlayResult {
    p.set_knob("blank", true);
    p.idle(2)?;
    p.expect(Canvas).to_match_screenshot("blank")
}
