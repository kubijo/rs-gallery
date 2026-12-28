//! What the prose tests share: text drawn in a harness, and what a frame painted or asked for.

use egui_kittest::{Harness, kittest::Queryable as _};

use super::{BODY_SIZE, MEASURE_IN_EMS, show};

/// A paragraph's measure with no scale set.
pub(super) const MEASURE: f32 = BODY_SIZE * MEASURE_IN_EMS;

/// `text` drawn at the top of an 800-point pane.
pub(super) fn drawn(text: &'static str) -> Harness<'static> {
    let mut harness = Harness::new_ui(move |ui| show(ui, egui::Id::unique("prose"), text));
    harness.run_steps(3);
    harness
}

/// How far across each fence's band was painted in the last frame, in the order drawn.
pub(super) fn bands(harness: &Harness<'_>) -> Vec<egui::Rangef> {
    let fill = harness.ctx.global_style().visuals.extreme_bg_color;
    let painted = harness.output().shapes.iter();
    painted
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(band) if band.fill == fill => Some(band.rect.x_range()),
            _ => None,
        })
        .collect()
}

/// What a drag from the left of the text `from` to the right of the text `to` copies.
pub(super) fn copied_by_a_drag(harness: &mut Harness<'_>, from: &str, to: &str) -> Vec<String> {
    let from = harness.get_by_label_contains(from).rect().left_center();
    let to = harness.get_by_label_contains(to).rect().right_center();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let dragged = [
        egui::Event::PointerMoved(from),
        button(from, true),
        egui::Event::PointerMoved(to),
        button(to, false),
        egui::Event::Copy,
    ];
    let mut copied = Vec::new();
    for event in dragged {
        harness.event(event);
        harness.step();
        for asked in &harness.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = asked {
                copied.push(text.clone());
            }
        }
    }
    copied
}

/// What a click of the pointer at `at` asks the platform to open.
pub(super) fn opened_by_a_click(harness: &mut Harness<'_>, at: egui::Pos2) -> Vec<String> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut opened = Vec::new();
    for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
        harness.event(event);
        harness.step();
        for asked in &harness.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = asked {
                opened.push(open.url.clone());
            }
        }
    }
    opened
}

/// Where each picture, a formula's or an icon's, was painted in the last frame.
pub(super) fn pictures(harness: &Harness<'_>) -> Vec<egui::Rect> {
    let painted = harness.output().shapes.iter();
    painted
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Mesh(picture) if picture.texture_id != egui::TextureId::default() => {
                Some(picture.calc_bounds())
            }
            _ => None,
        })
        .collect()
}

/// The colour each run of text reading `said` was painted in during the last frame.
pub(super) fn colours_of(harness: &Harness<'_>, said: &str) -> Vec<egui::Color32> {
    let mut colours = Vec::new();
    for clipped in &harness.output().shapes {
        if let egui::Shape::Text(text) = &clipped.shape
            && text.galley.text() == said
        {
            let fallback = text.fallback_color;
            colours.extend(text.galley.job.sections.iter().map(
                |section| match section.format.color {
                    egui::Color32::PLACEHOLDER => text.override_text_color.unwrap_or(fallback),
                    colour => text.override_text_color.unwrap_or(colour),
                },
            ));
        }
    }
    colours
}

/// `text` drawn in a block `width` wide: the block's width once drawn, and the harness.
pub(super) fn drawn_in(width: f32, text: &'static str) -> (f32, Harness<'static>) {
    let taken = std::sync::Arc::new(std::sync::Mutex::new(0.0));
    let seen = taken.clone();
    let mut harness = Harness::new_ui(move |ui| {
        let column = egui::Layout::top_down(egui::Align::Min);
        let block = ui.allocate_ui_with_layout(egui::vec2(width, 0.0), column, |ui| {
            show(ui, egui::Id::unique("prose"), text);
        });
        *seen.lock().expect("the width") = block.response.rect.width();
    });
    harness.run_steps(3);
    let taken = *taken.lock().expect("the width");
    (taken, harness)
}
