//! What every panel is built out of: the header bar it opens with, the caret that folds it, and
//! the rail it folds to.

use gallery::prelude::*;

use super::{panel_stage, shell_stage};

use crate::{
    Caret, caret,
    chrome::{Bar, IconCell, RowFill, RowState, TextCell, row_text, separator},
    collapsed_panel,
    stepped::Stepped,
    theme::{accent, line, size, space, state, surface, text},
    window,
};

scene_meta! { title: "Shell / Chrome" }

/// The bar each panel opens with: a title, a note on what the panel is for,
/// and the panel's controls from its end, parted into groups.
/// Filled, it says something by its colour; flush at its end, a cell there meets the edge.
#[scene(default)]
fn header(ctx: &mut SceneCtx, ui: &mut Ui) {
    let title = ctx.text("title", "Controls").get();
    let note = ctx.text("note", "what the panel is for").get();
    let width = 460.0;
    let tall = size::HEADER + line::DIVIDER_WIDTH;
    shell_stage(ctx, ui, egui::vec2(width, 5.0 * tall), |ui| {
        let mut showing = true;
        Bar::titled(&title).show(ui, |ui| {
            ui.selectable_value(&mut showing, false, "Source");
            ui.selectable_value(&mut showing, true, "Preview");
            separator(ui, line::SEPARATOR);
            _ = ui.button("Clear");
        });
        Bar::titled(&title).flush_end().show(ui, |ui| {
            TextCell::new("Clear").show(ui);
            separator(ui, line::SEPARATOR);
            TextCell::new("Source").show(ui);
            TextCell::new("Preview").selected(true).show(ui);
            separator(ui, line::SEPARATOR);
            TextCell::new("Perf").show(ui);
            TextCell::new("Actions").selected(true).show(ui);
        });
        Bar::titled(&title).note(&note).show(ui, |_| {});
        ICONS.with(|icons| {
            Bar::new().fill(accent::PLAYING).show_leading(ui, |ui| {
                ui.colored_label(text::ON_FILL, "Paused a play");
                separator(ui, line::SEPARATOR_ON_FILL);
                ui.spacing_mut().item_spacing.x = 0.0;
                for (word, icon) in [("Resume", &icons.play), ("Stop", &icons.stop)] {
                    TextCell::new(word)
                        .icon(icon)
                        .on_fill()
                        .inset(space::ITEM)
                        .show(ui);
                }
            });
            Bar::titled(&title).flush_end().show(ui, |ui| {
                TextCell::new("Run")
                    .icon(&icons.play)
                    .accent(accent::RUN)
                    .show(ui);
            });
        });
    });
    ui.label("Too narrow for all it holds, the title gives way to the controls.");
    let long = ctx
        .text("long title", "Interactions · Components / Dial / Mid drag")
        .get();
    shell_stage(ctx, ui, egui::vec2(340.0, tall), |ui| {
        ICONS.with(|icons| {
            Bar::titled(&long)
                .note("runs the scene's plays on the canvas")
                .flush_end()
                .show(ui, |ui| {
                    IconCell::new(&icons.pop_out, "Pop out")
                        .glyph(size::GLYPH)
                        .show(ui);
                    separator(ui, line::SEPARATOR);
                    Stepped {
                        icon: &icons.pace,
                        sets: "Play speed",
                        steps: &["1/8", "1×"],
                        at: 1,
                        reads: "1×",
                        hint: "",
                        held: "",
                        back: None,
                    }
                    .show(ui);
                });
        });
    });
}

/// What folds a panel, pointing the way it goes — each hugs its panel's canvas-facing edge.
#[scene("carets", order = 1)]
fn carets(ctx: &mut SceneCtx, ui: &mut Ui) {
    ui.label("Hover one for the tooltip it carries.");
    ui.add_space(8.0);
    for (at, (dir, hint)) in [
        (Caret::Left, "Collapse scenes (Cmd+Shift+L)"),
        (Caret::Right, "Collapse controls (Cmd+Shift+R)"),
    ]
    .into_iter()
    .enumerate()
    {
        ui.push_id(at, |ui| {
            shell_stage(ctx, ui, egui::vec2(60.0, 26.0), |ui| {
                caret(ui, dir).on_hover_text(hint);
            });
        });
    }
}

/// Where a folded panel goes: a rail down the edge, holding the caret that brings it back.
/// Clicking it opens a panel that is not there in a scene, so it vanishes; the knob puts it back.
#[scene("rail", order = 2)]
fn rail(ctx: &mut SceneCtx, ui: &mut Ui) {
    let mut folded = !ctx.toggle("panel open", false).get();
    shell_stage(ctx, ui, egui::vec2(240.0, 180.0), |ui| {
        collapsed_panel(
            ui,
            "shell-scenes-rail",
            "Scenes",
            true,
            "Show scenes (Cmd+Shift+L)",
            &mut folded,
        );
    });
}

thread_local! {
    static ICONS: crate::Icons = crate::Icons::load();
}

/// Cells with one icon on them, clicked as buttons: square and as tall as their bar or row.
/// The window's own fill the bar they sit in, and close turns red under the pointer;
/// a header's bare until hovered; a play's run cell shown only with its row wanted.
#[scene("icon cells", order = 4)]
fn icon_cells(ctx: &mut SceneCtx, ui: &mut Ui) {
    let wanted = ctx.toggle("run cell wanted", true).get();
    ui.label("Hover one for how it answers the pointer.");
    let tall = size::HEADER + line::DIVIDER_WIDTH;
    shell_stage(ctx, ui, egui::vec2(260.0, 3.0 * tall), |ui| {
        ICONS.with(|icons| {
            Bar::new()
                .fill(surface::TITLE_BAR)
                .flush_end()
                .show(ui, |ui| {
                    for (icon, label, hot) in [
                        (&icons.close, "Close window", accent::DANGER),
                        (&icons.window_maximize, "Maximize window", state::HOVER),
                        (&icons.window_minimize, "Minimize window", state::HOVER),
                    ] {
                        IconCell::new(icon, label)
                            .fill(Some(surface::TITLE_BAR), hot)
                            .ink(text::FAINT, text::NORMAL)
                            .show(ui);
                    }
                });
            Bar::titled("Header").flush_end().show(ui, |ui| {
                IconCell::new(&icons.pop_out, "Pop out")
                    .glyph(size::GLYPH)
                    .show(ui);
            });
            Bar::titled("Row").flush_end().show(ui, |ui| {
                IconCell::new(&icons.play, "Run")
                    .fill(Some(accent::RUN), crate::theme::lit(accent::RUN))
                    .ink(text::ON_FILL, text::ON_FILL)
                    .shown(wanted)
                    .show(ui);
            });
        });
    });
}

/// The window's own title bar: its title, the shell's toolbar, parted from the window's buttons.
/// A title too long for the bar gives way to what the bar holds, down to a stub of it.
#[scene("title bar", order = 5)]
fn title_bar(ctx: &mut SceneCtx, ui: &mut Ui) {
    let title = ctx.text("title", "Gallery · 0.16.0").get();
    let maximized = ctx.toggle("maximized", false).get();
    let chosen = ctx.toggle("type set by the reader", false).get();
    shell_stage(ctx, ui, egui::vec2(560.0, size::TITLE_BAR), |ui| {
        ICONS.with(|icons| {
            let reads = window::Reads {
                scale: if chosen { 1.2 } else { 1.0 },
                chosen,
            };
            window::title_bar_with(ui, &title, maximized, None, icons, |ui| {
                window::type_scale(ui, icons, reads, &crate::prose::SCALES);
            });
        });
    });
}

/// A setting of a few steps, in a bar: its icon, its slider, and what it reads.
/// Set off its default, the reading is a link back to it.
#[scene("stepped", order = 6)]
fn stepped(ctx: &mut SceneCtx, ui: &mut Ui) {
    const STEPS: [&str; 4] = ["1/8", "1/4", "1/2", "1×"];
    let at = ctx.select("stands at", &STEPS, 3).get();
    let enabled = ctx.toggle("enabled", true).get();
    let back = (at != 3).then_some("Full speed");
    shell_stage(
        ctx,
        ui,
        egui::vec2(300.0, size::HEADER + line::DIVIDER_WIDTH),
        |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ICONS.with(|icons| {
                    Bar::new().show(ui, |ui| {
                        Stepped {
                            icon: &icons.pace,
                            sets: "Play speed",
                            steps: &STEPS,
                            at,
                            reads: STEPS[at],
                            hint: "How fast a play runs",
                            held: "Not while a play runs",
                            back,
                        }
                        .show(ui);
                    });
                });
            });
        },
    );
}

/// What opens over the panels, held open:
/// a tooltip, a dropdown's list and a colour's picker.
#[scene("popups", order = 7)]
fn popups(ctx: &mut SceneCtx, ui: &mut Ui) {
    panel_stage(ctx, ui, egui::vec2(620.0, 460.0), |ui| {
        let mut opener = |x: f32, name: &str| {
            let at = ui.max_rect().min + egui::vec2(x, space::ITEM);
            ui.put(
                egui::Rect::from_min_size(at, egui::vec2(90.0, 22.0)),
                egui::Button::new(name),
            )
        };
        let (tooltip, list, picker) = (
            opener(10.0, "Perf"),
            opener(190.0, "regular"),
            opener(300.0, "accent"),
        );
        egui::Tooltip::for_widget(&tooltip).show(|ui| ui.label("Performance window (⌘B)"));
        // The style and both widths
        // are those egui's dropdown and colour button set.
        egui::Popup::menu(&list)
            .open(true)
            .width(list.rect.width())
            .style(egui::style::StyleModifier::default())
            .show(|ui| {
                ui.set_min_width(ui.available_width());
                for (weight, picked) in [("light", false), ("regular", true), ("bold", false)] {
                    _ = ui.selectable_label(picked, weight);
                }
            });
        egui::Popup::menu(&picker).open(true).show(|ui| {
            ui.spacing_mut().slider_width = 275.0;
            let mut colour = accent::SCENE;
            egui::color_picker::color_picker_color32(
                ui,
                &mut colour,
                egui::color_picker::Alpha::BlendOrAdditive,
            );
        });
    });
}

/// A list's rows, painted edge to edge: how each stands is all its fill says,
/// and a name too long for its row is cut short.
#[scene("rows", order = 3)]
fn rows(ctx: &mut SceneCtx, ui: &mut Ui) {
    let long = ctx
        .text("long name", "a name far too long to fit its row")
        .get();
    let rows = [
        (RowState::Rest, "at rest"),
        (RowState::Stripe, "every other row"),
        (RowState::Here, "where a run stands"),
        (RowState::Hovered, "under the pointer"),
        (RowState::Selected, "picked"),
        (RowState::Rest, long.as_str()),
    ];
    let height = size::ROOMY_ROW;
    #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
    let tall = height * rows.len() as f32;
    panel_stage(ctx, ui, egui::vec2(180.0, tall), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (state, name) in rows {
            let (row, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), height),
                egui::Sense::hover(),
            );
            RowFill::reserve(ui).paint(ui, row, state);
            row_text(
                ui,
                name,
                row.x_range().shrink(space::INSET),
                row.center().y,
                egui::TextStyle::Button,
                text::NORMAL,
            );
        }
    });
}
