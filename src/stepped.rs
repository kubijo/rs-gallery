//! A setting of a few steps, in a bar.

use crate::svg::Icon;
use crate::theme::{size::GLYPH, space};

/// What it keeps clear of its neighbours, the same at either end.
const PAD: f32 = space::ITEM;
/// Between the icon and the slider's first end, and its last end and the reading.
const APART: f32 = space::ITEM;
/// Between the slider and the name at either end of it.
const GAP: f32 = space::INLINE;
/// The slider's least width, and what each step past that adds to it.
const TRACK: f32 = 72.0;
const STEP: f32 = 10.0;
/// How long a tick under the slider's rail is.
const TICK: f32 = 3.0;

/// A slider of named steps with a tick at each: its icon, its first and last steps' names
/// at its ends, and what it stands at on the right.
/// Drawn straight on the bar it sits in, with no surface of its own:
/// a surface in a bar is one more edge for the eye to follow.
pub(crate) struct Stepped<'a, S> {
    pub(crate) icon: &'a Icon,
    /// What it sets: with what it reads, the slider's accessible name.
    pub(crate) sets: &'a str,
    /// Each step's name, left to right.
    pub(crate) steps: &'a [S],
    /// The step it stands at, or the nearest to where it does.
    pub(crate) at: usize,
    /// What it stands at: a step's name, unless it stands between two.
    pub(crate) reads: &'a str,
    /// Said over any part of it.
    pub(crate) hint: &'a str,
    /// Said over it while it is disabled.
    pub(crate) held: &'a str,
    /// A way back from a setting of the reader's own, by this name:
    /// the reading is then a button, in a link's colour, and a double click on the slider asks too.
    pub(crate) back: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Asked {
    Step(usize),
    Back,
}

pub(crate) struct Shown {
    pub(crate) asked: Option<Asked>,
    pub(crate) rect: egui::Rect,
}

impl<S: AsRef<str>> Stepped<'_, S> {
    pub(crate) fn show(self, ui: &mut egui::Ui) -> Shown {
        let last = self.steps.len().saturating_sub(1);
        let name = |at: usize| self.steps.get(at).map_or("", AsRef::as_ref);
        let small = |ui: &egui::Ui, text: &str| {
            let text = egui::RichText::new(text).weak().small();
            galley(ui, text)
        };
        let ink = match self.back {
            Some(_) => ui.visuals().hyperlink_color,
            None => ui.visuals().strong_text_color(),
        };
        let strong = |ui: &egui::Ui, text: &str| galley(ui, egui::RichText::new(text).color(ink));

        let (first, lastly) = (small(ui, name(0)), small(ui, name(last)));
        let reading = strong(ui, self.reads);
        // As wide as the widest it reads, so a step moves nothing beside it.
        let widest = self
            .steps
            .iter()
            .map(|step| strong(ui, step.as_ref()).size().x);
        let reads = widest.fold(reading.size().x, f32::max).ceil();
        #[expect(clippy::cast_precision_loss, reason = "a handful of steps")]
        let track = TRACK.max(last as f32 * STEP);
        let (first_w, lastly_w) = (first.size().x.ceil(), lastly.size().x.ceil());
        let across =
            2.0 * PAD + GLYPH + 2.0 * APART + first_w + lastly_w + 2.0 * GAP + track + reads;

        let height = ui.spacing().interact_size.y;
        let bar = ui.max_rect().y_range();
        let mut asked = None;
        // Left to right in a block of its own, so Tab walks it as it reads.
        let reading_order = egui::Layout::left_to_right(egui::Align::Center);
        let taken = ui.allocate_ui_with_layout(egui::vec2(across, height), reading_order, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let said = |part: egui::Response| {
                part.on_hover_text(self.hint)
                    .on_disabled_hover_text(self.held)
            };
            let text = |ui: &mut egui::Ui, galley: std::sync::Arc<egui::Galley>, width: f32| {
                let (rect, part) =
                    ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                let at = egui::Align2::RIGHT_CENTER
                    .align_size_within_rect(galley.size(), rect)
                    .min;
                ui.painter().galley(at, galley, ui.visuals().text_color());
                part
            };

            ui.add_space(PAD);
            let (rect, icon) =
                ui.allocate_exact_size(egui::Vec2::splat(GLYPH), egui::Sense::hover());
            self.icon
                .paint(ui.painter(), rect, ui.visuals().strong_text_color());
            said(icon);
            ui.add_space(APART);
            said(text(ui, first, first_w));
            ui.add_space(GAP);

            // Under the slider, which is drawn first:
            // where its handle stands is known only once it is.
            let ticks = ui.painter().add(egui::Shape::Noop);
            ui.spacing_mut().slider_width = track;
            // The rail leads, one unbroken bar in secondary text's grey with no fill behind the handle
            // to repaint it; the steps are short faded marks under it, which cut nothing.
            let rail = ui.visuals().weak_text_color();
            let tick = rail.gamma_multiply(0.6);
            let mut at = self.at.min(last);
            let moved = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.widgets.inactive.bg_fill = rail;
                    visuals.slider_trailing_fill = false;
                    ui.add(egui::Slider::new(&mut at, 0..=last).show_value(false))
                })
                .inner
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let enabled = ui.is_enabled();
            moved.widget_info(|| {
                let label = format!("{} {}", self.sets, self.reads);
                egui::WidgetInfo::labeled(egui::WidgetType::Slider, enabled, label)
            });
            if moved.changed() {
                asked = Some(Asked::Step(at));
            }
            // Read off the pointer: `egui::Slider` senses drags alone, and reports no clicks.
            // It wins over the step its second click also set.
            let twice = ui.input(|input| {
                input
                    .pointer
                    .button_double_clicked(egui::PointerButton::Primary)
            });
            if self.back.is_some() && twice && moved.contains_pointer() {
                asked = Some(Asked::Back);
            }
            // The handle's middle goes from a handle's half in from one end
            // to as far in from the other, as `egui::Slider` places it.
            let half = moved.rect.height() / 2.5;
            let half = match ui.visuals().handle_shape {
                egui::style::HandleShape::Circle => half,
                egui::style::HandleShape::Rect { aspect_ratio } => half * aspect_ratio,
            };
            let travel = moved.rect.x_range().shrink(half);
            let stroke = egui::Stroke::new(1.0, tick);
            let under = moved.rect.center().y + ui.spacing().slider_rail_height / 2.0 + 1.0;
            #[expect(clippy::cast_precision_loss, reason = "a handful of steps")]
            let marks = (0..=last).map(|at| {
                let across = egui::lerp(travel, at as f32 / last.max(1) as f32);
                let ends = [egui::pos2(across, under), egui::pos2(across, under + TICK)];
                egui::Shape::line_segment(ends, stroke)
            });
            ui.painter().set(ticks, egui::Shape::Vec(marks.collect()));
            said(moved);

            ui.add_space(GAP);
            said(text(ui, lastly, lastly_w));
            ui.add_space(APART);
            match self.back {
                None => {
                    said(text(ui, reading, reads));
                }
                Some(back) => {
                    let size = egui::vec2(reads, height);
                    let (rect, part) = ui.allocate_exact_size(size, egui::Sense::click());
                    part.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, back)
                    });
                    let at = egui::Align2::RIGHT_CENTER
                        .align_size_within_rect(reading.size(), rect)
                        .min;
                    ui.painter().galley(at, reading, ink);
                    let part = said(part).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if part.clicked() {
                        asked = Some(Asked::Back);
                    }
                }
            }
            ui.add_space(PAD);
        });
        let rect = egui::Rect::from_x_y_ranges(taken.response.rect.x_range(), bar);
        Shown { asked, rect }
    }
}

fn galley(ui: &egui::Ui, text: egui::RichText) -> std::sync::Arc<egui::Galley> {
    egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    )
}
