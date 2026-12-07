//! What the shell does around the canvas, as a scene's size calls for it.

use gallery::prelude::*;

use super::shell_stage;

scene_meta! { title: "Shell / Canvas" }

/// A scene as wide as its knob says, to see "Fit width" over the canvas:
/// offered while it overflows, and gone once it fits.
/// At the knob's widest, wider than any monitor, it stays after a click.
#[scene(default)]
fn overflow(ctx: &mut SceneCtx, ui: &mut Ui) {
    let width = ctx.slider("width", 1600.0, 200.0, 4000.0, 10.0).get();
    shell_stage(ctx, ui, egui::vec2(width, 120.0), |ui| {
        let band = ui.max_rect();
        ui.painter()
            .rect_filled(band, 0.0, crate::theme::surface::SUNKEN);
        ui.painter().text(
            band.center(),
            egui::Align2::CENTER_CENTER,
            format!("{width:.0} pt wide"),
            egui::FontId::proportional(18.0),
            crate::theme::text::NORMAL,
        );
    });
}
