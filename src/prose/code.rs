//! Code in prose: inline code, and a fenced block on its band.

use std::sync::Arc;

use markdown::mdast;

use crate::diagnostic::Code;

use super::kept::{Kept, kept};
use super::look::{Look, Set, baseline, one_line};
use super::{CODE_INSET, CODE_PADDING, CODE_SIZE, TAG_PADDING, TAG_SIZE, follow, scale};

/// Inline code, on the baseline of the copy it sits in.
///
/// Placed by hand for that: a row sets its widgets by their boxes, top,
/// middle or bottom, and a smaller monospace face in a box of its own
/// then stands off the line the copy is on.
///
/// The row is given the room, and a label is set in it where the baseline
/// puts it, so the code is selected with the text either side of it.
/// Code that is a link keeps its fill, takes the link's colour and opens on a click.
pub(super) fn code_piece(ui: &mut egui::Ui, text: &str, set: Set<'_>) -> egui::Response {
    let mut rich = set.rich(ui, text);
    if set.link.is_some() {
        rich = rich.color(ui.visuals().hyperlink_color);
    }
    let code = one_line(ui, rich);
    // A letter of the copy around it: the height
    // of its line, and where its baseline falls.
    let copy = one_line(ui, Set { code: false, ..set }.rich(ui, "x"));
    let inset = f32::from(CODE_INSET);
    let size = egui::vec2(code.size().x + 2.0 * inset, copy.size().y);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let lift = match (baseline(&copy), baseline(&code)) {
        (Some(of_copy), Some(of_code)) => of_copy - of_code,
        _ => 0.0,
    };
    let at = egui::pos2(rect.left() + inset, rect.top() + lift);
    let lettered = egui::Rect::from_min_size(at, code.size());
    ui.painter().rect_filled(
        lettered.expand2(egui::vec2(inset, 1.0)),
        4.0,
        Look::of(ui).code_fill,
    );
    let place = egui::UiBuilder::new()
        .max_rect(lettered)
        .layout(egui::Layout::top_down(egui::Align::Min));
    let mut label = egui::Label::new(code).wrap_mode(egui::TextWrapMode::Extend);
    if set.link.is_some() {
        label = label.sense(egui::Sense::click());
    }
    let code = ui.new_child(place).add(label);
    match set.link {
        Some(url) => {
            follow(ui, &code, url);
            code.on_hover_cursor(egui::CursorIcon::PointingHand)
        }
        None => code,
    }
}

/// A fence's surfaces, their turn to be painted taken before what goes over them:
/// the band under its lines, and over that the strip under its tag.
/// Each is as tall as what it lies under turns out to be.
pub(super) struct Under {
    band: egui::layers::ShapeIdx,
    strip: egui::layers::ShapeIdx,
}

impl Under {
    pub(super) fn reserve(ui: &egui::Ui) -> Self {
        let band = ui.painter().add(egui::Shape::Noop);
        let strip = ui.painter().add(egui::Shape::Noop);
        Self { band, strip }
    }
}

/// A fenced block: monospace on a band of its own across `bleed`,
/// its lines starting where the prose around it does,
/// scrolled sideways when it is wider than its block,
/// and coloured when the fence names a language the shell highlights.
pub(super) fn code_block(
    ui: &mut egui::Ui,
    id: egui::Id,
    code: &mdast::Code,
    bleed: egui::Rangef,
    Under { band, strip }: Under,
) {
    let fill = ui.visuals().extreme_bg_color;
    let lines = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(tag) = code.lang.as_deref().filter(|tag| !tag.is_empty()) {
            let top = ui.cursor().top();
            ui.add_space(TAG_PADDING);
            let tag = egui::RichText::new(tag)
                .monospace()
                .size(TAG_SIZE * scale(ui))
                .color(ui.visuals().weak_text_color());
            ui.add(egui::Label::new(tag).selectable(false));
            ui.add_space(TAG_PADDING);
            let across = egui::Rect::from_x_y_ranges(bleed, top..=ui.cursor().top());
            ui.painter().set(
                strip,
                egui::Shape::rect_filled(across, 0.0, Look::of(ui).tag_fill),
            );
        }
        ui.add_space(f32::from(CODE_PADDING));
        egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
            let language = code.lang.as_deref().unwrap_or_default();
            let size = CODE_SIZE * scale(ui);
            let shelf = Kept::of(ui.ctx());
            let look = Look::of(ui);
            let key = egui::util::hash((language, &code.value, size.to_bits(), look.dark));
            let job = kept(&shelf.fences, key, || {
                let job = fence_job(language, &code.value, size, look);
                (Arc::new(job), code.value.len())
            });
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        });
        ui.add_space(f32::from(CODE_PADDING));
    });
    let across = egui::Rect::from_x_y_ranges(bleed, lines.response.rect.y_range());
    ui.painter()
        .set(band, egui::Shape::rect_filled(across, 0.0, fill));
}

/// A fence's text laid out in its colours:
/// reading its tokens is a parse of the whole block.
fn fence_job(language: &str, text: &str, size: f32, look: &Look) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut set = |run: &str, color| {
        if !run.is_empty() {
            let font_id = egui::FontId::monospace(size);
            let format = egui::TextFormat {
                font_id,
                color,
                ..Default::default()
            };
            job.append(run, 0.0, format);
        }
    };
    let plain = look.code_text;
    let Some(tokens) = Code::in_language(&grammar(language), text) else {
        set(text, plain);
        return job;
    };
    for (at, (line, tokens)) in tokens.lines().enumerate() {
        if at > 0 {
            set("\n", plain);
        }
        let mut plain_from = 0;
        for (range, kind) in tokens {
            set(&line[plain_from..range.start], plain);
            set(&line[range.clone()], look.token(*kind));
            plain_from = range.end;
        }
        set(&line[plain_from..], plain);
    }
    job
}

/// The grammar a fence's tag asks for, as arborium names it:
/// what comes before a comma, as rustdoc's `rust,ignore` has one, in either case.
fn grammar(language: &str) -> String {
    let named = language.split(',').next().unwrap_or_default();
    match named.to_ascii_lowercase().as_str() {
        "rs" => "rust".to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::{Harness, kittest::Queryable as _};
    use indoc::indoc;

    use super::*;
    use crate::diagnostic::Kind;
    use crate::prose::testing::{bands, copied_by_a_drag, drawn};
    use crate::prose::{mark_root, show};

    /// What a fence in `language` lays out: its text, and each run's text with its colour.
    fn fence(language: &str, text: &str) -> (String, Vec<(String, egui::Color32)>) {
        let job = fence_job(language, text, CODE_SIZE, &Look::DARK);
        let runs = job.sections.iter().map(|section| {
            let run = job.text[section.byte_range.start.0..section.byte_range.end.0].to_owned();
            (run, section.format.color)
        });
        (job.text.clone(), runs.collect())
    }

    #[test]
    fn a_fence_is_coloured_as_the_report_colours_its_language() {
        let source = indoc! {r#"
            // twice
            let doubled = "two";

            fn main() {}"#};
        for language in ["rust", "rs", "Rust", "rust,ignore"] {
            let (text, runs) = fence(language, source);
            assert_eq!(text, source, "a `{language}` fence keeps its text");
            for (run, kind) in [
                ("let", Kind::Keyword),
                ("\"two\"", Kind::String),
                ("// twice", Kind::Comment),
            ] {
                assert!(
                    runs.contains(&(run.to_owned(), Look::DARK.token(kind))),
                    "`{run}` in a `{language}` fence is coloured as {kind:?}: {runs:?}",
                );
            }
        }

        let (text, runs) = fence("json", r#"{"padding": 16}"#);
        assert_eq!(text, r#"{"padding": 16}"#);
        assert!(
            runs.iter()
                .any(|(_, colour)| *colour != Look::DARK.code_text),
            "a `json` fence is coloured: {runs:?}",
        );
    }

    #[test]
    fn a_fence_is_headed_by_its_tag_as_written_and_one_without_has_no_header() {
        let harness = drawn(indoc! {"
            ```rs
            let tagged = 1;
            ```

            ```
            untagged
            ```
        "});
        let tag = harness.get_by_label("rs").rect();
        let code = harness.get_by_label_contains("let tagged").rect();
        assert!(
            tag.bottom() <= code.top() && (tag.left() - code.left()).abs() < 0.5,
            "the tag over the fence's lines, on their left edge: {tag:?} {code:?}"
        );
        let labels = harness.query_all_by_role(egui::accesskit::Role::Label);
        assert_eq!(labels.count(), 3, "a tag and two fences, and nothing else");
    }

    const LONG_FENCE: &str = indoc! {"
        ```text
        a line of code a good deal longer than the block it is drawn in, so that it scrolls
        ```
    "};

    #[test]
    fn a_fences_band_runs_across_the_pane_from_a_scenes_own_column() {
        let pane = std::cell::Cell::new(egui::Rangef::NOTHING);
        let mut harness = Harness::new_ui(|ui| {
            egui::Frame::new().inner_margin(24).show(ui, |ui| {
                mark_root(ui);
                pane.set(ui.clip_rect().x_range());
                show(ui, egui::Id::unique("prose"), LONG_FENCE);
            });
        });
        harness.run_steps(3);
        let code = harness.get_by_label_contains("a line of code").rect();
        assert_eq!(bands(&harness), [pane.get()], "one band, the pane's width");
        assert!(
            pane.get().min + 23.5 < code.left(),
            "its lines keep the column's margin: {code:?} in {:?}",
            pane.get()
        );
    }

    #[test]
    fn a_fences_band_in_a_flow_block_keeps_to_the_block() {
        let blocks = std::cell::RefCell::new(Vec::new());
        let mut harness = Harness::new_ui(|ui| {
            mark_root(ui);
            let mut knobs = Vec::new();
            let mut ctx = crate::SceneCtx::new(&mut knobs, None, None);
            blocks.borrow_mut().clear();
            ctx.flow(
                ui,
                [200.0, 240.0],
                |width| *width,
                |ctx, ui, _| {
                    let given = ui.max_rect().x_range();
                    ctx.prose(ui, LONG_FENCE);
                    blocks.borrow_mut().push((given, ui.min_rect().x_range()));
                },
            );
        });
        harness.run_steps(3);
        let blocks = blocks.borrow();
        let (given, taken): (Vec<_>, Vec<_>) = blocks.iter().copied().unzip();
        assert_eq!(
            (given[0].span(), given[1].span()),
            (200.0, 240.0),
            "each block as wide as it was asked to be"
        );
        assert_eq!(bands(&harness), given, "each band across its own block");
        assert_eq!(
            taken, given,
            "and a line longer than the block scrolls in it, widening nothing"
        );
        assert!(
            given[0].max <= given[1].min,
            "side by side, so neither band runs under the other: {given:?}"
        );
    }

    #[test]
    fn a_fences_band_in_a_row_that_wraps_is_as_wide_as_the_row() {
        let row = std::cell::Cell::new(egui::Rangef::NOTHING);
        let mut harness = Harness::new_ui(|ui| {
            egui::Frame::new().inner_margin(24).show(ui, |ui| {
                mark_root(ui);
                ui.horizontal_wrapped(|ui| {
                    row.set(ui.max_rect().x_range());
                    ui.label("before");
                    show(ui, egui::Id::unique("prose"), LONG_FENCE);
                });
            });
        });
        harness.run_steps(3);
        let (before, code) = (
            harness.get_by_label("before").rect(),
            harness.get_by_label_contains("a line of code").rect(),
        );
        assert_eq!(bands(&harness), [row.get()], "one band, the row's width");
        assert!(
            before.bottom() <= code.top() && (code.left() - before.left()).abs() < 0.5,
            "under what came before it, from the row's left: {before:?} {code:?}"
        );
    }

    #[test]
    fn inline_code_is_selected_with_the_text_either_side_of_it() {
        let mut harness = drawn("Set `mask_opacity` lower.");
        let copied = copied_by_a_drag(&mut harness, "Set", "lower");
        assert_eq!(copied, ["Set mask_opacity lower."]);
    }

    #[test]
    fn a_fence_in_a_language_not_built_in_is_set_plain() {
        for language in ["", "text", "klingon"] {
            let source = indoc! {"
                let doubled = 2;
                  indented"};
            let (text, runs) = fence(language, source);
            assert_eq!(text, source);
            assert!(
                runs.iter()
                    .all(|(_, colour)| *colour == Look::DARK.code_text),
                "a `{language}` fence has one colour: {runs:?}",
            );
        }
    }
}
