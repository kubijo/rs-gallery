//! A scene's prose: Markdown parsed to an mdast tree,
//! drawn as one block of the document.
//!
//! The parser is the `markdown` crate's; what a node looks like is decided here,
//! so prose reads in the shell's type whatever the staged component is styled as.

mod code;
mod kept;
mod list;
mod look;
mod math;
mod table;
#[cfg(test)]
mod testing;
mod tree;

use std::sync::Arc;

use markdown::mdast::Node;

use self::code::{Under, code_block, code_piece};
use self::kept::{Kept, kept};
use self::list::{items, quoted};
use self::look::{Ink, Set};
use self::math::{math_block, math_piece, overhang};
use self::table::grid;
use self::tree::parse;

const BODY_SIZE: f32 = 13.0;
const CODE_SIZE: f32 = 12.0;
const HEADING_SIZES: [f32; 3] = [19.0, 15.0, 13.0];
const DISPLAY_MATH_SIZE: f32 = 15.0;
/// A formula in a line is set this much over the copy's size:
/// STIX Two Math's lowercase is lower than the shell's Ubuntu's at one size.
const INLINE_MATH_SCALE: f32 = 1.1;
/// A line's height over its type's size.
const LEADING: f32 = 1.428_57;
const CODE_INSET: i8 = 4;

/// A paragraph is at most this many of its type's size wide:
/// about 70 characters, which is where a line stops being easy
/// to find the start of the next from.
const MEASURE_IN_EMS: f32 = 36.0;
const BLOCK_GAP: f32 = 8.0;
/// Room under a block of prose, before the stage it introduces.
const TRAIL: f32 = 6.0;
/// Extra room above a heading that follows something,
/// so it reads with what comes after it.
const HEADING_LEAD: f32 = 6.0;
const LINE_GAP: f32 = 2.0;
const MARKER_WIDTH: f32 = 18.0;
const TASK_ICON: f32 = 15.0;
const QUOTE_INDENT: i8 = 12;
const CODE_PADDING: i8 = 6;
/// A fence's tag, over its lines.
const TAG_SIZE: f32 = 10.0;
const TAG_PADDING: f32 = 2.0;
const CELL_PADDING: egui::Vec2 = egui::vec2(12.0, 6.0);
/// No column is squeezed under this by a wide neighbour.
const COLUMN_FLOOR: f32 = 80.0;

/// Where the shell leaves the reader's type scale for the frame,
/// as a bare `f32`: prose is drawn by the scenes' own copy
/// of this crate when they are hot-reloaded, and a type
/// of this crate's would not be the same type in both.
const SCALE_ID: &str = "gallery-prose-scale";

/// The range a type scale is kept to.
pub(crate) const SCALES: std::ops::RangeInclusive<f32> = 0.8..=1.5;

/// Where the shell leaves which `Ui` is a scene's own column,
/// as the bits of its id: a bare integer for the reason
/// [`SCALE_ID`] holds a bare float.
const ROOT_ID: &str = "gallery-prose-root";

/// Mark `ui` as the column a scene is drawn into,
/// edge to edge of its pane but for a margin.
pub(crate) fn mark_root(ui: &egui::Ui) {
    let root = ui.id().value();
    ui.data_mut(|data| data.insert_temp(egui::Id::new(ROOT_ID), root));
}

fn is_root(ui: &egui::Ui) -> bool {
    let root: Option<u64> = ui.data(|data| data.get_temp(egui::Id::new(ROOT_ID)));
    root == Some(ui.id().value())
}

/// Have prose drawn in `ctx` from here on
/// set its type at `scale` times its size.
pub(crate) fn set_scale(ctx: &egui::Context, scale: f32) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(SCALE_ID), scale));
}

/// What [`set_scale`] last left in `ctx`.
#[cfg(test)]
pub(crate) fn scale_set(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp(egui::Id::new(SCALE_ID)))
}

/// What the type and the room between blocks are
/// multiplied by: what [`set_scale`] left, or 1.
/// A fill's padding and inset stay as they are.
fn scale(ui: &egui::Ui) -> f32 {
    let set: Option<f32> = ui.data(|data| data.get_temp(egui::Id::new(SCALE_ID)));
    set.filter(|scale| SCALES.contains(scale)).unwrap_or(1.0)
}

/// The widest a paragraph runs.
fn measure(ui: &egui::Ui) -> f32 {
    BODY_SIZE * MEASURE_IN_EMS * scale(ui)
}

/// The height of a line of body copy.
fn line(ui: &egui::Ui) -> f32 {
    BODY_SIZE * LEADING * scale(ui)
}

/// Draw `text` as a block of its own: as wide as the row
/// it is in, so that in a row that wraps it ends the one
/// before it and nothing follows it on its own.
pub(crate) fn show(ui: &mut egui::Ui, id: egui::Id, text: &str) {
    let wraps = ui.layout().main_wrap;
    let width = if wraps {
        ui.max_rect().width()
    } else {
        ui.available_width()
    };
    // Across the whole pane from a scene's own column, whose margins are the pane's;
    // anywhere else across what the prose was given, so no band runs under a neighbour.
    let bleed = if is_root(ui) {
        ui.clip_rect().x_range()
    } else if wraps {
        ui.max_rect().x_range()
    } else {
        ui.available_rect_before_wrap().x_range()
    };
    let shelf = Kept::of(ui.ctx());
    let tree = kept(&shelf.trees, egui::util::hash(text), || {
        (parse(text).map(Arc::new), text.len())
    });
    let opens_a_section = tree
        .as_ref()
        .is_some_and(|root| matches!(root.children.first(), Some(Node::Heading(_))));
    let leads = opens_a_section && ui.min_rect().height() > 0.0;
    let column = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(egui::vec2(width, 0.0), column, |ui| {
        ui.set_min_width(width);
        if leads {
            // A heading under a stage keeps the room
            // it has under a paragraph of its own block.
            // In the block, which runs downwards
            // whichever way the row it is in does.
            ui.add_space((BLOCK_GAP + HEADING_LEAD) * scale(ui));
        }
        ui.spacing_mut().item_spacing.y = BLOCK_GAP * scale(ui);
        match tree {
            Some(root) => blocks(ui, id, &root.children, bleed),
            // Markdown with no MDX in it always parses;
            // what did not is shown as written.
            None => {
                ui.label(Set::default().rich(ui, textwrap::dedent(text).trim()));
            }
        }
    });
    if wraps {
        // What follows starts a row under the block,
        // whatever room is left beside its last line.
        ui.end_row();
    } else if ui.layout().is_vertical() {
        ui.add_space(TRAIL * scale(ui));
    }
}

/// `bleed` is how far across a block with a surface of its own runs it.
fn blocks(ui: &mut egui::Ui, id: egui::Id, nodes: &[Node], bleed: egui::Rangef) {
    for (at, node) in nodes.iter().enumerate() {
        if at > 0 && matches!(node, Node::Heading(_)) {
            ui.add_space(HEADING_LEAD * scale(ui));
        }
        block(ui, id.with(at), node, bleed);
    }
}

fn block(ui: &mut egui::Ui, id: egui::Id, node: &Node, bleed: egui::Rangef) {
    match node {
        Node::Heading(heading) => {
            let level = usize::from(heading.depth.clamp(1, 3)) - 1;
            let set = Set {
                strong: true,
                size: Some(HEADING_SIZES[level]),
                ..Set::default()
            };
            run(ui, &heading.children, set, Some(heading.depth));
        }
        Node::Paragraph(paragraph) => run(ui, &paragraph.children, Set::default(), None),
        Node::List(list) => items(ui, id, list, bleed, None),
        Node::Blockquote(quote) => quoted(ui, id, &quote.children, bleed),
        Node::FootnoteDefinition(note) => blocks(ui, id, &note.children, bleed),
        Node::Math(math) => math_block(ui, id, &math.value),
        Node::Code(code) if code.lang.as_deref() == Some("math") => {
            math_block(ui, id, &code.value);
        }
        Node::Code(code) => {
            let under = Under::reserve(ui);
            code_block(ui, id, code, bleed, under);
        }
        Node::Table(table) => {
            // Sideways, for one with more columns than its block has room for at their floors.
            egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                is_a(ui, egui::accesskit::Role::Table);
                grid(ui, table);
            });
        }
        Node::ThematicBreak(_) => {
            ui.scope(|ui| {
                ui.set_max_width(measure(ui).min(ui.available_width()));
                ui.separator();
            });
        }
        // A link's definition draws nothing of its own.
        Node::Definition(_) => {}
        // Whatever has no look here, raw HTML
        // among it, is shown as it was written.
        other => {
            ui.label(Set::default().rich(ui, &other.to_string()));
        }
    }
}

/// Say what `ui` holds to a screen reader, in whose tree each `Ui` is a node.
fn is_a(ui: &egui::Ui, role: egui::accesskit::Role) {
    ui.ctx()
        .accesskit_node_builder(ui.unique_id(), |node| node.set_role(role));
}

/// Inline nodes as one paragraph, wrapped at the measure.
/// To a screen reader it is a heading of the level `heading` gives, or a paragraph.
fn run(ui: &mut egui::Ui, nodes: &[Node], set: Set<'_>, heading: Option<u8>) {
    let size = set.size.unwrap_or(BODY_SIZE);
    // How far its tallest formula reaches past a line, over it or under it.
    // Every line is that much taller twice over, and egui leaves all of it under the copy,
    // so the lines are set that far down: half is then over each line, and half under.
    let past = overhang(ui, nodes, set);
    let drop = Ink::of(ui, size).drop + past;
    let mut lines = ui.available_rect_before_wrap();
    lines.set_width(measure(ui).min(lines.width()));
    // Drawn `drop` lower than the space it takes, so its capitals sit mid-line.
    let lowered = egui::UiBuilder::new().max_rect(lines.translate(egui::vec2(0.0, drop)));
    let mut paragraph = ui.new_child(lowered);
    paragraph.horizontal_wrapped(|ui| {
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(match heading {
                Some(_) => egui::accesskit::Role::Heading,
                None => egui::accesskit::Role::Paragraph,
            });
            if let Some(level) = heading {
                node.set_level(usize::from(level));
            }
        });
        // The lines' own height is all that parts them.
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let lead = 2.0 * past;
        ui.set_row_height(size * LEADING * scale(ui) + lead);
        inline(ui, nodes, Set { lead, ..set });
    });
    let taken = paragraph.min_rect().translate(egui::vec2(0.0, -drop));
    ui.allocate_rect(taken, egui::Sense::hover());
}

fn inline(ui: &mut egui::Ui, nodes: &[Node], set: Set<'_>) {
    for node in nodes {
        match node {
            // A line break in the source is a space in the paragraph.
            Node::Text(text) => piece(ui, &text.value.replace('\n', " "), set),
            Node::InlineCode(code) => piece(ui, &code.value, Set { code: true, ..set }),
            Node::Emphasis(of) => inline(
                ui,
                &of.children,
                Set {
                    italics: true,
                    ..set
                },
            ),
            Node::Strong(of) => inline(
                ui,
                &of.children,
                Set {
                    strong: true,
                    ..set
                },
            ),
            Node::Delete(of) => inline(
                ui,
                &of.children,
                Set {
                    struck: true,
                    ..set
                },
            ),
            Node::Link(link) => inline(
                ui,
                &link.children,
                Set {
                    link: Some(&link.url),
                    ..set
                },
            ),
            Node::Break(_) => ui.end_row(),
            Node::InlineMath(math) => math_piece(ui, &math.value, set),
            Node::Image(image) => piece(ui, &image.alt, set),
            other => piece(ui, &other.to_string(), set),
        }
    }
}

fn piece(ui: &mut egui::Ui, text: &str, set: Set<'_>) {
    match set.link {
        _ if set.code => {
            code_piece(ui, text, set);
        }
        Some(url) => {
            // Said outright: a strong run, or a quote's dimmed one,
            // has a colour of its own, and egui's link gives
            // its colour only to text that has none.
            let linked = set.rich(ui, text).color(ui.visuals().hyperlink_color);
            ui.hyperlink_to(linked, url);
        }
        None => {
            ui.label(set.rich(ui, text));
        }
    }
}

/// Open `url` on the click `on` took, as egui's
/// own link does: in the background on a middle one.
fn follow(ui: &egui::Ui, on: &egui::Response, url: &str) {
    if on.clicked_with_open_in_background() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    } else if on.clicked() {
        ui.ctx().open_url(egui::OpenUrl::same_tab(url));
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::{Harness, kittest::Queryable as _};
    use indoc::indoc;

    use super::testing::{MEASURE, colours_of, drawn, drawn_in, opened_by_a_click};
    use super::*;

    #[test]
    fn each_construct_says_what_it_is() {
        let mut harness = drawn(indoc! {"
            # Stage masks

            A mask shows *part* of a stage: see [the guide](https://example.com/masks)
            and `mask_opacity`.

            - wholly
            - by half

            > A note set back.

            ```rust
            let round = Stage::Fit.mask(Mask::Circle);
            ```
        "});
        for said in [
            "Stage masks",
            "part",
            "mask_opacity",
            "wholly",
            "by half",
            "A note set back.",
        ] {
            harness.get_by_label(said);
        }
        harness.get_by_label_contains("Stage::Fit.mask(Mask::Circle)");

        // egui 0.36 reports a link whose text can be selected as a label,
        // so what tells it apart is what a click on it asks of the platform.
        harness.get_by_label("the guide").click();
        let mut opened = Vec::new();
        for _ in 0..3 {
            harness.step();
            for asked in &harness.output().platform_output.commands {
                if let egui::OutputCommand::OpenUrl(open) = asked {
                    opened.push(open.url.clone());
                }
            }
        }
        assert_eq!(opened, ["https://example.com/masks"]);
    }

    #[test]
    fn a_scale_multiplies_the_type_and_one_out_of_range_is_not_taken() {
        let height_at = |scale: Option<f32>| {
            let mut harness = Harness::new_ui(move |ui| {
                if let Some(scale) = scale {
                    set_scale(ui.ctx(), scale);
                }
                show(ui, egui::Id::new("prose"), "A line of copy.");
            });
            harness.run_steps(3);
            harness.get_by_label("A line of copy.").rect().height()
        };
        let plain = height_at(None);
        assert!(
            (height_at(Some(1.5)) / plain - 1.5).abs() < 0.1,
            "half as tall again at 1.5: {} over {plain}",
            height_at(Some(1.5)),
        );
        assert!(
            (height_at(Some(9.0)) - plain).abs() < 0.5,
            "a scale no reader could have set leaves the type as it is"
        );
    }

    #[test]
    fn a_paragraph_keeps_to_its_measure_on_a_pane_wider_than_it() {
        let pane = std::cell::Cell::new(0.0);
        let mut harness = Harness::new_ui(|ui| {
            pane.set(ui.available_width());
            let long = "word ".repeat(120);
            show(ui, egui::Id::new("prose"), &long);
        });
        harness.run_steps(3);
        let paragraph = harness.get_by_label_contains("word word").rect();
        assert!(
            pane.get() > MEASURE * 1.2,
            "the pane, {} wide, is well wider than the measure of {MEASURE}",
            pane.get()
        );
        assert!(
            paragraph.width() <= MEASURE + 0.5 && paragraph.width() > MEASURE * 0.8,
            "wrapped at the measure of {MEASURE}: {paragraph:?}"
        );
        assert!(
            paragraph.height() > 40.0,
            "onto several lines: {paragraph:?}"
        );
    }

    #[test]
    fn a_link_is_link_coloured_whatever_it_stands_in() {
        let harness = drawn(indoc! {"
            # A heading with [in a heading](https://example.com)

            Then **[strong](https://example.com)** and [plain](https://example.com).

            > Quoted, [in a quote](https://example.com).
        "});
        let link = harness.ctx.global_style().visuals.hyperlink_color;
        for said in ["in a heading", "strong", "plain", "in a quote"] {
            assert_eq!(colours_of(&harness, said), [link], "`{said}`");
        }
    }

    #[test]
    fn code_that_is_a_link_opens_and_a_cells_link_opens_without_a_pointer() {
        let mut harness = drawn(indoc! {"
            Call [`mask`](https://example.com/mask) first.

            | where                             |
            | --------------------------------- |
            | [the guide](https://example.com/) |
        "});
        let code = harness.get_by_label("mask").rect().center();
        assert_eq!(
            opened_by_a_click(&mut harness, code),
            ["https://example.com/mask"]
        );

        // As a keyboard or a screen reader clicks: on the widget, at no place in it,
        // while the pointer is where the last click left it, over the paragraph.
        harness.get_by_label("the guide").click_accesskit();
        let mut opened = Vec::new();
        for _ in 0..3 {
            harness.step();
            for asked in &harness.output().platform_output.commands {
                if let egui::OutputCommand::OpenUrl(open) = asked {
                    opened.push(open.url.clone());
                }
            }
        }
        assert_eq!(opened, ["https://example.com/"]);
    }

    #[test]
    fn a_heading_in_a_row_that_wraps_keeps_its_lead_above_it() {
        let mut harness = Harness::new_ui(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("before");
                show(ui, egui::Id::new("prose"), "## Under the row");
            });
        });
        harness.run_steps(3);
        let rect = |label: &str| harness.get_by_label(label).rect();
        let (before, heading) = (rect("before"), rect("Under the row"));
        assert!(
            heading.top() - before.bottom() >= BLOCK_GAP + HEADING_LEAD - 0.5,
            "the lead is over the heading: {before:?} {heading:?}"
        );
        assert!(
            (heading.left() - before.left()).abs() < 0.5,
            "and none of it beside: {before:?} {heading:?}"
        );
    }

    #[test]
    fn a_rule_in_a_block_narrower_than_the_measure_is_no_wider_than_the_block() {
        let page = indoc! {"
            above

            ---

            below
        "};
        let (taken, _) = drawn_in(200.0, page);
        assert!(taken <= 200.5, "no wider than its block: {taken}");
    }

    #[test]
    fn a_screen_reader_is_told_what_each_block_is() {
        use egui::accesskit::Role;

        let harness = drawn(indoc! {"
            ## A heading

            A paragraph.

            - [x] a task done
            - a point

            | one | two |
            | --- | --- |
            | a   | b   |
        "});
        let count = |role| harness.query_all_by_role(role).count();
        assert_eq!(
            (
                count(Role::Heading),
                count(Role::List),
                count(Role::ListItem)
            ),
            (1, 1, 2)
        );
        assert_eq!(
            (count(Role::Table), count(Role::Row), count(Role::Cell)),
            (1, 2, 4)
        );
        harness.get_by_role_and_label(Role::CheckBox, "a task done");
        let heading = harness.get_by_role(Role::Heading);
        assert_eq!(
            egui_kittest::kittest::NodeT::accesskit_node(&heading).level(),
            Some(2),
            "a heading of the level its hashes gave it"
        );
        assert!(count(Role::Paragraph) >= 1, "and a paragraph is one");
    }

    #[test]
    fn prose_in_a_row_that_wraps_takes_a_row_of_its_own() {
        let mut harness = Harness::new_ui(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("before");
                show(ui, egui::Id::new("prose"), "A paragraph of prose.");
                ui.label("after");
            });
        });
        harness.run_steps(3);
        let rect = |label: &str| harness.get_by_label(label).rect();
        let (before, prose, after) = (rect("before"), rect("A paragraph of prose."), rect("after"));
        assert!(
            before.bottom() <= prose.top() && prose.bottom() <= after.top(),
            "each under the last: {before:?} {prose:?} {after:?}"
        );
        assert!(
            (prose.left() - before.left()).abs() < 0.5,
            "and the prose starts at the row's own left: {before:?} {prose:?}"
        );
    }
}
