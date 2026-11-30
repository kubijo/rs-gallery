//! Tables: each cell one piece of text, measured and placed by hand.

use markdown::mdast::{self, AlignKind, Node};

use super::look::{Look, Set, baseline, drop_of, one_line};
use super::{CELL_PADDING, CODE_INSET, COLUMN_FLOOR, follow, is_a, line};

/// Inline nodes as one piece of text, for where it has
/// to be measured and placed as a whole: a table's cell.
fn laid_out(ui: &egui::Ui, nodes: &[Node], set: Set<'_>) -> Laid {
    fn append(ui: &egui::Ui, laid: &mut Laid, nodes: &[Node], set: Set<'_>) {
        for node in nodes {
            let (text, set) = match node {
                Node::Text(text) => (text.value.replace('\n', " "), set),
                Node::InlineCode(code) => (code.value.clone(), Set { code: true, ..set }),
                Node::Emphasis(of) => {
                    let set = Set {
                        italics: true,
                        ..set
                    };
                    append(ui, laid, &of.children, set);
                    continue;
                }
                Node::Strong(of) => {
                    let set = Set {
                        strong: true,
                        ..set
                    };
                    append(ui, laid, &of.children, set);
                    continue;
                }
                Node::Delete(of) => {
                    let set = Set {
                        struck: true,
                        ..set
                    };
                    append(ui, laid, &of.children, set);
                    continue;
                }
                Node::Link(link) => {
                    let set = Set {
                        link: Some(&link.url),
                        ..set
                    };
                    append(ui, laid, &link.children, set);
                    continue;
                }
                Node::Break(_) => ("\n".to_owned(), set),
                Node::Image(image) => (image.alt.clone(), set),
                other => (other.to_string(), set),
            };
            let Laid { job, links } = &mut *laid;
            let mut rich = set.rich(ui, &text).line_height(Some(line(ui)));
            if let Some(url) = set.link {
                rich = rich.color(ui.visuals().hyperlink_color);
                let from = job.text.len();
                match links.last_mut() {
                    // One link, however many ways its words are set.
                    Some((bytes, last)) if bytes.end == from && last == url => {
                        bytes.end = from + text.len();
                    }
                    _ => links.push((from..from + text.len(), url.to_owned())),
                }
            }
            let after_code = job.sections.last().is_some_and(is_code);
            rich.append_to(
                job,
                ui.style(),
                egui::FontSelection::Default,
                egui::Align::Center,
            );
            // Room for the box `code_fills` paints around code, either side of it.
            if (set.code || after_code)
                && let Some(last) = job.sections.last_mut()
            {
                last.leading_space = f32::from(CODE_INSET);
            }
        }
    }
    let mut laid = Laid::default();
    append(ui, &mut laid, nodes, set);
    laid
}

/// A cell's text, and which of its bytes link where:
/// a galley is one widget, so a click on it is traced to its letter.
#[derive(Default)]
struct Laid {
    job: egui::text::LayoutJob,
    links: Vec<(std::ops::Range<usize>, String)>,
}

/// A letter of a galley: where it starts in the text,
/// and where it stands from the galley's origin.
struct Letter {
    byte: usize,
    line: usize,
    across: egui::Rangef,
    down: egui::Rangef,
    baseline: f32,
}

/// Each letter of `galley`, in order.
///
/// A row has a glyph for each of its characters and none
/// for the newline that ends it, so the two are counted off together;
/// egui's own cursor goes by the same count.
/// `None` where the counts differ and no letter can be told from the next:
/// a letter the font has only in parts is shaped into a glyph for each part.
fn letters(galley: &egui::Galley) -> Option<Vec<Letter>> {
    let mut characters = galley.job.text.char_indices();
    let mut letters = Vec::new();
    for (line, placed) in galley.rows.iter().enumerate() {
        for glyph in &placed.row.glyphs {
            let (byte, _) = characters.next()?;
            let left = placed.pos.x + glyph.pos.x;
            letters.push(Letter {
                byte,
                line,
                across: egui::Rangef::new(left, left + glyph.advance_width),
                down: placed.rect().y_range(),
                baseline: placed.pos.y + glyph.pos.y,
            });
        }
        if placed.ends_with_newline {
            characters.next();
        }
    }
    characters.next().is_none().then_some(letters)
}

/// Where the letter of `letters` under `at` starts
/// in its text, `at` being from the galley's origin.
fn byte_at(letters: &[Letter], at: egui::Pos2) -> Option<usize> {
    let under = |letter: &&Letter| letter.down.contains(at.y) && letter.across.contains(at.x);
    letters.iter().find(under).map(|letter| letter.byte)
}

/// Each unbroken run, on one line, of the `letters`
/// that `wanted` takes by where they start:
/// how far across it goes, and its baseline.
fn runs(letters: &[Letter], wanted: impl Fn(usize) -> bool) -> Vec<(egui::Rangef, f32)> {
    let mut runs: Vec<(usize, egui::Rangef, f32)> = Vec::new();
    let mut open = false;
    for letter in letters {
        let taken = wanted(letter.byte);
        match runs.last_mut() {
            Some((line, across, _)) if open && taken && *line == letter.line => {
                across.max = letter.across.max;
            }
            _ if taken => runs.push((letter.line, letter.across, letter.baseline)),
            _ => {}
        }
        open = taken;
    }
    runs.into_iter()
        .map(|(_, across, baseline)| (across, baseline))
        .collect()
}

fn is_code(section: &egui::text::LayoutSection) -> bool {
    section.format.font_id.family == egui::FontFamily::Monospace
}

/// The box behind each run of code in a cell's `galley`, drawn at `anchor`:
/// the shape `code_piece` gives code in a paragraph, kept `within` the cell's own column.
fn code_fills(
    ui: &egui::Ui,
    job: &egui::text::LayoutJob,
    letters: &[Letter],
    anchor: egui::Pos2,
    within: egui::Rangef,
) {
    let alone = Set {
        code: true,
        ..Set::default()
    };
    let alone = one_line(ui, alone.rich(ui, "x"));
    let Some(to_baseline) = baseline(&alone) else {
        return;
    };
    let in_code = |byte: usize| {
        let holds = |section: &&egui::text::LayoutSection| {
            (section.byte_range.start.0..section.byte_range.end.0).contains(&byte)
        };
        job.sections.iter().find(holds).is_some_and(is_code)
    };
    for (across, baseline) in runs(letters, in_code) {
        let top = anchor.y + baseline - to_baseline;
        let down = egui::Rangef::new(top, top + alone.size().y);
        let run = egui::Rect::from_x_y_ranges(across, down).translate(egui::vec2(anchor.x, 0.0));
        let mut fill = run.expand2(egui::vec2(f32::from(CODE_INSET), 1.0));
        // Code first on a row the cell wrapped onto has no room before it.
        fill.min.x = fill.min.x.max(within.min);
        fill.max.x = fill.max.x.min(within.max);
        ui.painter()
            .rect_filled(fill, 4.0, Look::of(ui).cell_code_fill);
    }
}

/// A table: columns as wide as their widest cell and set
/// as the table's own row of dashes says, on a layer of its own:
/// the header strong on a band, a rule under every row.
///
/// Measured and placed here rather than left to `egui::Grid`,
/// which sizes a column by the frame before and cannot set
/// a cell against its column's right or its middle.
/// Each cell is one piece of text for that.
#[expect(
    clippy::cast_precision_loss,
    reason = "a table has a handful of columns"
)]
pub(super) fn grid(ui: &mut egui::Ui, table: &mdast::Table) {
    let columns = table.align.len().max(1);
    // A cell is measured wrapped at what one wide column
    // could have with the rest at their floor.
    let padding = 2.0 * CELL_PADDING;
    let others = (columns - 1) as f32 * (COLUMN_FLOOR + padding.x);
    let widest = (ui.available_width() - others - padding.x).max(COLUMN_FLOOR);

    let mut widths = vec![0.0_f32; columns];
    let mut rows = Vec::new();
    for (at, row) in table.children.iter().enumerate() {
        let Node::TableRow(row) = row else {
            continue;
        };
        let set = Set {
            strong: at == 0,
            ..Set::default()
        };
        let mut cells = Vec::new();
        for (cell, width) in row.children.iter().zip(&mut widths) {
            let Node::TableCell(cell) = cell else {
                continue;
            };
            let laid = laid_out(ui, &cell.children, set);
            // Room after code a cell ends in, for the box around it:
            // before it, and between it and what follows, the text is set apart itself.
            let tail = match laid.job.sections.last() {
                Some(last) if is_code(last) => f32::from(CODE_INSET),
                _ => 0.0,
            };
            let wrapped = Some(egui::TextWrapMode::Wrap);
            let size = egui::WidgetText::from(laid.job.clone())
                .into_galley(ui, wrapped, widest - tail, egui::FontSelection::Default)
                .size();
            *width = width.max(size.x.ceil() + tail);
            cells.push((laid, tail));
        }
        rows.push(cells);
    }
    fit(
        &mut widths,
        ui.available_width() - columns as f32 * padding.x,
    );

    let origin = ui.cursor().min;
    let across = widths.iter().sum::<f32>() + columns as f32 * padding.x;
    let capital = Set::default().rich(ui, "H").line_height(Some(line(ui)));
    let drop = drop_of(&one_line(ui, capital));
    let look = Look::of(ui);
    let rule = egui::Stroke::new(1.0, look.row_rule);
    // Under the rows, and as tall as they turn out to be.
    let layer = ui.painter().add(egui::Shape::Noop);
    let mut top = origin.y;
    for (at, cells) in rows.into_iter().enumerate() {
        let align = |column: usize| match table.align.get(column) {
            Some(AlignKind::Right) => egui::Align::Max,
            Some(AlignKind::Center) => egui::Align::Center,
            _ => egui::Align::Min,
        };
        // Wrapped at the width its column came to,
        // which says how tall the row is.
        let cells: Vec<_> = cells
            .into_iter()
            .zip(&widths)
            .enumerate()
            .map(|(column, ((Laid { mut job, links }, tail), width))| {
                job.halign = align(column);
                job.wrap.max_width = *width - tail;
                (ui.painter().layout_job(job), links, tail)
            })
            .collect();
        let tallest = cells.iter().map(|(galley, ..)| galley.size().y);
        let height = tallest.fold(0.0, f32::max) + padding.y;
        let band = egui::Rect::from_min_size(egui::pos2(origin.x, top), egui::vec2(across, height));
        if at == 0 {
            ui.painter().rect_filled(band, 0.0, look.head_fill);
        }
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(band));
        is_a(&row, egui::accesskit::Role::Row);
        let mut left = origin.x + CELL_PADDING.x;
        for (column, ((galley, links, tail), width)) in cells.into_iter().zip(&widths).enumerate() {
            let column_wide = egui::Rangef::new(left, left + width);
            let across = egui::Rangef::new(left, left + width - tail);
            // What a galley set to one side
            // is laid out from: that side of its lines.
            let from = align(column).align_size_within_range(0.0, across).min;
            let anchor = egui::pos2(from, top + CELL_PADDING.y + drop);
            cell_text(&mut row, galley, &links, anchor, column_wide);
            left += width + padding.x;
        }
        top += height;
        ui.painter().hline(band.x_range(), top, rule);
    }
    let whole = egui::Rect::from_min_max(origin, egui::pos2(origin.x + across, top));
    ui.painter()
        .set(layer, egui::Shape::rect_filled(whole, 0.0, look.table_fill));
    ui.allocate_rect(whole, egui::Sense::hover());
}

/// Narrow `widths` to `room` between them when they take more:
/// the columns over their floor give way in proportion, and none goes under it.
/// With every column at its floor they take what they take, and the table scrolls.
fn fit(widths: &mut [f32], room: f32) {
    // A column brought down to its floor gives way no further, and the rest share
    // what that leaves: once for each column that could be brought down, at most.
    for _ in 0..widths.len() {
        let total: f32 = widths.iter().sum();
        let floored: f32 = widths.iter().filter(|width| **width <= COLUMN_FLOOR).sum();
        if total <= room || total <= floored {
            return;
        }
        let share = ((room - floored) / (total - floored)).max(0.0);
        for width in widths.iter_mut().filter(|width| **width > COLUMN_FLOOR) {
            *width = (*width * share).max(COLUMN_FLOOR);
        }
    }
}

/// A cell's text, laid out from `anchor`,
/// opening the link of `links` a click falls on.
fn cell_text(
    ui: &mut egui::Ui,
    galley: std::sync::Arc<egui::Galley>,
    links: &[(std::ops::Range<usize>, String)],
    anchor: egui::Pos2,
    column: egui::Rangef,
) {
    let taken = galley.rect.translate(anchor.to_vec2());
    // Untraced, a cell has no box behind its code, and a click anywhere on it is on its first link.
    let traced = letters(&galley);
    let letters = traced.as_deref().unwrap_or_default();
    code_fills(ui, &galley.job, letters, anchor, column);
    // A label, so the cell is selected with the prose around the table;
    // in a child, so the table takes its space once, as a whole.
    let place = egui::UiBuilder::new()
        .max_rect(taken)
        .layout(egui::Layout::top_down(egui::Align::Min));
    let mut label = egui::Label::new(galley.clone());
    if !links.is_empty() {
        label = label.sense(egui::Sense::click());
    }
    let mut cell = ui.new_child(place);
    is_a(&cell, egui::accesskit::Role::Cell);
    let cell = cell.add(label);
    let link_at = |pointer: egui::Pos2| {
        let byte = byte_at(letters, pointer - anchor.to_vec2())?;
        links.iter().find(|(bytes, _)| bytes.contains(&byte))
    };
    if let Some((bytes, _)) = cell.hover_pos().and_then(link_at) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        // Underlined while the pointer is on it, as a paragraph's link is.
        let stroke = egui::Stroke::new(1.0, ui.visuals().hyperlink_color);
        for (across, baseline) in runs(letters, |byte| bytes.contains(&byte)) {
            let under = anchor.y + baseline + 2.0;
            let across = egui::Rangef::new(anchor.x + across.min, anchor.x + across.max);
            ui.painter().hline(across, under, stroke);
        }
    }
    // A click from the keyboard or a screen reader is on the cell, at no letter: its first link.
    // Told by the pointer's own buttons, as egui gives such a click the pointer's place too.
    let aimed = if traced.is_some() && ui.input(|input| input.pointer.any_click()) {
        cell.interact_pointer_pos().and_then(link_at)
    } else {
        links.first()
    };
    if let Some((_, url)) = aimed {
        follow(ui, &cell, url);
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;
    use indoc::indoc;

    use super::{COLUMN_FLOOR, Look, fit, letters};
    use crate::prose::testing::{copied_by_a_drag, drawn, drawn_in, opened_by_a_click};

    #[test]
    fn a_link_in_a_tables_cell_opens_on_a_click_on_its_own_words_alone() {
        let mut harness = drawn(indoc! {"
            | where                                              |
            | -------------------------------------------------- |
            | plain words, then [the guide](https://example.com) |
        "});
        let cell = harness.get_by_label_contains("plain words").rect();
        let on_plain = cell.left_center() + egui::vec2(3.0, 0.0);
        let on_link = cell.right_center() - egui::vec2(3.0, 0.0);
        assert_eq!(
            opened_by_a_click(&mut harness, on_plain),
            [""; 0],
            "the words before the link open nothing"
        );
        assert_eq!(
            opened_by_a_click(&mut harness, on_link),
            ["https://example.com"]
        );
    }

    #[test]
    fn a_tables_cells_are_selected_with_the_prose_around_the_table() {
        let mut harness = drawn(indoc! {"
            Before the table.

            | opacity | corners |
            | ------: | ------- |
            |     1.0 | covered, by `mask` |

            After the table.
        "});
        let copied = copied_by_a_drag(&mut harness, "Before", "After");
        let [copied] = copied.as_slice() else {
            panic!("one copy: {copied:?}");
        };
        let words: Vec<&str> = copied.split_whitespace().collect();
        assert_eq!(
            words.join(" "),
            "Before the table. opacity corners 1.0 covered, by mask After the table.",
            "each cell in reading order, between the paragraphs: {copied:?}"
        );
    }

    #[test]
    fn a_table_of_several_wide_columns_keeps_to_its_block_and_wraps_its_cells() {
        let (taken, harness) = drawn_in(
            500.0,
            indoc! {"
                | one | two |
                | --- | --- |
                | first words enough to fill a line of the pane on their own, and then some | second words enough to fill a line of the pane on their own, and then some |
            "},
        );
        assert!(taken <= 500.5, "no wider than its block: {taken}");
        let (first, second) = (
            harness.get_by_label_contains("first words").rect(),
            harness.get_by_label_contains("second words").rect(),
        );
        assert!(
            first.right() < second.left() && second.right() <= 500.5 + first.left(),
            "side by side within the block: {first:?} {second:?}"
        );
        assert!(
            first.height() > 30.0 && second.height() > 30.0,
            "each wrapped onto several lines: {first:?} {second:?}"
        );
    }

    #[test]
    fn a_cells_link_is_found_after_a_letter_with_a_mark_of_its_own_and_underlined_under_the_pointer()
     {
        // An `e` and the accent that combines with it: two characters before the link.
        let mut harness = drawn(indoc! {"
            | where                                        |
            | -------------------------------------------- |
            | cafe\u{301} [g](https://example.com) |
        "});
        // A link of one letter: counted a character out, the click is on what stands beside it.
        let cell = harness.get_by_label_contains("cafe").rect();
        let on_link = cell.right_center() - egui::vec2(3.0, 0.0);
        assert_eq!(
            opened_by_a_click(&mut harness, on_link),
            ["https://example.com"]
        );
        let link = harness.ctx.global_style().visuals.hyperlink_color;
        let underlined = harness.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == link)
        });
        assert!(underlined, "the link under the pointer is underlined");
    }

    #[test]
    fn a_cells_link_is_one_run_however_its_words_are_set_and_its_code_keeps_to_its_column() {
        let mut harness = drawn(indoc! {"
            | where                               | how    |
            | ----------------------------------- | ------ |
            | [**the** guide](https://example.com) | `code` |
        "});
        let link = harness.get_by_label_contains("the guide").rect();
        harness.event(egui::Event::PointerMoved(
            link.left_center() + egui::vec2(3.0, 0.0),
        ));
        harness.run_steps(2);
        let colour = harness.ctx.global_style().visuals.hyperlink_color;
        let fill = Look::DARK.cell_code_fill;
        let (mut underlines, mut chips) = (Vec::new(), Vec::new());
        for clipped in &harness.output().shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == colour => {
                    underlines.push(points[1].x - points[0].x);
                }
                egui::Shape::Rect(chip) if chip.fill == fill && chip.corner_radius.nw > 0 => {
                    chips.push(chip.rect);
                }
                _ => {}
            }
        }
        let [underline] = underlines[..] else {
            panic!("one underline for the one link: {underlines:?}");
        };
        assert!(
            underline > link.width() * 0.9,
            "under all of it, from a pointer on its first word: {underline} of {link:?}"
        );

        let [chip] = chips[..] else {
            panic!("one chip: {chips:?}");
        };
        let how = harness.get_by_label("how").rect();
        let code = harness.get_by_label("code").rect();
        assert!(
            (chip.left() - how.left()).abs() < 0.5 && chip.right() >= code.right(),
            "the chip from its column's text edge to past its code: {chip:?} {how:?} {code:?}"
        );
    }

    #[test]
    fn a_cell_whose_letters_cannot_be_told_apart_is_untraced() {
        let fonts = drawn("x").ctx.clone();
        let laid = |text: &str| {
            let job = egui::text::LayoutJob::simple_singleline(
                text.to_owned(),
                egui::FontId::proportional(13.0),
                egui::Color32::WHITE,
            );
            fonts.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let plain = laid("plain text");
        assert_eq!(letters(&plain).map(|letters| letters.len()), Some(10));

        // The same rows against a text a character longer: a glyph short, as a cluster would leave it.
        let mut short = (*laid("plain text")).clone();
        short.job = std::sync::Arc::new(egui::text::LayoutJob::simple_singleline(
            "plain texts".to_owned(),
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
        ));
        assert!(
            letters(&short).is_none(),
            "a character with no glyph of its own"
        );
    }

    #[test]
    fn columns_narrowed_to_their_room_share_what_one_at_its_floor_leaves() {
        let fitted = |mut widths: Vec<f32>, room: f32| {
            fit(&mut widths, room);
            widths
        };
        assert_eq!(
            fitted(vec![90.0, 400.0], 600.0),
            [90.0, 400.0],
            "room enough"
        );
        let narrowed = fitted(vec![90.0, 400.0], 300.0);
        assert!(
            narrowed[0] == COLUMN_FLOOR && (narrowed[1] - (300.0 - COLUMN_FLOOR)).abs() < 0.01,
            "the one brought down to its floor leaves the other the rest: {narrowed:?}"
        );
        assert_eq!(
            fitted(vec![200.0; 4], 100.0),
            [COLUMN_FLOOR; 4],
            "and with no room every column keeps its floor"
        );
    }

    #[test]
    fn a_tables_columns_line_up_as_its_dashes_set_them() {
        let harness = drawn(indoc! {"
            | name      | opacity | note   |
            | --------- | ------: | :----: |
            | as it is  |     1.0 | whole  |
            | see-through, a longer name | 0.5 | half |
        "});
        let rect = |label: &str| harness.get_by_label(label).rect();
        let (first, second) = (rect("as it is"), rect("see-through, a longer name"));
        assert!(
            (first.left() - second.left()).abs() < 0.5,
            "a column with no colon starts each cell at its left: {first:?} {second:?}"
        );
        assert!(
            rect("name").top() < first.top() && first.top() < second.top(),
            "the header, then the rows in order"
        );

        let (header, one, half) = (rect("opacity"), rect("1.0"), rect("0.5"));
        assert!(
            (one.right() - half.right()).abs() < 0.5 && (header.right() - one.right()).abs() < 0.5,
            "a column ending in a colon ends each cell at its right: {header:?} {one:?} {half:?}"
        );

        let (whole, halved) = (rect("whole"), rect("half"));
        assert!(
            (whole.center().x - halved.center().x).abs() < 0.5,
            "a column with a colon either side centres each cell: {whole:?} {halved:?}"
        );
        assert!(
            first.right() < one.left() && one.right() < whole.left(),
            "and the columns stand apart, left to right"
        );
    }
}
