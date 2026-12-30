//! Compose Multiplatform composables on a stage:
//! see [`SceneCtx::compose_stage`](crate::SceneCtx::compose_stage).

mod copies;
mod gradle;
mod keys;
pub(crate) mod mark;
mod nodes;
#[cfg(not(target_vendor = "apple"))]
mod queue;
mod runtimes;
#[cfg(test)]
mod tests;
mod vm;
mod vulkan;
mod watchdog;
mod wire;

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    thread::JoinHandle,
    time::Duration,
};

use eframe::egui_wgpu::{RenderState, WgpuSetup, WgpuSetupExisting};
use egui::emath::GuiRounding as _;
use keys::Leaving;
pub(crate) use mark::{Asked, Offers};
pub(crate) use vm::{Catalog, redraw};
pub use wire::Value;
use wire::{Arg, Canvas, Cursor, Event, Failure, Focus, Framebuffer, Image, Layout, Moment};
use wire::{Node, Pointed, Reply, Request, Size, Spot, Target, Turn};

use crate::{GlLoader, Mask, Pointer, SceneRevision};
use crate::{context::ScenePanic, crash, live, offscreen, offscreen::GlDeps, pass::WgpuDeps};

/// What a scene calls a composable with, by parameter:
/// see [`args!`](macro@crate::args).
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Args(Vec<Arg>);

impl Args {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Give the parameter called `name` this `value`.
    #[must_use]
    pub fn with(self, name: &str, value: impl IntoKotlin) -> Self {
        self.and(name, value.into_kotlin())
    }

    /// Leave the callback called `name` to its own default,
    /// where the scene would otherwise be told of its calls:
    /// for a component that looks different without one.
    ///
    /// ```ignore
    /// args! { title: "Read only" }.without("onDelete")
    /// ```
    #[must_use]
    pub fn without(self, name: &str) -> Self {
        self.and(name, Value::Default)
    }

    fn and(mut self, name: &str, value: Value) -> Self {
        // As `stringify!` spells a parameter
        // named for one of Rust's keywords.
        let name = name.trim_start_matches("r#").to_owned();
        self.0.push(Arg { name, value });
        self
    }
}

/// What to call a composable with, by the names of its parameters.
/// Those with a default can be left out, and callbacks always are.
///
/// ```ignore
/// ctx.compose_stage(ui, Stage::Fit, "primary-button", args! { label: "Save", enabled: on.get() });
/// ```
#[macro_export]
macro_rules! args {
    ($($name:ident: $value:expr),* $(,)?) => {
        $crate::kotlin::Args::new()$(.with(stringify!($name), $value))*
    };
}

/// A value a composable takes, of a type
/// that the table in `docs/kotlin.md` lists.
pub trait IntoKotlin {
    fn into_kotlin(self) -> Value;
}

/// What a composable's callback is called with:
/// `()`, one value of a type that the table
/// in `docs/kotlin.md` lists, or a pair of such values.
///
/// Text comes as a `String`, never a `&str`.
pub trait FromKotlin: Sized {
    /// `None` when they are of other types.
    fn from_kotlin(values: &[Value]) -> Option<Self>;
}

macro_rules! same_in_kotlin {
    ($($rust:ty => $value:ident),* $(,)?) => {$(
        impl IntoKotlin for $rust {
            fn into_kotlin(self) -> Value {
                Value::$value(self)
            }
        }

        impl FromKotlin for $rust {
            fn from_kotlin(values: &[Value]) -> Option<Self> {
                match values {
                    [Value::$value(value)] => Some(value.clone()),
                    _ => None,
                }
            }
        }
    )*};
}

same_in_kotlin! {
    bool => Flag,
    i32 => Whole,
    i64 => Wide,
    f32 => Real,
    f64 => Precise,
    String => Text,
}

impl IntoKotlin for &str {
    fn into_kotlin(self) -> Value {
        Value::Text(self.to_owned())
    }
}

impl IntoKotlin for egui::Color32 {
    fn into_kotlin(self) -> Value {
        let [r, g, b, a] = self.to_srgba_unmultiplied();
        Value::Colour(u32::from_be_bytes([a, r, g, b]))
    }
}

impl FromKotlin for egui::Color32 {
    fn from_kotlin(values: &[Value]) -> Option<Self> {
        let [Value::Colour(argb)] = values else {
            return None;
        };
        let [a, r, g, b] = argb.to_be_bytes();
        Some(Self::from_rgba_unmultiplied(r, g, b, a))
    }
}

impl FromKotlin for () {
    fn from_kotlin(values: &[Value]) -> Option<Self> {
        values.is_empty().then_some(())
    }
}

impl<A: FromKotlin, B: FromKotlin> FromKotlin for (A, B) {
    fn from_kotlin(values: &[Value]) -> Option<Self> {
        let [first, second] = values else {
            return None;
        };
        let one = std::slice::from_ref;
        Some((A::from_kotlin(one(first))?, B::from_kotlin(one(second))?))
    }
}

/// A composable on a stage, and the callbacks it called this frame.
#[derive(Default)]
pub struct Composed {
    /// The image it was drawn into; `None` while its stage
    /// is folded, it failed, or it came to no size.
    pub response: Option<egui::Response>,
    embed: String,
    /// The callbacks it has;
    /// `None` while its stage is folded or it failed.
    callbacks: Option<Vec<String>>,
    events: Vec<Event>,
}

impl Composed {
    /// What the callback for the parameter `name`
    /// was last called with this frame, if it was.
    ///
    /// # Panics
    /// When the composable has no such callback,
    /// or calls it with something other than a `T`.
    #[must_use]
    #[track_caller]
    pub fn event<T: FromKotlin>(&self, name: &str) -> Option<T> {
        self.events(name).pop()
    }

    /// [`event`](Self::event), of each call this frame, in order.
    ///
    /// # Panics
    /// As [`event`](Self::event).
    #[must_use]
    #[track_caller]
    pub fn events<T: FromKotlin>(&self, name: &str) -> Vec<T> {
        if let Some(callbacks) = &self.callbacks
            && !callbacks.iter().any(|callback| callback == name)
        {
            let embed = &self.embed;
            match callbacks.as_slice() {
                [] => panic!("`{embed}` has no callback a scene can hear"),
                has => panic!(
                    "`{embed}` has no callback `{name}` a scene can hear; it has `{}`",
                    has.join("`, `")
                ),
            }
        }
        let mut called = Vec::new();
        for event in self.events.iter().filter(|event| event.name == name) {
            called.push(T::from_kotlin(&event.values).unwrap_or_else(|| {
                panic!(
                    "`{name}` of `{}` was called with `{}`, not `{}`",
                    self.embed,
                    in_rust(&event.values),
                    std::any::type_name::<T>(),
                )
            }));
        }
        called
    }

    /// Whether the callback for the parameter `name`,
    /// which takes nothing, was called this frame.
    ///
    /// # Panics
    /// As [`event`](Self::event).
    #[must_use]
    #[track_caller]
    pub fn called(&self, name: &str) -> bool {
        self.event::<()>(name).is_some()
    }
}

/// The type that a [`FromKotlin`] reads `values` as.
fn in_rust(values: &[Value]) -> String {
    let types: Vec<_> = values
        .iter()
        .map(|value| match value {
            Value::Flag(_) => "bool",
            Value::Whole(_) => "i32",
            Value::Wide(_) => "i64",
            Value::Real(_) => "f32",
            Value::Precise(_) => "f64",
            Value::Text(_) => "String",
            Value::Colour(_) => "Color32",
            Value::Default => unreachable!("no callback is told of a default"),
        })
        .collect();
    match types.as_slice() {
        [one] => (*one).to_owned(),
        types => format!("({})", types.join(", ")),
    }
}

/// Kotlin, as a stage reaches it.
///
/// Lent to a scene as GL is: the JVM is in a static,
/// and the scenes dylib's own copy of that is empty.
pub(crate) trait Host: Sync {
    /// Send `request`;
    /// `memory` is what one for [`Target::Memory`] paints into.
    ///
    /// # Errors
    /// With what a composable threw, or why there is no Kotlin to ask.
    fn ask(&self, request: &Request, memory: Option<&mut [u8]>) -> Result<Reply, Failure>;

    /// A number for a new stage.
    fn open(&self) -> u32;

    /// The number Skia has for what gallery is `drawing` with;
    /// `None` when it has to draw on the CPU.
    fn skia(&self, drawing: Option<Drawing<'_>>) -> Option<u32>;
}

/// What gallery draws with, for Skia to draw with too:
/// the current GL context, by its loader, or wgpu's device.
#[derive(Clone, Copy)]
pub(crate) enum Drawing<'a> {
    Gl(&'a GlLoader),
    Wgpu(&'a RenderState),
}

/// The scene's own targets, whichever renderer has them.
pub(crate) enum Targets<'a, 'scene> {
    Gl(&'a mut GlDeps<'scene>),
    Wgpu(&'a mut WgpuDeps<'scene>),
}

impl Targets<'_, '_> {
    fn drawing(&self) -> Drawing<'_> {
        match self {
            Self::Gl(gl) => Drawing::Gl(&gl.loader),
            Self::Wgpu(wgpu) => Drawing::Wgpu(&wgpu.state),
        }
    }
}

/// What a scene needs to draw composables:
/// Kotlin, and the stages it keeps from frame to frame.
pub(crate) struct Stages {
    host: &'static dyn Host,
    /// By the order the scene makes its calls in.
    kept: HashMap<usize, ComposeStage>,
    /// Whether anyone is there to press a button.
    in_window: bool,
}

/// A scene's stages, none drawn yet;
/// `None` for a catalog with no `[kotlin]` table.
pub(crate) fn stages(in_window: bool) -> Option<Stages> {
    let host = vm::CATALOG.get()?;
    if in_window {
        _ = host.in_window.set(());
    }
    let kept = HashMap::new();
    Some(Stages {
        host,
        kept,
        in_window,
    })
}

/// What `setup` asks for, opened so that Skia
/// can use it too; `None` for a catalog with
/// no `[kotlin]` table, or where that can't be done.
pub(crate) fn shared_with_skia(setup: &WgpuSetup) -> Option<WgpuSetupExisting> {
    vm::CATALOG.get()?;
    vulkan::open_locked(setup).map_err(not_shared).ok()
}

/// Have Compose say `why` Skia can't use
/// what wgpu was opened with after all.
pub(crate) fn not_shared(why: String) {
    if let Some(catalog) = vm::CATALOG.get() {
        _ = catalog.unshared.set(why);
    }
}

/// Start Kotlin on a thread, ahead of the first composable
/// of `window`, which would freeze it for as long as that takes.
pub(crate) fn warm_up(window: &crash::Child) -> Option<JoinHandle<()>> {
    let catalog = vm::CATALOG.get()?;
    window.start_kotlin(|| {
        if let Err(Failure { message, .. }) = catalog.ask(&Request::WarmUp, None) {
            anstream::eprintln!("gallery: start Kotlin in the background: {message}");
        }
    })
}

/// End the process and any build of its, and run nothing else
/// on the way: `exit` would wait for a composable that is stuck,
/// and clean up under a JVM that is still starting.
pub(crate) fn end(code: i32) -> ! {
    crate::watch::stop_all();
    // SAFETY: it only ends the process.
    unsafe { libc::_exit(code) }
}

/// The mark over a window's scenes panel that its catalog has Kotlin,
/// and what it was asked for, of what it `offers`.
pub(crate) fn mark(
    ui: &mut egui::Ui,
    over: egui::Rect,
    icons: &crate::svg::Icons,
    offers: Offers,
) -> Option<Asked> {
    let catalog = vm::CATALOG.get()?;
    mark::render_mark(ui, over, icons, offers, || catalog.about())
}

/// Draw the last build of the catalog's module from now on;
/// whether it is a new one, for which every [`Stages`] is to be dropped.
pub(crate) fn swap(hot: &crate::watch::Rebuilds) -> bool {
    vm::CATALOG.get().is_some_and(|catalog| catalog.swap(hot))
}

/// Take up the `[kotlin]` of a catalog's `gallery.toml`,
/// if it has one.
///
/// # Errors
/// As [`runtimes::resolved`] and [`vm::open`].
pub(crate) fn open(config: &gallery_build::Config) -> Result<Option<&'static Catalog>, String> {
    let Some(kotlin) = declared(config)? else {
        return Ok(None);
    };
    let profile = crate::hot::profile_dir().map_err(|e| e.to_string())?;
    let mut module = DefaultHasher::new();
    (&kotlin.project, &kotlin.module).hash(&mut module);
    // Beside the profiles, as Gradle's build is the same for each,
    // and one for each module, as a workspace can have several catalogs.
    let dir = profile
        .with_file_name("gallery-kotlin")
        .join(format!("{:016x}", module.finish()));
    vm::open(kotlin, dir).map(Some)
}

/// Whether [`open`] would take `config`, without opening it:
/// a running window's stages would start on a module it hasn't built.
///
/// # Errors
/// As [`open`].
pub(crate) fn check(config: &gallery_build::Config) -> Result<(), String> {
    match declared(config)? {
        Some(kotlin) => vm::Runtimes::of(&kotlin).map(drop),
        None => Ok(()),
    }
}

fn declared(config: &gallery_build::Config) -> Result<Option<gallery_build::Kotlin>, String> {
    let dir = config.path.parent().expect("a file is in a directory");
    let kotlin = config.kotlin.clone();
    let kotlin = kotlin.map(|kotlin| runtimes::resolved(kotlin, dir));
    kotlin
        .transpose()
        .map_err(|e| format!("`{}`: {e}", config.path))
}

/// A composable's stage: its composition in Kotlin,
/// and what it was last painted into here.
struct ComposeStage {
    id: u32,
    host: &'static dyn Host,
    /// A play that starts over changes the egui id,
    /// and so gets a new stage.
    of: (egui::Id, String),
    /// Its pixels, when Skia draws on the CPU.
    pixels: Option<egui::TextureHandle>,
    /// What it failed with, and what was [`asked`]
    /// of it then: it is not asked the same again.
    failed: Option<((SceneRevision, String), Failure)>,
    /// Whether it last came to no size,
    /// and so to a hint that says so.
    empty: bool,
    /// Where it was last told the pointer is,
    /// if over it or held by it.
    pointed: Option<Spot>,
    nodes: Vec<Node>,
    /// What has the keys on it, as Compose last said.
    focus: Focus,
    /// Where Compose takes them to be: it is told
    /// when egui has them anywhere else.
    /// Not `focus` for one that asks for them again
    /// each time it is told that they are elsewhere.
    told: Focus,
    /// Whether it asked for them in the last frame,
    /// not having them.
    asked: bool,
}

impl Drop for ComposeStage {
    fn drop(&mut self) {
        // Kotlin has forgotten it either way.
        let _ = self.host.ask(&Request::Forget(self.id), None);
    }
}

pub(crate) struct Call<'a> {
    /// Its place among the scene's,
    /// by which it keeps its stage and its texture.
    pub at: usize,
    pub embed: &'a str,
    pub args: Args,
    /// Whether its stage takes its size from it.
    pub fit: bool,
    pub mask: Mask,
    pub revision: SceneRevision,
}

impl Stages {
    /// Whether the stage at `at` last showed words
    /// of gallery's in place of its composable.
    pub(crate) fn in_words(&self, at: usize) -> bool {
        let stage = self.kept.get(&at);
        stage.is_some_and(|stage| stage.failed.is_some() || stage.empty)
    }

    /// Say why the stage at `at` shows no composable.
    pub(crate) fn tell(&mut self, ui: &mut egui::Ui, at: usize, failure: &ScenePanic) {
        ui.colored_label(ui.visuals().error_fg_color, failure.to_string());
        if !self.in_window {
            return;
        }
        ui.horizontal(|ui| {
            let button = |ui: &mut egui::Ui, label| {
                let button = ui.button(label);
                button.on_hover_cursor(egui::CursorIcon::PointingHand)
            };
            if button(ui, "Retry").clicked() {
                self.kept.remove(&at);
                ui.ctx().request_repaint();
            }
            if button(ui, "Copy").clicked() {
                let failed = self.kept.get(&at).and_then(|stage| stage.failed.as_ref());
                let stack = failed.and_then(|(_, failure)| failure.stack.as_deref());
                let stack = stack.map(|stack| format!("\n\n{stack}"));
                ui.copy_text(format!("{failure}{}", stack.unwrap_or_default()));
            }
        });
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        targets: Option<Targets<'_, '_>>,
        call: Call<'_>,
    ) -> Result<Composed, ScenePanic> {
        let of = (
            ui.scope_id().with(("gallery-compose", call.at)),
            call.embed.to_owned(),
        );
        // Taken once a frame: the image then takes
        // its room, and a second look would find less.
        let moment = moment(ui, &call);
        let kept = self.kept.remove(&call.at).filter(|stage| {
            let failed = stage.failed.as_ref();
            stage.of == of && failed.is_none_or(|(then, _)| *then == asked(&call, &moment))
        });
        let mut stage = kept.unwrap_or_else(|| ComposeStage {
            id: self.host.open(),
            host: self.host,
            of,
            pixels: None,
            failed: None,
            empty: false,
            pointed: None,
            nodes: Vec::new(),
            focus: Focus::Elsewhere,
            told: Focus::Elsewhere,
            asked: false,
        });
        let shown = match &stage.failed {
            Some((_, failure)) => Err(failure.clone()),
            None => stage.show(ui, targets, &call, &moment),
        };
        if let Err(failure) = &shown
            && stage.failed.is_none()
        {
            if let Some(stack) = &failure.stack {
                anstream::eprintln!("{stack}");
            }
            stage.failed = Some((asked(&call, &moment), failure.clone()));
        }
        self.kept.insert(call.at, stage);
        shown.map_err(ScenePanic::from)
    }
}

impl ComposeStage {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        targets: Option<Targets<'_, '_>>,
        call: &Call<'_>,
        moment: &Moment,
    ) -> Result<Composed, Failure> {
        let composed = |response, callbacks, events| Composed {
            response,
            embed: call.embed.to_owned(),
            callbacks: Some(callbacks),
            events,
        };
        if !call.fit {
            drawable(ui, call, moment.room)?;
        }
        let mut layout = self.compose(ui.ctx(), moment.clone())?;
        let size = layout.size;
        drawable(ui, call, size)?;
        self.empty = size.width == 0 || size.height == 0;
        if self.empty {
            let Size { width, height } = size;
            let nothing = format!(
                "`{}` came to {width}×{height}: give its stage a size",
                call.embed
            );
            ui.colored_label(egui::Color32::YELLOW, nothing);
            wake(ui, &layout);
            return Ok(composed(None, layout.callbacks, layout.events));
        }
        let scale = ui.pixels_per_point();
        #[expect(clippy::cast_precision_loss, reason = "a texture's side")]
        let points = egui::vec2(size.width as f32, size.height as f32) / scale;
        let (rect, _) = ui.allocate_exact_size(points, egui::Sense::hover());
        // Under the stage's own id. egui's would change
        // with the number of widgets before it, and a pointer
        // at rest on the image then counts as gone for a frame.
        //
        // It takes no focus: what is on it does.
        let sense = egui::Sense::CLICK | egui::Sense::DRAG;
        let mut response = ui.interact(rect, self.of.0, sense);
        response.set_intrinsic_size(points);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), call.embed)
        });
        // Its corner alone, or it comes out a pixel wider
        // or narrower than what was drawn for it.
        let rect = egui::Rect::from_min_size(rect.min.round_to_pixels(scale), points);

        let mut events = std::mem::take(&mut layout.events);
        let mut stale = layout.stale;
        let pointers = pointers(ui, &response, rect, size, call.mask, &mut self.pointed);
        // egui takes the keys off a node for a click
        // of any button, as that is on the image.
        let clicked = response.contains_pointer() && ui.input(|input| input.pointer.any_click());
        let pressed = clicked
            || pointers
                .iter()
                .any(|at| matches!(at, Pointed::Down(_) | Pointed::Up(_)));
        let left = self.leave_to_press(ui, &response);
        self.keep_for_escape(ui);
        let had = self.focused(ui);
        let keys = match had {
            Focus::Elsewhere => Vec::new(),
            Focus::On(_) | Focus::Whole => keys::typed(ui),
        };
        // It may have moved them on since it asked.
        let kept = self.asked && had != Focus::Elsewhere && had == self.focus;
        let confirmed = (kept && layout.focus != Focus::Elsewhere).then_some(layout.focus);
        let given = confirmed.or((left || had != self.told).then_some(had));
        if given.is_some() || !pointers.is_empty() || !keys.is_empty() {
            let moment = Moment {
                focus: given,
                pointers,
                keys,
                ..moment.clone()
            };
            layout = self.compose(ui.ctx(), moment)?;
            events.append(&mut layout.events);
            stale |= layout.stale;
            if layout.scrolled {
                offscreen::take_scroll(ui);
            }
            if layout.size != size {
                ui.ctx().request_repaint();
            }
        }
        wake(ui, &layout);
        keys::take(ui, &layout.taken);
        let has = layout.focus;
        // By itself it takes them from no widget of egui's:
        // a menu that closes gives them back to its button.
        let is_eguis = had == Focus::Elsewhere && ui.memory(|memory| memory.focused().is_some());
        let moves = has != self.focus;
        let follows = match given {
            Some(Focus::Elsewhere) => false,
            Some(Focus::On(_) | Focus::Whole) => true,
            None => moves && !is_eguis,
        };
        let moved = ui.is_enabled() && (pressed || follows);
        if given == Some(Focus::Elsewhere) && !moved {
            self.told = Focus::Elsewhere;
        } else if moved || moves {
            self.told = has;
        }
        // One that asked for the keys is told in the next frame
        // if it has them: a menu it opens takes them only then.
        // Refused, it can still get them there, by a Tab that lands on it.
        self.asked = moves && has != Focus::Elsewhere && !pressed && had == Focus::Elsewhere;
        if self.asked {
            ui.ctx().request_repaint();
        }
        self.show_nodes(ui, rect, had, has, moved);
        let (texture, uv) = self.paint(ui, targets, call.at, size, stale)?;
        ui.painter().image(texture, rect, uv, egui::Color32::WHITE);
        // The arrow is also what Compose has
        // where nothing asked for a cursor.
        let response = match layout.cursor {
            Cursor::Arrow => response,
            cursor => response.on_hover_and_drag_cursor(cursor.into()),
        };
        Ok(composed(Some(response), layout.callbacks, events))
    }

    /// The widget that has egui's focus
    /// while `focus` has the keys on the stage.
    fn widget(&self, focus: Focus) -> Option<egui::Id> {
        match focus {
            Focus::Elsewhere => None,
            Focus::On(node) => Some(nodes::widget(self.of.0, node)),
            Focus::Whole => Some(self.of.0.with("whole")),
        }
    }

    /// What egui has the keys go to on the stage.
    fn focused(&self, ui: &egui::Ui) -> Focus {
        let focused = ui.memory(|memory| memory.focused());
        // Asked first, as what has them may be gone from the nodes.
        if focused == self.widget(self.focus) {
            return self.focus;
        }
        let node = focused.and_then(|focused| nodes::of(self.of.0, &self.nodes, focused));
        node.map_or(Focus::Elsewhere, Focus::On)
    }

    /// Have a press that isn't on `image` take the keys away,
    /// and say whether there is one.
    ///
    /// egui waits for a click to do so, and a drag
    /// that selects a label's text to copy is none.
    fn leave_to_press(&self, ui: &egui::Ui, image: &egui::Response) -> bool {
        let pressed = ui.input(|input| input.pointer.any_pressed());
        let left = pressed && !image.contains_pointer();
        if left && let Some(widget) = self.widget(self.focused(ui)) {
            ui.memory_mut(|memory| memory.surrender_focus(widget));
        }
        left
    }

    /// Have the keys stay for an Escape, for Compose to be asked first.
    ///
    /// egui takes them away for one in the frame after they moved,
    /// as a widget can't lock them until it has had them for a frame.
    fn keep_for_escape(&self, ui: &egui::Ui) {
        if let Some(widget) = self.widget(self.focus)
            && ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            ui.memory_mut(|memory| {
                if memory.focused().is_none() && memory.had_focus_last_frame(widget) {
                    memory.request_focus(widget);
                }
            });
        }
    }

    /// Lay what is on the stage over its image at `rect`,
    /// and have egui agree with Compose on what `has` the keys,
    /// in place of what `had` them, where that `moved`.
    fn show_nodes(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        had: Focus,
        has: Focus,
        moved: bool,
    ) {
        use egui::FocusDirection::{Next, Previous};

        let layer = ui.layer_id();
        let (had, widget) = (self.widget(had), self.widget(has));
        let leaving = had.and(widget).and_then(|widget| {
            // egui has queued a Tab from when it had the keys.
            ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
            keys::leaving(ui).map(|leaving| (leaving, widget))
        });
        let leave_by = |ui: &egui::Ui, widget, direction| {
            ui.memory_mut(|memory| {
                // From here, though another had it as the frame began.
                memory.request_focus(widget);
                memory.move_focus(direction);
                memory.interested_in_focus(widget, layer);
            });
        };
        // egui goes back to the widget added last,
        // and on to the one added next.
        if let Some((Leaving::Previous, widget)) = leaving {
            leave_by(ui, widget, Previous);
        }
        // So it does past a node that Tab came to,
        // and that Compose refused the keys.
        let refused = had.is_some() && widget.is_none();
        let via = ui.memory(|memory| memory.focused_via());
        if let Some(via @ (Next | Previous)) = via.filter(|_| refused) {
            ui.memory_mut(|memory| memory.move_focus(via));
            // egui goes back only as the next frame begins.
            ui.ctx().request_repaint();
        }
        let over = nodes::Over {
            stage: self.of.0,
            image: rect,
        };
        over.add(ui, &self.nodes);
        // A list that scrolls has other nodes where the last were.
        ui.ctx().allow_widget_id_changes_in(rect);
        if has == Focus::Whole {
            let sense = egui::Sense::focusable_noninteractive();
            ui.interact(rect, self.of.0.with("whole"), sense);
        }
        ui.memory_mut(|memory| match (widget, had) {
            (Some(widget), _) if moved => memory.request_focus(widget),
            (None, Some(had)) if moved => memory.surrender_focus(had),
            _ => {}
        });
        match leaving {
            Some((Leaving::Next, widget)) => leave_by(ui, widget, Next),
            Some((Leaving::Dropped, widget)) => {
                ui.memory_mut(|memory| memory.surrender_focus(widget));
            }
            Some((Leaving::Previous, _)) | None => {}
        }
        if let Some(widget) = widget {
            // Which of these keys it takes, Compose says.
            let every = egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(widget, every));
        }
        self.focus = has;
        if self.focused(ui) != self.told {
            ui.ctx().request_repaint();
        }
    }

    /// Its layout in `moment`, once the links it followed
    /// and the text it copied are egui's to deal with.
    fn compose(&mut self, ctx: &egui::Context, moment: Moment) -> Result<Layout, Failure> {
        let stage = self.id;
        let moment = Moment { stage, ..moment };
        match self.host.ask(&Request::Compose(moment), None)? {
            Reply::Composed(mut layout) => {
                if let Some(nodes) = layout.nodes.take() {
                    self.nodes = nodes;
                }
                for link in layout.links.drain(..) {
                    ctx.open_url(egui::OpenUrl::same_tab(link));
                }
                // The clipboard is the user's, whatever a play clicks.
                if let Some(text) = layout.copied.take()
                    && !live::playing(ctx)
                {
                    ctx.copy_text(text);
                }
                Ok(layout)
            }
            other => Err(refused(format!("Kotlin answered a stage with {other:?}"))),
        }
    }

    /// Its texture, painted again if it is `stale`,
    /// and the part of that to show.
    fn paint(
        &mut self,
        ui: &egui::Ui,
        targets: Option<Targets<'_, '_>>,
        at: usize,
        size: Size,
        stale: bool,
    ) -> Result<(egui::TextureId, egui::Rect), Failure> {
        let ask = |target, memory| {
            let stage = self.id;
            let canvas = Canvas {
                stage,
                size,
                target,
            };
            self.host.ask(&Request::Paint(canvas), memory).map(drop)
        };
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        let side = [size.width, size.height];
        let context = self.host.skia(targets.as_ref().map(Targets::drawing));
        match targets.zip(context) {
            Some((Targets::Gl(gl), context)) => {
                let texture = gl.render_skia(at, side, stale, |name| {
                    ask(Target::Gl(Framebuffer { context, name }), None)
                })?;
                // GL's rows run up from the bottom.
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 1.0), egui::pos2(1.0, 0.0));
                return Ok((texture, uv));
            }
            Some((Targets::Wgpu(wgpu), context)) => {
                let texture = wgpu.render_skia(at, side, stale, |texture| {
                    let handle = vulkan::image(texture);
                    ask(Target::Vulkan(Image { context, handle }), None)
                })?;
                return Ok((texture, uv));
            }
            None => {}
        }
        let side = side.map(|side| side as usize);
        let held = self
            .pixels
            .as_ref()
            .is_some_and(|held| held.resolution() == side);
        if stale || !held {
            // Drawn as egui's own pixels: converting
            // each of them takes a dev build longer than Skia.
            let mut pixels = bytemuck::zeroed_vec::<egui::Color32>(side[0] * side[1]);
            let memory = bytemuck::cast_slice_mut(&mut pixels);
            ask(Target::Memory, Some(memory))?;
            let image = egui::ColorImage::new(side, pixels);
            let options = egui::TextureOptions::NEAREST;
            match &mut self.pixels {
                Some(held) => held.set(image, options),
                None => {
                    self.pixels = Some(ui.ctx().load_texture(&self.of.1, image, options));
                }
            }
        }
        let texture = self.pixels.as_ref().expect("loaded above").id();
        Ok((texture, uv))
    }
}

/// `call` where `ui` is now, of no stage yet
/// and with nothing pointing at it.
fn moment(ui: &egui::Ui, call: &Call<'_>) -> Moment {
    let scale = ui.pixels_per_point();
    let room = ui.available_size() * scale;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "no room is negative, and one beyond a u32 is beyond a texture"
    )]
    // Whole pixels, a hair short of the next counting
    // as it: 260 points come back as 259.99997.
    let side = |pixels: f32| ((pixels + 0.01) as u32).max(1);
    let room = if call.fit {
        let longest = longest(ui);
        // A row its neighbours have filled leaves nothing,
        // where a component would come out a pixel wide;
        // as egui's own do there, it takes the width it wants.
        let width = if room.x < 1.0 {
            longest
        } else {
            side(room.x).min(longest)
        };
        Size {
            width,
            height: longest,
        }
    } else {
        Size {
            width: side(room.x),
            height: side(room.y),
        }
    };
    Moment {
        stage: 0,
        embed: call.embed.to_owned(),
        args: call.args.0.clone(),
        focus: None,
        pointers: Vec::new(),
        keys: Vec::new(),
        room,
        fit: call.fit,
        scale,
        seconds: ui.input(|input| input.time),
        // Off when egui's own are, as in a still.
        animates: ui.style().animation_time > 0.0,
    }
}

/// What `call` asks for in `moment`, but for the time.
///
/// As JSON, in which an argument that is NaN is the same
/// the next frame; and of one revision of the scene,
/// as a reader reloads it to have another go.
fn asked(call: &Call<'_>, moment: &Moment) -> (SceneRevision, String) {
    let moment = Moment {
        seconds: 0.0,
        ..moment.clone()
    };
    let asked = serde_json::to_string(&moment).expect("a message is always JSON");
    (call.revision, asked)
}

/// The most pixels to a texture's side.
fn longest(ui: &egui::Ui) -> u32 {
    let longest = ui.input(|input| input.max_texture_side);
    u32::try_from(longest).unwrap_or(u32::MAX)
}

/// # Errors
/// When no texture is as large as `size`.
fn drawable(ui: &egui::Ui, call: &Call<'_>, size: Size) -> Result<(), Failure> {
    let longest = longest(ui);
    if size.width.max(size.height) <= longest {
        return Ok(());
    }
    let (came, instead) = if call.fit {
        ("came to", "fixed")
    } else {
        ("has a stage of", "smaller")
    };
    Err(refused(format!(
        "`{}` {came} {}×{} pixels, and {longest} is the most to a side here: \
         give its stage a {instead} size",
        call.embed, size.width, size.height
    )))
}

fn wake(ui: &egui::Ui, layout: &Layout) {
    if let Some(seconds) = layout.wakes {
        let after = Duration::from_secs_f64(seconds);
        ui.ctx().request_repaint_after(after);
    }
}

/// What the pointer did over the image at `rect`, in its pixels,
/// and where that leaves it `pointed`.
fn pointers(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
    size: Size,
    mask: Mask,
    pointed: &mut Option<Spot>,
) -> Vec<Pointed> {
    let was = *pointed;
    let id = response.id;
    let side = [size.width, size.height];
    let covered = !(response.contains_pointer() && response.enabled());
    let shows = (mask, rect);
    let landed = offscreen::pointer_over(ui, id, rect, side, shows, covered, true);
    let notch = ui
        .ctx()
        .options(|options| options.input_options.line_scroll_speed);
    let at = landed.at.map(|(x, y)| Spot { x, y });
    let cancel = landed.dropped.then_some(Pointed::Cancel);
    // At rest it is somewhere else on a stage that moved under it,
    // and new to one that turned up there.
    let shifted = landed.events.is_empty() && at != was;
    let arrived = at.filter(|_| shifted).map(Pointed::Move);
    let mut pointers: Vec<_> = cancel
        .into_iter()
        .chain(arrived)
        .chain(landed.events.into_iter().map(|event| match event {
            Pointer::Move { x, y } => Pointed::Move(Spot { x, y }),
            Pointer::Down { x, y } => Pointed::Down(Spot { x, y }),
            Pointer::Up { x, y } => Pointed::Up(Spot { x, y }),
            // egui's is how far to move the content,
            // Compose's how far to move over it.
            Pointer::Wheel { x, y, delta } => Pointed::Scroll(Turn {
                at: Spot { x, y },
                by: Spot {
                    x: -delta.x / notch,
                    y: -delta.y / notch,
                },
            }),
        }))
        .collect();
    if was.is_some() && !landed.over {
        pointers.push(Pointed::Leave);
    }
    *pointed = at.or(was).filter(|_| landed.over);
    pointers
}

impl From<Cursor> for egui::CursorIcon {
    fn from(cursor: Cursor) -> Self {
        match cursor {
            Cursor::Arrow => Self::Default,
            Cursor::Crosshair => Self::Crosshair,
            Cursor::Caret => Self::Text,
            Cursor::Wait => Self::Wait,
            Cursor::Hand => Self::PointingHand,
            Cursor::Move => Self::Move,
            Cursor::North => Self::ResizeNorth,
            Cursor::NorthEast => Self::ResizeNorthEast,
            Cursor::East => Self::ResizeEast,
            Cursor::SouthEast => Self::ResizeSouthEast,
            Cursor::South => Self::ResizeSouth,
            Cursor::SouthWest => Self::ResizeSouthWest,
            Cursor::West => Self::ResizeWest,
            Cursor::NorthWest => Self::ResizeNorthWest,
        }
    }
}

fn refused(message: String) -> Failure {
    Failure {
        message,
        file: None,
        line: None,
        stack: None,
    }
}

impl From<Failure> for ScenePanic {
    fn from(failure: Failure) -> Self {
        Self {
            message: failure.message,
            at: failure.file.map(|file| crate::play::SourceAt {
                file,
                line: failure.line.unwrap_or_default(),
                column: 1,
            }),
            in_kotlin: true,
        }
    }
}
