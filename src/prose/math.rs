//! Formulas in prose: typeset once, drawn within a line or on lines of their own.

use std::sync::Arc;

use egui::emath::GuiRounding as _;
use markdown::mdast::Node;

use super::code::code_piece;
use super::kept::{Kept, kept};
use super::look::{Set, baseline, one_line};
use super::{BODY_SIZE, DISPLAY_MATH_SIZE, INLINE_MATH_SCALE, follow, measure, scale};

/// The size a formula is typeset at;
/// one set at another is this one's drawing scaled.
const TYPESET_EM: f32 = 10.0;

/// A formula typeset at [`TYPESET_EM`]: its drawing,
/// its size in points, and how far under its top its baseline is.
pub(super) struct Typeset {
    drawing: usvg::Tree,
    size: egui::Vec2,
    baseline: f32,
}

static MATH_FONT: std::sync::LazyLock<Result<latex_rust::MathFont, String>> =
    std::sync::LazyLock::new(|| {
        latex_rust::MathFont::stix_two_math().map_err(|why| why.to_string())
    });

/// `source` parsed, laid out and outlined in `ink`, with what the drawing weighs.
fn typeset(source: &str, display: bool, ink: egui::Color32) -> Result<(Typeset, usize), String> {
    let font = MATH_FONT.as_ref().map_err(Clone::clone)?;
    let style = if display {
        latex_rust::MathStyle::Display
    } else {
        latex_rust::MathStyle::Text
    };
    let tree = latex_rust::parse(source).map_err(|why| why.to_string())?;
    let laid = latex_rust::layout(&tree, font, style).map_err(|why| why.to_string())?;
    let options = latex_rust::SvgOptions {
        font_size_pt: latex_rust::Dim::from_ieee32_bits(TYPESET_EM.to_bits()),
        color: latex_rust::Color::rgb(ink.r(), ink.g(), ink.b()),
        ..latex_rust::SvgOptions::default()
    };
    let image = latex_rust::render_svg_with_metrics(&laid, font, &options)
        .map_err(|why| why.to_string())?;
    let points = |length: &latex_rust::Dim| f32::from_bits(length.to_ieee32_bits());
    let drawing = usvg::Tree::from_data(image.svg.as_bytes(), &usvg::Options::default())
        .map_err(|why| why.to_string())?;
    let set = Typeset {
        drawing,
        size: egui::vec2(points(&image.width_pt), points(&image.height_pt)),
        baseline: points(&image.baseline_pt),
    };
    Ok((set, image.svg.len()))
}

/// A formula at the size it is wanted.
struct Formula {
    set: Arc<Typeset>,
    /// What tells this formula's pictures from another's.
    key: u64,
    /// The wanted size over [`TYPESET_EM`].
    by: f32,
}

impl Formula {
    fn size(&self) -> egui::Vec2 {
        self.set.size * self.by
    }

    fn baseline(&self) -> f32 {
        self.set.baseline * self.by
    }

    /// Paint with the top left corner at `at`, as near
    /// as whole pixels put it: drawn at the size in pixels
    /// it is shown at, to within the pixel each side is rounded up by.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a side in pixels, at least 1 and at most what a texture can be"
    )]
    fn paint(&self, ui: &egui::Ui, at: egui::Pos2) {
        let per_point = ui.pixels_per_point();
        let most = ui.input(|input| input.max_texture_side) as f32;
        let wanted = self.size() * per_point;
        // One too big for a texture is drawn smaller, both ways alike, and shown stretched.
        let fits = (most / wanted.max_elem()).min(1.0);
        let pixels = (wanted * fits).ceil().max(egui::Vec2::splat(1.0));
        let side = [pixels.x as usize, pixels.y as usize];
        let shelf = Kept::of(ui.ctx());
        let picture = kept(&shelf.pictures, egui::util::hash((self.key, side)), || {
            let [across, down] = side.map(|pixels| pixels as u32);
            let mut canvas = tiny_skia::Pixmap::new(across, down).expect("a side of 1 or more");
            let drawn = self.set.drawing.size();
            let fitted = tiny_skia::Transform::from_scale(
                pixels.x / drawn.width(),
                pixels.y / drawn.height(),
            );
            resvg::render(&self.set.drawing, fitted, &mut canvas.as_mut());
            let image = egui::ColorImage::from_rgba_premultiplied(side, canvas.data());
            let name = format!("gallery-formula-{:016x}", self.key);
            let texture = ui
                .ctx()
                .load_texture(name, image, egui::TextureOptions::LINEAR);
            (texture, canvas.data().len())
        });
        let shown =
            egui::Rect::from_min_size(at.round_to_pixels(per_point), pixels / per_point / fits);
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter()
            .image(picture.id(), shown, whole, egui::Color32::WHITE);
    }
}

/// `source` typeset in the strong text colour whatever
/// the copy's: STIX's strokes are thinner than Ubuntu's,
/// and in the copy's grey a formula reads fainter than it.
/// In a link it is the link's colour, and where the copy's colour
/// is set for it, a quote's dimmed one say, it is that.
fn formula(
    ui: &egui::Ui,
    source: &str,
    display: bool,
    size: f32,
    linked: bool,
) -> Result<Formula, String> {
    let visuals = ui.visuals();
    let ink = if linked {
        visuals.hyperlink_color
    } else {
        let strong = visuals.strong_text_color();
        visuals.override_text_color.unwrap_or(strong)
    };
    let key = egui::util::hash((source, display, ink));
    let shelf = Kept::of(ui.ctx());
    let set = kept(&shelf.formulas, key, || {
        match typeset(source, display, ink) {
            Ok((set, weight)) => (Ok(Arc::new(set)), weight),
            Err(why) => (Err(why), source.len()),
        }
    })?;
    Ok(Formula {
        set,
        key,
        by: size / TYPESET_EM,
    })
}

/// A formula within a line, with where it sits in it.
struct Inline {
    formula: Formula,
    /// The height of a line of the copy around it.
    line: f32,
    /// How far under that line's top the copy's baseline is.
    baseline: f32,
}

impl Inline {
    fn of(ui: &egui::Ui, source: &str, set: Set<'_>) -> Result<Self, String> {
        let size = set.size.unwrap_or(BODY_SIZE) * INLINE_MATH_SCALE * scale(ui);
        let formula = formula(ui, source, false, size, set.link.is_some())?;
        let copy = one_line(ui, Set { code: false, ..set }.rich(ui, "x"));
        let baseline = baseline(&copy).ok_or("the copy has no baseline")?;
        Ok(Self {
            formula,
            line: copy.size().y,
            baseline,
        })
    }

    /// How far the formula reaches past the line,
    /// over it or under it, whichever is more.
    fn overhang(&self) -> f32 {
        let over = self.formula.baseline() - self.baseline;
        let under = (self.formula.size().y - self.formula.baseline()) - (self.line - self.baseline);
        over.max(under).max(0.0)
    }
}

/// The most any formula in `nodes` reaches past its line.
pub(super) fn overhang(ui: &egui::Ui, nodes: &[Node], set: Set<'_>) -> f32 {
    let of = |node: &Node| match node {
        Node::InlineMath(math) => {
            Inline::of(ui, &math.value, set).map_or(0.0, |inline| inline.overhang())
        }
        other => other
            .children()
            .map_or(0.0, |children| overhang(ui, children, set)),
    };
    nodes.iter().map(of).fold(0.0, f32::max)
}

/// A formula within a line, on the baseline of the copy around it.
/// Its room is the line's, which `set.lead` has made tall enough for it:
/// it is painted past the line's top by what it reaches over the copy.
///
/// A formula that cannot be typeset is shown
/// as its source, as code, with the error on hover.
pub(super) fn math_piece(ui: &mut egui::Ui, source: &str, set: Set<'_>) {
    let inline = match Inline::of(ui, source, set) {
        Ok(inline) => inline,
        Err(why) => {
            code_piece(ui, source, Set { code: true, ..set }).on_hover_text(why);
            return;
        }
    };
    let size = egui::vec2(inline.formula.size().x, inline.line);
    let sense = match set.link {
        Some(_) => egui::Sense::click(),
        None => egui::Sense::hover(),
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| {
        let what = match set.link {
            Some(_) => egui::WidgetType::Link,
            None => egui::WidgetType::Label,
        };
        egui::WidgetInfo::labeled(what, true, source)
    });
    if let Some(url) = set.link {
        follow(ui, &response, url);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let top = rect.top() + inline.baseline - inline.formula.baseline();
    inline.formula.paint(ui, egui::pos2(rect.left(), top));
}

/// A formula set for display: on lines of its own, in the middle
/// of the measure, scrolled sideways when it is wider than its block.
/// A formula that cannot be typeset is shown as its source, with the error under it.
pub(super) fn math_block(ui: &mut egui::Ui, id: egui::Id, source: &str) {
    match formula(ui, source, true, DISPLAY_MATH_SIZE * scale(ui), false) {
        Ok(formula) => {
            let across = measure(ui).min(ui.available_width()).max(formula.size().x);
            egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                let size = egui::vec2(across, formula.size().y);
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, source)
                });
                let drawn = egui::Rect::from_center_size(rect.center(), formula.size());
                formula.paint(ui, drawn.min);
            });
        }
        Err(why) => {
            let code = Set {
                code: true,
                ..Set::default()
            };
            ui.label(code.rich(ui, source));
            ui.label(
                Set::default()
                    .rich(ui, &why)
                    .color(ui.visuals().warn_fg_color),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;
    use indoc::indoc;

    use super::*;
    use crate::prose::LEADING;
    use crate::prose::testing::{MEASURE, bands, drawn, drawn_in, opened_by_a_click, pictures};
    use crate::prose::tree::parse;

    #[test]
    fn a_formula_is_math_however_it_is_marked() {
        let root = parse(indoc! {r"
            Inline $a^2$ here.

            $$
            a^2
            $$

            ```math
            a^2
            ```
        "})
        .expect("a tree");
        let Node::Paragraph(paragraph) = &root.children[0] else {
            panic!("a paragraph first: {:?}", root.children[0]);
        };
        assert!(
            matches!(&paragraph.children[1], Node::InlineMath(math) if math.value == "a^2"),
            "single dollars mark a formula in a line: {:?}",
            paragraph.children,
        );
        assert!(
            matches!(&root.children[1], Node::Math(math) if math.value == "a^2"),
            "double dollars mark one on lines of its own: {:?}",
            root.children[1],
        );
        assert!(
            matches!(&root.children[2], Node::Code(code) if code.lang.as_deref() == Some("math")),
            "and so does a fence that says math: {:?}",
            root.children[2],
        );

        let harness = drawn(indoc! {r"
            Inline $a^2$ here.

            $$
            a^2
            $$

            ```math
            a^2
            ```
        "});
        assert_eq!(pictures(&harness).len(), 3, "each is drawn as a formula");
        assert!(bands(&harness).is_empty(), "and the fence as no code");
    }

    #[test]
    fn a_formula_takes_a_quotes_dimmed_colour_and_a_links_own_and_opens_as_its_link() {
        let mut harness = drawn(indoc! {r"
            Plain $a$ and [linked $b$](https://example.com).

            > Quoted $c$.
        "});
        let visuals = harness.ctx.global_style().visuals.clone();
        let shelf = Kept::of(&harness.ctx);
        let typeset_in = |source: &str, ink: egui::Color32| {
            let key = egui::util::hash((source, false, ink));
            kept(&shelf.formulas, key, || (Err("not typeset".to_owned()), 1)).is_ok()
        };
        assert!(
            typeset_in("a", visuals.strong_text_color()),
            "plain, strong"
        );
        assert!(
            typeset_in("b", visuals.hyperlink_color),
            "in a link, the link's"
        );
        assert!(
            typeset_in("c", visuals.weak_text_color()),
            "in a quote, dimmed"
        );

        let linked = harness
            .get_by_role_and_label(egui::accesskit::Role::Link, "b")
            .rect();
        assert_eq!(
            opened_by_a_click(&mut harness, linked.center()),
            ["https://example.com"]
        );
    }

    #[test]
    fn a_tall_formula_after_copy_that_wrapped_onto_its_row_keeps_that_rows_baseline() {
        let (_, harness) = drawn_in(
            220.0,
            r"one two three four five six seven eight $\frac{a}{b}$ tail",
        );
        let (set, _) = typeset(r"\frac{a}{b}", false, egui::Color32::WHITE).expect("typeset");
        let down = set.baseline * BODY_SIZE * INLINE_MATH_SCALE / TYPESET_EM;
        let [picture] = pictures(&harness)[..] else {
            panic!("one formula drawn");
        };
        // Each row's baseline, and how many rows the text reading `starts` was laid out in.
        let baselines = |starts: &str| {
            let mut shapes = harness.output().shapes.iter();
            let found = shapes.find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(starts) => {
                    let rows = text.galley.rows.iter();
                    let each = rows.filter_map(|row| {
                        Some(text.pos.y + row.pos.y + row.row.glyphs.first()?.pos.y)
                    });
                    Some(each.collect::<Vec<_>>())
                }
                _ => None,
            });
            found.unwrap_or_else(|| panic!("`{starts}` is drawn"))
        };
        let (wrapped, after) = (baselines("one two"), baselines(" tail"));
        assert!(wrapped.len() > 1, "the copy wraps: {wrapped:?}");
        let formula = picture.top() + down;
        let (before, after) = (wrapped[wrapped.len() - 1], after[0]);
        assert!(
            (formula - before).abs() < 1.0 && (formula - after).abs() < 1.0,
            "one baseline for the copy before, the formula and the copy after: \
             {before}, {formula}, {after}"
        );
        let rows: Vec<f32> = wrapped.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            rows.iter().all(|gap| (gap - rows[0]).abs() < 0.5) && rows[0] > BODY_SIZE * LEADING,
            "and every line as far from the last, further than copy alone: {rows:?}"
        );
    }

    #[test]
    fn a_formula_in_a_line_sits_on_the_lines_baseline_and_one_of_its_own_in_the_middle() {
        let (set, _) =
            typeset(r"\frac{a}{b}", false, egui::Color32::WHITE).expect("a fraction is typeset");
        assert!(
            0.0 < set.baseline && set.baseline < set.size.y,
            "a fraction reaches over and under its baseline: {} of {}",
            set.baseline,
            set.size.y,
        );

        let harness = drawn(r"x $\frac{a}{b}$");
        let by = BODY_SIZE * INLINE_MATH_SCALE / TYPESET_EM;
        let inline = Typeset {
            baseline: set.baseline * by,
            size: set.size * by,
            ..set
        };
        let [picture] = pictures(&harness)[..] else {
            panic!("one formula drawn");
        };
        let paragraph = harness.get_by_label("x ").rect();
        assert!(
            picture.top() >= paragraph.top() - inline.size.y && inline.size.y > BODY_SIZE * LEADING,
            "the fraction is taller than a line of copy: {picture:?} beside {paragraph:?}"
        );
        let copy = harness.output().shapes.iter().find_map(|clipped| {
            let egui::Shape::Text(text) = &clipped.shape else {
                return None;
            };
            Some(text.pos.y + baseline(&text.galley)?)
        });
        let copy = copy.expect("the copy before the formula");
        assert!(
            (picture.top() + inline.baseline - copy).abs() < 1.0,
            "the formula's baseline is the copy's, {copy}: {picture:?} with it {} down",
            inline.baseline,
        );

        let harness = drawn(indoc! {r"
            Lead in.

            $$
            x + y
            $$
        "});
        let formula = harness.get_by_label("x + y").rect();
        let middle = harness.get_by_label("Lead in.").rect().left() + MEASURE / 2.0;
        assert!(
            (formula.center().x - middle).abs() < 1.0,
            "a formula of its own is in the middle of the measure: {formula:?}, {middle}",
        );
    }

    #[test]
    fn a_formula_that_cannot_be_typeset_is_shown_as_its_source_with_the_error() {
        let harness = drawn(indoc! {r"
            $$
            \notacommand{x}
            $$
        "});
        harness.get_by_label(r"\notacommand{x}");
        harness.get_by_label_contains("unknown command");
    }

    #[test]
    fn a_formula_is_drawn_with_its_strokes() {
        let harness = drawn(indoc! {r"
            Struck out: $\cancel{x}$.

            $$
            \boxed{y}
            $$
        "});
        assert_eq!(pictures(&harness).len(), 2, "both are drawn, as formulas");

        // How many pixels of `source`, drawn four to the unit, have ink on them.
        let inked = |source: &str| {
            let (set, _) = typeset(source, false, egui::Color32::WHITE).expect("typeset");
            let size = set
                .drawing
                .size()
                .to_int_size()
                .scale_by(4.0)
                .expect("a size");
            let mut canvas = tiny_skia::Pixmap::new(size.width(), size.height()).expect("room");
            let fourfold = tiny_skia::Transform::from_scale(4.0, 4.0);
            resvg::render(&set.drawing, fourfold, &mut canvas.as_mut());
            canvas
                .pixels()
                .iter()
                .filter(|pixel| pixel.alpha() > 0)
                .count()
        };
        let (plain, struck) = (inked("x"), inked(r"\cancel{x}"));
        assert!(
            struck > plain + plain / 4,
            "the stroke through it is drawn: {struck} pixels against {plain}"
        );
    }
}
