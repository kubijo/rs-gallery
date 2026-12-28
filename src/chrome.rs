//! The shell's own building blocks, each drawn from [`crate::theme`]'s roles
//! and each shown on its own in the `Shell /` scenes.

use crate::theme::{self, line, size, space, state, surface, text};

/// A panel's header: a band [`size::HEADER`] tall with its gutter under it,
/// a title and a note at its start, and its controls laid out from its end.
///
/// ```ignore
/// Bar::titled("Actions").show(ui, |ui| ui.button("Clear").clicked());
/// ```
#[derive(Clone, Copy)]
pub(crate) struct Bar<'a> {
    fill: egui::Color32,
    title: Option<&'a str>,
    note: Option<&'a str>,
    flush_end: bool,
}

impl<'a> Bar<'a> {
    /// A bar with nothing at its start.
    pub(crate) const fn new() -> Self {
        Self {
            fill: surface::HEADER,
            title: None,
            note: None,
            flush_end: false,
        }
    }

    pub(crate) const fn titled(title: &'a str) -> Self {
        Self {
            title: Some(title),
            ..Self::new()
        }
    }

    /// In `fill` rather than a header's own: a bar that says something by its colour.
    pub(crate) const fn fill(self, fill: egui::Color32) -> Self {
        Self { fill, ..self }
    }

    /// Fainter words after the title, saying what the panel is for.
    pub(crate) const fn note(self, note: &'a str) -> Self {
        Self {
            note: Some(note),
            ..self
        }
    }

    /// Its last control meets the bar's end, with no inset and no gap between its controls:
    /// for cells as tall as the bar, that keep their own room.
    pub(crate) const fn flush_end(self) -> Self {
        Self {
            flush_end: true,
            ..self
        }
    }

    /// The bar across the top of `ui`, then `trailing`'s controls from its end, right to left.
    /// `ui` goes on under the bar's gutter.
    /// The title and note take what room the controls leave, the title cut short to fit
    /// and the note left out where there is too little of it.
    pub(crate) fn show<R>(self, ui: &mut egui::Ui, trailing: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let mut holder = self.band(ui);
        let inside = holder.max_rect();
        let mut end = holder.new_child(
            egui::UiBuilder::new()
                .max_rect(inside)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        end.spacing_mut().button_padding = space::BAR_BUTTON;
        if self.flush_end {
            end.spacing_mut().item_spacing.x = 0.0;
            end.add_space(-space::INSET);
        }
        let controls = trailing(&mut end);
        // Never past its own start: controls that fill the bar leave the title no room at all.
        let before = end.min_rect().left().min(inside.right()) - space::ITEM;
        let start = inside.with_max_x(before.max(inside.left()));
        self.start(&mut holder, start);
        controls
    }

    /// The bar across the top of `ui`, then `leading`'s content after its title, left to right.
    pub(crate) fn show_leading<R>(
        self,
        ui: &mut egui::Ui,
        leading: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        let mut holder = self.band(ui);
        let inside = holder.max_rect();
        leading(&mut self.start(&mut holder, inside))
    }

    /// The title and the note across `room`, from its start: what goes on after them.
    fn start(self, ui: &mut egui::Ui, room: egui::Rect) -> egui::Ui {
        /// The least of a note worth showing: under it, a cut note says nothing.
        const NOTE_LEAST: f32 = 48.0;
        let mut start = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(room)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        start.set_clip_rect(room.intersect(ui.clip_rect()));
        start.spacing_mut().button_padding = space::BAR_BUTTON;
        if let Some(title) = self.title {
            let font = title_font(&start);
            let title = egui::RichText::new(title).color(text::NORMAL).font(font);
            start.add(egui::Label::new(title).truncate());
        }
        if let Some(note) = self.note
            && start.available_width() >= NOTE_LEAST
        {
            start.add(egui::Label::new(egui::RichText::new(note).weak()).truncate());
        }
        start
    }

    /// Paints the band and its gutter where `ui` has got to, moves `ui` on past both,
    /// and gives back the band's inside, inset at its sides, for what the bar holds.
    /// Every bar takes `ui` this one child however it is shown: egui numbers the widgets after it
    /// by how many children came before, so a bar of two children here and one there
    /// would give the scene under the canvas's header new ids, and its focus, once a play ended.
    fn band(self, ui: &mut egui::Ui) -> egui::Ui {
        let area = ui.available_rect_before_wrap();
        let bar = egui::Rect::from_min_size(area.min, egui::vec2(area.width(), size::HEADER));
        ui.painter().rect_filled(bar, 0.0, self.fill);
        // The gutter in a band of its own right under the bar, and what the header heads
        // right under that: the room between two items would show as a strip of the panel's ground.
        let gutter = egui::Rect::from_x_y_ranges(
            area.x_range(),
            egui::Rangef::new(bar.bottom(), bar.bottom() + line::DIVIDER_WIDTH),
        );
        ui.painter().rect_filled(gutter, 0.0, line::DIVIDER);
        let between = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
        ui.advance_cursor_after_rect(bar.union(gutter));
        ui.spacing_mut().item_spacing.y = between;
        ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(egui::vec2(space::INSET, 0.0))))
    }
}

/// A short upright rule in a bar's row, parting one group of its controls from the next:
/// [`line::SEPARATOR_SPAN`] of the bar's height, a physical pixel wide, in `color`.
pub(crate) fn separator(ui: &mut egui::Ui, color: egui::Color32) {
    let height = ui.max_rect().height();
    let (cell, _) = ui.allocate_exact_size(egui::vec2(space::ITEM, height), egui::Sense::hover());
    let span = height * line::SEPARATOR_SPAN;
    hairline_down(
        ui,
        cell.center().x,
        egui::Rangef::new(cell.center().y - span / 2.0, cell.center().y + span / 2.0),
        color,
    );
}

/// A rule across `x`, one physical pixel tall, in the pixel row from `y` snapped to the grid:
/// a point's line at a display scale such as 1.25 spans two pixel rows and bleeds into its neighbours.
pub(crate) fn hairline_across(ui: &egui::Ui, x: egui::Rangef, y: f32, color: egui::Color32) {
    let (at, pixel) = snapped(ui, y);
    let rule = egui::Rect::from_x_y_ranges(x, egui::Rangef::new(at, at + pixel));
    ui.painter().rect_filled(rule, 0.0, color);
}

/// [`hairline_across`] turned upright: down `y`, one physical pixel wide from `x`.
pub(crate) fn hairline_down(ui: &egui::Ui, x: f32, y: egui::Rangef, color: egui::Color32) {
    let (at, pixel) = snapped(ui, x);
    let rule = egui::Rect::from_x_y_ranges(egui::Rangef::new(at, at + pixel), y);
    ui.painter().rect_filled(rule, 0.0, color);
}

/// `at` on the pixel grid, and how wide a physical pixel is in points.
fn snapped(ui: &egui::Ui, at: f32) -> (f32, f32) {
    let ppp = ui.pixels_per_point();
    (
        egui::emath::GuiRounding::round_to_pixels(at, ppp),
        1.0 / ppp,
    )
}

/// A cell with one icon on it, clicked as a button:
/// square and as tall as its bar or row, or across a rect it is given.
///
/// ```ignore
/// IconCell::new(&icons.pop_out, "Pop out").glyph(size::GLYPH).show(ui).clicked()
/// ```
#[derive(Clone, Copy)]
pub(crate) struct IconCell<'a> {
    icon: &'a crate::svg::Icon,
    label: &'a str,
    glyph: f32,
    rest: Option<egui::Color32>,
    hot: egui::Color32,
    ink: egui::Color32,
    hot_ink: egui::Color32,
    shown: bool,
    id_salt: Option<&'a str>,
}

impl<'a> IconCell<'a> {
    /// `label` is what a screen reader says of it, and a play finds it by.
    pub(crate) const fn new(icon: &'a crate::svg::Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            glyph: size::ICON,
            rest: None,
            hot: state::HOVER,
            ink: text::MUTED,
            hot_ink: text::NORMAL,
            shown: true,
            id_salt: None,
        }
    }

    /// What tells it apart in place of its label, for a cell whose label changes
    /// as it is used: one widget to egui, and to a screen reader, whatever it reads.
    pub(crate) const fn id_salt(self, salt: &'a str) -> Self {
        Self {
            id_salt: Some(salt),
            ..self
        }
    }

    pub(crate) const fn glyph(self, glyph: f32) -> Self {
        Self { glyph, ..self }
    }

    /// Filled with `rest` at rest, `None` for bare, and `hot` under the pointer or pressed.
    pub(crate) const fn fill(self, rest: Option<egui::Color32>, hot: egui::Color32) -> Self {
        Self { rest, hot, ..self }
    }

    /// Its icon in `ink`, and `hot` under the pointer.
    pub(crate) const fn ink(self, ink: egui::Color32, hot: egui::Color32) -> Self {
        Self {
            ink,
            hot_ink: hot,
            ..self
        }
    }

    /// Drawn only where `wanted`, or under the pointer or focused itself;
    /// there to be clicked and tabbed to either way.
    pub(crate) const fn shown(self, wanted: bool) -> Self {
        Self {
            shown: wanted,
            ..self
        }
    }

    /// A square as tall as `ui`'s row, where `ui` has got to.
    pub(crate) fn show(self, ui: &mut egui::Ui) -> egui::Response {
        let side = ui.max_rect().height();
        let (cell, response) =
            ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
        self.paint(ui, cell, response)
    }

    /// Across `cell`, which `ui` has not laid out.
    pub(crate) fn show_at(self, ui: &egui::Ui, cell: egui::Rect) -> egui::Response {
        let response = ui.interact(
            cell,
            ui.make_persistent_id(self.id_salt.unwrap_or(self.label)),
            egui::Sense::click(),
        );
        self.paint(ui, cell, response)
    }

    fn paint(self, ui: &egui::Ui, cell: egui::Rect, response: egui::Response) -> egui::Response {
        let enabled = ui.is_enabled();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, self.label));
        let hot = response.hovered() || response.is_pointer_button_down_on();
        if self.shown || hot || response.has_focus() {
            let fill = if hot { Some(self.hot) } else { self.rest };
            if let Some(fill) = fill {
                ui.painter().rect_filled(cell, 0.0, fill);
            }
            let ink = if response.hovered() {
                self.hot_ink
            } else {
                self.ink
            };
            let drawn = egui::Rect::from_center_size(cell.center(), egui::Vec2::splat(self.glyph));
            self.icon.paint(ui.painter(), drawn, ink);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// A cell with a word on it, and an icon before it if given, clicked as a button:
/// as tall as its bar and square. On a bar's own ground it is bare until hovered
/// and filled while `selected`, as a bar's other cells are; it can stand on an accent's fill
/// or be filled with one instead.
#[derive(Clone, Copy)]
pub(crate) struct TextCell<'a> {
    text: &'a str,
    selected: bool,
    icon: Option<&'a crate::svg::Icon>,
    look: Look,
    inset: f32,
}

/// What a [`TextCell`] stands on, and so how it answers the pointer.
#[derive(Clone, Copy)]
enum Look {
    /// A bar's own ground: bare, filled as a row is when hovered or picked.
    Bar,
    /// An accent's fill: in the ink drawn on it, brightening it under the pointer.
    OnFill,
    /// Filled with this accent itself.
    Accent(egui::Color32),
}

impl<'a> TextCell<'a> {
    pub(crate) const fn new(text: &'a str) -> Self {
        Self {
            text,
            selected: false,
            icon: None,
            look: Look::Bar,
            inset: space::INSET,
        }
    }

    /// Room either side of what it reads, [`space::INSET`] unless told:
    /// a cell among several on a crowded bar takes less.
    pub(crate) const fn inset(self, inset: f32) -> Self {
        Self { inset, ..self }
    }

    /// Filled with `accent` at rest, brighter under the pointer, in the ink drawn on it:
    /// the one action a bar stands for.
    pub(crate) const fn accent(self, accent: egui::Color32) -> Self {
        Self {
            look: Look::Accent(accent),
            ..self
        }
    }

    /// With `icon` before its word.
    pub(crate) const fn icon(self, icon: &'a crate::svg::Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    /// On a bar filled with an accent: in the ink drawn on it,
    /// and brightening the accent under the pointer rather than greying it.
    pub(crate) const fn on_fill(self) -> Self {
        Self {
            look: Look::OnFill,
            ..self
        }
    }

    /// Filled as picked: one of a group shown, or a toggle that is on.
    pub(crate) const fn selected(self, selected: bool) -> Self {
        Self { selected, ..self }
    }

    /// Shown filled while `on`, and turning it over on a click.
    pub(crate) fn toggle(self, ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
        let response = self.selected(*on).show(ui);
        if response.clicked() {
            *on = !*on;
        }
        response
    }

    pub(crate) fn show(self, ui: &mut egui::Ui) -> egui::Response {
        let galley = egui::WidgetText::from(self.text).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
        let lead = if self.icon.is_some() {
            size::GLYPH + space::INLINE
        } else {
            0.0
        };
        let content = egui::vec2(lead + galley.size().x, galley.size().y);
        let size = egui::vec2(content.x + 2.0 * self.inset, ui.max_rect().height());
        let (cell, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let enabled = ui.is_enabled();
        let selected = self.selected;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, self.text)
        });
        let hot = response.hovered();
        let ink = match self.look {
            Look::Accent(accent) => {
                let fill = if hot { theme::lit(accent) } else { accent };
                ui.painter().rect_filled(cell, 0.0, fill);
                text::ON_FILL
            }
            Look::OnFill => {
                if hot {
                    ui.painter().rect_filled(cell, 0.0, state::HOVER_OVERLAY);
                }
                text::ON_FILL
            }
            Look::Bar => {
                let state = RowState::of(self.selected, hot, RowState::Rest);
                RowFill::reserve(ui).paint(ui, cell, state);
                if hot || self.selected {
                    text::NORMAL
                } else {
                    text::MUTED
                }
            }
        };
        let left = cell.center().x - content.x / 2.0;
        if let Some(icon) = self.icon {
            let at = egui::pos2(left + size::GLYPH / 2.0, cell.center().y);
            let drawn = egui::Rect::from_center_size(at, egui::Vec2::splat(size::GLYPH));
            icon.paint(ui.painter(), drawn, ink);
        }
        let at = egui::pos2(left + lead, cell.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, ink);
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// A button reading `text` beside `icon`, the icon in `tint` whatever the button does;
/// `style` sets the button up.
pub(crate) fn tinted_icon_button<'a>(
    ui: &mut egui::Ui,
    icon: &crate::svg::Icon,
    tint: egui::Color32,
    text: &'a str,
    style: impl FnOnce(egui::Button<'a>) -> egui::Button<'a>,
) -> egui::Response {
    let salt = egui::IdSalt::new("icon");
    let atom = egui::Atom::custom(salt, egui::Vec2::splat(size::ICON));
    let shown = style(egui::Button::new((atom, text)).gap(space::INLINE)).atom_ui(ui);
    if let Some(rect) = shown.rect(salt) {
        icon.paint(ui.painter(), rect, tint);
    }
    shown.response
}

/// A search field across the whole of its row: sunk, square, its loupe inside at a panel's inset.
/// At its end, a button clearing what it holds, named `clear`,
/// or while empty and unfocused, the shortcut that focuses it.
pub(crate) fn search_field(
    ui: &mut egui::Ui,
    text: &mut String,
    id: egui::Id,
    hint: &str,
    clear: &str,
    icons: &crate::svg::Icons,
    shortcut: egui::KeyboardShortcut,
) -> egui::Response {
    let focused = ui.memory(|memory| memory.has_focus(id));
    let loupe = egui::IdSalt::new("loupe");
    let cross = egui::IdSalt::new("clear");
    let clearable = !text.is_empty();
    let mut field = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(hint.to_owned())
        .prefix(egui::Atom::custom(loupe, egui::Vec2::splat(size::GLYPH)))
        .frame(
            egui::Frame::NONE
                .fill(surface::SUNKEN)
                .inner_margin(egui::Margin::symmetric(space::INSET as i8, 0)),
        )
        .min_size(egui::vec2(0.0, size::ROOMY_ROW))
        // egui 0.38's default style aligns every text field to its top.
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(f32::INFINITY);
    if clearable {
        field = field.suffix(egui::Atom::custom(cross, egui::Vec2::splat(size::ICON)));
    } else if !focused {
        let is_mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
        let keys = shortcut.format(&egui::ModifierNames::NAMES, is_mac);
        field = field.suffix(egui::RichText::new(keys).small().color(text::FAINT));
    }
    let shown = ui
        .scope(|ui| {
            ui.spacing_mut().icon_spacing = space::ITEM;
            field.show(ui)
        })
        .inner;
    let ink = if focused { text::NORMAL } else { text::FAINT };
    if let Some(at) = shown.response.rect(loupe) {
        icons.search.paint(ui.painter(), at, ink);
    }
    let clear_at = shown.response.rect(cross);
    let mut response = shown.response.response;
    if let Some(at) = clear_at {
        // Interacted after the field, so it lies on top and wins the click.
        // From the glyph to the field's end, its whole height: none of it over the text.
        let target =
            egui::Rect::from_x_y_ranges(at.left()..=response.rect.right(), response.rect.y_range());
        let button = ui
            .interact(target, id.with("clear"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        button
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), clear));
        let ink = if button.hovered() {
            text::NORMAL
        } else {
            text::FAINT
        };
        icons.close.paint(ui.painter(), at, ink);
        if button.clicked() {
            text.clear();
            ui.memory_mut(|memory| memory.request_focus(id));
            response.mark_changed();
        }
    }
    // Inside what shows of it: a field across a panel at the window's edge
    // runs under the window's border, which would cover its own edge there.
    let inside_border = ui.ctx().viewport_rect().shrink(crate::window::BORDER);
    let shown = response
        .rect
        .intersect(ui.clip_rect())
        .intersect(inside_border);
    let edge = if focused {
        theme::accent::FOCUS
    } else {
        line::CONTROL_EDGE
    };
    ui.painter().rect_stroke(
        shown,
        0.0,
        egui::Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    response
}

/// `add` drawing egui's own fields, a text edit or a slider's value, as fields:
/// a control's edge at rest, the focus colour while one holds focus.
/// Buttons take their edge from the same stroke, so it is set only here.
pub(crate) fn field<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        let widgets = &mut visuals.widgets;
        for look in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            look.bg_stroke = egui::Stroke::new(1.0, line::CONTROL_EDGE);
        }
        visuals.selection.stroke = egui::Stroke::new(1.0, theme::accent::FOCUS);
        add(ui)
    })
    .inner
}

/// How a row of a list stands, which is all its fill says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowState {
    Rest,
    /// Every other row, so a long list reads across.
    Stripe,
    /// Where something stands now: a run's current step.
    Here,
    Hovered,
    Selected,
}

impl RowState {
    /// The state that shows of all a row is in: picked over hovered over marked.
    pub(crate) const fn of(selected: bool, hovered: bool, marked: Self) -> Self {
        if selected {
            Self::Selected
        } else if hovered {
            Self::Hovered
        } else {
            marked
        }
    }

    const fn fill(self) -> Option<egui::Color32> {
        match self {
            Self::Rest => None,
            Self::Stripe | Self::Here => Some(state::STRIPE),
            Self::Hovered => Some(state::HOVER),
            Self::Selected => Some(state::SELECTED),
        }
    }
}

/// A row's fill, its place kept under what is drawn on the row after it:
/// reserve it first, and paint it once the row knows how it stands.
pub(crate) struct RowFill(egui::layers::ShapeIdx);

impl RowFill {
    pub(crate) fn reserve(ui: &egui::Ui) -> Self {
        Self(ui.painter().add(egui::Shape::Noop))
    }

    /// Fills `row` as `state` says, square to its edges.
    pub(crate) fn paint(self, ui: &egui::Ui, row: egui::Rect, state: RowState) {
        if let Some(fill) = state.fill() {
            ui.painter()
                .set(self.0, egui::Shape::rect_filled(row, 0.0, fill));
        }
    }
}

/// `text` on one line of a row painted by hand: from `across`'s start, cut short at its end,
/// its small letters centred on `middle`. The galley it drew, for where it ends and whether it was cut.
pub(crate) fn row_text(
    ui: &egui::Ui,
    text: impl Into<egui::WidgetText>,
    across: egui::Rangef,
    middle: f32,
    style: egui::TextStyle,
    ink: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    let galley = text.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        across.span(),
        style.clone(),
    );
    paint_row_text(ui, &galley, across.min, middle, style, ink);
    galley
}

/// A `galley` its caller laid out, painted from `left`
/// and centred on `middle` as [`row_text`] centres.
pub(crate) fn paint_row_text(
    ui: &egui::Ui,
    galley: &std::sync::Arc<egui::Galley>,
    left: f32,
    middle: f32,
    style: egui::TextStyle,
    ink: egui::Color32,
) {
    let at = egui::pos2(
        left,
        middle - galley.size().y / 2.0 - small_letters_sink(ui, style),
    );
    ui.painter().galley(at, galley.clone(), ink);
}

/// How far under the middle of its line a small letter of `style` stands: what text set by hand
/// in a row is raised by, to have as much of the row over its small letters as under them.
/// A line's box is centred on its capitals, and names in small letters, a play's or a step's,
/// fill only the band under that, so centred by their box they read as low.
fn small_letters_sink(ui: &egui::Ui, style: egui::TextStyle) -> f32 {
    let letter = egui::WidgetText::from("x").into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        style,
    );
    let over = letter.mesh_bounds.top();
    let under = letter.size().y - letter.mesh_bounds.bottom();
    (over - under) / 2.0
}

/// The face and size of a panel's title.
pub(crate) fn title_font(ui: &egui::Ui) -> egui::FontId {
    egui::FontId::new(
        size::TITLE_TEXT,
        theme::shell_family(ui.ctx(), crate::fonts::SHELL_TITLE),
    )
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;

    use super::*;

    #[test]
    fn a_bar_too_narrow_for_its_title_cuts_it_short_of_its_controls_and_leaves_its_note_out() {
        const TITLE: &str = "Interactions · Components / Dial / Mid drag";
        const NOTE: &str = "runs the scene's plays on the canvas";
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(240.0, 60.0))
            .build_ui(|ui| {
                Bar::titled(TITLE).note(NOTE).show(ui, |ui| {
                    _ = ui.button("Clear");
                });
            });
        harness.run();
        let title = harness.get_by_label(TITLE).rect();
        let clear = harness.get_by_label("Clear").rect();
        assert!(
            title.right() <= clear.left(),
            "the title, read whole, ends at {} short of the controls at {}",
            title.right(),
            clear.left()
        );
        assert!(
            harness.query_by_label(NOTE).is_none(),
            "no room for the note"
        );
    }
}
