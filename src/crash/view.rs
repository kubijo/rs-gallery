//! What the canvas shows in place of a scene that is held back.

use std::fmt::Write as _;

use super::Crash;
use crate::theme::{space, status, text};

/// How to run a scene that was held back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Run {
    /// With the knobs it crashed with.
    Again,
    WithDefaults,
}

/// The report of `crash`, and what is asked for if a button was pressed.
pub(crate) fn render_crash(ui: &mut egui::Ui, crash: &Crash) -> Option<Run> {
    let mut run = None;
    let button = |ui: &mut egui::Ui, label: &str| {
        let button = ui.button(label);
        button.on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(16.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(space::ITEM);
            let title = egui::RichText::new("The window crashed on this scene");
            ui.label(title.heading().color(status::BAD));
            ui.label(format!(
                "It {}, and was opened again with the scene held back.",
                crash.how
            ));
            ui.horizontal(|ui| {
                if button(ui, "Run again").clicked() {
                    run = Some(Run::Again);
                }
                if !crash.up.knobs.is_empty() && button(ui, "Run with its defaults").clicked() {
                    run = Some(Run::WithDefaults);
                }
                if button(ui, "Copy report").clicked() {
                    ui.copy_text(report(crash));
                }
                let log = crash.log.as_ref();
                let log = log.and_then(|log| anstyle_hyperlink::path_to_url(log.as_std_path()));
                if let Some(url) = log
                    && button(ui, "Open the full log").clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            });
            if let Some(why) = &crash.why {
                ui.label(egui::RichText::new(why).monospace().color(status::BAD));
            }
            if let Some(play) = &crash.up.play {
                ui.label(format!("The play `{play}` was running."));
            }
            for (title, controls) in [
                ("The scene's knobs", &crash.up.knobs),
                ("The catalog's globals", &crash.up.globals),
            ] {
                if controls.is_empty() {
                    continue;
                }
                ui.add_space(space::ITEM);
                ui.strong(title);
                let grid = egui::Grid::new(title).num_columns(2).min_row_height(0.0);
                grid.show(ui, |ui| {
                    for control in controls {
                        ui.colored_label(text::FAINT, &control.key);
                        ui.monospace(&control.value);
                        ui.end_row();
                    }
                });
            }
            if let Some(stack) = &crash.stack {
                ui.add_space(space::ITEM);
                ui.strong("In Kotlin, the last call first");
                let stack = egui::RichText::new(stack).monospace();
                ui.add(egui::Label::new(stack).extend());
            }
        });
    });
    run
}

fn report(crash: &Crash) -> String {
    let mut report = format!(
        "gallery {}: while it showed `{}`, the window {}\n",
        env!("CARGO_PKG_VERSION"),
        crash.up.scene,
        crash.how
    );
    let mut line = |line: String| {
        _ = writeln!(report, "{line}");
    };
    if let Some(why) = &crash.why {
        line(why.clone());
    }
    if let Some(play) = &crash.up.play {
        line(format!("play: {play}"));
    }
    for (kind, controls) in [("knob", &crash.up.knobs), ("global", &crash.up.globals)] {
        for control in controls {
            line(format!("{kind}: {} = {}", control.key, control.value));
        }
    }
    if let Some(stack) = &crash.stack {
        line(format!("\n{stack}"));
    }
    if let Some(log) = &crash.log {
        line(format!("\nthe JVM's report: {log}"));
    }
    report
}
