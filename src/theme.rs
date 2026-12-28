//! The shell's look, each value named for what it is for: a draw site
//! asks for a panel's surface, muted text or a gap between neighbours,
//! never a colour or a number of points.
//!
//! Panels are islands of one tone parted by gutters of a darker one,
//! after the scheme of ArtCraft's Pro theme (`storytold/craft-libs`,
//! `crates/theme`): what parts two regions is the background
//! showing between them, not a line drawn on top.
//!
//! The canvas is the catalog's, not the shell's: [`surface::CANVAS`]
//! is what every capture is drawn on, so it changes only with
//! the captures, and [`chrome`] stops at the canvas's edge.

use std::sync::Arc;

/// What things sit on.
pub(crate) mod surface {
    use egui::Color32;

    /// Behind the panels, showing between them as the gutters that part them.
    pub(crate) const BACKGROUND: Color32 = Color32::from_gray(0x1e);
    /// The scene's ground, in the window and in every capture.
    pub(crate) const CANVAS: Color32 = Color32::from_gray(0x1a);
    /// Panels and rails.
    pub(crate) const PANEL: Color32 = Color32::from_gray(0x32);
    /// The window's title bar: the background the panels stand on,
    /// so the bar frames them and its gutter under it is no line.
    pub(crate) const TITLE_BAR: Color32 = BACKGROUND;
    /// A panel's header band, a step under the panel it heads.
    pub(crate) const HEADER: Color32 = Color32::from_gray(0x26);
    /// Popups, menus and the shell's own windows.
    pub(crate) const RAISED: Color32 = Color32::from_gray(0x3c);
    /// Under a popup, to part it from what it covers.
    pub(crate) const POPUP_SHADOW: egui::Shadow = egui::Shadow {
        offset: [2, 4],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(96),
    };
    /// Fields and wells, a step under what holds them.
    pub(crate) const SUNKEN: Color32 = Color32::from_gray(0x24);
    /// A filled control at rest.
    pub(crate) const CONTROL: Color32 = Color32::from_gray(0x42);
}

/// What parts and outlines.
pub(crate) mod line {
    use egui::Color32;

    /// Between neighbouring regions: the background
    /// showing through, so each reads as an island.
    pub(crate) const DIVIDER: Color32 = super::surface::BACKGROUND;
    /// How wide a gutter between regions is.
    pub(crate) const DIVIDER_WIDTH: f32 = 2.0;
    /// A control's edge or groove, and a track not travelled yet.
    pub(crate) const CONTROL_EDGE: Color32 = Color32::from_gray(0x4a);
    /// Between groups of controls in one bar: short of the bar's ends, so it parts
    /// what is in the bar without cutting the bar in two.
    pub(crate) const SEPARATOR: Color32 = Color32::from_gray(0x48);
    /// A separator on an accent's fill: its ink, faded.
    pub(crate) const SEPARATOR_ON_FILL: Color32 = Color32::from_rgba_premultiplied(89, 89, 89, 89);
    /// How much of its bar's height a separator spans.
    pub(crate) const SEPARATOR_SPAN: f32 = 0.75;
}

/// Ink, in the levels a reader tells apart.
pub(crate) mod text {
    use egui::Color32;

    /// Titles and what a reader acts on.
    pub(crate) const NORMAL: Color32 = Color32::from_gray(0xde);
    /// Labels and running text.
    pub(crate) const MUTED: Color32 = Color32::from_gray(0xd5);
    /// Hints, secondary notes, and glyphs that recede until hovered.
    pub(crate) const FAINT: Color32 = Color32::from_gray(0xac);
    /// On an accent's fill.
    pub(crate) const ON_FILL: Color32 = Color32::WHITE;
}

/// How a control or a row answers the pointer.
pub(crate) mod state {
    use egui::Color32;

    pub(crate) const HOVER: Color32 = Color32::from_gray(0x4e);
    /// A hover laid over what is under it, an accent's fill or a row's own:
    /// faint white, so what is under it brightens and stays itself.
    pub(crate) const HOVER_OVERLAY: Color32 = Color32::from_rgba_premultiplied(38, 38, 38, 38);
    pub(crate) const PRESSED: Color32 = Color32::from_gray(0x5a);
    /// A picked row; neutral, as the accent is kept for focus and links.
    pub(crate) const SELECTED: Color32 = Color32::from_gray(0x52);
    /// Every other row of a list, a quarter of the way to a hover.
    pub(crate) const STRIPE: Color32 = Color32::from_gray(0x37);
}

/// Colour that says something.
pub(crate) mod accent {
    use egui::Color32;

    /// Keyboard focus, links and the text cursor.
    pub(crate) const FOCUS: Color32 = Color32::from_rgb(0x37, 0x8e, 0xf0);
    /// A play holding the canvas: deep enough for white text, as the dark theme's
    /// font atlas draws dark text on a light fill thin.
    pub(crate) const PLAYING: Color32 = Color32::from_rgb(0xb8, 0x5a, 0x00);
    /// The action that runs a play.
    pub(crate) const RUN: Color32 = Color32::from_rgb(0x2e, 0x8c, 0x40);
    /// What cannot be taken back, under the pointer: closing the window.
    pub(crate) const DANGER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);
    /// A folder of scenes in the sidebar, and a scene in it.
    pub(crate) const FOLDER: Color32 = Color32::from_rgb(0xc8, 0x9b, 0x3c);
    pub(crate) const SCENE: Color32 = Color32::from_rgb(0x6c, 0x9c, 0xd8);
}

/// How something came out, or that it is still going: a play's steps,
/// a rebuild, a frame's cost. Light enough to read as ink on a panel.
pub(crate) mod status {
    use egui::Color32;

    pub(crate) const OK: Color32 = Color32::from_rgb(0x4a, 0xde, 0x80);
    /// Came out, short of what was asked: a screenshot within its budget, a slow frame.
    pub(crate) const WARN: Color32 = Color32::from_rgb(0xfa, 0xcc, 0x15);
    pub(crate) const BAD: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
    pub(crate) const BUSY: Color32 = Color32::from_rgb(0xf0, 0xa6, 0x3a);
}

/// Gaps, in the few steps the shell spaces things by.
pub(crate) mod space {
    /// Between parts of one thing: an icon and its label.
    pub(crate) const INLINE: f32 = 4.0;
    /// Between neighbouring controls, and around a run's steps.
    pub(crate) const ITEM: f32 = 8.0;
    /// From a panel's edge to what it holds, a header's title included.
    pub(crate) const INSET: f32 = 12.0;
    /// Inside a button in a bar: tight, so the button sits within a bar's height.
    pub(crate) const BAR_BUTTON: egui::Vec2 = egui::vec2(INLINE, 1.0);
    /// Around a panel's body: its inset at the sides, an item's gap at top and bottom.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "whole points, well inside an i8"
    )]
    pub(crate) const PANEL: egui::Margin = egui::Margin::symmetric(INSET as i8, ITEM as i8);
}

/// Heights and corners.
pub(crate) mod size {
    /// The window's own title bar.
    pub(crate) const TITLE_BAR: f32 = 28.0;
    /// A panel's header.
    pub(crate) const HEADER: f32 = 30.0;
    /// A row picked from a list, a control high.
    pub(crate) const ROW: f32 = 24.0;
    /// A row with room to breathe,
    /// for a short list of what is acted on.
    pub(crate) const ROOMY_ROW: f32 = 32.0;
    /// The corners of a control: square, where ArtCraft's Pro rounds them by 3.
    pub(crate) const CONTROL_RADIUS: u8 = 0;
    /// A panel title's type size.
    pub(crate) const TITLE_TEXT: f32 = 13.0;
    /// The window's title's type size, in its title bar.
    pub(crate) const WINDOW_TITLE_TEXT: f32 = 11.0;
    /// An icon beside text, or alone on a control as small as a row.
    pub(crate) const ICON: f32 = 12.0;
    /// An icon alone on a control as tall as a bar. Phosphor's regular strokes are a sixteenth
    /// of the icon wide: at 16 they are a whole pixel, and under it they are drawn as a blur.
    pub(crate) const GLYPH: f32 = 16.0;
}

/// `from` mixed toward `to` by `at`, 0 to 1, in OKLCh: halfway between two hues
/// is a hue between them as vivid as they are, not the grey or brown a mix of their channels,
/// or a straight line through OKLab, passes through. A grey takes the other colour's hue.
///
/// ```
/// use gallery::egui::Color32;
///
/// let amber = gallery::mix(Color32::GREEN, Color32::RED, 0.5);
/// ```
pub fn mix(from: egui::Color32, to: egui::Color32, at: f32) -> egui::Color32 {
    use palette::{IntoColor as _, Mix as _, Oklcha, Srgba};

    /// Under this a colour is a grey, its hue only rounding.
    const GREY: f32 = 1e-3;
    let oklch = |colour: egui::Color32| -> Oklcha {
        let [r, g, b, a] = colour.to_srgba_unmultiplied();
        Srgba::new(r, g, b, a)
            .into_format::<f32, f32>()
            .into_linear()
            .into_color()
    };
    let (mut from, mut to) = (oklch(from), oklch(to));
    // A grey takes the other's hue, or a mix toward white would swing through red.
    if from.chroma < GREY {
        from.hue = to.hue;
    }
    if to.chroma < GREY {
        to.hue = from.hue;
    }
    let mixed: Srgba<f32> = from.mix(to, at.clamp(0.0, 1.0)).into_color();
    let [r, g, b, a]: [u8; 4] = mixed.into_format::<u8, u8>().into();
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// An accent's fill under the pointer: the accent, a little toward white.
pub(crate) fn lit(accent: egui::Color32) -> egui::Color32 {
    mix(accent, egui::Color32::WHITE, 0.15)
}

/// The shell's look on `ui` and all it holds,
/// and on what opens over it while the [`Look`] lives.
/// The canvas puts the catalog's own style back before a scene draws.
pub(crate) fn chrome(ui: &mut egui::Ui) -> Look {
    let family = shell_family(ui.ctx(), crate::fonts::SHELL);
    dress(ui.style_mut(), &family);
    Look::over(ui.ctx(), &family)
}

fn dress(style: &mut egui::Style, family: &egui::FontFamily) {
    chrome_visuals(&mut style.visuals);
    style.override_font_id = None;
    style.override_text_style = None;
    // The shell's bars are laid out for these sizes.
    style.text_styles = egui::style::default_text_styles();
    for (style, font) in &mut style.text_styles {
        if *style != egui::TextStyle::Monospace {
            font.family = family.clone();
        }
    }
}

/// The shell's look on the context, whose style egui gives
/// to tooltips, popups and dialogs whatever they open over.
/// The catalog's comes back as this is dropped.
#[must_use = "what opens over the shell has its look only while this lives"]
pub(crate) struct Look {
    ctx: egui::Context,
    /// By theme: the catalog's styles,
    /// or the shell's while a scene draws.
    aside: [Arc<egui::Style>; 2],
}

pub(crate) const THEMES: [egui::Theme; 2] = [egui::Theme::Dark, egui::Theme::Light];

impl Look {
    fn over(ctx: &egui::Context, family: &egui::FontFamily) -> Self {
        let aside = THEMES.map(|theme| {
            let mut style = ctx.style_of(theme);
            let on_popups = Arc::make_mut(&mut style);
            dress(on_popups, family);
            raise(&mut on_popups.visuals);
            style
        });
        let ctx = ctx.clone();
        let mut look = Self { ctx, aside };
        look.swap();
        look
    }

    /// Have `draw` find the catalog's style on the context,
    /// and keep what it changes there.
    pub(crate) fn lifted<R>(&mut self, draw: impl FnOnce() -> R) -> R {
        self.swap();
        let drawn = draw();
        self.swap();
        drawn
    }

    fn swap(&mut self) {
        for (theme, aside) in THEMES.into_iter().zip(&mut self.aside) {
            let shown = self.ctx.style_of(theme);
            show_numbers_as(aside, shown.visuals.numeric_color_space);
            self.ctx
                .set_style_of(theme, std::mem::replace(aside, shown));
        }
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        self.swap();
    }
}

/// Carry over whether a colour picker shows U8 or F,
/// a reader's choice that egui keeps on the context's styles.
pub(crate) fn show_numbers_as(
    style: &mut Arc<egui::Style>,
    numbers: egui::style::NumericColorSpace,
) {
    if style.visuals.numeric_color_space != numbers {
        Arc::make_mut(style).visuals.numeric_color_space = numbers;
    }
}

/// The shell's font family `name`, or egui's proportional one
/// where a catalog set fonts of its own without it:
/// egui draws only boxes in a family it has no fonts for.
pub(crate) fn shell_family(ctx: &egui::Context, name: &str) -> egui::FontFamily {
    let family = egui::FontFamily::Name(name.into());
    if ctx.fonts(|fonts| fonts.families().contains(&family)) {
        family
    } else {
        egui::FontFamily::Proportional
    }
}

/// egui's visuals for the shell's panels, from the roles above,
/// over whatever theme the catalog gives its scenes.
fn chrome_visuals(visuals: &mut egui::Visuals) {
    visuals.panel_fill = surface::PANEL;
    visuals.window_fill = surface::RAISED;
    visuals.window_stroke = egui::Stroke::new(1.0, surface::RAISED);
    visuals.menu_corner_radius = egui::CornerRadius::same(size::CONTROL_RADIUS);
    visuals.popup_shadow = surface::POPUP_SHADOW;
    visuals.override_text_color = None;
    visuals.button_frame = true;
    visuals.extreme_bg_color = surface::SUNKEN;
    visuals.text_edit_bg_color = None;
    visuals.code.bg_color = surface::SUNKEN;
    visuals.faint_bg_color = state::STRIPE;
    visuals.hyperlink_color = accent::FOCUS;
    visuals.selection.bg_fill = state::SELECTED;
    visuals.selection.stroke.color = text::NORMAL;
    visuals.weak_text_color = Some(text::FAINT);
    visuals.error_fg_color = status::BAD;
    visuals.warn_fg_color = status::WARN;
    visuals.text_cursor.stroke.color = accent::FOCUS;
    visuals.handle_shape = egui::style::HandleShape::Circle;
    visuals.slider_trailing_fill = true;
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = surface::PANEL;
    widgets.noninteractive.weak_bg_fill = surface::PANEL;
    widgets.noninteractive.bg_stroke = egui::Stroke::new(line::DIVIDER_WIDTH, line::DIVIDER);
    widgets.noninteractive.fg_stroke.color = text::MUTED;
    for (look, fill, ink) in [
        (&mut widgets.inactive, surface::CONTROL, text::NORMAL),
        (&mut widgets.hovered, state::HOVER, egui::Color32::WHITE),
        (&mut widgets.active, state::PRESSED, egui::Color32::WHITE),
        (&mut widgets.open, state::HOVER, text::NORMAL),
    ] {
        look.bg_fill = fill;
        look.weak_bg_fill = fill;
        look.bg_stroke = egui::Stroke::NONE;
        look.fg_stroke.color = ink;
        look.corner_radius = egui::CornerRadius::same(size::CONTROL_RADIUS);
    }
}

/// Controls as far off a popup as [`chrome_visuals`] has them off a panel.
fn raise(visuals: &mut egui::Visuals) {
    const STEP: u8 = surface::RAISED.r() - surface::PANEL.r();
    let raised = |fill: egui::Color32| egui::Color32::from_gray(fill.r() + STEP);
    visuals.selection.bg_fill = raised(visuals.selection.bg_fill);
    let widgets = &mut visuals.widgets;
    for look in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        look.bg_fill = raised(look.bg_fill);
        look.weak_bg_fill = raised(look.weak_bg_fill);
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    /// How far apart two colours are, channel by channel, at most.
    fn off(a: Color32, b: Color32) -> u8 {
        let (a, b) = (a.to_array(), b.to_array());
        (0..4).map(|at| a[at].abs_diff(b[at])).max().unwrap_or(0)
    }

    #[test]
    fn the_context_has_the_catalogs_style_only_while_a_scene_draws_and_keeps_its_changes() {
        let ctx = egui::Context::default();
        let fills = || THEMES.map(|theme| ctx.style_of(theme).visuals.window_fill);
        let (catalogs, shells) = (fills(), [surface::RAISED; 2]);
        let changed = [Color32::RED, Color32::BLUE];
        assert!(!catalogs.contains(&shells[0]), "or this says nothing");
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut look = chrome(ui);
            assert_eq!(fills(), shells);
            look.lifted(|| {
                assert_eq!(fills(), catalogs);
                for (theme, fill) in THEMES.into_iter().zip(changed) {
                    ctx.style_mut_of(theme, |style| style.visuals.window_fill = fill);
                }
            });
            assert_eq!(fills(), shells);
        });
        output.textures_delta.clear();
        assert_eq!(fills(), changed);
    }

    #[test]
    fn a_popup_and_its_controls_are_the_shells_whatever_the_catalogs_are() {
        let ctx = egui::Context::default();
        ctx.style_mut_of(egui::Theme::Light, |style| {
            style.visuals.override_text_color = Some(Color32::RED);
            style.visuals.text_edit_bg_color = Some(Color32::WHITE);
            style.visuals.button_frame = false;
            style.override_text_style = Some(egui::TextStyle::Small);
            style.text_styles.clear();
        });
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _look = chrome(ui);
            let [dark, light] = THEMES.map(|theme| {
                let style = ctx.style_of(theme);
                let visuals = &style.visuals;
                let fonts = (style.text_styles.clone(), style.override_text_style.clone());
                let field = (visuals.text_color(), visuals.text_edit_bg_color());
                let fill = visuals.widgets.inactive.weak_bg_fill;
                let button = visuals.button_frame.then_some(fill);
                (egui::Frame::popup(&style), (fonts, field), button)
            });
            assert_eq!(dark, light);
            let (popup, _, button) = dark;
            assert_eq!(popup.corner_radius, egui::CornerRadius::ZERO);
            let lighter = button.is_some_and(|fill| fill.r() > surface::CONTROL.r());
            assert!(lighter, "a button stands out on a popup: {button:?}");
        });
        output.textures_delta.clear();
    }

    #[test]
    fn a_mix_starts_and_ends_at_its_colours() {
        let (from, to) = (status::OK, status::BAD);
        assert!(
            off(mix(from, to, 0.0), from) <= 1,
            "{:?}",
            mix(from, to, 0.0)
        );
        assert!(off(mix(from, to, 1.0), to) <= 1, "{:?}", mix(from, to, 1.0));
    }

    #[test]
    fn halfway_between_two_hues_is_a_colour_not_a_grey() {
        let [r, g, b, _] = mix(status::OK, status::BAD, 0.5).to_array();
        let spread = r.max(g).max(b) - r.min(g).min(b);
        assert!(
            spread > 100,
            "green into red keeps its saturation midway: {r} {g} {b}"
        );
        assert!(r > b && g > b, "and is warm, between them: {r} {g} {b}");
    }

    #[test]
    fn a_mix_toward_white_keeps_the_colours_hue() {
        let [r, g, b, _] = lit(accent::RUN).to_array();
        assert!(g > r && g > b, "a green lit is still green: {r} {g} {b}");
    }
}
