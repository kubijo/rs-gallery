//! Prose's fills and inks, how a run of text is set, and where its ink sits in a line.

use crate::diagnostic::Kind;

use super::{BODY_SIZE, CODE_SIZE, LEADING, scale};

/// The fills and inks prose has of its own,
/// for a dark style and for a light one.
///
/// egui's style has a background for code and one
/// for what is sunk, and no layers to set a table on.
pub(super) struct Look {
    pub(super) dark: bool,
    /// Inline code on a layer one step off the page,
    /// in text brighter than the copy around it,
    /// so it reads without a box that shouts.
    pub(super) code_fill: egui::Color32,
    pub(super) code_text: egui::Color32,
    /// A fence's tag, on a strip between
    /// the page's shade and the band's.
    pub(super) tag_fill: egui::Color32,
    /// A table on a layer of its own, its header
    /// an accent of that layer, its rows parted
    /// by a rule that is subtle on it.
    pub(super) table_fill: egui::Color32,
    pub(super) head_fill: egui::Color32,
    pub(super) row_rule: egui::Color32,
    /// Inline code in a cell, a layer up from the table's,
    /// where `code_fill` would not show.
    pub(super) cell_code_fill: egui::Color32,
}

impl Look {
    pub(super) const DARK: Self = Self {
        dark: true,
        code_fill: egui::Color32::from_gray(0x2A),
        code_text: egui::Color32::from_gray(0xD2),
        tag_fill: egui::Color32::from_gray(0x13),
        table_fill: egui::Color32::from_gray(0x26),
        head_fill: egui::Color32::from_gray(0x39),
        row_rule: egui::Color32::from_gray(0x39),
        cell_code_fill: egui::Color32::from_gray(0x39),
    };
    const LIGHT: Self = Self {
        dark: false,
        code_fill: egui::Color32::from_gray(0xE8),
        code_text: egui::Color32::from_gray(0x16),
        tag_fill: egui::Color32::from_gray(0xED),
        table_fill: egui::Color32::from_gray(0xF4),
        head_fill: egui::Color32::from_gray(0xE0),
        row_rule: egui::Color32::from_gray(0xE0),
        cell_code_fill: egui::Color32::from_gray(0xE0),
    };

    pub(super) fn of(ui: &egui::Ui) -> &'static Self {
        if ui.visuals().dark_mode {
            &Self::DARK
        } else {
            &Self::LIGHT
        }
    }

    /// A token's colour: the one the test report's
    /// page gives its kind, dark or light.
    pub(super) fn token(&self, kind: Kind) -> egui::Color32 {
        let (dark, light) = match kind {
            Kind::Keyword => (0xBC_8C_FF, 0x8A_3F_BF),
            Kind::Function => (0x58_A6_FF, 0x1F_5F_BF),
            Kind::Macro => (0x39_C5_CF, 0x0B_7A_85),
            Kind::String => (0x3F_B9_50, 0x1A_7A_42),
            Kind::Comment | Kind::Attribute => (0x8E_95_A3, 0x4C_52_60),
            Kind::Type | Kind::Label => (0xE3_B3_41, 0x9A_62_00),
            Kind::Constant => (0xF0_88_3E, 0xB5_45_2B),
            Kind::Name | Kind::Tick => return self.code_text,
        };
        let [_, red, green, blue] = u32::to_be_bytes(if self.dark { dark } else { light });
        egui::Color32::from_rgb(red, green, blue)
    }
}

/// How a run of inline text is set, as the nodes around it ask.
#[derive(Clone, Copy, Default)]
pub(super) struct Set<'a> {
    pub(super) italics: bool,
    pub(super) strong: bool,
    pub(super) struck: bool,
    pub(super) code: bool,
    pub(super) size: Option<f32>,
    pub(super) link: Option<&'a str>,
    /// Points added to each line's height, for a paragraph with a formula taller than a line.
    /// On every piece of it, as egui sizes a wrapped label's later rows by the text alone.
    pub(super) lead: f32,
}

impl Set<'_> {
    pub(super) fn rich(&self, ui: &egui::Ui, text: &str) -> egui::RichText {
        let scale = scale(ui);
        let size = self.size.unwrap_or(BODY_SIZE) * scale;
        let mut rich = egui::RichText::new(text)
            .size(size)
            .line_height(Some(size * LEADING + self.lead));
        if self.code {
            // On its own line height: in the copy's taller one its glyphs
            // sit at the top, and the fill behind them hangs low.
            rich = rich
                .monospace()
                .size(CODE_SIZE * scale)
                .color(Look::of(ui).code_text)
                .line_height(None);
        }
        if self.italics {
            rich = rich.italics();
        }
        if self.strong {
            rich = rich.strong();
        }
        if self.struck {
            rich = rich.strikethrough();
        }
        rich
    }
}

/// Where the ink of a line of copy sits in the line egui gives it.
///
/// egui centres a line by its font's box, and the bundled Ubuntu's box
/// has more room under the baseline than over a capital,
/// so text set by the box alone rides high beside a bar, a dot or an icon.
pub(super) struct Ink {
    /// How far to set a line down for its capitals to sit mid-line.
    pub(super) drop: f32,
    /// The middle of a lowercase letter, from the top of a line so set down.
    pub(super) lowercase_middle: f32,
}

impl Ink {
    /// Of copy whose size, before the reader's scale, is `size`.
    pub(super) fn of(ui: &egui::Ui, size: f32) -> Self {
        let sized = Set {
            size: Some(size),
            ..Set::default()
        };
        let capital = one_line(ui, sized.rich(ui, "H"));
        let drop = drop_of(&capital);
        let box_top = (size * LEADING * scale(ui) - capital.size().y) / 2.0 + drop;
        let lowercase = one_line(ui, sized.rich(ui, "x"));
        Self {
            drop,
            lowercase_middle: box_top + lowercase.mesh_bounds.center().y,
        }
    }
}

/// How far down a line holding `capital` alone has to go
/// for the letter to have as much of the line over it as under.
pub(super) fn drop_of(capital: &egui::Galley) -> f32 {
    let over = capital.mesh_bounds.top();
    let under = capital.size().y - capital.mesh_bounds.bottom();
    ((under - over) / 2.0).max(0.0)
}

/// `rich` laid out on one line, to be measured and painted by hand.
pub(super) fn one_line(ui: &egui::Ui, rich: egui::RichText) -> std::sync::Arc<egui::Galley> {
    let unwrapped = Some(egui::TextWrapMode::Extend);
    egui::WidgetText::from(rich).into_galley(
        ui,
        unwrapped,
        f32::INFINITY,
        egui::FontSelection::Default,
    )
}

/// How far under a galley's top its first line's baseline is.
pub(super) fn baseline(galley: &egui::Galley) -> Option<f32> {
    let line = galley.rows.first()?;
    Some(line.pos.y + line.row.glyphs.first()?.pos.y)
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;

    use super::*;
    use crate::prose::{show, testing::colours_of};

    #[test]
    fn under_a_light_style_code_is_dark_on_light() {
        let mut harness = Harness::new_ui(|ui| {
            let page = indoc::indoc! {"
                Set `mask` here.

                ```rust
                let a = 1;
                ```
            "};
            show(ui, egui::Id::unique("prose"), page);
        });
        harness.ctx.set_visuals(egui::Visuals::light());
        harness.run_steps(3);
        assert_eq!(colours_of(&harness, "mask"), [Look::LIGHT.code_text]);
        let inks = colours_of(&harness, "let a = 1;");
        assert!(
            inks.contains(&Look::LIGHT.token(Kind::Keyword))
                && !inks.contains(&Look::DARK.code_text),
            "a fence in the light page's colours: {inks:?}"
        );
    }
}
