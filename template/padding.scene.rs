//! What the checkerboard margin around a stage costs,
//! and when to turn it off.
//!
//! Drag `padding` to nothing and watch the right-hand pair.
//! The rectangle barely changes, its own corners having covered
//! the margin all along. The round face changes completely.
//!
//! The margin was the only part of the stage
//! still showing, so it read as a bezel.
//!
//! The last pair is a square render for a round display:
//! a mask shows it as the display would, and `mask opacity`
//! lets what the display cuts off show through.

use gallery::prelude::*;

scene_meta! { title: "Layout / Stage padding" }

/// Big enough that the default margin is a visible ring,
/// small enough that two sit side by side.
const SIDE: f32 = 150.0;

#[scene(default)]
fn round_and_square(ctx: &mut SceneCtx, ui: &mut Ui) {
    let padding = ctx.slider("padding", 0.0, 0.0, 32.0, 1.0).get();
    let tint = ctx
        .color("face", egui::Color32::from_rgb(0x6C, 0x9C, 0xD8))
        .get();
    #[expect(clippy::cast_possible_truncation, reason = "the slider stops at 32")]
    let padding = padding as i8;
    let mask_opacity = ctx.slider("mask opacity", 1.0, 0.0, 1.0, 0.05).get();

    let face = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, SIDE), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), SIDE / 2.0, tint);
    };
    let panel = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, SIDE), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, tint);
    };

    ctx.prose(
        ui,
        &format!(
            "
            ## A round face

            The margin is the whole of what shows around a circle, so it reads as a smaller
            device inside a larger bezel. The badge reports the same size either way:
            the stage is the face, not the face plus a frame.

            Left, the default `{PADDING}`; right, `padding({padding})`.
            "
        ),
    );
    ui.horizontal(|ui| {
        ctx.stage(ui, Stage::Fixed(egui::Vec2::splat(SIDE)), face);
        ctx.stage(
            ui,
            Stage::Fixed(egui::Vec2::splat(SIDE)).padding(padding),
            face,
        );
    });

    ctx.prose(
        ui,
        "
        ## A rectangle, for comparison

        The same two paddings. Its corners reach the stage's edge, so there is little to see.
        ",
    );
    ui.horizontal(|ui| {
        ctx.stage(ui, Stage::Fixed(egui::Vec2::splat(SIDE)), panel);
        ctx.stage(
            ui,
            Stage::Fixed(egui::Vec2::splat(SIDE)).padding(padding),
            panel,
        );
    });

    // What a renderer draws for a round display:
    // the whole square, a label in its corner.
    let render = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, SIDE), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, tint);
        ui.painter().text(
            rect.min + egui::vec2(6.0, 6.0),
            egui::Align2::LEFT_TOP,
            "cut off",
            egui::FontId::proportional(11.0),
            egui::Color32::BLACK,
        );
    };

    ctx.prose(
        ui,
        &format!(
            "
            ## A square render for a round display

            The display shows the circle inscribed in what was rendered. A mask shows the stage
            the same way, and covers the rest less than wholly when a widget drawn where the
            display cuts it off should stay there to be noticed.

            Left, as rendered; right, `mask(Mask::Circle).mask_opacity({mask_opacity})`.
            "
        ),
    );
    let square = Stage::Fixed(egui::Vec2::splat(SIDE)).padding(0);
    ui.horizontal(|ui| {
        ctx.stage(ui, square, render);
        ctx.stage(
            ui,
            square.mask(Mask::Circle).mask_opacity(mask_opacity),
            render,
        );
    });
}
