//! The per-scene rendering context.
//!
//! [`SceneCtx`] is what a scene receives each frame beside the [`Ui`](egui::Ui) it draws into.
//! Its knob accessors are **declarative by use**:
//! calling `ctx.slider(...)` both registers the control and returns a [`Knob`] to it.
//! The first frame creates it at its default; later frames hold what the panel or a `set` left there.
//! Values persist in the host per scene, so they survive hot-reloads.
//! A [`button`](SceneCtx::button) is the exception: it runs a callback once instead of holding a value.
//! Under the glow renderer the context also exposes offscreen GL rendering (see [`SceneCtx::offscreen`]).

use std::{any::TypeId, rc::Rc, sync::Arc};

use eframe::{egui_wgpu, glow};

use crate::GlobalKey;
use crate::globals::{GlobalState, GlobalWrite, Writable};
use crate::handle::{Knob, KnobValue, Pending};
use crate::knobs::{ChoiceStyle, KnobState, Pad2D, Pad2DSpec, Span};
use crate::kotlin;
use crate::offscreen::{GlDeps, ImageInput, Offscreen, StageTexture};
use crate::pass::{ScenePass, WgpuDeps};

/// Identifies the scene code currently loaded by the host.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SceneRevision(u64);

impl SceneRevision {
    pub(crate) const INITIAL: Self = Self(0);

    pub(crate) fn next(self) -> Self {
        Self(self.0.checked_add(1).expect("scene revision overflow"))
    }
}

/// What a scene receives each frame alongside its [`Ui`](egui::Ui): the knob accessors,
/// and the methods that draw. Those take the `Ui` to draw into rather than holding one,
/// so a scene can stage into any layout egui offers.
///
/// ```
/// use gallery::prelude::*;
///
/// #[scene]
/// fn greeting(ctx: &mut SceneCtx, ui: &mut Ui) {
///     let name = ctx.text("name", "world").get();
///     ui.heading(format!("Hello, {name}"));
/// }
/// ```
pub struct SceneCtx<'a> {
    knobs: &'a mut Vec<KnobState>,
    handles: Vec<Rc<dyn Pending>>,
    /// Knobs a capture's overrides hold this frame; their handles refuse writes.
    pinned: Vec<Pin>,
    /// Whether an accessor changed a knob's range or options this frame.
    reshaped: bool,
    /// The scene's panic, caught in the copy of gallery it was raised in.
    panicked: Option<ScenePanic>,
    globals: Option<&'a [u8]>,
    global_writable: &'a [Writable],
    global_writes: Vec<GlobalWrite>,
    revision: SceneRevision,
    cursor: usize,
    stages: usize,
    /// Counts this frame's blocks of prose,
    /// so each table and code block in one keeps its own id.
    proses: usize,
    /// The content's rect in the stage last drawn:
    /// what its mask is inscribed in, for the pointer
    /// on an image to be told by the circle that was painted.
    staged_content: egui::Rect,
    /// Counts this frame's `offscreen`, `render_pass`
    /// and `compose_stage` calls, so each keeps its own render target.
    offscreens: usize,
    gl: Option<GlDeps<'a>>,
    wgpu: Option<WgpuDeps<'a>>,
    /// Behind a pointer and never left out, for this type
    /// to be laid out alike in a window and a scenes dylib
    /// of which only one was built with the `kotlin` feature.
    kotlin: Option<&'a mut kotlin::Stages>,
    stage_styles: Option<StageStyles>,
}

/// A scene's panic, caught where it was raised and handed back to the host.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct ScenePanic {
    pub(crate) message: String,
    /// The catalog's own line it came from.
    pub(crate) at: Option<crate::play::SourceAt>,
    /// Whether a composable failed rather than the scene;
    /// its stage says so already.
    pub(crate) in_kotlin: bool,
}

impl ScenePanic {
    pub(crate) fn verb(&self) -> &'static str {
        if self.in_kotlin { "failed" } else { "panicked" }
    }
}

impl std::fmt::Display for ScenePanic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.at {
            Some(at) => write!(f, "{} (at {}:{})", self.message, at.file, at.line),
            None => f.write_str(&self.message),
        }
    }
}

/// Run a scene, keeping its panic on `ctx` rather than unwinding it into the host.
///
/// `#[scene]` registers a wrapper calling this, so it runs in the scenes dylib's copy of gallery:
/// a panic is only catchable by the `std` that raised it.
#[doc(hidden)]
pub fn __run_scene(
    ctx: &mut SceneCtx<'_>,
    ui: &mut egui::Ui,
    scene: &'static str,
    render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
) {
    crate::play::draws(scene);
    if let Err(error) = crate::play::caught(|| render(ctx, ui)) {
        ctx.panicked = Some(ScenePanic {
            message: error.reason().to_owned(),
            at: error.at().cloned(),
            in_kotlin: false,
        });
    }
}

/// A knob an override holds, by label, kind and rank among knobs of both,
/// so a knob coming or going before it doesn't move the pin.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Pin {
    label: String,
    kind: std::mem::Discriminant<KnobState>,
    rank: usize,
}

impl Pin {
    pub(crate) fn of(knobs: &[KnobState], at: usize) -> Self {
        let label = knobs[at].label();
        let kind = std::mem::discriminant(&knobs[at]);
        Self {
            label: label.to_owned(),
            kind,
            rank: knobs[..at]
                .iter()
                .filter(|k| k.label() == label && std::mem::discriminant(*k) == kind)
                .count(),
        }
    }
}

/// A scene that panics never reaches `finish`;
/// its handles still close, so a stashed one can't claim a later write landed.
impl Drop for SceneCtx<'_> {
    fn drop(&mut self) {
        for handle in &self.handles {
            handle.close();
        }
    }
}

#[derive(Clone)]
pub(crate) struct StageStyles {
    chrome: Arc<egui::Style>,
    content: Arc<egui::Style>,
}

impl StageStyles {
    pub(crate) fn new(chrome: Arc<egui::Style>, content: Arc<egui::Style>) -> Self {
        Self { chrome, content }
    }
}

/// How much room a [`stage`](SceneCtx::stage) takes.
/// `(300.0, 200.0)`, `(300, 200)` and `200` (a square) all convert.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Fit,
    /// For a component that behaves differently at different sizes
    /// — a scroll area, a wrapping layout, anything with a breakpoint.
    Fixed(egui::Vec2),
    Fill,
}

impl Stage {
    /// Let the stage scroll vertically when its content outgrows it.
    ///
    /// Only does something on a stage with a bound to outgrow,
    /// so pair it with [`Self::Fill`] or [`Self::Fixed`].
    /// A [`Self::Fit`] stage grows to its content and never overflows.
    ///
    /// The stage owns the scroll area rather than the scene,
    /// so the bar and the clipped edge line up with the checkerboard
    /// while the padding stays with the content inside the viewport.
    ///
    /// A scene that wants to skip the rows
    /// it cannot see reads [`egui::Ui::clip_rect`].
    #[must_use]
    pub fn scrollable(self) -> StageSpec {
        StageSpec::from(self).scrollable()
    }

    /// Set the checkerboard showing around this stage — see [`StageSpec::padding`].
    #[must_use]
    pub fn padding(self, points: i8) -> StageSpec {
        StageSpec::from(self).padding(points)
    }

    /// Select the transparency backdrop for this stage.
    #[must_use]
    pub fn checkerboard(self, checkerboard: Checkerboard) -> StageSpec {
        StageSpec::from(self).checkerboard(checkerboard)
    }

    /// Put this stage on the light transparency backdrop.
    #[must_use]
    pub fn on_light(self) -> StageSpec {
        self.checkerboard(Checkerboard::Light)
    }

    /// Put this stage on the dark transparency backdrop.
    #[must_use]
    pub fn on_dark(self) -> StageSpec {
        self.checkerboard(Checkerboard::Dark)
    }

    /// Show this stage's content in a shape — see [`StageSpec::mask`].
    #[must_use]
    pub fn mask(self, mask: Mask) -> StageSpec {
        StageSpec::from(self).mask(mask)
    }

    /// The checkerboard's box around content
    /// of this size — see [`StageSpec::outer_size`].
    #[must_use]
    pub fn outer_size(self, content: egui::Vec2) -> egui::Vec2 {
        StageSpec::from(self).outer_size(content)
    }
}

/// The transparency backdrop behind one stage.
/// Existing stages default to [`Self::Dark`].
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Checkerboard {
    Light,
    #[default]
    Dark,
}

/// The shape a stage shows its content in.
#[non_exhaustive]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mask {
    /// The content's whole box.
    #[default]
    Rect,
    /// The circle inscribed in the content's box,
    /// at its centre: a round display, which cuts off
    /// what a square render draws in its corners.
    Circle,
}

impl Mask {
    /// Whether the shape, inscribed in `rect`, leaves the point at `pos` to see.
    /// [`Self::Rect`] covers nothing, in `rect` or out of it.
    pub(crate) fn shows(self, rect: egui::Rect, pos: egui::Pos2) -> bool {
        match self {
            Self::Rect => true,
            Self::Circle => (pos - rect.center()).length() <= rect.size().min_elem() / 2.0,
        }
    }
}

/// A [`Stage`] and how it behaves — what [`stage`](SceneCtx::stage)
/// actually takes. Every `Stage` converts, so the flags are opt-in
/// and spelling a plain size still works.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StageSpec {
    size: Stage,
    scroll: bool,
    padding: i8,
    checkerboard: Checkerboard,
    mask: Mask,
    mask_opacity: f32,
}

impl From<Stage> for StageSpec {
    fn from(size: Stage) -> Self {
        Self {
            size,
            scroll: false,
            padding: PADDING,
            checkerboard: Checkerboard::default(),
            mask: Mask::default(),
            mask_opacity: 1.0,
        }
    }
}

impl StageSpec {
    /// As [`Stage::scrollable`], on a spec that already carries other settings.
    #[must_use]
    pub fn scrollable(mut self) -> Self {
        self.scroll = true;
        self
    }

    /// How much checkerboard shows around the content, in points. [`PADDING`] by default.
    ///
    /// `0` puts the content against the edge of its stage, for a component whose own shape
    /// is the thing being looked at: the margin a rectangle hides behind its corners is all
    /// that shows around a round face, where it reads as a bezel.
    ///
    /// Clamped at zero — a negative margin would put content outside the checkerboard
    /// and hand a scrolling stage a viewport bigger than the box it was told to keep to.
    #[must_use]
    pub fn padding(mut self, points: i8) -> Self {
        self.padding = points.max(0);
        self
    }

    /// Select the transparency backdrop independently of the preview theme.
    #[must_use]
    pub fn checkerboard(mut self, checkerboard: Checkerboard) -> Self {
        self.checkerboard = checkerboard;
        self
    }

    /// Put this stage on the light transparency backdrop.
    #[must_use]
    pub fn on_light(self) -> Self {
        self.checkerboard(Checkerboard::Light)
    }

    /// Put this stage on the dark transparency backdrop.
    #[must_use]
    pub fn on_dark(self) -> Self {
        self.checkerboard(Checkerboard::Dark)
    }

    /// Show the content in `mask`'s shape, the rest
    /// of the stage's box covered over.
    ///
    /// Covered rather than cut: egui draws a texture as one quad
    /// and clips to rectangles only, so the canvas's colour
    /// is painted over what lies outside the shape.
    ///
    /// Widgets drawn there still take the pointer; the pointer events
    /// gallery reports for an image ([`ImageInput`]) leave out a press
    /// or a scroll that lands there.
    ///
    /// The padding stays as it is and is covered too,
    /// so a round face wants `.padding(0)` beside this.
    #[must_use]
    pub fn mask(mut self, mask: Mask) -> Self {
        self.mask = mask;
        self
    }

    /// How much the mask covers what is outside
    /// its shape, from 0 to 1. Wholly, by default.
    ///
    /// Less than 1 leaves it showing through, for a catalog
    /// that wants a widget drawing where its device would
    /// cut it off to stay there to be noticed.
    #[must_use]
    pub fn mask_opacity(mut self, opacity: f32) -> Self {
        // `clamp` hands a NaN back, which egui asserts against when it paints.
        self.mask_opacity = if opacity.is_nan() {
            1.0
        } else {
            opacity.clamp(0.0, 1.0)
        };
        self
    }

    /// The size of the checkerboard's box around content of this size:
    /// the content and this stage's padding on every side.
    ///
    /// What a layout of several stages reserves for each,
    /// such as [`SceneCtx::flow`]'s widths.
    ///
    /// The caption above the box is not part of it.
    ///
    /// A [`Stage::Fill`] stage, and a scrolling [`Stage::Fit`] one,
    /// take the room they are given whatever their content,
    /// so this says nothing of them.
    #[must_use]
    pub fn outer_size(&self, content: egui::Vec2) -> egui::Vec2 {
        content + egui::Vec2::splat(2.0 * f32::from(self.padding))
    }
}

impl From<egui::Vec2> for Stage {
    fn from(size: egui::Vec2) -> Self {
        Self::Fixed(size)
    }
}

impl From<egui::Vec2> for StageSpec {
    fn from(size: egui::Vec2) -> Self {
        Stage::from(size).into()
    }
}

/// `(width, height)`, and a bare side length for a square, per numeric type.
macro_rules! stage_from {
    ($($number:ty),+ $(,)?) => {$(
        impl From<($number, $number)> for Stage {
            fn from((width, height): ($number, $number)) -> Self {
                Self::Fixed(egui::vec2(width as f32, height as f32))
            }
        }

        impl From<$number> for Stage {
            fn from(side: $number) -> Self {
                Self::Fixed(egui::Vec2::splat(side as f32))
            }
        }

        // Spelled out per type rather than blanketed over `Into<Stage>`,
        // which would overlap the reflexive `From<StageSpec>`.
        impl From<($number, $number)> for StageSpec {
            fn from(size: ($number, $number)) -> Self {
                Stage::from(size).into()
            }
        }

        impl From<$number> for StageSpec {
            fn from(side: $number) -> Self {
                Stage::from(side).into()
            }
        }
    )+};
}

stage_from!(f32, f64, u16, i16, u32, i32, usize, isize);

/// Breathing room between a staged component and the edge of its checkerboard,
/// unless a stage says otherwise ([`StageSpec::padding`]).
pub const PADDING: i8 = 16;
const STAGE_LEADING_TIGHTEN: f32 = 2.0;
const STAGE_CAPTION_SPACING: f32 = -2.0;
const STAGE_TRAILING_SPACE: f32 = 6.0;

/// Where [`hide_captions`] leaves word, as a bare `bool`:
/// stages are drawn by the scenes' own copy of this crate,
/// in which a type of this one's would be another.
const HIDE_CAPTIONS_ID: &str = "gallery-hide-captions";

/// The AccessKit author id of a stage's fold button without
/// its caption, by which an accessibility reference leaves it out.
pub(crate) const HIDDEN_TOGGLE: &str = "gallery-hidden-toggle";

/// Have stages drawn in `ctx` from here on without the caption above them,
/// so that a change to gallery's own row fails no reference of a component.
pub(crate) fn hide_captions(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(HIDE_CAPTIONS_ID), true));
}

fn captions_hidden(ui: &egui::Ui) -> bool {
    ui.data(|data| data.get_temp(egui::Id::unique(HIDE_CAPTIONS_ID)))
        .unwrap_or(false)
}

/// What a [`render_pass`](SceneCtx::render_pass) scene shows where it cannot draw.
const PASS_NEEDS_WGPU: &str = "render_pass() needs the wgpu renderer";

impl<'a> SceneCtx<'a> {
    #[cfg(test)]
    pub(crate) fn new(
        knobs: &'a mut Vec<KnobState>,
        gl: Option<GlDeps<'a>>,
        wgpu: Option<WgpuDeps<'a>>,
    ) -> Self {
        Self::with_revision(knobs, gl, wgpu, SceneRevision::INITIAL)
    }

    #[cfg(test)]
    pub(crate) fn with_revision(
        knobs: &'a mut Vec<KnobState>,
        gl: Option<GlDeps<'a>>,
        wgpu: Option<WgpuDeps<'a>>,
        revision: SceneRevision,
    ) -> Self {
        Self::with_globals(knobs, gl, wgpu, revision, None, None)
    }

    pub(crate) fn with_globals(
        knobs: &'a mut Vec<KnobState>,
        gl: Option<GlDeps<'a>>,
        wgpu: Option<WgpuDeps<'a>>,
        revision: SceneRevision,
        globals: Option<&'a GlobalState>,
        stage_styles: Option<StageStyles>,
    ) -> Self {
        Self {
            knobs,
            handles: Vec::new(),
            pinned: Vec::new(),
            reshaped: false,
            panicked: None,
            globals: globals.map(|globals| globals.parts().1),
            global_writable: globals.map_or(&[], GlobalState::writable),
            global_writes: Vec::new(),
            revision,
            cursor: 0,
            stages: 0,
            proses: 0,
            staged_content: egui::Rect::NOTHING,
            offscreens: 0,
            gl,
            wgpu,
            kotlin: None,
            stage_styles,
        }
    }

    pub(crate) fn lend_kotlin(&mut self, kotlin: Option<&'a mut kotlin::Stages>) {
        self.kotlin = kotlin;
    }

    #[doc(hidden)]
    pub fn __gallery_globals<T: crate::CatalogGlobals>(&self) -> T {
        crate::globals::decode(
            self.globals
                .expect("this scene takes globals but its catalog declares none"),
        )
    }

    /// The host-issued revision of the loaded scene code.
    #[must_use]
    pub fn scene_revision(&self) -> SceneRevision {
        self.revision
    }

    /// Prose between a scene's stages, written as Markdown:
    /// headings, paragraphs, lists, block quotes, tables, code,
    /// and emphasis, `code` and links within them.
    ///
    /// A block of its own wherever it is called.
    /// In a row that wraps it takes a whole row, so it never sits beside a stage;
    /// inside one block of a [`flow`](Self::flow) it is as wide as that block.
    ///
    /// A paragraph wraps at a width that reads, not at the pane's;
    /// a table or a code block may be wider.
    ///
    /// The indentation its lines share is taken off,
    /// so the text can be indented with the code:
    ///
    /// ```
    /// use gallery::prelude::*;
    ///
    /// #[scene]
    /// fn masked(ctx: &mut SceneCtx, ui: &mut Ui) {
    ///     ctx.prose(ui, "
    ///         ## How much the mask covers
    ///
    ///         Wholly unless told: `mask_opacity(0.82)` leaves the corners showing through.
    ///     ");
    /// }
    /// ```
    ///
    /// It is drawn in the shell's own type,
    /// whatever the staged component is styled as.
    ///
    /// Images and raw HTML have no look here and show as their text.
    pub fn prose(&mut self, ui: &mut egui::Ui, text: &str) {
        let id = ui.scope_id().with(("gallery-prose", self.proses));
        self.proses += 1;
        crate::prose::show(ui, id, text);
    }

    /// Put a component on the checkerboard, captioned with its size and collapsible.
    /// The canvas is plain, so headings and prose drawn onto `ui` read as headings and prose.
    ///
    /// [`stage!`](crate::stage) spells the common cases shorter.
    pub fn stage(
        &mut self,
        ui: &mut egui::Ui,
        size: impl Into<StageSpec>,
        add: impl FnOnce(&mut egui::Ui),
    ) {
        let spec = size.into();
        let id = Self::stage_id(ui, self.stages);
        self.stages += 1;
        let current_style = ui.style().clone();
        let (stage_style, content_style) = self.stage_styles.as_ref().map_or_else(
            || (current_style.clone(), current_style),
            |styles| (styles.chrome.clone(), styles.content.clone()),
        );
        let stack_spacing = ui.layout().is_vertical() && spec.size != Stage::Fill;
        let follows_content = ui.cursor().min.y > ui.min_rect().bottom();
        // One block wherever it is placed: the badge and the content are two items,
        // and a parent laying out in a row would otherwise set them beside each other.
        ui.vertical(|ui| {
            ui.set_style(stage_style);
            if stack_spacing && follows_content && !captions_hidden(ui) {
                // Pull the badge into the preceding label's ordinary item gap.
                ui.add_space(-STAGE_LEADING_TIGHTEN);
            }
            self.staging(ui, id, spec, content_style, add);
            if stack_spacing {
                ui.add_space(STAGE_TRAILING_SPACE);
            }
        });
    }

    /// One stage per size, in as many columns as fit across `ui`, aligned in a grid.
    /// `add` draws the stage at that index.
    ///
    /// The column count is measured from the widest of them against the room available,
    /// so the matrix reflows as the pane resizes — CSS's `repeat(auto-fit, ..)`.
    /// Hence `sizes` up front rather than a stage at a time.
    ///
    /// A grid rather than a wrapping row: the columns line up for comparison,
    /// and nothing is packed — the order given is the order shown.
    ///
    /// A cell needing more than a `Ui` takes [`matrix_with`](Self::matrix_with) instead.
    pub fn matrix(
        &mut self,
        ui: &mut egui::Ui,
        sizes: &[egui::Vec2],
        mut add: impl FnMut(&mut egui::Ui, usize),
    ) {
        self.matrix_with(ui, sizes, |ctx, ui, at| {
            ctx.stage(ui, sizes[at], |ui| add(ui, at));
        });
    }

    /// [`matrix`](Self::matrix)'s columns with the staging left to the caller,
    /// so a cell can call a knob, [`texture_stage`](Self::texture_stage),
    /// or whatever the host added to `SceneCtx` itself.
    ///
    /// `sizes` only measures the columns here — what
    /// a cell is staged at is the caller's to pass on.
    ///
    /// The count of columns allows each cell the default [`PADDING`],
    /// whatever its stage asks for: cells with less fit fewer across
    /// than they could, and cells with more can overrun the pane.
    pub fn matrix_with(
        &mut self,
        ui: &mut egui::Ui,
        sizes: &[egui::Vec2],
        mut add: impl FnMut(&mut Self, &mut egui::Ui, usize),
    ) {
        let Some(widest) = sizes.iter().map(|size| size.x).reduce(f32::max) else {
            return;
        };
        let id = ui.scope_id().with(("gallery-matrix", self.stages));
        // What one cell costs the row: a stage's box at the widest of them,
        // and the gap before the next column.
        let boxed = Stage::Fit.outer_size(egui::vec2(widest, 0.0)).x;
        let cell = boxed + ui.spacing().item_spacing.x;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to at least one column, and a pane never holds enough to overflow"
        )]
        let across = (ui.available_width() / cell).floor().max(1.0) as usize;

        egui::Grid::new(id).show(ui, |ui| {
            for at in 0..sizes.len() {
                add(self, ui, at);
                if (at + 1) % across == 0 {
                    ui.end_row();
                }
            }
        });
    }

    /// A block for each of `items`, left to right and top-aligned,
    /// as wide as `width` says of it, wrapped onto a new row where
    /// the next would overrun `ui`. `add` fills a block with its item.
    ///
    /// Unlike [`matrix_with`](Self::matrix_with), no block takes the widest
    /// one's column or the tallest one's row, so stages of unlike sizes pack.
    ///
    /// The widths are asked for up front because a row wraps on a width known
    /// before it is laid out, which a stage has none of: [`StageSpec::outer_size`]
    /// gives a stage's.
    ///
    /// A block is as tall as its content, so content that fills the height
    /// it is offered, such as a `ScrollArea`, has none to fill.
    ///
    /// Each item is handed over whole, so it can
    /// hold what `add` uses up, a closure run once say.
    pub fn flow<T>(
        &mut self,
        ui: &mut egui::Ui,
        items: impl IntoIterator<Item = T>,
        width: impl Fn(&T) -> f32,
        mut add: impl FnMut(&mut Self, &mut egui::Ui, T),
    ) {
        let rows = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
        let column = egui::Layout::top_down(egui::Align::Min);
        ui.with_layout(rows, |ui| {
            for item in items {
                // egui asserts against a negative size;
                // `max` also turns a NaN into none.
                let width = width(&item).max(0.0);
                ui.allocate_ui_with_layout(egui::vec2(width, 0.0), column, |cell| {
                    // Narrower content would otherwise shrink the block to itself.
                    cell.set_min_width(width);
                    add(self, cell, item);
                });
            }
        });
    }

    fn staging(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        spec: StageSpec,
        content_style: Arc<egui::Style>,
        add: impl FnOnce(&mut egui::Ui),
    ) {
        let StageSpec {
            size,
            scroll,
            padding,
            checkerboard,
            mask,
            mask_opacity,
        } = spec;
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
        let (direction, action) = if open {
            (crate::Caret::Down, "Collapse stage")
        } else {
            (crate::Caret::Right, "Expand stage")
        };
        let described = |toggle: egui::Response| {
            toggle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, action));
            toggle.on_hover_text(action)
        };

        // The badge sits above the stage but reports a size `Fit` only knows
        // once drawn, so keep the position and paint the text in afterwards.
        let badge_at = if captions_hidden(ui) {
            // Tab still stops at the toggle, so a play that goes on from there
            // does the same in a test as in a window. It takes no clicks:
            // egui would hand it those near the stage's corner.
            let nowhere = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO);
            let sense = egui::Sense::focusable_noninteractive();
            let toggle = described(ui.interact(nowhere, id.with("toggle"), sense));
            ui.ctx()
                .accesskit_node_builder(toggle.id, |node| node.set_author_id(HIDDEN_TOGGLE));
            None
        } else {
            let row = ui.horizontal(|ui| {
                // The 12-point hit target has blank space around the painted caret.
                ui.spacing_mut().item_spacing.x = STAGE_CAPTION_SPACING;
                let toggle = crate::caret(ui, direction);
                let center_y = toggle.rect.center().y;
                if described(toggle).clicked() {
                    open = !open;
                    ui.data_mut(|d| d.insert_temp(id, open));
                }
                egui::pos2(ui.cursor().min.x, center_y)
            });
            Some(row.inner)
        };

        // `fill` is passed in rather than read off `ui`: inside a scroll area the available width
        // shrinks the moment the bar appears, and a stage that resized to it would take the bar
        // away again, flipping every frame.
        let sized = |ui: &mut egui::Ui, fill: egui::Vec2| {
            ui.scope(|ui| {
                ui.set_style(content_style.clone());
                match size {
                    Stage::Fit => add(ui),
                    Stage::Fixed(wanted) => {
                        ui.allocate_ui(wanted, |ui| {
                            ui.set_min_size(wanted);
                            add(ui);
                        });
                    }
                    Stage::Fill => {
                        ui.allocate_ui(fill, |ui| {
                            ui.set_min_size(fill);
                            add(ui);
                        });
                    }
                }
            })
            .response
            .rect
        };
        let padding = egui::Margin::same(padding);

        // Reserved before the content, so the checkerboard lands beneath it.
        let backdrop = ui.painter().add(egui::Shape::Noop);
        let framed = egui::Frame::new()
            // A scrolling stage pads inside its viewport instead, so the bar and the clipped edge
            // reach the checkerboard rather than stopping a margin short of it.
            .inner_margin(if scroll { egui::Margin::ZERO } else { padding })
            .show(ui, |ui| {
                if !open {
                    return ui.min_rect();
                }
                let available = ui.available_size();
                if !scroll {
                    return sized(ui, available);
                }
                // egui fades a scrollable edge to `ui.stack().bg_color()` — the nearest opaque frame
                // fill above it. A stage's frame is transparent, so that finds the panel behind
                // and the fade paints the panel's colour over the checkerboard.
                ui.style_mut().spacing.scroll.fade.strength = 0.0;
                // Clamped: a stage squeezed thinner than its own padding would otherwise
                // ask for a negative box, which egui rejects outright.
                let inside = (available - padding.sum()).max(egui::Vec2::ZERO);
                let scrolling = |ui: &mut egui::Ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(padding)
                                .show(ui, |ui| sized(ui, inside))
                                .inner
                        })
                        // The badge reports the stage itself, not the run of content it scrolls
                        // over — a viewport of 200 rows is 200 rows tall, which says nothing.
                        .inner_rect
                };
                match size {
                    // A fixed stage claims its box first and scrolls inside it. A scroll area sizes
                    // itself to what is available, so left to ask for its own room it takes only
                    // what the canvas had left — reporting that as the stage, and leaving nothing
                    // underneath for the checkerboard. Claiming it first also lets the box outgrow
                    // the canvas, which is what tells a capture to come back bigger.
                    Stage::Fixed(wanted) => {
                        let boxed = wanted + padding.sum();
                        let claimed = ui
                            .allocate_ui(boxed, |ui| {
                                ui.set_min_size(boxed);
                                scrolling(ui);
                            })
                            .response
                            .rect;
                        claimed.shrink2(padding.sum() / 2.0)
                    }
                    Stage::Fit | Stage::Fill => scrolling(ui),
                }
            });

        // The component's own size, not the padded box around it.
        let content = framed.inner;
        self.staged_content = content;
        if open {
            let backdrop_rect = framed.response.rect;
            ui.painter().set(
                backdrop,
                egui::Shape::Vec(crate::checkerboard(backdrop_rect, checkerboard)),
            );
            if mask == Mask::Circle {
                Self::cover_outside_circle(ui, backdrop_rect, content, mask_opacity);
            }
        }
        if let Some(badge_at) = badge_at {
            ui.painter().text(
                badge_at,
                egui::Align2::LEFT_CENTER,
                format!("{:.0}×{:.0}", content.width(), content.height()),
                egui::FontId::proportional(10.0),
                ui.visuals().weak_text_color(),
            );
        }
    }

    /// Paint over what of `stage` lies outside the circle inscribed
    /// in `content`, with the colour behind the stage at `opacity`.
    ///
    /// One stroke as wide as the ring from the circle to the stage's farthest corner,
    /// which egui antialiases at the circle's edge as a mesh of that ring would not be.
    /// egui strokes a circle outwards from its radius (`Shape::Circle` in epaint's
    /// tessellator takes its stroke `.outside()`), so the circle's own radius is the one given.
    fn cover_outside_circle(ui: &egui::Ui, stage: egui::Rect, content: egui::Rect, opacity: f32) {
        let center = content.center();
        let radius = content.size().min_elem() / 2.0;
        let corners = [
            stage.left_top(),
            stage.right_top(),
            stage.left_bottom(),
            stage.right_bottom(),
        ];
        let reach = corners
            .into_iter()
            .map(|corner| (corner - center).length())
            .fold(radius, f32::max);
        if reach <= radius {
            return;
        }
        // A point past the corner, where the stroke's outer edge fades out.
        let ring = reach - radius + 1.0;
        let behind = match ui.stack().bg_color() {
            egui::Color32::TRANSPARENT => ui.visuals().panel_fill,
            filled => filled,
        };
        ui.painter()
            .with_clip_rect(stage.intersect(ui.clip_rect()))
            .circle_stroke(
                center,
                radius,
                egui::Stroke::new(ring, behind.gamma_multiply(opacity)),
            );
    }

    fn stage_id(ui: &egui::Ui, at: usize) -> egui::Id {
        ui.scope_id().with(("gallery-stage", at))
    }

    /// Whether the stage this call is about to make is open — the id [`stage`](Self::stage)
    /// will derive, read before it does.
    fn staging_open(&self, ui: &egui::Ui) -> bool {
        let id = Self::stage_id(ui, self.stages);
        ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true)
    }

    /// [`offscreen`](Self::offscreen) on a stage: the checkerboard, size caption and collapse toggle
    /// egui content gets, so a rendered frame reads as the same kind of thing as a widget.
    /// `None` while the stage is folded, which is also when `draw` never runs — a fold costs no GL.
    ///
    /// `stage` sizes the box as it does for any content, so [`Stage::Fit`] is the image itself;
    /// `size` is the texture's own, in pixels.
    pub fn offscreen_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: impl Into<StageSpec>,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&Offscreen),
    ) -> Option<egui::Response> {
        self.staged(ui, stage.into(), size.into(), draw, egui::Sense::hover())
    }

    /// [`offscreen_input`](Self::offscreen_input) on a stage — see
    /// [`offscreen_stage`](Self::offscreen_stage) for the chrome, and [`Pointer`](crate::Pointer) for the events.
    /// `None` while the stage is collapsed: nothing is drawn, so nothing can be pointed at.
    pub fn offscreen_input_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: impl Into<StageSpec>,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&Offscreen),
    ) -> Option<ImageInput> {
        let size = size.into();
        let spec = stage.into();
        let id = Self::stage_id(ui, self.stages).with("pointer");
        let response = self.staged(ui, spec, size, draw, egui::Sense::click_and_drag())?;
        let shows = (spec.mask, self.staged_content);
        let pointers = crate::offscreen::pointer(ui, id, response.rect, size, shows);
        Some(ImageInput { response, pointers })
    }

    /// Put a texture the scene owns on a stage, with the chrome `offscreen_stage` gives a texture
    /// gallery owns — and no copy, since nothing crosses into a framebuffer of gallery's.
    ///
    /// Gallery owns the awkward part: GL textures are bottom-left origin, so the image is flipped,
    /// and [`StageTexture::showing`] crops off the end the flip put the content on. The stage is sized
    /// and captioned by the shown part, not the allocation behind it.
    ///
    /// Any [`TextureId`](egui::TextureId) works — under glow,
    /// [`register_native_texture`](Self::register_native_texture) makes one from a GL name.
    /// Register once and keep it: a `TextureId` cannot be freed, so re-registering every frame
    /// leaks. `None` while the stage is folded, when nothing is drawn to point at.
    ///
    /// ```
    /// use gallery::prelude::*;
    ///
    /// fn cached(ctx: &mut SceneCtx, ui: &mut Ui, id: egui::TextureId, laid_out_height: u32) {
    ///     let texture = StageTexture::new(id, [512, 512]).showing([512, laid_out_height]);
    ///     let shown = ctx.texture_stage(ui, Stage::Fit, texture.interactive());
    ///     for at in shown.iter().flat_map(|shown| &shown.pointers) { /* ... */ }
    /// }
    /// ```
    pub fn texture_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: impl Into<StageSpec>,
        adopted: StageTexture,
    ) -> Option<ImageInput> {
        let shown = adopted.shown();
        // An empty measurement would draw a sliver a reader takes for a lost image,
        // and the caption's `×0` is easy to miss. [`StageTexture::showing`] has the cause.
        let empty = shown[0] == 0 || shown[1] == 0;
        #[expect(
            clippy::cast_precision_loss,
            reason = "small, non-negative pixel dimensions"
        )]
        let sized = egui::load::SizedTexture::new(
            adopted.texture(),
            egui::vec2(shown[0] as f32, shown[1] as f32),
        );
        let spec = stage.into();
        // The hint is not the content the mask was asked for, and would be lost under it.
        let spec = if empty { spec.mask(Mask::Rect) } else { spec };
        let id = Self::stage_id(ui, self.stages).with("pointer");
        let mut response = None;
        self.stage(ui, spec, |ui| {
            response = Some(if empty {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    format!(
                        "texture_stage: nothing to show at {}×{}",
                        shown[0], shown[1]
                    ),
                )
            } else {
                ui.add(
                    egui::Image::new(sized)
                        .uv(adopted.uv())
                        .sense(adopted.sense()),
                )
            });
        });
        let response = response?;
        // No image was drawn, so nothing can be pointed at — mapping against the hint's own rect
        // would hand back coordinates in an image that does not exist.
        let pointers = if adopted.is_interactive() && !empty {
            let shows = (spec.mask, self.staged_content);
            crate::offscreen::pointer(ui, id, response.rect, shown, shows)
        } else {
            Vec::new()
        };
        Some(ImageInput { response, pointers })
    }

    /// Render the target for this call site, then show it inside a stage.
    ///
    /// Two steps rather than one closure: `stage` lends a `Ui` and nothing more, while the GL half
    /// needs the whole context. Drawing the texture first leaves only an image, which a `Ui` can stage.
    #[expect(
        clippy::cast_precision_loss,
        reason = "small, non-negative pixel dimensions"
    )]
    fn staged(
        &mut self,
        ui: &mut egui::Ui,
        stage: StageSpec,
        size: [u32; 2],
        draw: impl FnOnce(&Offscreen),
        sense: egui::Sense,
    ) -> Option<egui::Response> {
        // Claimed whether or not the GL runs, so folding one stage away doesn't move the targets
        // of the call sites after it.
        let at = self.offscreens;
        self.offscreens += 1;
        let drawn = self
            .staging_open(ui)
            .then(|| self.gl.as_mut().map(|deps| deps.render(at, size, draw)));
        // As for an empty texture: a mask would cover the hint.
        let stage = if self.gl.is_none() {
            stage.mask(Mask::Rect)
        } else {
            stage
        };

        let mut shown = None;
        self.stage(ui, stage, |ui| {
            shown = Some(match drawn.flatten() {
                Some(tex_id) => {
                    // GL textures are bottom-left origin; flip V so the image reads upright.
                    let sized = egui::load::SizedTexture::new(
                        tex_id,
                        egui::vec2(size[0] as f32, size[1] as f32),
                    );
                    ui.add(
                        egui::Image::new(sized)
                            .uv(egui::Rect::from_min_max(
                                egui::pos2(0.0, 1.0),
                                egui::pos2(1.0, 0.0),
                            ))
                            .sense(sense),
                    )
                }
                None => {
                    ui.colored_label(egui::Color32::YELLOW, "offscreen() needs the glow renderer")
                }
            });
        });
        shown
    }

    /// Draw the Compose Multiplatform composable
    /// that `@Embed` names `embed`, from the Gradle module
    /// of `[kotlin]` in `gallery.toml`: see `docs/kotlin.md`.
    /// Needs gallery's `kotlin` feature.
    ///
    /// [`Stage::Fit`] is as large as it makes itself,
    /// in what width there is; any other stage keeps its own size,
    /// with the composable at its top left.
    /// Its state outlives the frame, and its clock is the scene's.
    ///
    /// ```
    /// use gallery::prelude::*;
    ///
    /// #[scene]
    /// fn setting(ctx: &mut SceneCtx, ui: &mut Ui) {
    ///     let on = ctx.toggle("on", true);
    ///     let args = args! { title: "Wi-Fi", on: on.get() };
    ///     let shown = ctx.compose_stage(ui, Stage::Fit, "setting", args);
    ///     if let Some(changed) = shown.event("onChange") {
    ///         on.set(changed);
    ///     }
    /// }
    /// ```
    ///
    /// One that throws, or is called with what it doesn't take,
    /// shows why on its stage and fails a headless run.
    /// It is tried again once `args` or its room change.
    ///
    /// Calls are told apart by their order, counted along
    /// with those of [`offscreen`](Self::offscreen)
    /// and [`render_pass`](Self::render_pass).
    /// Leaving one out gives its place to the next,
    /// and its state too if both are of one `embed`.
    #[cfg(feature = "kotlin")]
    pub fn compose_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: impl Into<StageSpec>,
        embed: &str,
        args: kotlin::Args,
    ) -> kotlin::Composed {
        let spec = stage.into();
        // Claimed though it may be folded, as in `staged`.
        let at = self.offscreens;
        self.offscreens += 1;
        // Taken for the closure, as `stage` has the rest of `self`.
        let mut kotlin = self.kotlin.take();
        let (mut gl, mut wgpu) = (self.gl.take(), self.wgpu.take());
        // Words are not what the mask was asked for,
        // and would be lost under it.
        let words = kotlin.as_ref().is_none_or(|kotlin| kotlin.in_words(at));
        let mask = if words { Mask::Rect } else { spec.mask };
        let revision = self.revision;

        let mut shown = Ok(kotlin::Composed::default());
        self.stage(ui, spec.mask(mask), |ui| {
            let Some(kotlin) = &mut kotlin else {
                let missing = "compose_stage() needs a `[kotlin]` table in gallery.toml";
                ui.colored_label(egui::Color32::YELLOW, missing);
                return;
            };
            let call = kotlin::Call {
                at,
                embed,
                args,
                fit: spec.size == Stage::Fit,
                mask: spec.mask,
                revision,
            };
            let gl = gl.as_mut().map(kotlin::Targets::Gl);
            let targets = gl.or_else(|| wgpu.as_mut().map(kotlin::Targets::Wgpu));
            shown = kotlin.show(ui, targets, call);
            if let Err(failure) = &shown {
                kotlin.tell(ui, at, failure);
            }
        });
        if kotlin.as_ref().is_some_and(|k| k.in_words(at) != words) {
            // The mask was chosen by what the last frame showed.
            ui.ctx().request_repaint();
        }
        (self.kotlin, self.gl, self.wgpu) = (kotlin, gl, wgpu);
        shown.unwrap_or_else(|failure| {
            self.panicked.get_or_insert(failure);
            kotlin::Composed::default()
        })
    }

    /// The wgpu render state — `Some` only under [`Renderer::Wgpu`](crate::Renderer::Wgpu),
    /// so a scene met by `None` falls back to ordinary egui drawing.
    /// In a window and in a headless capture alike,
    /// so a scene drawing through wgpu renders the same pixels into both.
    ///
    /// What an [`egui_wgpu::Callback`] scene cannot reach otherwise: a render pipeline
    /// is created against `target_format`, and the renderer keeps the built pipeline
    /// in [`callback_resources`](egui_wgpu::Renderer::callback_resources),
    /// where [`paint`](egui_wgpu::CallbackTrait::paint) looks it up.
    ///
    /// Do that insert from the scene, keyed by a type the scene declares. Entries are keyed
    /// by `TypeId`, so insert and lookup then name one compilation unit's type — the dylib's,
    /// which is also the only side a `--hot` rebuild replaces. Look the entry up on every
    /// frame and build it when it is missing, and a swap costs at most one rebuild.
    #[must_use]
    pub fn render_state(&self) -> Option<egui_wgpu::RenderState> {
        self.wgpu.as_ref().map(|deps| deps.state.clone())
    }

    /// Render non-egui content into a texture of `size` pixels and show it inline. gallery owns
    /// the colour texture and the depth buffer (one per call site, kept across frames, resized in
    /// place, registered once), begins a cleared render pass on them, and shows the result.
    /// Inside `draw`, build a pipeline against [`ScenePass::FORMAT`], [`ScenePass::SAMPLES`] and
    /// [`ScenePass::depth_state`] — all three, since a pipeline is matched against the whole of
    /// what the pass carries — and draw into [`ScenePass::pass`].
    /// Wgpu renderer only; under glow it shows a hint instead.
    ///
    /// This is the route for anything that has to sort itself — a mesh, a scene with overlapping
    /// solids — because egui's own render pass carries no depth attachment, so a callback drawing
    /// straight into it is ordered by nothing but the order its triangles were submitted.
    ///
    /// Call sites are told apart by the order the scene makes them, as knobs are, so a scene
    /// drawing several images gives each its own; one behind a toggle shifts every call site
    /// after it to a new target.
    pub fn render_pass(
        &mut self,
        ui: &mut egui::Ui,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&mut ScenePass<'_>),
    ) -> egui::Response {
        self.painted(ui, size.into(), draw, egui::Sense::hover())
    }

    /// [`render_pass`](Self::render_pass) on a stage: the checkerboard, size caption and collapse
    /// toggle egui content gets, so a rendered frame reads as the same kind of thing as a widget.
    /// `None` while the stage is folded, which is also when `draw` never runs:
    /// a fold costs no drawing.
    ///
    /// `stage` sizes the box as it does for any content, so [`Stage::Fit`] is the image itself;
    /// `size` is the texture's own, in pixels.
    pub fn render_pass_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: impl Into<StageSpec>,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&mut ScenePass<'_>),
    ) -> Option<egui::Response> {
        let size = size.into();
        let spec = stage.into();
        // Claimed whether or not the drawing runs, so folding one stage away doesn't move
        // the targets of the call sites after it.
        let at = self.offscreens;
        self.offscreens += 1;
        let drawn = self
            .staging_open(ui)
            .then(|| self.wgpu.as_mut().map(|deps| deps.render(at, size, draw)));
        // As for an empty texture: a mask would cover the hint.
        let spec = if self.wgpu.is_none() {
            spec.mask(Mask::Rect)
        } else {
            spec
        };

        let mut shown = None;
        self.stage(ui, spec, |ui| {
            shown = Some(match drawn.flatten() {
                Some(tex_id) => ui.add(Self::sized_image(tex_id, size, egui::Sense::hover())),
                None => ui.colored_label(egui::Color32::YELLOW, PASS_NEEDS_WGPU),
            });
        });
        shown
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "small, non-negative pixel dimensions"
    )]
    fn sized_image(
        tex_id: egui::TextureId,
        size: [u32; 2],
        sense: egui::Sense,
    ) -> egui::Image<'static> {
        let sized =
            egui::load::SizedTexture::new(tex_id, egui::vec2(size[0] as f32, size[1] as f32));
        // No V flip, unlike a GL attachment: a wgpu texture is top-left origin already.
        egui::Image::new(sized).sense(sense)
    }

    fn painted(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        draw: impl FnOnce(&mut ScenePass<'_>),
        sense: egui::Sense,
    ) -> egui::Response {
        // Counted even under glow, so a call site keeps the same slot whichever renderer
        // the scene meets.
        let at = self.offscreens;
        self.offscreens += 1;
        let Some(deps) = self.wgpu.as_mut() else {
            return ui.colored_label(egui::Color32::YELLOW, PASS_NEEDS_WGPU);
        };
        let tex_id = deps.render(at, size, draw);
        ui.add(Self::sized_image(tex_id, size, sense))
    }

    /// The GL proc-address loader — `Some` only under [`Renderer::Glow`](crate::Renderer::Glow). Build a
    /// femtovg renderer (`OpenGl::new_from_function_cstr`) or your own `glow::Context` from it at any
    /// glow/femtovg version — gallery pins none. The low-level floor under [`offscreen`](Self::offscreen).
    #[must_use]
    pub fn gl_loader(&self) -> Option<crate::GlLoader> {
        self.gl.as_ref().map(|deps| deps.loader.clone())
    }

    /// Register a raw GL texture name (an offscreen FBO's colour attachment) with egui and return a
    /// [`TextureId`](egui::TextureId) to draw via `ui.image(...)`. You pass the GL name, not a typed
    /// `glow::Texture`, so it stays glow-version-agnostic. Glow renderer only — panics under wgpu. The
    /// escape hatch behind [`offscreen`](Self::offscreen).
    pub fn register_native_texture(&mut self, gl_name: std::num::NonZeroU32) -> egui::TextureId {
        let deps = self
            .gl
            .as_mut()
            .expect("register_native_texture requires the glow renderer");
        (deps.register)(glow::NativeTexture(gl_name))
    }

    /// Render non-egui content into an offscreen texture of `size` pixels and show it inline. gallery
    /// owns the framebuffer + texture (one per call site, kept across frames, resized in place,
    /// registered once), binds it around `draw`, and returns the shown image's
    /// [`Response`](egui::Response). Inside `draw`, build a GL library (femtovg, raw glow, …)
    /// from [`Offscreen::gl_loader`] and paint into the bound FBO — at any glow/femtovg version.
    /// Glow renderer only; under wgpu it shows a hint instead.
    ///
    /// Call sites are told apart by the order the scene makes them, as knobs are, so a scene staging
    /// several images gives each its own; one behind a toggle shifts the ones after it to new targets.
    pub fn offscreen(
        &mut self,
        ui: &mut egui::Ui,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&Offscreen),
    ) -> egui::Response {
        self.shown(ui, size.into(), draw, egui::Sense::hover())
    }

    /// Like [`offscreen`](Self::offscreen), and reports the pointer that landed on the image
    /// — press, move, release and wheel, in its own pixel space — for content that hit-tests itself.
    /// [`Pointer`](crate::Pointer) has the coordinate and capture rules.
    ///
    /// The image takes the drag and the wheel, so neither also moves the canvas behind it;
    /// a scene that would rather leave the canvas scrolling calls [`offscreen`](Self::offscreen).
    pub fn offscreen_input(
        &mut self,
        ui: &mut egui::Ui,
        size: impl Into<[u32; 2]>,
        draw: impl FnOnce(&Offscreen),
    ) -> ImageInput {
        let size = size.into();
        let id = ui.scope_id().with(("gallery-offscreen", self.offscreens));
        let response = self.shown(ui, size, draw, egui::Sense::click_and_drag());
        let pointers = if self.gl.is_some() {
            let shows = (Mask::Rect, response.rect);
            crate::offscreen::pointer(ui, id, response.rect, size, shows)
        } else {
            Vec::new()
        };
        ImageInput { response, pointers }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "small, non-negative pixel dimensions"
    )]
    fn shown(
        &mut self,
        ui: &mut egui::Ui,
        size: [u32; 2],
        draw: impl FnOnce(&Offscreen),
        sense: egui::Sense,
    ) -> egui::Response {
        // Taken before the deps are borrowed, and counted even under wgpu,
        // so a call site keeps the same slot whichever renderer the scene meets.
        let at = self.offscreens;
        self.offscreens += 1;
        let Some(deps) = self.gl.as_mut() else {
            return ui.colored_label(egui::Color32::YELLOW, "offscreen() needs the glow renderer");
        };
        let tex_id = deps.render(at, size, draw);
        // GL textures are bottom-left origin; flip V so the image reads upright in egui.
        let sized =
            egui::load::SizedTexture::new(tex_id, egui::vec2(size[0] as f32, size[1] as f32));
        ui.add(
            egui::Image::new(sized)
                .uv(egui::Rect::from_min_max(
                    egui::pos2(0.0, 1.0),
                    egui::pos2(1.0, 0.0),
                ))
                .sense(sense),
        )
    }

    pub(crate) fn take_panic(&mut self) -> Option<ScenePanic> {
        self.panicked.take()
    }

    pub(crate) fn take_global_writes(&mut self) -> Vec<GlobalWrite> {
        std::mem::take(&mut self.global_writes)
    }

    /// The knob at the current cursor, created (or replaced, if its kind/label changed) from `fresh`.
    fn slot(
        &mut self,
        fresh: impl FnOnce() -> KnobState,
        keep: impl FnOnce(&KnobState) -> bool,
    ) -> &mut KnobState {
        let i = self.cursor;
        self.cursor += 1;
        if i >= self.knobs.len() {
            self.knobs.push(fresh());
        } else if !keep(&self.knobs[i]) {
            self.knobs[i] = fresh();
        }
        &mut self.knobs[i]
    }

    /// Draw a momentary button in the Controls panel
    /// and run `on_click` once when it is clicked.
    ///
    /// The callback runs during the scene's ordinary render call,
    /// never from the panel or across a hot-reload boundary.
    ///
    /// Returns `true` when the callback ran this frame.
    pub fn button(&mut self, label: &str, on_click: impl FnOnce()) -> bool {
        let clicked = match self.slot(
            || KnobState::Button {
                label: label.to_owned(),
                clicked: false,
            },
            |k| matches!(k, KnobState::Button { label: l, .. } if l == label),
        ) {
            KnobState::Button { clicked, .. } => std::mem::take(clicked),
            _ => false,
        };
        if clicked {
            on_click();
        }
        clicked
    }

    pub fn text(&mut self, label: &str, default: &str) -> Knob<String> {
        self.slot(
            || KnobState::Text {
                label: label.to_owned(),
                value: default.to_owned(),
            },
            |k| matches!(k, KnobState::Text { label: l, .. } if l == label),
        );
        self.handle()
    }

    /// A numeric slider over `min..=max`.
    /// `step` is the snap increment and sets the readout's decimals
    /// (`0.1` → one, `0.01` → two); pass `0.0` for a smooth slider.
    pub fn slider(
        &mut self,
        label: &str,
        default: f32,
        min: f32,
        max: f32,
        step: f32,
    ) -> Knob<f32> {
        let knob = self.slot(
            || KnobState::Slider {
                label: label.to_owned(),
                value: default,
                min,
                max,
                step,
            },
            |k| matches!(k, KnobState::Slider { label: l, .. } if l == label),
        );
        if let KnobState::Slider {
            value,
            min: was_min,
            max: was_max,
            step: was_step,
            ..
        } = knob
            && !(Span::new(*was_min, *was_max).same_bits(Span::new(min, max))
                && was_step.to_bits() == step.to_bits())
        {
            (*was_min, *was_max, *was_step) = (min, max, step);
            *value =
                crate::handle::slider_value(*value, Span::new(min, max), step).unwrap_or(*value);
            self.reshaped = true;
        }
        self.handle()
    }

    pub fn toggle(&mut self, label: &str, default: bool) -> Knob<bool> {
        self.slot(
            || KnobState::Toggle {
                label: label.to_owned(),
                value: default,
            },
            |k| matches!(k, KnobState::Toggle { label: l, .. } if l == label),
        );
        self.handle()
    }

    pub fn color(&mut self, label: &str, default: egui::Color32) -> Knob<egui::Color32> {
        self.slot(
            || KnobState::Color {
                label: label.to_owned(),
                value: default,
            },
            |k| matches!(k, KnobState::Color { label: l, .. } if l == label),
        );
        self.handle()
    }

    /// A dropdown of `options`, holding the selected index.
    pub fn select(&mut self, label: &str, options: &[&str], default: usize) -> Knob<usize> {
        self.choice(label, options, default, ChoiceStyle::Dropdown)
    }

    /// Like [`select`](Self::select), rendered as a vertical stack of radio buttons.
    pub fn radio(&mut self, label: &str, options: &[&str], default: usize) -> Knob<usize> {
        self.choice(label, options, default, ChoiceStyle::Radio)
    }

    /// Like [`select`](Self::select), rendered as an inline segmented row of buttons;
    /// long option sets wrap onto further rows.
    pub fn buttons(&mut self, label: &str, options: &[&str], default: usize) -> Knob<usize> {
        self.choice(label, options, default, ChoiceStyle::Buttons)
    }

    fn choice(
        &mut self,
        label: &str,
        options: &[&str],
        default: usize,
        style: ChoiceStyle,
    ) -> Knob<usize> {
        let options: Vec<String> = options.iter().map(|opt| (*opt).to_owned()).collect();
        let last = options.len().saturating_sub(1);
        let knob = self.slot(
            {
                let options = options.clone();
                move || KnobState::Select {
                    label: label.to_owned(),
                    value: default.min(last),
                    options,
                    style,
                }
            },
            |k| matches!(k, KnobState::Select { label: l, style: s, .. } if l == label && *s == style),
        );
        if let KnobState::Select {
            value,
            options: current,
            ..
        } = knob
            && *current != options
        {
            *current = options;
            *value = (*value).min(last);
            self.reshaped = true;
        }
        self.handle()
    }

    /// A labelled separator grouping the following knobs.
    pub fn group(&mut self, label: &str) {
        self.slot(
            || KnobState::Group {
                label: label.to_owned(),
            },
            |k| matches!(k, KnobState::Group { label: l } if l == label),
        );
    }

    /// A 2-axis pad, wherever it currently sits.
    pub fn pad2d(&mut self, label: &str, spec: Pad2DSpec) -> Knob<Pad2D> {
        let knob = self.slot(
            || KnobState::Pad2D {
                label: label.to_owned(),
                x: spec.default_x,
                y: spec.default_y,
                min_x: spec.min_x,
                max_x: spec.max_x,
                min_y: spec.min_y,
                max_y: spec.max_y,
                invert_y: spec.invert_y,
            },
            |k| matches!(k, KnobState::Pad2D { label: l, .. } if l == label),
        );
        let (span_x, span_y) = (
            Span::new(spec.min_x, spec.max_x),
            Span::new(spec.min_y, spec.max_y),
        );
        let reshaped = match knob {
            KnobState::Pad2D {
                x,
                y,
                min_x,
                max_x,
                min_y,
                max_y,
                invert_y,
                ..
            } if !Span::new(*min_x, *max_x).same_bits(span_x)
                || !Span::new(*min_y, *max_y).same_bits(span_y)
                || *invert_y != spec.invert_y =>
            {
                [*min_x, *max_x, *min_y, *max_y] = [spec.min_x, spec.max_x, spec.min_y, spec.max_y];
                *invert_y = spec.invert_y;
                Some(Pad2D { x: *x, y: *y })
            }
            _ => None,
        };
        if let Some(at) = reshaped {
            // A NaN bound leaves it as is.
            at.write(knob);
            self.reshaped = true;
        }
        self.handle()
    }

    /// Hold `knobs` against this frame's handle writes.
    pub(crate) fn pin(&mut self, knobs: &[Pin]) {
        self.pinned = knobs.to_vec();
    }

    /// A handle on the knob the accessor just declared.
    fn handle<T: KnobValue>(&mut self) -> Knob<T> {
        let slot = self.cursor - 1;
        let (handle, pending) = Knob::new(slot, self.knobs[slot].clone());
        if !self.pinned.is_empty() && self.pinned.contains(&Pin::of(self.knobs, slot)) {
            pending.close();
        } else {
            self.handles.push(pending);
        }
        handle
    }

    /// Land this frame's handle writes and close the handles.
    /// Returns the declared knob count, which the store truncates to, and whether a knob changed.
    pub(crate) fn finish(&mut self) -> (usize, bool) {
        let mut written = std::mem::take(&mut self.reshaped);
        for handle in self.handles.drain(..) {
            written |= handle.apply(self.knobs);
            handle.close();
        }
        (self.cursor, written)
    }

    /// Write a catalog global through the [`GlobalKey`] its control was declared with.
    ///
    /// ```
    /// use gallery::prelude::*;
    ///
    /// const SCALE: GlobalKey<f32> = GlobalKey::new("Scale");
    ///
    /// #[scene]
    /// fn zoomed(ctx: &mut SceneCtx, ui: &mut Ui) {
    ///     if ui.button("Actual size").clicked() {
    ///         ctx.set_global(SCALE, 1.0);
    ///     }
    /// }
    /// ```
    ///
    /// Lands after the scene returns, so the next frame renders it; the last write per label wins.
    /// Returns `false` when no control has the key's label and type.
    /// A value the control can't take is dropped and reported in the Actions panel.
    /// Captures reapply recipe globals over it, so a scene writing one the recipe sets
    /// keeps a `settle` capture from going quiet.
    pub fn set_global<T: 'static>(&mut self, key: GlobalKey<T>, value: T) -> bool {
        let label = key.label();
        if !self
            .global_writable
            .iter()
            .any(|writable| writable.label == label && writable.value == TypeId::of::<T>())
        {
            return false;
        }
        self.global_writes.retain(|write| write.label != label);
        self.global_writes.push(GlobalWrite {
            label: label.to_owned(),
            value: Box::new(value),
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODE: GlobalKey<u8> = GlobalKey::new("mode");

    #[derive(Default, serde::Deserialize, serde::Serialize)]
    struct ModeAndName {
        mode: u8,
        name: String,
    }

    impl crate::CatalogGlobals for ModeAndName {
        fn controls(&mut self, controls: &mut crate::GlobalControls<'_>) {
            self.mode = controls.buttons(MODE, &[("one", 1), ("two", 2)], self.mode);
            self.name = controls.text("name", &self.name);
        }
    }

    #[test]
    fn set_global_accepts_only_a_declared_label_with_its_accessor_type() {
        let state = GlobalState::new(
            crate::GlobalEntry::of::<ModeAndName>(),
            SceneRevision::INITIAL,
        )
        .expect("global state");
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::with_globals(
            &mut knobs,
            None,
            None,
            SceneRevision::INITIAL,
            Some(&state),
            None,
        );

        assert!(
            !ctx.set_global(GlobalKey::new("missing"), 1),
            "an unknown label"
        );
        assert!(
            !ctx.set_global(GlobalKey::<i32>::new("name"), 1),
            "a key typed apart from a string-labelled control"
        );
        assert!(ctx.set_global(MODE, 1));
        assert!(ctx.set_global(MODE, 2));
        assert!(ctx.set_global(GlobalKey::new("name"), "text".to_owned()));

        let writes = ctx.take_global_writes();
        let written: Vec<&str> = writes.iter().map(|write| write.label.as_str()).collect();
        assert_eq!(
            written,
            ["mode", "name"],
            "the last write to a label replaces earlier ones"
        );
        assert_eq!(writes[0].value.downcast_ref::<u8>(), Some(&2));
        assert_eq!(
            writes[1].value.downcast_ref::<String>().map(String::as_str),
            Some("text")
        );
    }

    #[test]
    fn set_global_misses_without_catalog_globals() {
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        assert!(!ctx.set_global(MODE, 1));
        assert!(ctx.take_global_writes().is_empty());
    }

    #[test]
    fn scene_revision_is_a_stable_opaque_value() {
        fn has_traits<T: Copy + Eq + std::hash::Hash + std::fmt::Debug>() {}
        has_traits::<SceneRevision>();

        let revision = SceneRevision::INITIAL.next();
        let mut knobs = Vec::new();
        let ctx = SceneCtx::with_revision(&mut knobs, None, None, revision);
        assert_eq!(ctx.scene_revision(), revision);
        assert_eq!(ctx.scene_revision(), revision);
    }

    #[test]
    fn slider_declares_at_its_default_then_returns_the_stored_value() {
        let mut knobs = Vec::new();
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .slider("amt", 0.5, 0.0, 1.0, 0.1)
                .get(),
            0.5
        );
        assert_eq!(knobs.len(), 1);
        if let KnobState::Slider { value, .. } = &mut knobs[0] {
            *value = 0.8;
        }
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .slider("amt", 0.5, 0.0, 1.0, 0.1)
                .get(),
            0.8
        );
        assert_eq!(knobs.len(), 1);
    }

    #[test]
    fn button_invokes_its_callback_once_for_each_panel_click() {
        let mut knobs = vec![KnobState::Button {
            label: "Reset".to_owned(),
            clicked: true,
        }];
        let mut calls = 0;

        assert!(SceneCtx::new(&mut knobs, None, None).button("Reset", || calls += 1));
        assert_eq!(calls, 1);
        assert!(!SceneCtx::new(&mut knobs, None, None).button("Reset", || calls += 1));
        assert_eq!(calls, 1, "the click is consumed rather than becoming state");
    }

    #[test]
    fn a_knob_is_recreated_when_its_label_changes() {
        let mut knobs = Vec::new();
        SceneCtx::new(&mut knobs, None, None).slider("a", 0.5, 0.0, 1.0, 0.1);
        if let KnobState::Slider { value, .. } = &mut knobs[0] {
            *value = 0.9;
        }
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .slider("b", 0.2, 0.0, 1.0, 0.1)
                .get(),
            0.2
        );
    }

    #[test]
    fn finish_counts_the_knobs_used_this_frame() {
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        ctx.slider("a", 0.0, 0.0, 1.0, 0.1);
        ctx.toggle("b", false);
        assert_eq!(ctx.finish(), (2, false), "two declared, nothing written");
    }

    #[test]
    fn select_clamps_an_out_of_range_default_to_the_last_option() {
        let mut knobs = Vec::new();
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .select("s", &["x", "y"], 9)
                .get(),
            1
        );
    }

    #[test]
    fn a_selection_past_options_that_shrank_clamps_to_the_new_last_one() {
        let mut knobs = Vec::new();
        SceneCtx::new(&mut knobs, None, None).select("s", &["x", "y", "z"], 2);
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .select("s", &["x"], 0)
                .get(),
            0
        );
    }

    #[test]
    fn a_range_that_grows_takes_a_write_into_its_new_part() {
        let mut knobs = Vec::new();
        let pad = |max| Pad2DSpec {
            default_x: 0.0,
            default_y: 0.0,
            min_x: 0.0,
            max_x: max,
            min_y: 0.0,
            max_y: max,
            invert_y: false,
        };
        frame(&mut knobs, |ctx| {
            ctx.slider("index", 0.0, 0.0, 3.0, 1.0);
            ctx.pad2d("aim", pad(1.0));
        });
        frame(&mut knobs, |ctx| {
            assert!(ctx.slider("index", 0.0, 0.0, 10.0, 1.0).set(7.0));
            assert!(ctx.pad2d("aim", pad(4.0)).set(Pad2D { x: 3.0, y: 2.0 }));
        });
        frame(&mut knobs, |ctx| {
            assert_eq!(ctx.slider("index", 0.0, 0.0, 10.0, 1.0).get(), 7.0);
            assert_eq!(ctx.pad2d("aim", pad(4.0)).get(), Pad2D { x: 3.0, y: 2.0 });
        });
        frame(&mut knobs, |ctx| {
            assert_eq!(
                ctx.slider("index", 0.0, 0.0, 2.0, 1.0).get(),
                2.0,
                "a range that shrinks past the value clamps it"
            );
            assert_eq!(ctx.pad2d("aim", pad(1.0)).get(), Pad2D { x: 1.0, y: 1.0 });
        });
        assert!(
            !frame(&mut knobs, |ctx| {
                ctx.slider("index", 0.0, 0.0, 2.0, 1.0);
                ctx.pad2d("aim", pad(1.0));
            }),
            "an unchanged range asks for no frame"
        );
        frame(&mut knobs, |ctx| {
            ctx.slider("nan", 0.0, 0.0, f32::NAN, 1.0);
        });
        assert!(
            !frame(&mut knobs, |ctx| {
                ctx.slider("nan", 0.0, 0.0, f32::NAN, 1.0);
            }),
            "nor does an unchanged NaN bound, which equals nothing, itself included"
        );
    }

    #[test]
    fn a_pinned_knob_refuses_writes_and_reads_its_held_value() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.slider("held", 5.0, 0.0, 9.0, 1.0);
            ctx.slider("free", 5.0, 0.0, 9.0, 1.0);
        });
        let pin = Pin::of(&knobs, 0);
        let written = frame(&mut knobs, |ctx| {
            ctx.pin(&[pin]);
            let held = ctx.slider("held", 5.0, 0.0, 9.0, 1.0);
            assert!(!held.set(3.0));
            assert_eq!(held.get(), 5.0);
            assert!(ctx.slider("free", 5.0, 0.0, 9.0, 1.0).set(3.0));
        });
        assert!(written, "the free knob's write landed");
        assert!(matches!(knobs[0], KnobState::Slider { value, .. } if value == 5.0));
        assert!(matches!(knobs[1], KnobState::Slider { value, .. } if value == 3.0));
    }

    #[test]
    fn a_pin_follows_its_knob_rather_than_its_slot() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.toggle("show", true);
            ctx.slider("b", 5.0, 0.0, 9.0, 1.0);
        });
        let b = Pin::of(&knobs, 1);
        frame(&mut knobs, |ctx| {
            ctx.pin(std::slice::from_ref(&b));
            assert!(
                !ctx.slider("b", 5.0, 0.0, 9.0, 1.0).set(3.0),
                "`b` moved up a slot, still held"
            );
        });
        frame(&mut knobs, |ctx| {
            ctx.pin(std::slice::from_ref(&b));
            assert!(
                ctx.toggle("b", false).set(true),
                "another kind under the same label is another knob"
            );
        });
        let mut fresh = Vec::new();
        frame(&mut fresh, |ctx| {
            ctx.pin(std::slice::from_ref(&b));
            assert!(
                ctx.toggle("new", false).set(true),
                "a knob new to the store is free"
            );
        });
    }

    #[test]
    fn a_group_of_the_same_label_appearing_before_a_held_knob_leaves_it_held() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.slider("x", 5.0, 0.0, 9.0, 1.0);
        });
        let pin = Pin::of(&knobs, 0);
        frame(&mut knobs, |ctx| {
            ctx.pin(std::slice::from_ref(&pin));
            ctx.group("x");
            assert!(!ctx.slider("x", 5.0, 0.0, 9.0, 1.0).set(3.0));
        });
    }

    #[test]
    fn same_label_knobs_are_held_one_by_one() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.slider("size", 1.0, 0.0, 9.0, 1.0);
            ctx.slider("size", 1.0, 0.0, 9.0, 1.0);
        });
        // The first is the one a recipe key reaches.
        let first = Pin::of(&knobs, 0);
        frame(&mut knobs, |ctx| {
            ctx.pin(&[first]);
            assert!(!ctx.slider("size", 1.0, 0.0, 9.0, 1.0).set(2.0));
            assert!(
                ctx.slider("size", 1.0, 0.0, 9.0, 1.0).set(2.0),
                "a label alone would hold both"
            );
        });
    }

    #[test]
    fn a_changed_range_or_option_list_alone_asks_for_a_frame() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.slider("n", 1.0, 0.0, 3.0, 1.0);
            ctx.select("s", &["a", "b"], 0);
        });
        assert!(frame(&mut knobs, |ctx| {
            ctx.slider("n", 1.0, 0.0, 9.0, 1.0);
            ctx.select("s", &["a", "b"], 0);
        }));
        assert!(frame(&mut knobs, |ctx| {
            ctx.slider("n", 1.0, 0.0, 9.0, 1.0);
            ctx.select("s", &["a", "b", "c"], 0);
        }));
        assert!(!frame(&mut knobs, |ctx| {
            ctx.slider("n", 1.0, 0.0, 9.0, 1.0);
            ctx.select("s", &["a", "b", "c"], 0);
        }));
        let pad = |invert_y| Pad2DSpec {
            invert_y,
            ..Pad2DSpec::default()
        };
        frame(&mut knobs, |ctx| {
            ctx.pad2d("aim", pad(false));
        });
        assert!(frame(&mut knobs, |ctx| {
            ctx.pad2d("aim", pad(true));
        }));
        assert!(!frame(&mut knobs, |ctx| {
            ctx.pad2d("aim", pad(true));
        }));
    }

    #[test]
    fn an_infinite_step_refuses_writes_rather_than_storing_nan() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            assert!(!ctx.slider("n", 0.5, 0.0, 1.0, f32::INFINITY).set(0.25));
        });
        assert!(matches!(knobs[0], KnobState::Slider { value, .. } if value == 0.5));
    }

    #[test]
    fn buttons_declares_a_select_knob_in_the_buttons_style() {
        let mut knobs = Vec::new();
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .buttons("mode", &["a", "b", "c"], 1)
                .get(),
            1
        );
        assert!(matches!(
            &knobs[0],
            KnobState::Select {
                style: ChoiceStyle::Buttons,
                value: 1,
                ..
            }
        ));
    }

    #[test]
    fn changing_a_choice_style_at_the_same_label_recreates_the_knob() {
        let mut knobs = Vec::new();
        SceneCtx::new(&mut knobs, None, None).radio("m", &["a", "b"], 0);
        if let KnobState::Select { value, .. } = &mut knobs[0] {
            *value = 1;
        }
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .buttons("m", &["a", "b"], 0)
                .get(),
            0,
            "switching style at the same label drops the stored value"
        );
    }

    /// One frame of a scene, ended as the shell ends it: writes landed, then the store truncated.
    fn frame(knobs: &mut Vec<KnobState>, scene: impl FnOnce(&mut SceneCtx<'_>)) -> bool {
        let mut ctx = SceneCtx::new(knobs, None, None);
        scene(&mut ctx);
        let (declared, written) = ctx.finish();
        drop(ctx);
        knobs.truncate(declared);
        written
    }

    #[test]
    fn every_knob_kind_takes_a_handle_write_and_reads_it_back_next_frame() {
        let mut knobs = Vec::new();
        let written = frame(&mut knobs, |ctx| {
            assert!(ctx.slider("amt", 0.5, 0.0, 1.0, 0.0).set(0.75));
            assert!(ctx.toggle("on", false).set(true));
            assert!(ctx.text("name", "before").set("after".to_owned()));
            assert!(
                ctx.color("tint", egui::Color32::BLACK)
                    .set(egui::Color32::from_rgb(0x11, 0x22, 0x33))
            );
            assert!(ctx.select("gear", &["p", "d", "r"], 0).select("d"));
            assert!(
                ctx.pad2d("aim", Pad2DSpec::default())
                    .set(Pad2D { x: 0.25, y: -0.5 })
            );
        });
        assert!(
            written,
            "the frame reports the writes, so the shell repaints"
        );

        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        assert_eq!(ctx.slider("amt", 0.5, 0.0, 1.0, 0.0).get(), 0.75);
        assert!(ctx.toggle("on", false).get());
        assert_eq!(ctx.text("name", "before").get(), "after");
        assert_eq!(
            ctx.color("tint", egui::Color32::BLACK).get(),
            egui::Color32::from_rgb(0x11, 0x22, 0x33)
        );
        assert_eq!(ctx.select("gear", &["p", "d", "r"], 0).get(), 1);
        assert_eq!(
            ctx.pad2d("aim", Pad2DSpec::default()).get(),
            Pad2D { x: 0.25, y: -0.5 }
        );
    }

    #[test]
    fn a_write_clamps_and_snaps_the_moment_it_is_made() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            let amt = ctx.slider("amt", 0.5, 0.0, 1.0, 0.25);
            assert!(amt.set(7.0), "an overshoot still lands");
            assert_eq!(amt.get(), 1.0, "clamped to the range");
            assert!(amt.set(0.6));
            assert_eq!(
                amt.get(),
                0.5,
                "0.6 snaps to the 0.25 grid, as the panel widget would"
            );

            // A step the range is not a multiple of, so its last stop overshoots the end.
            let odd = ctx.slider("odd", 0.0, 0.0, 1.0, 0.6);
            assert!(odd.set(1.0));
            assert_eq!(
                odd.get(),
                1.2,
                "snapped past the end, as the panel's own slider stores it"
            );

            let gear = ctx.select("gear", &["p", "d", "r"], 0);
            assert!(gear.set(9));
            assert_eq!(
                gear.get(),
                2,
                "an index past the end clamps to the last option"
            );

            let aim = ctx.pad2d("aim", Pad2DSpec::default());
            assert!(aim.set(Pad2D { x: 5.0, y: -5.0 }));
            assert_eq!(
                aim.get(),
                Pad2D { x: 1.0, y: -1.0 },
                "each axis clamps to its own range"
            );
        });
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        assert_eq!(
            ctx.slider("amt", 0.5, 0.0, 1.0, 0.25).get(),
            0.5,
            "the store holds what the handle read"
        );
    }

    #[test]
    fn a_select_write_takes_an_option_label_but_not_a_stranger() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            let gear = ctx.select("gear", &["p", "d", "r"], 0);
            assert!(gear.select("r"));
            assert!(
                !gear.select("x"),
                "an option the knob doesn't carry is dropped"
            );
            assert!(
                !ctx.select("empty", &[], 0).set(3),
                "no options means nothing to clamp to"
            );
        });
        assert_eq!(
            SceneCtx::new(&mut knobs, None, None)
                .select("gear", &["p", "d", "r"], 0)
                .get(),
            2,
            "the dropped write left the landed one alone"
        );
    }

    #[test]
    fn a_non_finite_write_is_dropped_rather_than_stored() {
        let mut knobs = Vec::new();
        let written = frame(&mut knobs, |ctx| {
            let amt = ctx.slider("amt", 0.5, 0.0, 1.0, 0.0);
            assert!(!amt.set(f32::NAN));
            assert!(!amt.set(f32::INFINITY));
            assert!(!ctx.pad2d("aim", Pad2DSpec::default()).set(Pad2D {
                x: f32::NAN,
                y: 0.0
            }));
        });
        assert!(!written, "nothing landed, so nothing asks for a frame");
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        assert_eq!(ctx.slider("amt", 0.5, 0.0, 1.0, 0.0).get(), 0.5);
        assert_eq!(
            ctx.pad2d("aim", Pad2DSpec::default()).get(),
            Pad2D { x: 0.0, y: 0.0 }
        );
    }

    #[test]
    fn rewriting_the_stored_value_asks_for_no_frame() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            ctx.toggle("power", true);
        });
        assert!(
            !frame(&mut knobs, |ctx| {
                let power = ctx.toggle("power", true);
                power.set(power.get());
            }),
            "a scene syncing a knob every frame would otherwise never let a capture settle"
        );
    }

    #[test]
    fn a_write_from_a_moved_callback_reaches_every_clone_and_the_store() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            let power = ctx.toggle("power", false);
            let on_change: Box<dyn Fn(bool)> = Box::new({
                let power = power.clone();
                move |on| {
                    power.set(on);
                }
            });
            on_change(true);
            assert!(power.get(), "the clone kept here sees the callback's write");
        });
        assert!(
            SceneCtx::new(&mut knobs, None, None)
                .toggle("power", false)
                .get()
        );
    }

    #[test]
    fn a_handle_outliving_its_frame_refuses_writes() {
        let mut knobs = Vec::new();
        let mut kept = None;
        frame(&mut knobs, |ctx| kept = Some(ctx.toggle("power", false)));
        let kept = kept.expect("the frame declared the toggle");
        assert!(!kept.set(true), "the frame is over");
        assert!(
            !SceneCtx::new(&mut knobs, None, None)
                .toggle("power", false)
                .get()
        );
    }

    #[test]
    fn a_frame_that_never_finishes_still_closes_its_handles() {
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        let power = ctx.toggle("power", false);
        drop(ctx);
        assert!(
            !power.set(true),
            "a scene that panicked never reached finish"
        );
    }

    #[test]
    fn a_written_value_survives_exactly_as_long_as_its_knob_stays_declared() {
        let mut knobs = Vec::new();
        frame(&mut knobs, |ctx| {
            assert!(ctx.slider("a", 0.1, 0.0, 1.0, 0.0).set(0.7));
            assert!(ctx.toggle("b", false).set(true));
        });
        // The scene stops declaring `b`.
        frame(&mut knobs, |ctx| {
            ctx.slider("a", 0.1, 0.0, 1.0, 0.0);
        });

        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        assert_eq!(
            ctx.slider("a", 0.1, 0.0, 1.0, 0.0).get(),
            0.7,
            "a still-declared knob keeps its written value"
        );
        assert!(
            !ctx.toggle("b", false).get(),
            "a truncated knob comes back at its default, write and all"
        );
    }

    #[test]
    fn any_size_shape_converts_to_a_fixed_stage() {
        assert_eq!(
            Stage::from((300.0, 200.0)),
            Stage::Fixed(egui::vec2(300.0, 200.0))
        );
        assert_eq!(
            Stage::from((300, 200)),
            Stage::Fixed(egui::vec2(300.0, 200.0)),
            "integer pairs convert, so a call site need not spell floats"
        );
        assert_eq!(
            Stage::from(64),
            Stage::Fixed(egui::Vec2::splat(64.0)),
            "a bare number is a square"
        );
        assert_eq!(Stage::from(64.0_f32), Stage::Fixed(egui::Vec2::splat(64.0)));
        assert_eq!(
            Stage::from(egui::vec2(4.0, 5.0)),
            Stage::Fixed(egui::vec2(4.0, 5.0))
        );
    }

    #[test]
    fn each_stage_selects_its_checkerboard() {
        assert_eq!(
            StageSpec::from(Stage::Fit).checkerboard,
            Checkerboard::Dark,
            "the compatible default is stable"
        );
        assert_eq!(Stage::Fit.on_light().checkerboard, Checkerboard::Light);
        assert_eq!(
            Stage::Fit.scrollable().on_light().checkerboard,
            Checkerboard::Light,
            "the modifier composes on an existing spec"
        );
        assert_eq!(
            Stage::Fit.on_light().on_dark().checkerboard,
            Checkerboard::Dark
        );
    }

    /// Guards the macro's arm order: `fit`/`fill` would otherwise parse
    /// as a size, and a lone closure has to fall through to the fitted arm.
    #[test]
    fn the_macro_accepts_every_stage_form() {
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            let mut drawn = 0;

            crate::stage!(ctx, ui, |ui| {
                ui.label("implicitly fitted");
                drawn += 1;
            });
            crate::stage!(ctx, ui, fit, |ui| {
                ui.label("explicitly fitted");
                drawn += 1;
            });
            crate::stage!(ctx, ui, fill, |ui| {
                ui.label("filled");
                drawn += 1;
            });
            crate::stage!(ctx, ui, (120.0, 80.0), |ui| {
                ui.label("float pair");
                drawn += 1;
            });
            crate::stage!(ctx, ui, (120, 80), |ui| {
                ui.label("integer pair");
                drawn += 1;
            });
            crate::stage!(ctx, ui, 64, |ui| {
                ui.label("square");
                drawn += 1;
            });
            crate::stage!(ctx, ui, scroll, |ui| {
                ui.label("scrolling");
                drawn += 1;
            });
            ctx.stage(
                ui,
                Stage::Fixed(egui::vec2(120.0, 80.0)).scrollable(),
                |ui| {
                    ui.label("a scrolling stage of its own size");
                    drawn += 1;
                },
            );

            assert_eq!(drawn, 8, "every form ran its body");
        });
        // Stepped rather than run to quiescence: scroll area fades its bar in
        // over time and so keeps asking for frames, which `run` treats as a runaway UI.
        harness.run_steps(2);
    }

    /// A fixed stage states its box, and `.scrollable()` says
    /// the content may run past it — not that the box gives way.
    ///
    /// Taking the whole canvas instead reports the canvas as the stage's size,
    /// and leaves no room beneath it for the checkerboard —
    /// which is how a capture loses its bottom edge.
    #[test]
    fn a_fixed_scrolling_stage_keeps_to_its_own_box_rather_than_the_canvas() {
        let took = std::cell::Cell::new(0.0);
        let room = std::cell::Cell::new(0.0);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            room.set(ui.available_height());
            let before = ui.min_rect().height();
            ctx.stage(
                ui,
                Stage::Fixed(egui::vec2(120.0, 80.0)).scrollable(),
                |ui| {
                    for row in 0..200 {
                        ui.label(format!("Row {row}"));
                    }
                },
            );
            took.set(ui.min_rect().height() - before);
        });
        harness.run_steps(2);

        // The box and its padding, plus the badge above it — nowhere near the canvas it sits on.
        let box_and_padding = 80.0 + 2.0 * f32::from(PADDING);
        assert!(
            took.get() < room.get() && took.get() < box_and_padding * 2.0,
            "a 120×80 stage took {} of {} available",
            took.get(),
            room.get()
        );
    }

    /// The point of the scene taking its own `Ui`: a stage goes wherever a widget goes.
    ///
    /// Side by side only — the row never wraps, since egui breaks a row on a size
    /// the widget declares before it draws and a stage has none.
    /// [`matrix`](SceneCtx::matrix) is what reflows.
    #[test]
    fn stages_sit_side_by_side_in_a_horizontal_layout() {
        let corners = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            ui.horizontal_wrapped(|ui| {
                for width in [60.0, 60.0, 60.0] {
                    ctx.stage(ui, Stage::Fixed(egui::vec2(width, 40.0)), |ui| {
                        corners.borrow_mut().push(ui.min_rect().min);
                        ui.label("variant");
                    });
                }
            });
        });
        harness.run_steps(2);

        let corners = corners.borrow();
        let corners = &corners[..3];
        assert!(
            corners.windows(2).all(|pair| pair[0].y == pair[1].y),
            "three 60×40 stages fit across the harness, so none of them wrapped: {corners:?}"
        );
        assert!(
            corners.windows(2).all(|pair| pair[0].x < pair[1].x),
            "and they run left to right in the order the scene staged them: {corners:?}"
        );
    }

    /// The matrix takes as many columns as fit and no more,
    /// so a set too wide for the pane breaks onto further rows.
    #[test]
    fn a_matrix_takes_as_many_columns_as_the_pane_holds() {
        let corners = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            corners.borrow_mut().clear();
            // Each a third of the pane, so once the checkerboard padding is counted
            // at most two fit beside each other and four need more than one row.
            let third = ui.available_width() / 3.0;
            let sizes = [egui::vec2(third, 30.0); 4];
            ctx.matrix(ui, &sizes, |ui, at| {
                corners.borrow_mut().push((at, ui.min_rect().min));
                ui.label("cell");
            });
        });
        harness.run_steps(3);

        let corners = corners.borrow();
        let rows: Vec<f32> = corners.iter().map(|(_, at)| at.y).collect();
        assert!(
            rows.iter().any(|y| *y > rows[0]),
            "four thirds-of-a-pane stages cannot share one row: {corners:?}"
        );
        // Column alignment is the reason this is a grid rather than a wrapping row.
        let first_column: Vec<f32> = corners
            .iter()
            .filter(|(at, _)| at % 2 == 0)
            .map(|(_, corner)| corner.x)
            .collect();
        assert!(
            first_column.windows(2).all(|pair| pair[0] == pair[1]),
            "every cell starting a row shares the first column's x: {corners:?}"
        );
    }

    /// `padding(0)` takes the checkerboard margin away and leaves the content box alone:
    /// two stages of one size differ by exactly the margin between them.
    ///
    /// A difference rather than an absolute, since the height of either stage carries a badge
    /// and a frame besides the margin under test. Each sits in its own scope, so the spacing
    /// egui puts between two items lands in neither measurement.
    #[test]
    fn a_stage_can_be_told_to_keep_no_checkerboard_around_its_content() {
        let took = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            took.borrow_mut().clear();
            for spec in [
                StageSpec::from(Stage::Fixed(egui::vec2(80.0, 40.0))),
                Stage::Fixed(egui::vec2(80.0, 40.0)).padding(0),
            ] {
                let scope = ui.scope(|ui| {
                    ctx.stage(ui, spec, |ui| {
                        ui.label("content");
                    });
                });
                took.borrow_mut().push(scope.response.rect.height());
            }
        });
        harness.run_steps(2);

        let took = took.borrow();
        let (padded, bare) = (took[0], took[1]);
        assert!(
            (padded - bare - 2.0 * f32::from(PADDING)).abs() < 0.5,
            "the margin is all that differs: padded {padded}, bare {bare}"
        );
    }

    /// What a layout reserves for a stage is what the stage
    /// then takes: its width outright, and of its height
    /// all but the caption, which is the same either way.
    #[test]
    fn a_stage_takes_the_box_its_spec_says_it_will() {
        const CONTENT: egui::Vec2 = egui::vec2(200.0, 40.0);
        let fixed = Stage::Fixed(CONTENT);
        let specs = [
            StageSpec::from(Stage::Fit),
            Stage::Fit.padding(4),
            StageSpec::from(fixed),
            fixed.padding(12),
            fixed.scrollable(),
            fixed.scrollable().padding(7),
        ];
        let took = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            took.borrow_mut().clear();
            for spec in specs.into_iter().flat_map(|spec| [spec, spec.padding(0)]) {
                let scope = ui.scope(|ui| {
                    ctx.stage(ui, spec, |ui| {
                        ui.allocate_exact_size(CONTENT, egui::Sense::hover());
                    });
                });
                took.borrow_mut().push(scope.response.rect.size());
            }
        });
        harness.run_steps(2);

        let took = took.borrow();
        for (spec, sizes) in specs.iter().zip(took.chunks(2)) {
            let (padded, bare) = (sizes[0], sizes[1]);
            let said = spec.outer_size(CONTENT);
            assert!(
                (padded.x - said.x).abs() < 0.5,
                "{spec:?} said {} wide and took {}",
                said.x,
                padded.x
            );
            assert!(
                (padded.y - bare.y - (said.y - CONTENT.y)).abs() < 0.5,
                "{spec:?} said {} tall around {}: padded took {}, bare {}",
                said.y,
                CONTENT.y,
                padded.y,
                bare.y
            );
        }
    }

    /// Each block starts where the one before it ended,
    /// whatever their widths, and the one the row has
    /// no room for starts the next row, under the tallest
    /// before it.
    ///
    /// An item is handed to `add` whole: these
    /// hold a `String`, which nothing copies.
    #[test]
    fn a_flow_packs_blocks_by_their_own_widths_and_wraps_the_one_that_overruns() {
        const TALL: f32 = 90.0;
        let placed = std::cell::RefCell::new(Vec::new());
        let gap = std::cell::Cell::new(0.0);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            placed.borrow_mut().clear();
            gap.set(ui.spacing().item_spacing.x);
            let blocks = [
                ("narrow".to_owned(), 100.0, 20.0),
                ("wide".to_owned(), 300.0, TALL),
                ("full".to_owned(), ui.available_width(), 20.0),
                // egui asserts against a negative size,
                // which a careless width would be.
                ("none".to_owned(), -5.0, 20.0),
            ];
            ctx.flow(
                ui,
                blocks,
                |(_, width, _)| *width,
                |_, ui, (name, _, height)| {
                    placed.borrow_mut().push((name, ui.max_rect().min));
                    ui.allocate_exact_size(egui::vec2(10.0, height), egui::Sense::hover());
                },
            );
        });
        harness.run_steps(2);

        let placed = placed.borrow();
        let names: Vec<&str> = placed.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["narrow", "wide", "full", "none"],
            "in order, each once"
        );
        let (narrow, wide, full) = (placed[0].1, placed[1].1, placed[2].1);
        assert_eq!(narrow.y, wide.y, "two that fit share a row: {placed:?}");
        assert!(
            (wide.x - (narrow.x + 100.0 + gap.get())).abs() < 0.5,
            "the second starts a gap past the first's own 100 points, \
             though its content is narrower than that: {placed:?}"
        );
        assert!(
            (full.x - narrow.x).abs() < 0.5 && full.y >= narrow.y + TALL,
            "one as wide as the pane starts a row under the tallest of the last: {placed:?}"
        );
    }

    #[test]
    fn a_mask_leaves_the_padding_as_it_was_set() {
        assert_eq!(Stage::Fit.mask(Mask::Circle).padding, PADDING);
        assert_eq!(Stage::Fit.padding(8).mask(Mask::Circle).padding, 8);
        assert_eq!(Stage::Fit.mask(Mask::Circle).padding(8).padding, 8);
        assert_eq!(
            StageSpec::from(Stage::Fit).mask_opacity,
            1.0,
            "a mask covers wholly unless told otherwise"
        );
        let opacity = |asked: f32| {
            Stage::Fit
                .mask(Mask::Circle)
                .mask_opacity(asked)
                .mask_opacity
        };
        assert_eq!((opacity(7.0), opacity(-1.0)), (1.0, 0.0));
        assert_eq!(
            opacity(f32::NAN),
            1.0,
            "what is no number covers wholly, rather than reach egui's painter"
        );
    }

    const FACE: egui::Color32 = egui::Color32::from_rgb(255, 0, 0);
    const FACE_SIDE: f32 = 100.0;
    /// What the stage under test sits on,
    /// as a scene's canvas is filled behind its stages.
    const CANVAS: egui::Color32 = egui::Color32::from_rgb(0, 0, 255);

    /// `add` on a frame filled with [`CANVAS`], rendered.
    fn on_canvas(add: impl Fn(&mut SceneCtx<'_>, &mut egui::Ui)) -> image::RgbaImage {
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            egui::Frame::new()
                .fill(CANVAS)
                .show(ui, |ui| add(&mut ctx, ui));
        });
        harness.run_steps(2);
        harness.render().expect("the stage renders")
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a point inside the harness's canvas"
    )]
    fn pixel(image: &image::RgbaImage, at: egui::Pos2) -> [u8; 4] {
        image.get_pixel(at.x as u32, at.y as u32).0
    }

    /// A square of [`FACE`] staged at `spec`
    /// as egui content, or as a texture of the scene's.
    ///
    /// Its pixels at its top-left corner, 5 points outside
    /// its inscribed circle and 5 inside it along the diagonal,
    /// and at its centre.
    fn face_pixels(spec: StageSpec, as_texture: bool) -> [[u8; 4]; 4] {
        let drawn = std::cell::Cell::new(egui::Rect::NOTHING);
        let image = on_canvas(|ctx, ui| {
            if as_texture {
                let id = egui::Id::unique("face-texture");
                // Loaded outside `data_mut`: both take the context's lock.
                let kept = ui.data(|data| data.get_temp::<egui::TextureHandle>(id));
                let texture = kept.unwrap_or_else(|| {
                    let image = egui::ColorImage::filled([4, 4], FACE);
                    let options = egui::TextureOptions::NEAREST;
                    let loaded = ui.ctx().load_texture("face", image, options);
                    ui.data_mut(|data| data.insert_temp(id, loaded.clone()));
                    loaded
                });
                let shown = ctx
                    .texture_stage(ui, spec, StageTexture::new(texture.id(), [100_u32, 100]))
                    .expect("an open stage");
                drawn.set(shown.response.rect);
            } else {
                ctx.stage(ui, spec, |ui| {
                    let side = egui::Vec2::splat(FACE_SIDE);
                    let (rect, _) = ui.allocate_exact_size(side, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, FACE);
                    drawn.set(rect);
                });
            }
        });
        let rect = drawn.get();
        let along = |from_centre: f32| {
            rect.center() + egui::Vec2::splat(std::f32::consts::FRAC_1_SQRT_2) * from_centre
        };
        let radius = FACE_SIDE / 2.0;
        [
            pixel(&image, rect.min + egui::vec2(3.0, 3.0)),
            pixel(&image, along(radius + 5.0)),
            pixel(&image, along(radius - 5.0)),
            pixel(&image, rect.center()),
        ]
    }

    /// Everything of a round face's box outside its circle shows
    /// the canvas, from the circle's edge to the corner,
    /// and everything inside it the face: whether egui drew
    /// the content or a texture did.
    #[test]
    fn a_circle_mask_covers_what_a_stage_shows_outside_its_circle() {
        let (face, canvas) = (FACE.to_array(), CANVAS.to_array());
        for as_texture in [false, true] {
            let fixed = Stage::Fixed(egui::Vec2::splat(FACE_SIDE));
            let spec = if as_texture { Stage::Fit } else { fixed };

            let unmasked = face_pixels(spec.padding(0), as_texture);
            assert_eq!(unmasked, [face; 4], "unmasked: {as_texture}");

            let masked = spec.mask(Mask::Circle).padding(0);
            let [corner, outside, inside, middle] = face_pixels(masked, as_texture);
            assert_eq!(
                (corner, outside),
                (canvas, canvas),
                "covered from the circle out: {as_texture}"
            );
            assert_eq!(
                (inside, middle),
                (face, face),
                "shown up to the circle: {as_texture}"
            );

            // Half of the canvas's blue over the face's red.
            let [corner, outside, ..] = face_pixels(masked.mask_opacity(0.5), as_texture);
            for half in [corner, outside] {
                let off = |channel: usize, from: u8| half[channel].abs_diff(from) > 4;
                assert!(
                    !off(0, 128) && !off(1, 0) && !off(2, 128),
                    "half covered: {half:?} ({as_texture})"
                );
            }
        }
    }

    /// Padding around a masked stage is covered with its corners,
    /// so the checkerboard shows inside the circle alone.
    #[test]
    fn a_circle_mask_covers_the_padding_around_it_too() {
        let spec = Stage::Fixed(egui::Vec2::splat(FACE_SIDE)).mask(Mask::Circle);
        let drawn = std::cell::Cell::new(egui::Rect::NOTHING);
        let image = on_canvas(|ctx, ui| ctx.stage(ui, spec, |ui| drawn.set(ui.max_rect())));
        let content = drawn.get();
        let half = f32::from(PADDING) / 2.0;
        // Where the circle touches the content's edge the padding is nearest to it.
        let beside_the_circle = egui::pos2(content.center().x, content.top() - half);
        for in_the_padding in [content.min - egui::Vec2::splat(half), beside_the_circle] {
            assert_eq!(
                pixel(&image, in_the_padding),
                CANVAS.to_array(),
                "the padding at {in_the_padding:?} is the canvas's colour, not the checkerboard's"
            );
        }
        assert_ne!(
            pixel(&image, content.center()),
            CANVAS.to_array(),
            "the checkerboard shows in the circle"
        );
    }

    /// A hint gallery draws where an image should be is no content to mask:
    /// under a circle it would shrink to one as wide as its line is tall.
    #[test]
    fn a_masked_stage_with_nothing_to_show_keeps_its_hint_whole() {
        let drawn = std::cell::Cell::new(egui::Rect::NOTHING);
        let image = on_canvas(|ctx, ui| {
            let nothing =
                StageTexture::new(egui::TextureId::User(0), [300_u32, 300]).showing([300_u32, 0]);
            let shown = ctx
                .texture_stage(ui, Stage::Fit.mask(Mask::Circle), nothing)
                .expect("an open stage");
            drawn.set(shown.response.rect);
        });
        let hint = drawn.get();
        let in_the_padding = hint.left_center() - egui::vec2(f32::from(PADDING) / 2.0, 0.0);
        assert_ne!(
            pixel(&image, in_the_padding),
            CANVAS.to_array(),
            "the checkerboard is left around the hint"
        );
    }

    /// The pointer on a masked image is told by the circle that was painted,
    /// which is the stage's content's and not the image's where the two differ.
    #[test]
    fn a_masked_image_takes_the_pointer_in_the_circle_its_stage_paints() {
        // A 100-point image in the top-left of a 200-point masked box:
        // the painted circle is the box's, 100 points round its centre.
        let pressed_at = |offset: egui::Vec2| {
            let image = std::cell::Cell::new(egui::Rect::NOTHING);
            let seen = std::cell::RefCell::new(Vec::new());
            let mut harness = egui_kittest::Harness::new_ui(|ui| {
                let mut knobs = Vec::new();
                let mut ctx = SceneCtx::new(&mut knobs, None, None);
                let texture =
                    StageTexture::new(egui::TextureId::User(0), [100_u32, 100]).interactive();
                let stage = Stage::Fixed(egui::Vec2::splat(200.0)).mask(Mask::Circle);
                let shown = ctx
                    .texture_stage(ui, stage, texture)
                    .expect("an open stage");
                image.set(shown.response.rect);
                seen.borrow_mut().extend(shown.pointers);
            });
            harness.step();
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: image.get().min + offset,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
            drop(harness);
            seen.into_inner()
        };

        let near_the_box_centre = pressed_at(egui::vec2(90.0, 90.0));
        assert!(
            matches!(near_the_box_centre[..], [crate::Pointer::Down { .. }]),
            "outside the image's own circle, inside the one painted: {near_the_box_centre:?}"
        );
        let at_the_box_corner = pressed_at(egui::vec2(5.0, 5.0));
        assert!(
            at_the_box_corner.is_empty(),
            "under the mask: {at_the_box_corner:?}"
        );
    }

    #[test]
    fn a_press_on_an_image_is_still_held_once_a_widget_turns_up_above() {
        let image = std::cell::Cell::new(egui::Rect::NOTHING);
        let above = std::cell::Cell::new(false);
        let seen = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            if above.get() {
                ui.label("pressed");
            }
            let texture = StageTexture::new(egui::TextureId::User(0), [100_u32, 100]).interactive();
            let shown = ctx
                .texture_stage(ui, Stage::Fit, texture)
                .expect("an open stage");
            image.set(shown.response.rect);
            seen.borrow_mut().extend(shown.pointers);
        });
        harness.step();
        let pos = image.get().center();
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
            above.set(true);
            harness.step();
        }
        let seen = seen.borrow();
        assert!(
            matches!(
                seen[..],
                [crate::Pointer::Down { .. }, crate::Pointer::Up { .. }]
            ),
            "{seen:?}"
        );
    }

    /// A stage told to show nothing says so, rather than drawing a sliver that reads as gallery
    /// having lost the texture. Nothing is reported as pointed at either, there being no image.
    #[test]
    fn a_texture_with_nothing_to_show_says_so_instead_of_drawing_a_sliver() {
        use egui_kittest::kittest::Queryable as _;

        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            let shown = ctx.texture_stage(
                ui,
                Stage::Fit,
                StageTexture::new(egui::TextureId::User(0), [300_u32, 300])
                    .showing([300_u32, 0])
                    .interactive(),
            );
            assert!(
                shown.is_some_and(|shown| shown.pointers.is_empty()),
                "and nothing is reported as pointed at, there being no image to point at"
            );
        });
        harness.run_steps(2);

        let said = harness
            .query_all_by_label_contains("nothing to show")
            .count();
        assert_eq!(said, 1, "the empty measurement is named, not drawn");
    }

    /// A matrix of one size in a pane that fits them all takes one row,
    /// so the column count is measured rather than fixed.
    #[test]
    fn a_matrix_that_fits_across_the_pane_stays_on_one_row() {
        let rows = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            rows.borrow_mut().clear();
            let sizes = [egui::vec2(40.0, 30.0); 3];
            ctx.matrix(ui, &sizes, |ui, _| {
                rows.borrow_mut().push(ui.min_rect().min.y);
                ui.label("cell");
            });
        });
        harness.run_steps(3);

        let rows = rows.borrow();
        assert!(
            rows.windows(2).all(|pair| pair[0] == pair[1]),
            "three 40-wide stages fit across the pane together: {rows:?}"
        );
    }

    /// `matrix` stages through `matrix_with`, so the column arithmetic is one copy, not two.
    #[test]
    fn a_caller_staged_matrix_lays_out_as_the_staged_one_does() {
        /// Where each cell's content starts, over sizes uneven enough to catch a mismeasured column.
        fn corners(caller_stages: bool) -> Vec<egui::Pos2> {
            let corners = std::cell::RefCell::new(Vec::new());
            let mut harness = egui_kittest::Harness::new_ui(|ui| {
                let mut knobs = Vec::new();
                let mut ctx = SceneCtx::new(&mut knobs, None, None);
                corners.borrow_mut().clear();
                let sizes = [
                    egui::vec2(70.0, 30.0),
                    egui::vec2(110.0, 30.0),
                    egui::vec2(90.0, 30.0),
                    egui::vec2(70.0, 40.0),
                ];
                if caller_stages {
                    ctx.matrix_with(ui, &sizes, |ctx, ui, at| {
                        ctx.stage(ui, sizes[at], |ui| {
                            corners.borrow_mut().push(ui.min_rect().min);
                            ui.label("cell");
                        });
                    });
                } else {
                    ctx.matrix(ui, &sizes, |ui, _| {
                        corners.borrow_mut().push(ui.min_rect().min);
                        ui.label("cell");
                    });
                }
            });
            harness.run_steps(3);
            corners.borrow().clone()
        }

        let staged = corners(false);
        let by_caller = corners(true);
        assert_eq!(staged.len(), 4, "every cell drew: {staged:?}");
        assert_eq!(
            staged, by_caller,
            "staging for the caller puts the cells where staging by hand does"
        );
    }

    /// What `matrix` cannot host: its callback holds the only borrow of the context,
    /// so a cell can reach nothing else on it.
    #[test]
    fn a_matrix_cell_can_stage_through_a_method_of_the_host_s_own() {
        /// Stands in for the staging methods a host adds over `SceneCtx` from outside.
        trait Captioned {
            fn captioned(&mut self, ui: &mut egui::Ui, size: egui::Vec2, caption: &str);
        }
        impl Captioned for SceneCtx<'_> {
            fn captioned(&mut self, ui: &mut egui::Ui, size: egui::Vec2, caption: &str) {
                self.stage(ui, size, |ui| {
                    ui.label(caption);
                });
            }
        }

        let order = std::cell::RefCell::new(Vec::new());
        let staged = std::cell::Cell::new(0);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            order.borrow_mut().clear();
            let sizes = [egui::vec2(60.0, 30.0); 5];
            ctx.matrix_with(ui, &sizes, |ctx, ui, at| {
                order.borrow_mut().push(at);
                ctx.captioned(ui, sizes[at], "cell");
            });
            staged.set(ctx.stages);
        });
        harness.run_steps(2);

        assert_eq!(
            order.borrow().as_slice(),
            [0, 1, 2, 3, 4].as_slice(),
            "cells run in the order given"
        );
        assert_eq!(
            staged.get(),
            5,
            "and each claimed one stage, so the call sites after them keep their own targets"
        );
    }

    /// A fitted stage has no size until its content draws, so a horizontal layout could reasonably
    /// hand it the whole remaining width and leave every stage on a line of its own.
    #[test]
    fn a_fitted_stage_claims_only_its_content_in_a_horizontal_layout() {
        let corners = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            ui.horizontal_wrapped(|ui| {
                for _ in 0..3 {
                    ctx.stage(ui, Stage::Fit, |ui| {
                        corners.borrow_mut().push(ui.min_rect().min);
                        ui.label("fitted");
                    });
                }
            });
        });
        harness.run_steps(2);

        let corners = corners.borrow();
        let corners = &corners[..3];
        assert!(
            corners.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a fitted stage takes its content's width, not the row's: {corners:?}"
        );
    }

    /// The canvas a scene draws on is itself a scroll area, so a scrolling stage that grew to its
    /// content would scroll the canvas too and leave the viewer two bars around one list.
    #[test]
    fn a_scrolling_stage_keeps_to_the_canvas_instead_of_growing_to_its_content() {
        // Cells, because the closure holds its captures for as long as the harness lives.
        let room = std::cell::Cell::new(0.0);
        let took = std::cell::Cell::new(0.0);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            egui::ScrollArea::both().show(ui, |ui| {
                let mut knobs = Vec::new();
                let mut ctx = SceneCtx::new(&mut knobs, None, None);
                room.set(ui.available_height());
                let before = ui.min_rect().height();
                ctx.stage(ui, Stage::Fill.scrollable(), |ui| {
                    for row in 0..200 {
                        ui.label(format!("Row {row}"));
                    }
                });
                took.set(ui.min_rect().height() - before);
            });
        });
        harness.run_steps(2);

        assert!(
            took.get() <= room.get(),
            "200 rows tower over the canvas, yet the stage took {} of {}",
            took.get(),
            room.get()
        );
    }

    #[test]
    fn scrolling_stages_in_one_scene_scroll_apart() {
        use egui_kittest::kittest::Queryable as _;

        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let mut knobs = Vec::new();
            let mut ctx = SceneCtx::new(&mut knobs, None, None);
            for list in ["first", "second"] {
                let stage = Stage::Fixed(egui::vec2(200.0, 80.0)).scrollable();
                ctx.stage(ui, stage, |ui| {
                    for row in 0..40 {
                        ui.label(format!("{list} {row}"));
                    }
                });
            }
        });
        harness.run_steps(2);
        let top = |harness: &egui_kittest::Harness<'_>, row| harness.get_by_label(row).rect().top();
        let (first, second) = (top(&harness, "first 0"), top(&harness, "second 0"));

        harness.get_by_label("first 1").hover();
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(10);
        assert!(
            top(&harness, "first 0") < first,
            "the one under the pointer scrolls"
        );
        assert_eq!(top(&harness, "second 0"), second, "the other stays");
    }
}
