//! A stage shown in a shape: `.mask(Mask::Circle)`.
//!
//! A round display shows the circle inscribed
//! in what was rendered for it.
//!
//! These scenes stage one square render, a word in each corner,
//! so what the mask covers is there to be seen.
//!
//! Each render says in its middle which stage
//! it is on, where the mask leaves it to read.

use gallery::prelude::*;

scene_meta! { title: "Layout / Stage mask" }

const SIDE: f32 = 140.0;
const TINT: egui::Color32 = egui::Color32::from_rgb(0x6C, 0x9C, 0xD8);

/// What a renderer draws for a round display:
/// the whole of its box, with something
/// in every corner, and `name` in its middle.
fn render(ui: &mut Ui, size: egui::Vec2, name: &str) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, TINT);
    let small = egui::FontId::proportional(11.0);
    let inset = rect.shrink(3.0);
    for (corner, anchor) in [
        (inset.left_top(), egui::Align2::LEFT_TOP),
        (inset.right_top(), egui::Align2::RIGHT_TOP),
        (inset.left_bottom(), egui::Align2::LEFT_BOTTOM),
        (inset.right_bottom(), egui::Align2::RIGHT_BOTTOM),
    ] {
        painter.text(
            corner,
            anchor,
            "corner",
            small.clone(),
            egui::Color32::BLACK,
        );
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(14.0),
        egui::Color32::BLACK,
    );
}

/// `stages` in a row that wraps, each showing [`render`] at `size` with its name on it.
fn row(ctx: &mut SceneCtx, ui: &mut Ui, size: egui::Vec2, stages: &[(&str, StageSpec)]) {
    ctx.flow(
        ui,
        stages,
        |(_, stage)| stage.outer_size(size).x,
        |ctx, ui, (name, stage)| ctx.stage(ui, *stage, |ui| render(ui, size, name)),
    );
}

#[scene("opacity", order = 0)]
fn opacity(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        How much the mask covers, set with `mask_opacity`. Wholly unless told: less leaves
        what the display cuts off showing through, for a widget drawn there to be noticed.
        ",
    );
    let square = Stage::Fixed(egui::Vec2::splat(SIDE)).padding(0);
    let round = square.mask(Mask::Circle);
    row(
        ctx,
        ui,
        egui::Vec2::splat(SIDE),
        &[
            ("as rendered", square),
            ("mask, 1.0", round),
            ("mask, 0.82", round.mask_opacity(0.82)),
            ("mask, 0.5", round.mask_opacity(0.5)),
            ("mask, 0.0", round.mask_opacity(0.0)),
        ],
    );
}

#[scene("margin", order = 1)]
fn margin(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        The padding is covered with the corners, so the checkerboard never shows around
        a round face: `.padding(0)` only takes away room the stage would keep empty.
        ",
    );
    let round = Stage::Fixed(egui::Vec2::splat(SIDE)).mask(Mask::Circle);
    row(
        ctx,
        ui,
        egui::Vec2::splat(SIDE),
        &[
            ("padding 0", round.padding(0)),
            ("padding 16", round),
            ("padding 32", round.padding(32)),
            ("32, mask 0.5", round.padding(32).mask_opacity(0.5)),
        ],
    );
}

#[scene("oblong", order = 2)]
fn oblong(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "The circle is the one inscribed in the content's box, at its centre.",
    );
    for size in [egui::vec2(260.0, 120.0), egui::vec2(120.0, 200.0)] {
        let stage = Stage::Fixed(size).padding(0);
        row(
            ctx,
            ui,
            size,
            &[
                ("as rendered", stage),
                ("mask, 1.0", stage.mask(Mask::Circle)),
                ("mask, 0.5", stage.mask(Mask::Circle).mask_opacity(0.5)),
            ],
        );
    }
}

#[scene("backdrops", order = 3)]
fn backdrops(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        Content that is see-through: the checkerboard shows inside the circle,
        on either backdrop, and nowhere outside it.
        ",
    );
    let ring = |ui: &mut Ui, name: &str| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(SIDE), egui::Sense::hover());
        let stroke = egui::Stroke::new(6.0, TINT);
        ui.painter()
            .circle_stroke(rect.center(), SIDE / 2.0 - 12.0, stroke);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            name,
            egui::FontId::proportional(14.0),
            TINT,
        );
    };
    let round = Stage::Fixed(egui::Vec2::splat(SIDE))
        .padding(0)
        .mask(Mask::Circle);
    ui.horizontal(|ui| {
        ctx.stage(ui, round.on_dark(), |ui| ring(ui, "on dark"));
        ctx.stage(ui, round.on_light(), |ui| ring(ui, "on light"));
        ctx.stage(ui, round.on_light().mask_opacity(0.5), |ui| {
            ring(ui, "mask, 0.5");
        });
    });
}

/// Four quadrants of four colours, so a corner
/// the mask covers is a colour that goes missing.
fn quadrants(ui: &Ui) -> egui::TextureHandle {
    let id = egui::Id::unique("stage-mask-quadrants");
    if let Some(kept) = ui.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return kept;
    }
    let pixels = [
        [0xD9, 0x3A, 0x3A, 0xFF],
        [0x4C, 0xAF, 0x50, 0xFF],
        [0x3A, 0x6C, 0xD9, 0xFF],
        [0xE0, 0xB0, 0x30, 0xFF],
    ];
    let image = egui::ColorImage::from_rgba_unmultiplied([2, 2], pixels.as_flattened());
    let loaded = ui
        .ctx()
        .load_texture("quadrants", image, egui::TextureOptions::NEAREST);
    ui.data_mut(|data| data.insert_temp(id, loaded.clone()));
    loaded
}

#[scene("texture", order = 4)]
fn texture(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        A texture of the scene's own takes the mask as egui content does:
        here as it is, then masked, then masked at half.

        Under them, a masked stage with nothing to show: the hint gallery
        draws in the image's place is left whole.
        ",
    );
    let texture = quadrants(ui).id();
    let shown = || StageTexture::new(texture, [140_u32, 140]);
    let flush = Stage::Fit.padding(0);
    ui.horizontal(|ui| {
        ctx.texture_stage(ui, flush, shown());
        ctx.texture_stage(ui, flush.mask(Mask::Circle), shown());
        ctx.texture_stage(ui, flush.mask(Mask::Circle).mask_opacity(0.5), shown());
    });
    ctx.texture_stage(
        ui,
        Stage::Fit.mask(Mask::Circle),
        shown().showing([140_u32, 0]),
    );
}
