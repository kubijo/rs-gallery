//! Stages of unlike sizes in a row that wraps.
//!
//! `ctx.flow` packs each block by its own width, where `ctx.matrix_with`
//! gives every cell the widest one's column.
//!
//! A row wraps on widths known before it is laid out, so each stage's
//! comes from its spec: `outer_size` is its content and its padding.
//! Narrow the window and the row breaks where the next block no longer fits.

use gallery::prelude::*;

scene_meta! { title: "Layout / Flow" }

/// A stage with its name on it, as the row lays it out.
struct Frame {
    name: &'static str,
    size: egui::Vec2,
    stage: StageSpec,
}

impl Frame {
    fn new(name: &'static str, width: f32, height: f32) -> Self {
        let size = egui::vec2(width, height);
        Self {
            name,
            size,
            stage: Stage::Fixed(size).into(),
        }
    }

    /// With no checkerboard around the content,
    /// so its block is the content's own width.
    fn flush(mut self) -> Self {
        self.stage = self.stage.padding(0);
        self
    }

    fn round(mut self) -> Self {
        self.stage = self.stage.mask(Mask::Circle);
        self
    }
}

#[scene(default)]
fn mixed_widths(ctx: &mut SceneCtx, ui: &mut Ui) {
    let tint = ctx
        .color("face", egui::Color32::from_rgb(0x6C, 0x9C, 0xD8))
        .get();

    ctx.prose(
        ui,
        "
        Each block is as wide as its own stage, and none takes the banner's width.
        A flush stage reserves its content's width alone, a padded one its checkerboard's too.
        ",
    );
    let frames = [
        Frame::new("Banner", 360.0, 60.0),
        Frame::new("Tile", 120.0, 120.0),
        Frame::new("Round", 120.0, 120.0).flush().round(),
        Frame::new("Panel", 240.0, 160.0),
        Frame::new("Flush", 120.0, 160.0).flush(),
    ];
    ctx.flow(
        ui,
        frames,
        |frame| frame.stage.outer_size(frame.size).x,
        |ctx, ui, frame| {
            ctx.stage(ui, frame.stage, |ui| {
                let (rect, _) = ui.allocate_exact_size(frame.size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, tint);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    frame.name,
                    egui::FontId::proportional(14.0),
                    egui::Color32::BLACK,
                );
            });
        },
    );
}
