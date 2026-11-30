//! Lists and block quotes: items behind their markers, and quoted blocks set back.

use markdown::mdast::{self, Node};

use super::code::{Under, code_block};
use super::look::{Ink, Set, one_line};
use super::{
    BLOCK_GAP, BODY_SIZE, LINE_GAP, MARKER_WIDTH, QUOTE_INDENT, TASK_ICON, blocks, is_a, line,
    scale,
};

/// Whether `item` opens with a fence: its own, or that of a list it opens with,
/// whose marker is on the same line as its own.
fn opens_with_a_fence(item: &mdast::ListItem) -> bool {
    match item.children.first() {
        Some(Node::Code(code)) => code.lang.as_deref() != Some("math"),
        Some(Node::List(list)) => {
            matches!(list.children.first(), Some(Node::ListItem(first)) if opens_with_a_fence(first))
        }
        _ => false,
    }
}

/// A list's items stand a line apart, unless a blank line
/// between them in the source asked for a paragraph's room.
///
/// `ahead` is the surfaces of the fence the list opens with, when an item it is
/// the first thing in took their turn to be painted before its own marker.
pub(super) fn items(
    ui: &mut egui::Ui,
    id: egui::Id,
    list: &mdast::List,
    bleed: egui::Rangef,
    mut ahead: Option<Under>,
) {
    let gap = if list.spread { BLOCK_GAP } else { LINE_GAP } * scale(ui);
    ui.scope(|ui| {
        is_a(ui, egui::accesskit::Role::List);
        ui.spacing_mut().item_spacing.y = gap;
        let mut number = list.start.unwrap_or(1);
        // As wide as the list's last number, its longest, so every item starts at one edge.
        let count = u32::try_from(list.children.len()).unwrap_or(u32::MAX);
        let last = number.saturating_add(count).saturating_sub(1);
        let longest = one_line(ui, Set::default().rich(ui, &format!("{last}.")))
            .size()
            .x;
        let slot = if list.ordered { longest } else { 0.0 }.max(MARKER_WIDTH * scale(ui));
        for (at, item) in list.children.iter().enumerate() {
            let Node::ListItem(item) = item else {
                continue;
            };
            ui.horizontal_top(|ui| {
                is_a(ui, egui::accesskit::Role::ListItem);
                // A fence the item opens with runs its band across the marker's place too:
                // its surfaces are given their turn before the marker is painted.
                let under = ahead
                    .take()
                    .or_else(|| opens_with_a_fence(item).then(|| Under::reserve(ui)));
                let task = item.checked.map(|done| {
                    let said = item.children.first().map(ToString::to_string);
                    (done, said.unwrap_or_default())
                });
                marker(ui, slot, list.ordered.then_some(number), task);
                ui.vertical(|ui| {
                    // A list under its item's text stands as close as the items do;
                    // any other block in an item keeps a block's room.
                    let lists_only = item
                        .children
                        .iter()
                        .skip(1)
                        .all(|child| matches!(child, Node::List(_)));
                    if !lists_only {
                        ui.spacing_mut().item_spacing.y = BLOCK_GAP * scale(ui);
                    }
                    let id = id.with(at);
                    match (under, item.children.first()) {
                        (Some(under), Some(Node::Code(code))) => {
                            code_block(ui, id.with("first"), code, bleed, under);
                            blocks(ui, id, &item.children[1..], bleed);
                        }
                        (Some(under), Some(Node::List(inner))) => {
                            items(ui, id.with("first"), inner, bleed, Some(under));
                            blocks(ui, id, &item.children[1..], bleed);
                        }
                        _ => blocks(ui, id, &item.children, bleed),
                    }
                });
            });
            number += 1;
        }
    });
}

/// What stands before a list's item: its number, a task's box, or a dot.
/// A number is a label, so a selection copies it with its item;
/// a task's box is named by what the task says.
fn marker(ui: &mut egui::Ui, width: f32, number: Option<u32>, task: Option<(bool, String)>) {
    let room = egui::vec2(width, line(ui));
    let (slot, response) = ui.allocate_exact_size(room, egui::Sense::hover());
    let colour = ui.visuals().text_color();
    let ink = Ink::of(ui, BODY_SIZE);
    if let Some((checked, said)) = task {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, false, checked, &said)
        });
        let icon = if checked {
            &TASK_ICONS.0
        } else {
            &TASK_ICONS.1
        };
        let drawn =
            egui::Rect::from_center_size(slot.center(), egui::Vec2::splat(TASK_ICON * scale(ui)));
        icon.paint(ui.painter(), drawn, colour);
    } else if let Some(number) = number {
        let number = one_line(ui, Set::default().rich(ui, &format!("{number}.")));
        let top = slot.center().y - number.size().y / 2.0 + ink.drop;
        let at = egui::pos2(slot.right() - number.size().x, top);
        let place = egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(at, number.size()))
            .layout(egui::Layout::top_down(egui::Align::Min));
        ui.new_child(place).add(egui::Label::new(number));
    } else {
        let at = egui::pos2(slot.center().x, slot.top() + ink.lowercase_middle);
        ui.painter().circle_filled(at, 2.0 * scale(ui), colour);
    }
}

/// A task's box, done and open: Phosphor's `check-square` and `square`.
static TASK_ICONS: std::sync::LazyLock<(crate::svg::Icon, crate::svg::Icon)> =
    std::sync::LazyLock::new(|| {
        (
            crate::svg::Icon::from_svg(include_bytes!("../../assets/icons/task-done.svg")),
            crate::svg::Icon::from_svg(include_bytes!("../../assets/icons/task-open.svg")),
        )
    });

/// A block quote: its blocks set back
/// and dimmed, a bar down their left.
pub(super) fn quoted(ui: &mut egui::Ui, id: egui::Id, nodes: &[Node], bleed: egui::Rangef) {
    let dim = ui.visuals().weak_text_color();
    let inset = egui::Margin {
        left: QUOTE_INDENT,
        ..egui::Margin::ZERO
    };
    let shown = egui::Frame::new().inner_margin(inset).show(ui, |ui| {
        ui.visuals_mut().override_text_color = Some(dim);
        // Its own blocks' room, whatever a list it is quoted in has set for its items.
        ui.spacing_mut().item_spacing.y = BLOCK_GAP * scale(ui);
        blocks(ui, id, nodes, bleed);
    });
    let bar = shown.response.rect;
    ui.painter()
        .vline(bar.left() + 1.0, bar.y_range(), egui::Stroke::new(2.0, dim));
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;
    use indoc::indoc;

    use super::*;
    use crate::prose::testing::{copied_by_a_drag, drawn};

    #[test]
    fn a_fence_first_in_a_lists_item_leaves_the_items_number_over_its_band() {
        let harness = drawn(indoc! {"
            1. ```
               a fence
               ```
        "});
        let fill = harness.ctx.global_style().visuals.extreme_bg_color;
        let shapes = &harness.output().shapes;
        let band = shapes.iter().position(
            |clipped| matches!(&clipped.shape, egui::Shape::Rect(band) if band.fill == fill),
        );
        let number = shapes.iter().position(|clipped| {
            matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "1.")
        });
        assert!(
            band.zip(number).is_some_and(|(band, number)| band < number),
            "the band is painted before the number: {band:?} {number:?}"
        );

        // The fence of a list nested on its parent's own line, under that parent's number too.
        let nested = drawn(indoc! {"
            1. - ```
                 a fence
                 ```
        "});
        let shapes = &nested.output().shapes;
        let band = shapes.iter().position(
            |clipped| matches!(&clipped.shape, egui::Shape::Rect(band) if band.fill == fill),
        );
        let number = shapes.iter().position(|clipped| {
            matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "1.")
        });
        assert!(
            band.zip(number).is_some_and(|(band, number)| band < number),
            "nested, the band is painted before the outer number: {band:?} {number:?}"
        );
    }

    #[test]
    fn a_fence_in_a_tight_lists_item_stands_a_blocks_room_under_its_text() {
        let harness = drawn(indoc! {"
            - an item

              ```
              its fence
              ```
            - another
              - nested
        "});
        let rect = |label: &str| harness.get_by_label(label).rect();
        let (item, fence) = (rect("an item"), rect("its fence"));
        assert!(
            fence.top() - item.bottom() >= BLOCK_GAP,
            "a block's room over the fence: {item:?} {fence:?}"
        );
        let (another, nested) = (rect("another"), rect("nested"));
        assert!(
            nested.top() - another.bottom() < BLOCK_GAP,
            "a nested list stays as close as its items: {another:?} {nested:?}"
        );
    }

    #[test]
    fn a_lists_numbers_are_copied_with_its_items() {
        let mut harness = drawn(indoc! {"
            Before.

            1. first
            2. second
        "});
        let copied = copied_by_a_drag(&mut harness, "Before", "second");
        let words: Vec<&str> = copied
            .iter()
            .flat_map(|text| text.split_whitespace())
            .collect();
        assert_eq!(words, ["Before.", "1.", "first", "2.", "second"]);
    }

    #[test]
    fn a_long_lists_numbers_stay_right_of_the_lists_left_edge() {
        let harness = drawn(indoc! {"
            edge

            998. first
            999. second
            1000. third
        "});
        let edge = harness.get_by_label("edge").rect().left();
        let (first, third) = (
            harness.get_by_label("first").rect(),
            harness.get_by_label("third").rect(),
        );
        assert!(
            (first.left() - third.left()).abs() < 0.5,
            "items start at one edge whatever their number's length: {first:?} {third:?}"
        );
        let longest = harness.get_by_label("1000.").rect();
        assert!(
            edge <= longest.left() + 0.5 && longest.right() <= third.left(),
            "the longest number between the list's edge and its item: {longest:?} from {edge}"
        );
    }

    #[test]
    fn a_quote_in_a_tight_lists_item_keeps_a_blocks_room_between_its_paragraphs() {
        let harness = drawn(indoc! {"
            - > one
              >
              > two
        "});
        let rect = |label: &str| harness.get_by_label(label).rect();
        let (one, two) = (rect("one"), rect("two"));
        assert!(
            two.top() - one.bottom() >= BLOCK_GAP,
            "a block's room, not a tight list's: {one:?} {two:?}"
        );
    }
}
