use gallery::prelude::*;

use super::shell_stage;

use crate::svg::Icons;

scene_meta! { title: "Shell / Icons" }

thread_local! {
    static ICONS: Icons = Icons::load();
}

/// Every icon at the sizes the shell draws them, and past that: a curve that goes wrong shows up
/// long before it does at twelve points.
#[scene(default)]
fn sizes(ctx: &mut SceneCtx, ui: &mut Ui) {
    let tint = ctx.color("tint", crate::theme::text::FAINT).get();
    ICONS.with(|icons| {
        for (name, icon) in [
            ("folder", &icons.folder),
            ("app", &icons.app),
            ("search", &icons.search),
            ("window-minimize", &icons.window_minimize),
            ("window-maximize", &icons.window_maximize),
            ("window-restore", &icons.window_restore),
            ("close", &icons.close),
            ("play", &icons.play),
            ("pause", &icons.pause),
            ("stop", &icons.stop),
            ("step", &icons.step),
            ("restart", &icons.restart),
            #[cfg(feature = "kotlin")]
            ("reload", &icons.reload),
            ("reset", &icons.reset),
            ("passed", &icons.passed),
            ("failed", &icons.failed),
            ("skipped", &icons.skipped),
            ("running", &icons.running),
            ("type-size", &icons.type_size),
            ("pace", &icons.pace),
            ("pop-out", &icons.pop_out),
            ("bring-back", &icons.bring_back),
            ("source", &icons.source),
            ("preview", &icons.preview),
            ("debug", &icons.debug),
            ("perf", &icons.perf),
            ("actions", &icons.actions),
            ("fit-width", &icons.fit_width),
        ] {
            ui.label(name);
            shell_stage(ctx, ui, egui::vec2(220.0, 44.0), |ui| {
                ui.horizontal_centered(|ui| {
                    for size in [12.0, 16.0, 24.0, 32.0] {
                        icon.show(ui, size, tint);
                        ui.add_space(6.0);
                    }
                });
            });
        }
    });
}

/// The tints the sidebar sorts by: gold for a folder, blue for a scene.
#[scene("tints", order = 1)]
fn tints(ctx: &mut SceneCtx, ui: &mut Ui) {
    ICONS.with(|icons| {
        shell_stage(ctx, ui, egui::vec2(160.0, 40.0), |ui| {
            ui.horizontal_centered(|ui| {
                icons
                    .folder
                    .show(ui, crate::theme::size::GLYPH, crate::theme::accent::FOLDER);
                ui.add_space(10.0);
                icons
                    .app
                    .show(ui, crate::theme::size::GLYPH, crate::theme::accent::SCENE);
            });
        });
    });
}
