//! `gallery` — an egui-shelled component catalog with Storybook-style scene discovery.
//!
//! Scenes are authored next to their components with [`macro@scene`]
//! and discovered through `inventory` — no central list.
//!
//! Each file declares its place in the tree with [`scene_meta`]
//! (`title: "A / B"`, slashes nest); its scenes are children under it.
//! The egui shell (tree sidebar + preview) is fixed; a consumer configures
//! where scenes live (globs, see `gallery-build`).
//!
//! [`launch!`] compiles those scenes to a dylib and loads it through [`HotDylib`]
//! — one path, whether or not `--hot` adds the watcher that swaps it live.
//!
//! Building the shell into a binary that already links its scenes
//! is the other way in: pass [`Linked`] to [`run`] from your own `main`.

use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

// A scene file names `gallery::prelude` and `::gallery::`, paths that resolve everywhere
// but inside gallery itself. Aliasing the crate to its own name makes them resolve here too,
// so `scaffold_scenes` below can type-check the scenes a scaffold ships.
extern crate self as gallery;

/// Re-exported so a host writes `gallery::eframe::Result` without depending on eframe,
/// and so both sides link the same one. Bumping it is a breaking change here.
pub use eframe;
/// Likewise, for a scene drawing through a wgpu paint callback ([`SceneCtx::render_state`]).
/// Through eframe rather than a dependency of gallery's own: egui-wgpu is version-locked
/// to egui, and an instance declaring its own would drag a second egui in.
pub use eframe::egui_wgpu;
/// Likewise — and a scene reaches `egui::Color32` through the prelude, declaring none itself.
pub use egui;
/// Likewise, for a host installing asset loaders. The loaders are feature-gated and off here,
/// while `install_image_loaders` is not gated at all — so a host that forgets
/// `features = ["extras-svg"]` gets a call that compiles and installs nothing.
pub use egui_extras;
pub use gallery_build::Video;
pub use gallery_macros::{play, scene};
/// Macro plumbing: `#[scene]` expands to `::gallery::inventory::submit!`.
/// Not meant to be named.
#[doc(hidden)]
pub use inventory;

mod actions;
mod chrome;
mod context;
mod crash;
mod diagnostic;
mod fonts;
mod globals;
mod glow_capture;
#[cfg(doctest)]
mod guides;
mod handle;
mod hot;
mod interactions;
mod knobs;
#[cfg(feature = "kotlin")]
pub mod kotlin;
#[cfg(not(feature = "kotlin"))]
#[path = "kotlin/absent.rs"]
mod kotlin;
mod launcher;
mod live;
mod offscreen;
mod pass;
mod perf;
mod play;
mod prose;
mod render;
mod sheet;
mod stepped;
mod theme;
// Gallery's own chrome as scenes, off unless asked for: a consumer's sidebar is theirs.
// The sibling of `scaffold_scenes` below, which type-checks the template's.
#[cfg(feature = "shell-scenes")]
mod shell_scenes;
mod style;
mod svg;
mod testing;
mod tree;
mod update;
mod verdicts;
mod video;
mod watch;
mod window;
pub use actions::action;
#[doc(hidden)]
pub use actions::report_actions_to as __report_actions_to;
use actions::{Log, collecting, render_actions};
#[doc(hidden)]
pub use context::__run_scene;
pub use context::{Checkerboard, Mask, PADDING, SceneCtx, SceneRevision, Stage, StageSpec};
use crash::Leaving;
#[doc(hidden)]
pub use crash::report_panics_to as __report_panics_to;
pub use globals::{CatalogGlobals, GlobalControls, GlobalEntry, GlobalKey, GlobalLabel};
use globals::{GlobalState, GlobalWrite};
pub use handle::{Knob, KnobValue};
pub use hot::HotDylib;
pub use knobs::{ChoiceStyle, KnobState, Pad2D, Pad2DSpec};
use knobs::{
    KnobStore, has_panel_globals, render_global_toolbar, render_knobs, render_panel_globals,
};
pub use launcher::launch;
use offscreen::{GlDeps, RenderTarget, TargetStore};
pub use offscreen::{ImageInput, Offscreen, Pointer, StageTexture};
pub use pass::ScenePass;
use pass::{PassStore, PassTarget, WgpuDeps};
use perf::{PERF_WINDOW_SIZE, PerfStats, perf_window_pos, render_performance};
#[doc(hidden)]
pub use play::__in_scenes_dylib;
pub use play::__run_play;
pub use play::{
    By, Canvas, DEFAULT_WAIT_FRAMES, DRAG_FRAMES, Expect, ExpectCanvas, Expected, Found, Numeric,
    PLAY_FRAME_SECONDS, Pace, Play, PlayEntry, PlayError, PlayResult, SCROLL_FRAMES, SceneKey,
    Screenshot, Soft, Subject,
};
pub use theme::mix;

/// googletest's matchers, for what a play expects of a value: `eq`, `contains_substring`,
/// `gt`, `all!`, `any!`, `not` and the rest. A plain value stands for `eq` to it.
pub mod matchers {
    pub use googletest::matchers::*;
}
use svg::Icons;
pub use svg::{Icon, IconError};
pub use testing::__test_main;
use tree::{
    TreeNode, breadcrumb, build_tree, fuzzy, node_matches, scene_key, scene_title, visible_scenes,
};
use watch::{HotStatus, HotWatcher, render_build_bar, render_hot_chip};

/// Common imports for scene files: `use gallery::prelude::*;`
/// then bare `scene_meta!` / `#[scene]`.
pub mod prelude {
    /// Every scene signature names it, so it comes bare rather than through `egui::`.
    pub use egui::Ui;
    /// What plays name beyond their own shorthands: `Role::Link`, `Key::Tab`, `Modifiers::SHIFT`.
    pub use egui::{Key, Modifiers, accesskit::Role};

    #[cfg(feature = "kotlin")]
    pub use crate::args;
    pub use crate::{
        By, Canvas, CatalogGlobals, Checkerboard, GlobalControls, GlobalKey, Icon, ImageInput,
        Knob, MSAA_SAMPLES, Mask, Offscreen, PADDING, Pace, Pad2D, Pad2DSpec, Play, PlayResult,
        Pointer, SceneCtx, SceneEntry, ScenePass, SceneRevision, Screenshot, Stage, StageSpec,
        StageTexture, action, egui, play, scene, scene_meta, stage,
    };
}

/// A discoverable component state, authored with [`macro@scene`]
/// and joined to its group by `module_path`.
/// `default` marks the group's default scene.
#[derive(Clone, Copy)]
pub struct SceneEntry {
    pub render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
    pub name: &'static str,
    pub module_path: &'static str,
    pub default: bool,
    /// Sort position within its group; unset (`u32::MAX`) sorts last, by name.
    pub order: u32,
    /// The scene function's source, for the Source tab (captured by [`macro@scene`]).
    pub source: &'static str,
}

inventory::collect!(SceneEntry);

/// A scene file's group metadata: its `title`
/// (slash-separated tree path), declared with [`scene_meta`].
#[derive(Clone, Copy)]
pub struct SceneGroupMeta {
    pub module_path: &'static str,
    pub title: &'static str,
}

inventory::collect!(SceneGroupMeta);

/// Declare a scene file's group title — its place
/// in the sidebar tree. Once per file.
///
/// ```
/// gallery::scene_meta! { title: "Components / Greeting" }
/// ```
#[macro_export]
macro_rules! scene_meta {
    (title: $title:expr) => {
        // A second use in the same module is a compile error (duplicate type).
        enum _SceneGroupDeclaredOnce {}

        $crate::inventory::submit! {
            $crate::SceneGroupMeta {
                module_path: ::core::module_path!(),
                title: $title,
            }
        }
    };
}

/// [`SceneCtx::stage`], with the size spelled the short way.
///
/// ```
/// use gallery::prelude::*;
///
/// fn card(ui: &mut Ui) {
///     ui.label("A card");
/// }
///
/// #[scene]
/// fn sizes(ctx: &mut SceneCtx, ui: &mut Ui) {
///     stage!(ctx, ui, card);                   // fits its content
///     stage!(ctx, ui, (300.0, 200.0), card);   // a pinned viewport
///     stage!(ctx, ui, (300, 200), card);       // ...however the numbers are written
///     stage!(ctx, ui, 200, card);              // a square
///     stage!(ctx, ui, fill, card);             // the whole canvas
///     stage!(ctx, ui, scroll, card);           // ...and scrolls once it overflows
/// }
/// ```
#[macro_export]
macro_rules! stage {
    // Before the size arm: `fit`/`fill` are bare idents, which `$size:expr` would swallow.
    ($ctx:expr, $ui:expr, fit, $add:expr $(,)?) => {
        $ctx.stage($ui, $crate::Stage::Fit, $add)
    };
    ($ctx:expr, $ui:expr, fill, $add:expr $(,)?) => {
        $ctx.stage($ui, $crate::Stage::Fill, $add)
    };
    ($ctx:expr, $ui:expr, scroll, $add:expr $(,)?) => {
        $ctx.stage($ui, $crate::Stage::Fill.scrollable(), $add)
    };
    ($ctx:expr, $ui:expr, $size:expr, $add:expr $(,)?) => {
        $ctx.stage($ui, $size, $add)
    };
    ($ctx:expr, $ui:expr, $add:expr $(,)?) => {
        $ctx.stage($ui, $crate::Stage::Fit, $add)
    };
}

/// A source's current scenes and their group metadata.
pub struct Manifest {
    pub scenes: Vec<SceneEntry>,
    pub groups: Vec<SceneGroupMeta>,
}

/// Where the shell's scenes come from.
/// [`SceneSource::before_frame`] lets a source poll for a reload.
pub trait SceneSource {
    /// The scenes and group metadata to show this frame.
    fn manifest(&mut self) -> Manifest;

    /// Per-frame hook before the shell draws (default: nothing).
    fn before_frame(&mut self, _ctx: &egui::Context) {}

    /// The loaded scene code's revision.
    fn scene_revision(&self) -> SceneRevision {
        SceneRevision::INITIAL
    }

    #[doc(hidden)]
    fn globals(&mut self) -> Option<GlobalEntry> {
        None
    }

    /// The plays registered beside the scenes.
    fn plays(&mut self) -> Vec<PlayEntry> {
        Vec::new()
    }
}

/// Scenes compiled into this binary, read from the `inventory`
/// registry — for a host that links its own scenes and drives
/// [`run`] directly. [`launch!`] takes the dylib path instead.
pub struct Linked;

impl SceneSource for Linked {
    fn manifest(&mut self) -> Manifest {
        Manifest {
            scenes: inventory::iter::<SceneEntry>().copied().collect(),
            groups: inventory::iter::<SceneGroupMeta>().copied().collect(),
        }
    }

    fn globals(&mut self) -> Option<GlobalEntry> {
        let mut entries = inventory::iter::<GlobalEntry>.into_iter();
        let entry = entries.next().copied();
        assert!(
            entries.next().is_none(),
            "a linked catalog may register only one CatalogGlobals type"
        );
        entry
    }

    fn plays(&mut self) -> Vec<PlayEntry> {
        inventory::iter::<PlayEntry>().copied().collect()
    }
}

/// The selected scene (by stable key), the sidebar filter,
/// the Preview/Source and debug-overlay toggles,
/// the scenes / controls / performance panel toggles,
/// whether a failed build's report is open,
/// and each scene's persisted knob values.
#[derive(Default)]
pub(crate) struct ShellState {
    pub(crate) selected: Option<String>,
    pub(crate) filter: String,
    show_source: bool,
    debug: bool,
    show_perf: bool,
    show_scenes: bool,
    show_controls: bool,
    show_actions: bool,
    show_build: bool,
    knobs: KnobStore,
    targets: TargetStore,
    passes: PassStore,
    /// Each scene's composables, by scene identity.
    composed: std::collections::HashMap<String, Option<kotlin::Stages>>,
    actions: Log,
    plays: interactions::Interactions,
    /// The Interactions section shows in a window of its own.
    plays_apart: bool,
    /// Whether the build bar was up when no play ran:
    /// one turning up mid-play would move the canvas under it.
    build_bar_up: bool,
    /// The room the build bar last took.
    build_bar_height: f32,
    /// The scene's widgets and which of them had focus
    /// on the last frame the running play had the window,
    /// kept while it is parked.
    scene_focus: Option<SceneFocus>,
}

/// The scene's widgets as a frame left them,
/// and the one of them with focus.
struct SceneFocus {
    widgets: std::collections::HashSet<egui::Id>,
    focused: Option<egui::Id>,
}

impl SceneFocus {
    /// Take the focus from `focused`, a widget not the scene's,
    /// back to the scene's widget that had it, else to nothing.
    ///
    /// egui's arrow keys still reach the widgets it saw take focus
    /// before the play ran, modal layer or not; headless,
    /// an arrow with nothing that way moves none.
    fn take_back(&self, ctx: &egui::Context, focused: egui::Id) {
        ctx.memory_mut(|memory| match self.focused {
            Some(had) => memory.request_focus(had),
            None => memory.surrender_focus(focused),
        });
    }
}

/// The eframe backend the shell runs on — the host's explicit,
/// required choice ([`Settings::renderer`]).
///
/// There's no default: a scene that renders through
/// a raw GL context needs to know `gl` is present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    /// egui's wgpu backend. [`SceneCtx::render_state`] is `Some`,
    /// so a scene can draw through a wgpu paint callback;
    /// [`SceneCtx::gl_loader`] is `None`.
    Wgpu,
    /// egui's glow (OpenGL) backend. [`SceneCtx::gl_loader`] is `Some`,
    /// so a scene can render non-egui content — femtovg into an offscreen
    /// FBO — and show it via [`SceneCtx::register_native_texture`];
    /// [`SceneCtx::render_state`] is `None`.
    Glow,
}

impl Renderer {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Glow => "glow",
        }
    }
}

/// One process-wide signal handler points at the currently running window.
/// The indirection lets a test or embedding process open more than one gallery
/// sequentially without registering twice.
static SIGNAL_TARGET: OnceLock<Arc<Mutex<Option<Shutdown>>>> = OnceLock::new();

#[derive(Clone, Default)]
struct Shutdown {
    requested: Arc<AtomicBool>,
    /// Whether a frame has seen the request, or the window is gone already.
    heeded: Arc<AtomicBool>,
    context: Arc<Mutex<Option<egui::Context>>>,
}

/// How long a window has to draw the frame that closes it.
const CLOSING_GRACE: Duration = Duration::from_millis(500);

/// How long a closed window waits for Kotlin to have started,
/// which a JVM that waits for a debugger never has.
const STARTING_GRACE: Duration = Duration::from_secs(3);

impl Shutdown {
    fn install() -> Self {
        let shutdown = Self::default();
        let target = SIGNAL_TARGET.get_or_init(|| {
            let target = Arc::new(Mutex::new(None::<Shutdown>));
            let on_signal = target.clone();
            if let Err(error) = ctrlc::set_handler(move || {
                if let Some(shutdown) = Self::of(&on_signal) {
                    shutdown.request();
                }
            }) {
                eprintln!("gallery: could not install the SIGINT/SIGTERM/SIGHUP handler: {error}");
            }
            target
        });
        if let Ok(mut active) = target.lock() {
            *active = Some(shutdown.clone());
        }
        shutdown
    }

    /// The running window's, if one is.
    fn of(target: &Mutex<Option<Self>>) -> Option<Self> {
        target.lock().ok()?.clone()
    }

    fn request(&self) {
        self.request_within(CLOSING_GRACE, || {
            crash::leave(Leaving::Closed);
            kotlin::end(130);
        });
    }

    /// Ask the window to close, and `give_up`
    /// if no frame of its has seen that within `grace`.
    ///
    /// egui closes a viewport at the end of a frame,
    /// and a Wayland compositor asks a window that
    /// is covered or on another workspace for none:
    /// left to the frame alone, such a window
    /// outlives its Ctrl-C until it is looked at.
    fn request_within(&self, grace: Duration, give_up: impl FnOnce()) {
        self.requested.store(true, Ordering::Release);
        let context = self
            .context
            .lock()
            .ok()
            .and_then(|context| context.as_ref().cloned());
        if let Some(context) = context {
            context.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
        std::thread::sleep(grace);
        if !self.heeded.load(Ordering::Acquire) {
            give_up();
        }
    }

    /// Register the live event loop with the signal handler and say whether this frame should stop.
    fn begin_frame(&self, context: &egui::Context) -> bool {
        if let Ok(mut active) = self.context.lock()
            && active.is_none()
        {
            *active = Some(context.clone());
        }
        let requested = self.requested.load(Ordering::Acquire);
        if requested {
            self.heeded.store(true, Ordering::Release);
            context.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
        requested
    }

    fn detach(&self) {
        self.heeded.store(true, Ordering::Release);
        if let Ok(mut context) = self.context.lock() {
            *context = None;
        }
    }
}

/// End as on a Ctrl-C: the window
/// if there is one yet, else the process.
fn interrupt() {
    match SIGNAL_TARGET.get().and_then(|target| Shutdown::of(target)) {
        Some(shutdown) => shutdown.request(),
        None => std::process::exit(130),
    }
}

/// How many samples egui's own render pass is configured for, on the window
/// and on the headless capture alike — the count a pipeline drawing into
/// that pass through an [`egui_wgpu::Callback`] has to match.
///
/// egui-wgpu hands a scene the colour format and nothing else, so a pipeline that guessed
/// the sample count would bind cleanly right up until the number moved under it.
/// Gallery sets both sides from here instead, and a scene spells this rather than a literal.
///
/// One, because egui antialiases by feathering rather than by sampling.
/// [`ScenePass::SAMPLES`] is the separate count for a target gallery renders into.
pub const MSAA_SAMPLES: u32 = 1;

/// A GL function-pointer loader (eframe's `get_proc_address`).
/// Version-agnostic: hand it to femtovg's `OpenGl::new_from_function_cstr`
/// or `glow::Context::from_loader_function_cstr`, at whatever glow/femtovg
/// version the scene likes — gallery pins none.
/// `Some` only under [`Renderer::Glow`];
/// see [`SceneCtx::gl_loader`].
pub type GlLoader = Arc<dyn Fn(&std::ffi::CStr) -> *const std::ffi::c_void + Send + Sync>;

/// Launch settings the host supplies. `renderer` is required
/// (no default); the rest default via [`Settings::new`].
#[derive(Debug, Clone)]
pub struct Settings {
    /// Which eframe backend to run on.
    pub renderer: Renderer,
    /// Window title before gallery's version suffix;
    /// the `gallery.toml` or [`run`] title when `None`, and `Gallery` when that is blank.
    pub title: Option<String>,
    /// Native application icon, also drawn beside
    /// the custom title when supplied.
    pub window_icon: Option<Arc<egui::IconData>>,
    /// Initial Controls-panel width; egui's default when `None`.
    /// A hand resize persists over it.
    pub controls_default_width: Option<f32>,
    /// Which sidebar folders start folded.
    pub collapsed: Collapsed,
}

impl Settings {
    /// Settings for `renderer`, with defaults for everything else.
    #[must_use]
    pub fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            title: None,
            window_icon: None,
            controls_default_width: None,
            collapsed: Collapsed::default(),
        }
    }

    /// Override the window title. Gallery's version is appended when the window is opened.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the native application icon and draw it in gallery's custom title bar.
    ///
    /// [`eframe::icon_data::from_png_bytes`] can decode
    /// an embedded PNG into the expected [`egui::IconData`].
    #[must_use]
    pub fn window_icon(mut self, icon: impl Into<Arc<egui::IconData>>) -> Self {
        self.window_icon = Some(icon.into());
        self
    }

    /// Seed the Controls panel's initial width (a hand resize still persists over it).
    #[must_use]
    pub fn controls_default_width(mut self, width: f32) -> Self {
        self.controls_default_width = Some(width);
        self
    }

    /// Fold sidebar folders on the first frame: `true` for all of them,
    /// or the top-level names to fold and leave the rest open.
    ///
    /// ```
    /// use gallery::{Renderer, Settings};
    ///
    /// let all = Settings::new(Renderer::Glow).collapsed(true);
    /// let two = Settings::new(Renderer::Glow).collapsed(["Components", "Layout"]);
    /// ```
    #[must_use]
    pub fn collapsed(mut self, which: impl Into<Collapsed>) -> Self {
        self.collapsed = which.into();
        self
    }
}

/// Which sidebar folders a gallery opens with folded — [`Settings::collapsed`] takes it.
///
/// A starting state, not a fixed one: egui remembers each folder from the moment it is first
/// drawn, so opening one keeps it open for the rest of the session. A filter still reveals
/// everything it matches, folded or not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Collapsed {
    /// Every folder starts open.
    #[default]
    Nothing,
    /// Every folder starts folded, at every depth.
    Everything,
    /// The top-level folders named here, compared without case. A name matching none of them
    /// folds nothing — including a one-segment title, which the sidebar shows as a scene.
    Roots(Vec<String>),
}

impl From<bool> for Collapsed {
    fn from(all: bool) -> Self {
        if all { Self::Everything } else { Self::Nothing }
    }
}

impl From<Vec<String>> for Collapsed {
    fn from(roots: Vec<String>) -> Self {
        Self::Roots(roots)
    }
}

impl From<Vec<&str>> for Collapsed {
    fn from(roots: Vec<&str>) -> Self {
        Self::Roots(roots.into_iter().map(ToOwned::to_owned).collect())
    }
}

/// So an array literal needs no `vec!` or `.to_vec()` around it.
impl<const N: usize> From<[&str; N]> for Collapsed {
    fn from(roots: [&str; N]) -> Self {
        Self::Roots(roots.into_iter().map(ToOwned::to_owned).collect())
    }
}

impl Collapsed {
    /// Whether a folder called `name` starts folded. `at_root` because
    /// [`Roots`](Self::Roots) names top-level folders only.
    fn folds(&self, name: &str, at_root: bool) -> bool {
        match self {
            Self::Nothing => false,
            Self::Everything => true,
            Self::Roots(roots) if at_root => {
                let name = name.to_lowercase();
                roots.iter().any(|root| root.to_lowercase() == name)
            }
            Self::Roots(_) => false,
        }
    }
}

/// The fixed egui shell over a [`SceneSource`].
pub struct Gallery<S: SceneSource> {
    source: S,
    state: ShellState,
    settings: Settings,
    icons: Arc<Icons>,
    window_icon: Option<Arc<egui::IconData>>,
    window_icon_texture: Option<egui::TextureHandle>,
    perf: Arc<Mutex<PerfStats>>,
    /// Set by the perf window when its close button is hit;
    /// the shell clears `show_perf` next frame.
    perf_close: Arc<AtomicBool>,
    /// Frozen at open: recomputing it each frame would yank
    /// the window back on every drag.
    perf_pos: Option<egui::Pos2>,
    frames_left: Option<u32>,
    /// A `--scene` request: a whole key, already matched by the launcher,
    /// and selected on the first frame once the tree exists.
    scene_request: Option<String>,
    /// Reveal a changed selection when the sidebar next draws.
    reveal_pending: bool,
    /// How much wider than the canvas the scene drew last frame,
    /// for the header drawn above it to offer the room.
    ///
    /// Keyed by the scene it was measured on:
    /// just after a switch, it is the last scene's.
    canvas_overflow: Option<(String, f32)>,
    /// The rebuild cycle to show: `Some` under `--hot`,
    /// and in a window opened again on the last build that worked.
    hot: Option<HotStatus>,
    /// The hot watcher is stopped before eframe
    /// starts tearing its renderers down.
    watcher: Option<HotWatcher>,
    /// As `watcher`, for the `[kotlin]` module.
    kotlin_watcher: Option<HotWatcher>,
    /// Set by SIGINT, SIGTERM, or SIGHUP;
    /// observed on the event-loop thread.
    shutdown: Option<Shutdown>,
    /// `Some` in a window whose parent
    /// opens it again after a crash.
    child: Option<crash::Child>,
    /// `Some` under [`Renderer::Glow`].
    glow: Option<Glow>,
    globals: Option<GlobalState>,
    globals_error: Option<String>,
    /// What the catalog multiplies prose's type by.
    prose_scale: f32,
    /// What its reader set instead, kept between runs.
    prose_choice: Option<f32>,
    /// Whether the reader's choice is taken from
    /// the last run and kept for the next.
    remembers: bool,
    /// The zoom the window's least size was last set at.
    least_at_zoom: f32,
}

/// The key the reader's prose scale is stored under.
const PROSE_CHOICE_KEY: &str = "prose-scale";

/// Where the catalog named `id` keeps what its reader chose: a file of its own among
/// every catalog's, in a directory no application's own name would give eframe.
/// `None` for an `id` with nothing in it a file can be named by,
/// and on a system with no place for an application's data.
pub(crate) fn reader_storage(id: &str) -> Option<std::path::PathBuf> {
    let catalog = sanitize_filename::sanitize(id);
    if catalog.trim_matches('.').is_empty() {
        return None;
    }
    Some(eframe::storage_dir("gallery-readers")?.join(format!("{catalog}.ron")))
}

/// What the glow backend hands the shell.
#[derive(Clone)]
struct Glow {
    /// The GL proc-address loader, handed to scenes as [`SceneCtx::gl_loader`].
    loader: GlLoader,
    /// gallery's own context, for [`SceneCtx::offscreen`]'s FBO bookkeeping;
    /// never in the scene API.
    gl: Arc<eframe::glow::Context>,
}

impl<S: SceneSource> Gallery<S> {
    #[must_use]
    pub fn new(
        source: S,
        settings: Settings,
        gl_loader: Option<GlLoader>,
        gl: Option<Arc<eframe::glow::Context>>,
    ) -> Self {
        let window_icon = settings.window_icon.clone();
        Self {
            source,
            state: ShellState {
                show_scenes: true,
                show_controls: true,
                ..ShellState::default()
            },
            settings,
            icons: Arc::new(Icons::load()),
            window_icon,
            window_icon_texture: None,
            perf: Arc::new(Mutex::new(PerfStats::new())),
            perf_close: Arc::new(AtomicBool::new(false)),
            perf_pos: None,
            frames_left: None,
            scene_request: None,
            reveal_pending: false,
            canvas_overflow: None,
            hot: None,
            watcher: None,
            kotlin_watcher: None,
            shutdown: None,
            child: None,
            glow: gl_loader.zip(gl).map(|(loader, gl)| Glow { loader, gl }),
            globals: None,
            globals_error: None,
            prose_scale: render::DEFAULT_PROSE_SCALE,
            prose_choice: None,
            remembers: false,
            least_at_zoom: 1.0,
        }
    }

    fn reconcile_globals(&mut self, entry: Option<GlobalEntry>, revision: SceneRevision) {
        if self.globals.as_ref().map(GlobalState::revision) == Some(revision) && entry.is_some() {
            return;
        }
        let result = match entry {
            Some(entry) => match &mut self.globals {
                Some(globals) => {
                    let reloaded = globals.reload(entry, revision);
                    if reloaded.is_err() {
                        self.globals = None;
                    }
                    reloaded
                }
                None => GlobalState::new(entry, revision).map(|globals| {
                    self.globals = Some(globals);
                }),
            },
            None => {
                self.globals = None;
                Ok(())
            }
        };
        self.globals_error = result.err();
    }

    fn sync_globals(&mut self) {
        let Some(globals) = &mut self.globals else {
            return;
        };
        match globals.sync() {
            Ok(()) => self.globals_error = None,
            Err(error) => self.globals_error = Some(error),
        }
    }
}

impl<S: SceneSource> eframe::App for Gallery<S> {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        fonts::follow_proportional(ui.ctx());
        fonts::load_families(ui.ctx());
        let signaled = self
            .shutdown
            .as_ref()
            .is_some_and(|shutdown| shutdown.begin_frame(ui.ctx()));
        let native_close = ui.ctx().input(|input| input.viewport().close_requested());
        if signaled || native_close {
            crash::leave(Leaving::Closed);
            return;
        }
        // The window's least size is in points,
        // which a zoom makes more or fewer pixels of,
        // and the window is told it in pixels:
        // once as it opens, and here whenever the zoom moves.
        let zoom = ui.ctx().zoom_factor();
        if (zoom - self.least_at_zoom).abs() > f32::EPSILON {
            self.least_at_zoom = zoom;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::MinInnerSize(window::MIN_SIZE));
        }
        // A running play's keys are the scene's alone, as in a headless run:
        // the shell's shortcuts and navigation wait until it is over.
        let playing = self.state.plays.running();
        // The canvas holds still under a play that is going: the window and the panels around it
        // keep their size. Paused, they are the reader's to size: a play resumed aims afresh.
        let sized = !playing || self.state.plays.paused();
        // A play runs over the layout its test does, at the catalog's own scale.
        let chosen = self.prose_choice.filter(|_| !playing);
        let reading = chosen.unwrap_or(self.prose_scale);
        prose::set_scale(ui.ctx(), reading);
        // Keep the field's identity: Tab can move focus during layout, and reload can remove it.
        let text_edit_focus = ui
            .memory(|memory| memory.focused())
            .filter(|_| ui.ctx().text_edit_focused());
        if !playing
            && text_edit_focus.is_none()
            && ui.input(|input| {
                input.events.iter().any(|event| {
                    matches!(event, egui::Event::Key {
                        key: egui::Key::Tab, pressed: true, modifiers, ..
                    } if modifiers.is_none() || modifiers.shift_only())
                })
            })
        {
            // egui has queued focus traversal without consuming Tab.
            // Leave the event for widgets, but do not also move focus
            // when the gallery owns navigation.
            ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
        }
        if !playing {
            self.state.scene_focus = None;
        }
        // Before the shell draws, as egui moves
        // focus by arrow keys at a frame's end.
        // Parked, the focus is the user's to put anywhere.
        if let Some(was) = &self.state.scene_focus
            && self.state.plays.has_window()
            && let Some(focused) = ui.memory(|memory| memory.focused())
            && !was.widgets.contains(&focused)
        {
            was.take_back(ui.ctx(), focused);
        }
        let frame_start = Instant::now();
        let glow = self.glow.clone();
        self.source.before_frame(ui.ctx());
        let revision = self.source.scene_revision();
        let globals = self.source.globals();
        self.reconcile_globals(globals, revision);
        let recomposed = self
            .hot
            .as_ref()
            .is_some_and(|hot| kotlin::swap(&hot.kotlin));
        if recomposed {
            self.state.composed.clear();
        }
        if recomposed || self.state.plays.revision != Some(revision) {
            let replay = self.state.plays.revision.is_some();
            self.state.plays.revision = Some(revision);
            self.state.plays.reload(self.source.plays(), replay);
        }
        // egui declares `Style::debug` under `#[cfg(debug_assertions)]`,
        // so the overlay this drives does not exist in a release build
        // — mirror its gate rather than fail to compile there.
        #[cfg(debug_assertions)]
        ui.ctx()
            .all_styles_mut(|style| style.debug.show_interactive_widgets = self.state.debug);
        let mut look = theme::chrome(ui);

        if self.window_icon_texture.is_none()
            && let Some(icon) = self.window_icon.as_deref()
            && !icon.is_empty()
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            self.window_icon_texture = Some(ui.ctx().load_texture(
                "gallery-window-icon",
                image,
                egui::TextureOptions::LINEAR,
            ));
        }

        let (window_title, maximized) = window::state(ui.ctx(), launcher::DEFAULT_WINDOW_TITLE);
        let title_action = egui::Panel::top("gallery-window-titlebar")
            .exact_size(window::TITLE_BAR_H)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                window::title_bar_with(
                    ui,
                    &window_title,
                    maximized,
                    self.window_icon_texture.as_ref(),
                    &self.icons,
                    |ui| {
                        // Right to left: the type scale by the window's buttons,
                        // the catalog's own globals to its left.
                        let reads = window::Reads {
                            scale: reading,
                            chosen: chosen.is_some(),
                        };
                        // Held as the globals are: a play's steps aim at the layout they found.
                        let asked = ui
                            .add_enabled_ui(!playing, |ui| {
                                window::type_scale(ui, &self.icons, reads, &prose::SCALES).0
                            })
                            .inner;
                        let catalogs = self.prose_scale;
                        match asked {
                            // A step back onto the catalog's own is no choice of the reader's,
                            // so a catalog that changes its own still reaches them.
                            Some(window::TypeScale::To(scale)) => {
                                let own = (scale - catalogs).abs() < f32::EPSILON;
                                self.prose_choice = (!own).then_some(scale);
                            }
                            Some(window::TypeScale::Catalogs) => self.prose_choice = None,
                            None => {}
                        }
                        if let Some(globals) = &mut self.globals {
                            chrome::separator(ui, theme::line::SEPARATOR);
                            ui.add_enabled_ui(!playing, |ui| {
                                render_global_toolbar(ui, globals.knobs_mut());
                            });
                        }
                    },
                )
            })
            .inner
            .filter(|action| sized || *action != window::Action::ToggleMaximize);
        window::apply(ui.ctx(), title_action, maximized, |position| {
            if let Some(window) = frame.winit_window() {
                window.show_window_menu(position);
            }
        });
        if title_action == Some(window::Action::Close) {
            return;
        }

        if self.perf_close.swap(false, Ordering::Relaxed) {
            self.state.show_perf = false;
        }
        let manifest = self.source.manifest();
        if let Some(key) = self.scene_request.take() {
            self.state.selected = Some(key);
            self.reveal_pending = true;
        }
        let tree = build_tree(&manifest);

        // Keep the selected scene if it still exists (across reloads/reordering); else the first.
        let still_here = self
            .state
            .selected
            .as_deref()
            .is_some_and(|key| manifest.scenes.iter().any(|scene| scene_key(scene) == key));
        if !still_here {
            let mut order = Vec::new();
            visible_scenes(&tree, &manifest.scenes, "", false, &mut order);
            self.state.selected = order.first().map(|&i| scene_key(&manifest.scenes[i]));
            self.reveal_pending = true;
        }

        if !playing {
            handle_shortcuts(ui.ctx(), &mut self.state);
        }

        // Its own viewport, on its own repaint clock: watching the numbers
        // never drives this loop, and the meter's own draw lands in its budget
        // rather than the frame it measures.
        if self.state.show_perf {
            if self.perf_pos.is_none() {
                self.perf_pos = perf_window_pos(ui.ctx());
            }
            let mut builder = egui::ViewportBuilder::default()
                .with_title(PERF_TITLE)
                .with_inner_size(PERF_WINDOW_SIZE)
                .with_decorations(false);
            if let Some(icon) = &self.window_icon {
                builder = builder.with_icon(icon.clone());
            }
            if let Some(pos) = self.perf_pos {
                builder = builder.with_position(pos);
            }
            let perf = self.perf.clone();
            let close = self.perf_close.clone();
            let icons = self.icons.clone();
            let window_icon = self.window_icon_texture.clone();
            ui.ctx().show_viewport_deferred(
                egui::ViewportId::from_hash_of("gallery-perf"),
                builder,
                move |ui, _class| {
                    let (closed, ()) =
                        window::shell_window(ui, PERF_TITLE, window_icon.as_ref(), &icons, |ui| {
                            render_performance(ui, &perf.lock().expect("perf stats"));
                        });
                    if closed {
                        close.store(true, Ordering::Relaxed);
                        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                    }
                    // Fast enough to read as live, far below the render loop it reports on.
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                },
            );
        } else {
            // Re-park on the next open, in case the shell has moved since.
            self.perf_pos = None;
        }

        let icons = self.icons.as_ref();
        // The canvas holds still under a play: the panels around it can't be collapsed.
        let panels_shown = (self.state.show_scenes, self.state.show_controls);
        if self.state.show_scenes {
            let reveal_selected = self
                .reveal_pending
                .then(|| self.state.selected.clone())
                .flatten();
            self.reveal_pending = false;
            egui::Panel::left("gallery-scenes")
                .resizable(sized)
                .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
                .show(ui, |ui| {
                    if panel_toggle(ui, "Scenes", Caret::Left, true)
                        .on_hover_text("Collapse scenes (Cmd+Shift+L)")
                        .clicked()
                    {
                        self.state.show_scenes = false;
                    }
                    let pad = theme::space::INSET as i8;
                    ui.spacing_mut().item_spacing.y = 0.0;
                    chrome::search_field(
                        ui,
                        &mut self.state.filter,
                        filter_id(),
                        "Filter scenes",
                        "Clear the filter",
                        icons,
                        FOCUS_FILTER,
                    );
                    let filter = self.state.filter.clone();
                    let mut shown = Vec::new();
                    visible_scenes(&tree, &manifest.scenes, &filter, false, &mut shown);
                    if !filter.is_empty() && shown.is_empty() {
                        egui::Frame::NONE
                            .inner_margin(theme::space::PANEL)
                            .show(ui, |ui| {
                                if no_scene_matches(ui, &filter) {
                                    self.state.filter.clear();
                                    ui.memory_mut(|memory| memory.request_focus(filter_id()));
                                }
                            });
                    }
                    let sidebar = Sidebar {
                        scenes: &manifest.scenes,
                        icons,
                        filter: &filter,
                        collapsed: &self.settings.collapsed,
                        reveal: reveal_selected.as_deref(),
                    };
                    // The tree's inset inside the scroll area,
                    // whose width a row's fill spans edge to edge.
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(egui::Margin::symmetric(pad, 0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                render_node(
                                    ui,
                                    &tree,
                                    &sidebar,
                                    &mut self.state.selected,
                                    false,
                                    true,
                                );
                            });
                    });
                    // Painted after the tree, so a list long enough to reach it runs underneath.
                    if let Some(hot) = &self.hot {
                        render_hot_chip(ui, ui.max_rect(), hot);
                    }
                    let watcher = self.kotlin_watcher.as_ref();
                    let watcher = watcher.filter(|watcher| watcher.is_running());
                    let offers = kotlin::Offers {
                        reload: watcher.is_some(),
                        restart: self.child.as_ref().is_some_and(crash::Child::can_restart),
                    };
                    match (kotlin::mark(ui, ui.max_rect(), icons, offers), watcher) {
                        (Some(kotlin::Asked::Restart), _) => restart(ui.ctx()),
                        (Some(kotlin::Asked::Reload), Some(watcher)) => watcher.rebuild(),
                        _ => {}
                    }
                });
        } else {
            collapsed_panel(
                ui,
                "gallery-scenes-rail",
                "Scenes",
                true,
                "Show scenes (Cmd+Shift+L)",
                &mut self.state.show_scenes,
            );
        }

        // The selected scene (after this frame's clicks)
        // + its key, driving the preview and controls.
        let key = self.state.selected.clone();
        let scene = key
            .as_deref()
            .and_then(|key| manifest.scenes.iter().find(|scene| scene_key(scene) == key));
        let renderer = self.settings.renderer.name();
        if let Some(reset) = self.state.plays.poll(ui.ctx(), key.as_deref(), renderer) {
            self.state.knobs.remove(&reset);
            if let Some(child) = &mut self.child {
                child.forget(&reset);
            }
        }
        // A play draws on the canvas: not the source
        // in its place, nor the build report over it.
        if self.state.plays.running() {
            self.state.show_source = false;
            self.state.show_build = false;
        }

        if self.state.show_controls {
            let mut controls = egui::Panel::right("gallery-controls")
                .resizable(sized)
                .frame(egui::Frame::NONE.fill(theme::surface::PANEL));
            if let Some(width) = self.settings.controls_default_width {
                controls = controls.default_size(width);
            }
            controls.show(ui, |ui| {
                if panel_toggle(ui, "Controls", Caret::Right, false)
                    .on_hover_text("Collapse controls (Cmd+Shift+R)")
                    .clicked()
                {
                    self.state.show_controls = false;
                }
                egui::Frame::NONE
                    .inner_margin(theme::space::PANEL)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let has_globals = self
                                .globals
                                .as_ref()
                                .is_some_and(|globals| has_panel_globals(globals.knobs()));
                            if has_globals {
                                ui.strong("Global");
                                ui.add_space(theme::space::INLINE);
                                if let Some(globals) = &mut self.globals {
                                    render_panel_globals(ui, globals.knobs_mut());
                                }
                                ui.add_space(theme::space::ITEM);
                                ui.separator();
                                ui.add_space(theme::space::INLINE);
                                ui.strong("Scene");
                                ui.add_space(theme::space::INLINE);
                            }
                            // A new scene declares its knobs during the preview below.
                            if let Some(knobs) =
                                key.as_deref().and_then(|key| self.state.knobs.get_mut(key))
                            {
                                render_knobs(ui, knobs);
                            } else if has_globals {
                                ui.weak("This scene has no scene-specific controls.");
                            } else {
                                ui.weak("This scene has no controls.");
                            }
                        });
                    });
            });
        } else {
            collapsed_panel(
                ui,
                "gallery-controls-rail",
                "Controls",
                false,
                "Show controls (Cmd+Shift+R)",
                &mut self.state.show_controls,
            );
        }
        if playing {
            (self.state.show_scenes, self.state.show_controls) = panels_shown;
        }

        // Apply control changes before rendering the preview.
        if let (Some(child), Some(globals)) = (&mut self.child, &mut self.globals) {
            child.restore_globals(globals.knobs_mut());
        }
        self.sync_globals();

        // Before the central panel, which takes whatever is left over.
        if self.state.show_actions {
            egui::Panel::bottom("gallery-actions")
                .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
                .show(ui, |ui| {
                    chrome::Bar::titled("Actions").flush_end().show(ui, |ui| {
                        if chrome::TextCell::new("Clear").show(ui).clicked() {
                            self.state.actions.clear();
                        }
                    });
                    egui::Frame::NONE
                        .inner_margin(theme::space::PANEL)
                        .show(ui, |ui| render_actions(ui, &self.state.actions));
                });
        }

        // Held back for a crash, a scene runs
        // for its button alone, so it has no plays either.
        let held = key
            .as_deref()
            .zip(self.child.as_ref())
            .and_then(|(key, child)| child.held(key).cloned());
        // The scene with plays, and what its title reads, for the Interactions section.
        let with_plays = scene
            .zip(key.as_deref())
            .filter(|(_, key)| held.is_none() && self.state.plays.has_plays(key))
            .map(|(scene, key)| (key.to_owned(), breadcrumb(scene, &manifest.groups)));
        if self.state.plays_apart
            && let Some((key, title)) = &with_plays
        {
            let ctx = ui.ctx().clone();
            let window_title = format!("Interactions · {title}");
            let mut builder = egui::ViewportBuilder::default()
                .with_title(&window_title)
                .with_inner_size([640.0, 520.0])
                .with_decorations(false);
            if let Some(icon) = &self.window_icon {
                builder = builder.with_icon(icon.clone());
            }
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("gallery-interactions"),
                builder,
                |ui, _| {
                    let window_icon = self.window_icon_texture.clone();
                    let (closed, moved) = window::shell_window(
                        ui,
                        &window_title,
                        window_icon.as_ref(),
                        &self.icons,
                        |ui| {
                            interactions::render_interactions(
                                ui,
                                &mut self.state.plays,
                                key,
                                title,
                                interactions::Placement::Apart,
                                &self.icons,
                            )
                        },
                    );
                    // Docking the section mid-play would move the canvas under it,
                    // so a closed window opens again until the play is over.
                    if (closed && !self.state.plays.running())
                        || moved == Some(interactions::Move::BringBack)
                    {
                        self.state.plays_apart = false;
                    }
                },
            );
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::surface::CANVAS))
            .show(ui, |ui| {
                // Last frame's, which only a canvas drawn again on this one keeps.
                let last_overflow = self
                    .canvas_overflow
                    .take()
                    .filter(|(measured, _)| key.as_ref() == Some(measured))
                    .map_or(0.0, |(_, overflow)| overflow);
                let playing = self.state.plays.playing();
                if let Some(playing) = &playing {
                    interactions::render_playing(ui, &mut self.state.plays, playing, &self.icons);
                } else {
                    // The same header bar as the side panels, so all three line up.
                    // Drawn with no scene too, or a failure would have nothing to sit under.
                    let crumbs = scene.map(|scene| breadcrumb(scene, &manifest.groups));
                    let bar = crumbs
                        .as_deref()
                        .map_or(chrome::Bar::new(), chrome::Bar::titled);
                    bar.flush_end().show(ui, |ui| {
                        if scene.is_none() {
                            return;
                        }
                        let icons = &self.icons;
                        let showing = &mut self.state.show_source;
                        if chrome::TextCell::new("Source")
                            .icon(&icons.source)
                            .selected(*showing)
                            .show(ui)
                            .clicked()
                        {
                            *showing = true;
                        }
                        if chrome::TextCell::new("Preview")
                            .icon(&icons.preview)
                            .selected(!*showing)
                            .show(ui)
                            .clicked()
                        {
                            *showing = false;
                        }
                        chrome::separator(ui, theme::line::SEPARATOR);
                        let debug = chrome::TextCell::new("Debug").icon(&icons.debug);
                        #[cfg(debug_assertions)]
                        debug.toggle(ui, &mut self.state.debug);
                        #[cfg(not(debug_assertions))]
                        ui.add_enabled_ui(false, |ui| debug.toggle(ui, &mut self.state.debug))
                            .inner
                            .on_disabled_hover_text("egui's debug overlay is a dev-build feature");
                        chrome::TextCell::new("Perf")
                            .icon(&icons.perf)
                            .toggle(ui, &mut self.state.show_perf)
                            .on_hover_text("Performance window (⌘B)");
                        chrome::TextCell::new("Actions")
                            .icon(&icons.actions)
                            .toggle(ui, &mut self.state.show_actions)
                            .on_hover_text("What the scene reports happening");
                        // Drawn last, at the far end of a bar filled from the right:
                        // coming and going with the scene's width, it moves none of the others.
                        if last_overflow > 0.5
                            && let Some(size) =
                                window::widened(ui.ctx(), last_overflow + WIDEN_MARGIN)
                        {
                            chrome::separator(ui, theme::line::SEPARATOR);
                            if chrome::TextCell::new("Fit width")
                                .icon(&icons.fit_width)
                                .show(ui)
                                .on_hover_text(
                                    "Widen the window to show the scene without scrolling sideways",
                                )
                                .clicked()
                            {
                                ui.ctx()
                                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                            }
                        }
                    });
                }

                // Between the header and the canvas, which a failure is about:
                // the scenes on it are the last that built, not the ones on disk.
                if let Some(hot) = &self.hot {
                    if playing.is_none() {
                        self.state.build_bar_up = !hot.failures().is_empty();
                    }
                    if self.state.build_bar_up {
                        let top = ui.cursor().top();
                        let can_restart =
                            self.child.as_ref().is_some_and(crash::Child::can_restart);
                        if render_build_bar(ui, hot, &mut self.state.show_build, can_restart) {
                            restart(ui.ctx());
                        }
                        let drawn = ui.cursor().top() - top;
                        if drawn > 0.0 {
                            self.state.build_bar_height = drawn;
                        } else if playing.is_some() {
                            // Its build fixed mid-play, the bar is gone, but its room stays till the end.
                            ui.add_space(self.state.build_bar_height);
                        }
                    }
                }

                if with_plays.is_some() && self.state.plays_apart {
                    // A panel of its own: under the docked one's id, its one bar
                    // would be the height the section docks back at.
                    egui::Panel::bottom("gallery-interactions-apart")
                        .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
                        .resizable(false)
                        .show(ui, |ui| {
                            let running = self.state.plays.running();
                            chrome::Bar::titled("Interactions")
                                .note("in a window of its own")
                                .flush_end()
                                .show(ui, |ui| {
                                    let placed = ui.add_enabled_ui(!running, |ui| {
                                        interactions::placing(
                                            ui,
                                            interactions::Placement::Apart,
                                            &self.icons,
                                        )
                                    });
                                    if placed.inner {
                                        self.state.plays_apart = false;
                                    }
                                });
                        });
                } else if let Some((key, title)) = &with_plays {
                    egui::Panel::bottom("gallery-interactions")
                        .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
                        .resizable(sized)
                        .default_size(250.0)
                        .show(ui, |ui| {
                            let moved = interactions::render_interactions(
                                ui,
                                &mut self.state.plays,
                                key,
                                title,
                                interactions::Placement::Docked,
                                &self.icons,
                            );
                            if moved == Some(interactions::Move::PopOut) {
                                self.state.plays_apart = true;
                            }
                        });
                }

                if let (Some(child), Some(key)) = (&mut self.child, &key) {
                    let draws =
                        !self.state.show_source && held.is_none() && self.globals_error.is_none();
                    let knobs = self.state.knobs.get(key).map_or(&[][..], Vec::as_slice);
                    let globals = self.globals.as_ref().map_or(&[][..], GlobalState::knobs);
                    let play = playing.as_ref().map(|playing| playing.name);
                    child.tell(key, knobs, globals, play, draws && scene.is_some());
                }

                if self.state.show_source {
                    if let Some(scene) = scene {
                        render_source_view(ui, scene.source);
                    }
                } else if let Some(crash) = &held {
                    if let Some(run) = crash::view::render_crash(ui, crash)
                        && let Some(child) = &mut self.child
                    {
                        child.release(&crash.up.scene, run);
                        ui.ctx().request_repaint();
                    }
                } else if let Some(error) = &self.globals_error {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        format!("Catalog globals: {error}"),
                    );
                } else if let (Some(scene), Some(key)) = (scene, &key) {
                    let store = self.state.knobs.entry(key.clone()).or_default();
                    let targets = self.state.targets.entry(key.clone()).or_default();
                    let passes = self.state.passes.entry(key.clone()).or_default();
                    // Cloned rather than borrowed: `GlDeps` below takes `frame` mutably.
                    let wgpu = frame.wgpu_render_state().cloned().map(|state| WgpuDeps {
                        state,
                        targets: passes,
                    });
                    let gl_deps = glow.as_ref().map(|glow| GlDeps {
                        loader: glow.loader.clone(),
                        gl: &glow.gl,
                        register: Box::new(|texture| frame.register_native_glow_texture(texture)),
                        targets,
                    });
                    let composed = self.state.composed.entry(key.clone());
                    let composed = composed.or_insert_with(|| kotlin::stages(true));
                    let globals = self.globals.as_ref();
                    let mut global_writes = Vec::new();
                    let mut overflow = 0.0;
                    let run = self.state.plays.generation(key);
                    let canvas = ui.available_rect_before_wrap();
                    self.state.plays.report_canvas(canvas);
                    let pins = self.state.plays.hold(key, store);
                    // While a play has the window the scene draws on a layer of its own,
                    // just above the shell's, where the play can keep the focus,
                    // as a modal does.
                    //
                    // Only on the frames that layer is the modal one,
                    // which starts a frame after egui is asked to make it so.
                    // Beneath a modal layer, the scene's widget with focus would give it up.
                    // On a layer no `Area` made, with no modal one, egui never finds the pointer:
                    // nothing on it scrolls, and a disabled widget shows no tooltip.
                    let scene_layer =
                        egui::LayerId::new(ui.layer_id().order, egui::Id::unique("gallery-scene"));
                    let on_own_layer =
                        ui.memory(|memory| memory.top_modal_layer()) == Some(scene_layer);
                    if playing.is_some() || on_own_layer {
                        // Ordered before it is first modal.
                        ui.ctx().set_sublayer(ui.layer_id(), scene_layer);
                    }
                    let shell_widgets = playing.is_some().then(|| widget_ids(ui.ctx()));
                    let mut reported = collecting(|| {
                        // A scope with or without the layer, for the scene's
                        // widgets to keep their ids as it changes layer.
                        let mut scope = egui::UiBuilder::new();
                        if on_own_layer {
                            scope = scope.layer_id(scene_layer);
                        }
                        ui.scope_builder(scope, |ui| {
                            // Each play run starts the widgets
                            // under the scene's `Ui` with fresh memory.
                            ui.push_id(run, |ui| {
                                let rendered = look.lifted(|| {
                                    render_canvas_with(
                                        ui,
                                        scene,
                                        store,
                                        &pins,
                                        gl_deps,
                                        wgpu,
                                        composed.as_mut(),
                                        revision,
                                        globals,
                                    )
                                });
                                global_writes = rendered.global_writes;
                                overflow = rendered.overflow;
                            });
                        });
                    });
                    // Once the scene has declared its knobs,
                    // for the next frame to draw with.
                    if let Some(child) = &mut self.child
                        && child.restore(key, store)
                    {
                        ui.ctx().request_repaint();
                    }
                    self.canvas_overflow = Some((key.clone(), overflow));
                    if let Some(shell_widgets) = shell_widgets {
                        let ctx = ui.ctx();
                        let over_scene = if on_own_layer {
                            scene_layer
                        } else {
                            ui.layer_id()
                        };
                        ctx.layer_painter(over_scene)
                            .with_clip_rect(ui.clip_rect())
                            .rect_stroke(
                                canvas,
                                0.0,
                                egui::Stroke::new(2.0, theme::accent::PLAYING),
                                egui::StrokeKind::Inside,
                            );
                        // The scene's widgets are those it made while it drew, wherever
                        // they show: scrolled out of the canvas, or in its own windows.
                        let scene: std::collections::HashSet<egui::Id> = widget_ids(ctx)
                            .difference(&shell_widgets)
                            .copied()
                            .collect();
                        self.state
                            .plays
                            .report_scene(scene.iter().map(|id| id.accesskit_id()).collect());
                        // Parked, the window is the user's.
                        // Beneath a modal layer its widgets take no focus,
                        // and nothing of it there scrolls under the wheel.
                        if self.state.plays.has_window() {
                            // The play's keys are the scene's alone: Tab, arrows or typing
                            // must not land in the window around it. egui moves focus only
                            // among the widgets on the modal layer and above, which wraps Tab
                            // round the scene's as it does headless, where they are all there is.
                            ctx.memory_mut(|memory| memory.set_modal_layer(scene_layer));
                            // egui heeds the modal layer from the next frame on,
                            // so on this one a widget of the shell's can still have focus.
                            if let Some(focused) = ctx.memory(|memory| memory.focused())
                                && !scene.contains(&focused)
                            {
                                match &self.state.scene_focus {
                                    Some(was) => was.take_back(ctx, focused),
                                    None => {
                                        ctx.memory_mut(|memory| memory.surrender_focus(focused));
                                    }
                                }
                            }
                            let focused = ctx
                                .memory(|memory| memory.focused())
                                .filter(|focused| scene.contains(focused));
                            self.state.scene_focus = Some(SceneFocus {
                                widgets: scene,
                                focused,
                            });
                        }
                    }
                    if let Some(globals) = &mut self.globals
                        && !global_writes.is_empty()
                    {
                        match globals.write(global_writes) {
                            Ok(written) => {
                                if written.changed {
                                    ui.ctx().request_repaint();
                                }
                                reported.extend(written.missed);
                            }
                            Err(error) => self.globals_error = Some(error),
                        }
                    }
                    self.state.plays.report(&reported);
                    self.state.actions.extend(key, reported);
                }
            });

        let previous_selection = self.state.selected.clone();
        if !playing {
            handle_navigation(
                ui.ctx(),
                &mut self.state,
                &tree,
                &manifest.scenes,
                text_edit_focus,
            );
        }
        self.reveal_pending |= self.state.selected != previous_selection;
        if sized {
            window::resize(ui.ctx());
        }

        // Timed here, not read from `frame.info().cpu_usage`: eframe reports
        // that per *viewport* redraw, so the perf window's own repaints overwrite it
        // and the meter ends up charging the shell for the instrument.
        // This is the shell's build cost; tessellate and paint sit outside it.
        self.perf
            .lock()
            .expect("perf stats")
            .record(frame_start.elapsed().as_secs_f32());

        if let Some(left) = self.frames_left.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx().request_repaint();
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crash::leave(Leaving::Closed);
        self.finish_shutdown();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // A window that forgets leaves what a remembering one kept as it found it.
        if !self.remembers {
            return;
        }
        // Nothing is written for a reader who chose nothing.
        match self.prose_choice {
            Some(choice) => eframe::set_value(storage, PROSE_CHOICE_KEY, &Some(choice)),
            None if storage.get_string(PROSE_CHOICE_KEY).is_some() => {
                storage.remove_string(PROSE_CHOICE_KEY);
            }
            None => {}
        }
    }

    /// Only what [`save`](eframe::App::save) writes is kept between runs:
    /// panels and windows open as the catalog sets them.
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// Close the window, for its parent to open it again.
fn restart(ctx: &egui::Context) {
    crash::leave(Leaving::Restart);
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

impl<S: SceneSource> Gallery<S> {
    fn finish_shutdown(&mut self) {
        let watchers = [self.watcher.take(), self.kotlin_watcher.take()];
        for watcher in watchers.into_iter().flatten() {
            watcher.stop_and_join();
        }
        if let Some(shutdown) = &self.shutdown {
            shutdown.detach();
        }
    }
}

impl<S: SceneSource> Drop for Gallery<S> {
    fn drop(&mut self) {
        self.finish_shutdown();
    }
}

/// The canvas: the scene, padded off the edges, and none of the shell around it.
/// Left plain — the checkerboard belongs to each [`SceneCtx::stage`], around
/// the component it frames, so a scene's prose reads as prose.
/// Catalog globals style staged content while this canvas retains the gallery style.
///
/// Shared with the headless renderer, which draws it as the whole viewport:
/// a captured PNG is then the same pixels the window shows for a canvas that size,
/// and stays so as the chrome around it changes.
///
/// Scoped by the scene: two of one shape would otherwise derive one id and share the scroll
/// offset, folded stages and widget memory egui keeps under it — the scroll area included,
/// so each scene keeps its own place in the canvas.
#[cfg(test)]
pub(crate) fn render_canvas(
    ui: &mut egui::Ui,
    scene: &SceneEntry,
    store: &mut Vec<KnobState>,
    gl_deps: Option<GlDeps<'_>>,
    wgpu: Option<WgpuDeps<'_>>,
) -> egui::Vec2 {
    render_canvas_at(
        ui,
        scene,
        store,
        gl_deps,
        wgpu,
        SceneRevision::INITIAL,
        None,
    )
    .size
}

// Scene code can replace its UI clip.
// Remember its new shapes so gallery can restore the canvas
// boundary after rendering, before egui appends the scroll bars.
struct PaintScope {
    root: egui::LayerId,
    starts: Vec<(egui::LayerId, usize)>,
}

struct PaintRanges(Vec<(egui::LayerId, std::ops::Range<usize>)>);

impl PaintScope {
    fn begin(ui: &egui::Ui) -> Self {
        let root = ui.layer_id();
        let layers = paint_layers(ui.ctx(), root);
        let starts = ui.ctx().graphics(|graphics| {
            layers
                .into_iter()
                .map(|layer| {
                    let next = graphics.get(layer).map_or(0, |list| list.next_idx().0);
                    (layer, next)
                })
                .collect()
        });
        Self { root, starts }
    }

    fn finish(self, context: &egui::Context) -> PaintRanges {
        let mut layers = paint_layers(context, self.root);
        for &(layer, _) in &self.starts {
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
        let ranges = context.graphics(|graphics| {
            layers
                .into_iter()
                .filter_map(|layer| {
                    let end = graphics.get(layer)?.next_idx().0;
                    let start = self
                        .starts
                        .iter()
                        .find_map(|&(seen, start)| (seen == layer).then_some(start))
                        .unwrap_or(0);
                    (start < end).then_some((layer, start..end))
                })
                .collect()
        });
        PaintRanges(ranges)
    }
}

impl PaintRanges {
    fn clip(self, context: &egui::Context, canvas: egui::Rect) {
        let ranges: Vec<_> = self
            .0
            .into_iter()
            .map(|(layer, range)| {
                let canvas = context
                    .layer_transform_from_global(layer)
                    .map_or(canvas, |transform| transform * canvas);
                (layer, range, canvas)
            })
            .collect();
        context.graphics_mut(|graphics| {
            for (layer, range, canvas) in ranges {
                let Some(list) = graphics.get_mut(layer) else {
                    continue;
                };
                for i in range {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |shape| {
                        shape.clip_rect = shape.clip_rect.intersect(canvas);
                    });
                }
            }
        });
    }
}

/// The widgets registered so far this pass, on every layer.
fn widget_ids(ctx: &egui::Context) -> std::collections::HashSet<egui::Id> {
    ctx.viewport(|viewport| {
        viewport
            .this_pass
            .widgets
            .layers()
            .flat_map(|(_, rects)| rects)
            .map(|widget| widget.id)
            .collect()
    })
}

fn paint_layers(context: &egui::Context, root: egui::LayerId) -> Vec<egui::LayerId> {
    let mut layers = vec![root];
    context.memory(|memory| {
        for layer in memory.layer_ids() {
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
    });
    context.viewport(|viewport| {
        for layer in viewport.this_pass.widgets.layer_ids() {
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
    });
    layers
}

#[cfg(test)]
pub(crate) fn render_canvas_at(
    ui: &mut egui::Ui,
    scene: &SceneEntry,
    store: &mut Vec<KnobState>,
    gl_deps: Option<GlDeps<'_>>,
    wgpu: Option<WgpuDeps<'_>>,
    revision: SceneRevision,
    globals: Option<&GlobalState>,
) -> Rendered {
    render_canvas_with(
        ui,
        scene,
        store,
        &[],
        gl_deps,
        wgpu,
        None,
        revision,
        globals,
    )
}

/// [`render_canvas_at`], holding `pinned` slots against the scene's writes.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a separate borrow of the caller's state"
)]
pub(crate) fn render_canvas_pinned(
    ui: &mut egui::Ui,
    scene: &SceneEntry,
    store: &mut Vec<KnobState>,
    pinned: &[context::Pin],
    gl_deps: Option<GlDeps<'_>>,
    wgpu: Option<WgpuDeps<'_>>,
    kotlin: Option<&mut kotlin::Stages>,
    globals: Option<&GlobalState>,
) -> Rendered {
    fonts::load_families(ui.ctx());
    render_canvas_with(
        ui,
        scene,
        store,
        pinned,
        gl_deps,
        wgpu,
        kotlin,
        SceneRevision::INITIAL,
        globals,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "each is a separate borrow of the caller's state"
)]
fn render_canvas_with(
    ui: &mut egui::Ui,
    scene: &SceneEntry,
    store: &mut Vec<KnobState>,
    pinned: &[context::Pin],
    gl_deps: Option<GlDeps<'_>>,
    wgpu: Option<WgpuDeps<'_>>,
    kotlin: Option<&mut kotlin::Stages>,
    revision: SceneRevision,
    globals: Option<&GlobalState>,
) -> Rendered {
    ui.push_id(scene_key(scene), |ui| {
        // A scene draws in the catalog's own colours and type, never the shell's around it,
        // as its captures do; the spacing the shell sets the canvas up with stays.
        let catalogs = ui.ctx().global_style();
        let style = ui.style_mut();
        style.visuals = catalogs.visuals.clone();
        style.text_styles = catalogs.text_styles.clone();
        style.override_font_id = catalogs.override_font_id.clone();
        style.override_text_style = catalogs.override_text_style.clone();
        let prepared = PaintScope::begin(ui);
        let mut preview_style = globals
            .is_some()
            .then(|| PreviewContextStyleGuard::new(ui.ctx()));
        let inherited_style = ui.style().clone();
        if let Some((entry, bytes)) = globals.map(GlobalState::parts) {
            entry
                .prepare(bytes, ui)
                .expect("gallery validated catalog globals before rendering");
        }
        if let Some(style) = &mut preview_style {
            style.prepared();
        }
        let content_style = ui.style().clone();
        ui.set_style(inherited_style.clone());
        let prepared = prepared.finish(ui.ctx());

        let scene_fade = ui.spacing().scroll.fade;
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let output = egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            // The canvas edge abuts shell panels, so only nested scene scrollers need a fade.
            ui.spacing_mut().scroll.fade = scene_fade;
            let scope = PaintScope::begin(ui);
            let ((declared, written), global_writes, panicked) = egui::Frame::new()
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    let mut ctx = SceneCtx::with_globals(
                        store,
                        gl_deps,
                        wgpu,
                        revision,
                        globals,
                        Some(context::StageStyles::new(
                            inherited_style.clone(),
                            content_style.clone(),
                        )),
                    );
                    ctx.pin(pinned);
                    ctx.lend_kotlin(kotlin);
                    prose::mark_root(ui);
                    (scene.render)(&mut ctx, ui);
                    let panicked = ctx.take_panic();
                    if let Some(panic) = &panicked
                        && !panic.in_kotlin
                    {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("The scene panicked: {panic}"),
                        );
                    }
                    (ctx.finish(), ctx.take_global_writes(), panicked)
                })
                .inner;
            if written {
                ui.ctx().request_repaint();
            }
            // Drop knobs the scene stopped declaring this frame.
            store.truncate(declared);
            (scope.finish(ui.ctx()), global_writes, panicked)
        });
        let (painted, global_writes, panicked) = output.inner;
        prepared.clip(ui.ctx(), output.inner_rect);
        painted.clip(ui.ctx(), output.inner_rect);
        Rendered {
            size: output.content_size,
            overflow: (output.content_size.x - output.inner_rect.width()).max(0.0),
            global_writes,
            panicked,
        }
    })
    .inner
}

/// A rendered canvas: its content size,
/// the catalog globals its scene wrote, and its panic.
pub(crate) struct Rendered {
    pub(crate) size: egui::Vec2,
    /// How much wider the content is than the canvas shows,
    /// scrolled sideways for the rest.
    pub(crate) overflow: f32,
    pub(crate) global_writes: Vec<GlobalWrite>,
    pub(crate) panicked: Option<context::ScenePanic>,
}

struct PreviewContextStyleGuard {
    context: egui::Context,
    preference: egui::ThemePreference,
    /// By theme, to put back.
    styles: [Arc<egui::Style>; 2],
    /// By theme, as the scene found them.
    found: [Arc<egui::Style>; 2],
}

impl PreviewContextStyleGuard {
    fn new(context: &egui::Context) -> Self {
        let styles = theme::THEMES.map(|theme| context.style_of(theme));
        Self {
            context: context.clone(),
            preference: context.options(|options| options.theme_preference),
            found: styles.clone(),
            styles,
        }
    }

    /// What the globals changed is the catalog's,
    /// not a click in a colour picker.
    fn prepared(&mut self) {
        self.found = theme::THEMES.map(|theme| self.context.style_of(theme));
    }
}

impl Drop for PreviewContextStyleGuard {
    fn drop(&mut self) {
        for (at, theme) in theme::THEMES.into_iter().enumerate() {
            let (mut style, found) = (self.styles[at].clone(), &self.found[at]);
            let mut left = self.context.style_of(theme);
            let numbers = left.visuals.numeric_color_space;
            if numbers != found.visuals.numeric_color_space {
                // A scene that sets a style of its own changes more than a click does.
                theme::show_numbers_as(&mut left, found.visuals.numeric_color_space);
                if left == *found {
                    theme::show_numbers_as(&mut style, numbers);
                }
            }
            self.context.set_style_of(theme, style);
        }
        self.context.set_theme(self.preference);
    }
}

/// What every level of the sidebar draws against,
/// gathered because none of it changes on the way down.
#[derive(Clone, Copy)]
struct Sidebar<'a> {
    scenes: &'a [SceneEntry],
    icons: &'a Icons,
    filter: &'a str,
    collapsed: &'a Collapsed,
    reveal: Option<&'a str>,
}

/// Render a tree node, honouring the filter: a group stays if its name
/// or a descendant matches, and a matched ancestor shows all its descendants.
/// Single-scene default groups render as flat leaves;
/// others as collapsible headers (folder icon over the triangle,
/// auto-expanded while filtering).
fn render_node(
    ui: &mut egui::Ui,
    node: &TreeNode,
    sidebar: &Sidebar<'_>,
    selected: &mut Option<String>,
    ancestor_matched: bool,
    at_root: bool,
) {
    let Sidebar {
        scenes,
        icons,
        filter,
        collapsed,
        reveal,
    } = *sidebar;
    let filtering = !filter.is_empty();
    for (name, child) in &node.children {
        let name_matches = filtering && fuzzy(name, filter);
        if filtering
            && !ancestor_matched
            && !name_matches
            && !node_matches(name, child, scenes, filter)
        {
            continue;
        }
        let descend = ancestor_matched || name_matches;
        let default_leaf =
            child.children.is_empty() && child.scenes.len() == 1 && scenes[child.scenes[0]].default;
        if default_leaf {
            leaf(ui, name, &scenes[child.scenes[0]], selected, icons);
        } else {
            let mut header = egui::CollapsingHeader::new(name);
            let forced_open =
                filtering || reveal.is_some_and(|key| tree_contains(child, scenes, key));
            header = if forced_open {
                header.open(Some(true))
            } else {
                header.default_open(!collapsed.folds(name, at_root))
            };
            let style = ui.style().clone();
            // egui ties full-width headers to frames; keep the hit area without the paint.
            let visuals = ui.visuals_mut();
            visuals.collapsing_header_frame = true;
            for widget in [
                &mut visuals.widgets.noninteractive,
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
                &mut visuals.widgets.open,
            ] {
                widget.weak_bg_fill = egui::Color32::TRANSPARENT;
                widget.bg_stroke = egui::Stroke::NONE;
            }
            // Under the header, its hover fill as a scene row paints its own: across the whole
            // scroll area, square. The frame's paint is off, so egui paints none.
            let fill = chrome::RowFill::reserve(ui);
            let resp = header.show(ui, |ui| {
                ui.set_style(style.clone());
                render_node(ui, child, sidebar, selected, descend, false);
            });
            ui.set_style(style);
            let row = egui::Rect::from_x_y_ranges(
                ui.clip_rect().x_range(),
                resp.header_response.rect.y_range(),
            );
            // Lit where the reader is, by the pointer or by Tab.
            let here = resp.header_response.hovered() || resp.header_response.has_focus();
            fill.paint(
                ui,
                row,
                chrome::RowState::of(false, here, chrome::RowState::Rest),
            );
            let hr = resp
                .header_response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .rect;
            let rect = egui::Rect::from_center_size(
                egui::pos2(hr.left() + theme::size::ICON / 2.0, hr.center().y),
                egui::Vec2::splat(theme::size::ICON),
            );
            icons
                .folder
                .paint(ui.painter(), rect, theme::accent::FOLDER);
        }
    }
    for &i in &node.scenes {
        if filtering && !ancestor_matched && !fuzzy(scenes[i].name, filter) {
            continue;
        }
        let label = scene_title(scenes[i].name);
        leaf(ui, &label, &scenes[i], selected, icons);
    }
}

/// What the sidebar says in place of a tree its filter left nothing of:
/// that the filter did it, and a way back. Whether the reader asked to clear the filter.
fn no_scene_matches(ui: &mut egui::Ui, filter: &str) -> bool {
    ui.spacing_mut().item_spacing.y = theme::space::ITEM;
    ui.weak(format!("No scene matches “{filter}”."));
    ui.button("Clear filter")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A play's name as the shell shows it, read as a sentence: its function's words.
/// Reports, recipes and the command line keep the function's name, which is what names the play.
pub(crate) fn play_title(name: &str) -> String {
    tree::sentence(&name.replace('_', " "))
}

fn tree_contains(node: &TreeNode, scenes: &[SceneEntry], key: &str) -> bool {
    node.scenes.iter().any(|&i| scene_key(&scenes[i]) == key)
        || node
            .children
            .values()
            .any(|child| tree_contains(child, scenes, key))
}

/// The egui id of the sidebar filter box, so Cmd+F can focus it.
fn filter_id() -> egui::Id {
    egui::Id::unique("gallery-filter")
}

/// Room beside a scene the window is widened for,
/// so it doesn't end at the window's edge.
const WIDEN_MARGIN: f32 = 16.0;

const FOCUS_FILTER: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);

/// Global commands run before layout so panel toggles and filter focus apply immediately.
fn handle_shortcuts(ctx: &egui::Context, state: &mut ShellState) {
    if ctx.input_mut(|i| i.consume_shortcut(&FOCUS_FILTER)) {
        ctx.memory_mut(|m| m.request_focus(filter_id()));
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) {
        state.show_perf = !state.show_perf;
    }
    let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    if ctx.input_mut(|i| i.consume_key(cmd_shift, egui::Key::L)) {
        state.show_scenes = !state.show_scenes;
    }
    if ctx.input_mut(|i| i.consume_key(cmd_shift, egui::Key::R)) {
        state.show_controls = !state.show_controls;
    }
}

/// Widgets consume handled events first;
/// only the remaining presses reach gallery navigation.
fn handle_navigation(
    ctx: &egui::Context,
    state: &mut ShellState,
    tree: &TreeNode,
    scenes: &[SceneEntry],
    text_edit_focus: Option<egui::Id>,
) {
    let text_edit_owns_tab = text_edit_focus
        .is_some_and(|id| ctx.viewport(|viewport| viewport.this_pass.used_ids.contains_key(&id)));
    let mut presses = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let navigation = match key {
                egui::Key::Escape => modifiers.matches_logically(egui::Modifiers::NONE),
                egui::Key::Tab => {
                    !text_edit_owns_tab && (modifiers.is_none() || modifiers.shift_only())
                }
                _ => false,
            };
            if navigation {
                presses.push((*key, modifiers.shift));
            }
            !navigation
        });
    });
    for (key, backwards) in presses {
        if key == egui::Key::Escape {
            state.filter.clear();
        } else {
            cycle_scene(state, tree, scenes, backwards);
        }
        ctx.request_repaint();
    }
}

fn cycle_scene(state: &mut ShellState, tree: &TreeNode, scenes: &[SceneEntry], backwards: bool) {
    let mut order = Vec::new();
    visible_scenes(tree, scenes, &state.filter, false, &mut order);
    let keys: Vec<String> = order.iter().map(|&i| scene_key(&scenes[i])).collect();
    if keys.is_empty() {
        return;
    }
    let current = state
        .selected
        .as_deref()
        .and_then(|key| keys.iter().position(|k| k == key));
    let idx = match current {
        Some(pos) if !backwards => (pos + 1) % keys.len(),
        Some(pos) => (pos + keys.len() - 1) % keys.len(),
        None => 0,
    };
    state.selected = Some(keys[idx].clone());
}

/// A selectable scene leaf with its component icon.
/// `label` is the display text — the group title for a file's default scene,
/// the start-cased scene name for additional (named) scenes.
fn leaf(
    ui: &mut egui::Ui,
    label: &str,
    scene: &SceneEntry,
    selected: &mut Option<String>,
    icons: &Icons,
) {
    let key = scene_key(scene);
    let is_selected = selected.as_deref() == Some(key.as_str());
    // Its fill is painted by hand under it, across the whole scroll area, square:
    // the button's own would stop at the tree's inset, rounded.
    let fill = chrome::RowFill::reserve(ui);
    let response = ui
        .push_id(&key, |ui| {
            ui.spacing_mut().button_padding.x = 0.0;
            let row = egui::vec2(ui.available_width(), theme::size::ROW);
            chrome::tinted_icon_button(ui, &icons.app, theme::accent::SCENE, label, |button| {
                button.frame(false).min_size(row)
            })
        })
        .inner;
    let row = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), response.rect.y_range());
    // Lit where the reader is, by the pointer or by Tab.
    let here = response.hovered() || response.has_focus();
    fill.paint(
        ui,
        row,
        chrome::RowState::of(is_selected, here, chrome::RowState::Rest),
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, label));
    let clicked = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked();
    if clicked {
        *selected = Some(key);
    }
}

/// Render a scene's captured source with Rust syntax highlighting (egui_extras' built-in highlighter).
fn render_source_view(ui: &mut egui::Ui, source: &str) {
    let theme = egui_extras::syntax_highlighting::CodeTheme::dark(12.0);
    let job =
        egui_extras::syntax_highlighting::highlight(ui.ctx(), ui.style(), &theme, source, "rs");
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(
                    egui::Label::new(job)
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .selectable(true),
                );
            });
        });
}

/// Paint a transparency checkerboard across `rect` (the preview canvas background).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "tile counts are small, non-negative screen dimensions"
)]
/// The backdrop a [`SceneCtx::stage`](crate::SceneCtx::stage) sits on,
/// so transparency and bounds read against the shell.
/// Shapes rather than paint: a fitted stage learns its rect
/// only after drawing, and fills in a slot reserved before it.
pub(crate) fn checkerboard(rect: egui::Rect, checkerboard: Checkerboard) -> Vec<egui::Shape> {
    const SIZE: f32 = 12.0;
    let colors = checkerboard_colors(checkerboard);

    let cols = (rect.width() / SIZE + 1.0) as usize;
    let rows = (rect.height() / SIZE + 1.0) as usize;
    let mut tiles = Vec::with_capacity(rows * cols);
    for row in 0..rows {
        for col in 0..cols {
            let corner = egui::pos2(
                rect.min.x + col as f32 * SIZE,
                rect.min.y + row as f32 * SIZE,
            );
            // Clamp, so the last row and column stop at the edge instead of overhanging it.
            let tile = egui::Rect::from_min_size(corner, egui::Vec2::splat(SIZE)).intersect(rect);
            let color = colors[(row + col) % 2];
            tiles.push(egui::Shape::rect_filled(tile, 0.0, color));
        }
    }
    tiles
}

fn checkerboard_colors(checkerboard: Checkerboard) -> [egui::Color32; 2] {
    match checkerboard {
        Checkerboard::Light => [
            egui::Color32::from_rgb(0xC8, 0xC8, 0xC8),
            egui::Color32::from_rgb(0xDE, 0xDE, 0xDE),
        ],
        Checkerboard::Dark => [
            egui::Color32::from_rgb(0x25, 0x25, 0x25),
            egui::Color32::from_rgb(0x35, 0x35, 0x35),
        ],
    }
}

// --- Panel chrome ---

/// A collapsed side panel shrinks to this width
/// — a rail just wide enough for the expand caret.
const RAIL_W: f32 = 30.0;

const PERF_TITLE: &str = "Performance";

/// A collapsed side panel: a thin full-height rail whose header cap holds
/// only the expand caret, pointing back toward the canvas,
/// and the panel's `name` down the rail under it.
///
/// Clicking it flips `open` on. `on_left` picks the side
/// (and thus which edge the caret hugs); the caller keeps
/// its own always-shown counterpart.
///
/// `id` must differ from the expanded panel's: egui persists panel size
/// per id, so a shared id would let this rail's pinned `RAIL_W`
/// overwrite the expanded panel's remembered width.
fn collapsed_panel(
    ui: &mut egui::Ui,
    id: &'static str,
    name: &str,
    on_left: bool,
    tooltip: &str,
    open: &mut bool,
) {
    let panel = if on_left {
        egui::Panel::left(id)
    } else {
        egui::Panel::right(id)
    };
    let dir = if on_left { Caret::Right } else { Caret::Left };
    panel
        .resizable(false)
        .exact_size(RAIL_W)
        .frame(egui::Frame::NONE.fill(theme::surface::PANEL))
        .show(ui, |ui| {
            if panel_toggle(ui, tooltip, dir, on_left)
                .on_hover_text(tooltip)
                .clicked()
            {
                *open = true;
            }
            // The rest of the rail opens the panel too, named for it.
            let rail = ui.available_rect_before_wrap();
            let body = ui
                .interact(rail, ui.scope_id().with("rail-body"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tooltip);
            body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if body.clicked() {
                *open = true;
            }
            let ink = if body.hovered() {
                theme::text::NORMAL
            } else {
                theme::text::FAINT
            };
            let font = chrome::title_font(ui);
            let galley = ui.painter().layout_no_wrap(name.to_owned(), font, ink);
            // A quarter turn back reads bottom to top, the letters' feet toward the right:
            // the line runs up from where it starts, its height laid to the right of that.
            let start = egui::pos2(
                rail.center().x - galley.size().y / 2.0,
                rail.top() + theme::space::INSET + galley.size().x,
            );
            ui.painter().add(
                egui::epaint::TextShape::new(start, galley, ink)
                    .with_angle(-std::f32::consts::FRAC_PI_2),
            );
        });
}

/// One hit target for a panel header's caret, title, and remaining width.
fn panel_toggle(ui: &mut egui::Ui, label: &str, dir: Caret, caret_right: bool) -> egui::Response {
    let area = ui.available_rect_before_wrap();
    let bounds = egui::Rect::from_min_size(area.min, egui::vec2(area.width(), theme::size::HEADER));
    chrome::Bar::new().show_leading(ui, |header| {
        let response = header
            .interact(
                bounds,
                header.scope_id().with("panel-toggle"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, header.is_enabled(), label)
        });
        // The caret's middle a caret's half in from the bar's padding,
        // the title at the padding: as far in as every other header's title.
        const CARET_HALF: f32 = 3.0;
        let inset = theme::space::INSET;
        let x = if caret_right {
            bounds.right() - inset - CARET_HALF
        } else {
            bounds.left() + inset + CARET_HALF
        };
        paint_caret(
            header.painter(),
            egui::pos2(x, bounds.center().y),
            dir,
            if response.hovered() {
                theme::text::NORMAL
            } else {
                theme::text::FAINT
            },
        );
        if bounds.width() > RAIL_W {
            let after_caret = 2.0 * CARET_HALF + theme::space::INLINE * 1.5;
            let x = bounds.left() + inset + if caret_right { 0.0 } else { after_caret };
            header.painter().text(
                egui::pos2(x, bounds.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                chrome::title_font(header),
                theme::text::NORMAL,
            );
        }
        response
    })
}

/// Which way a collapse [`caret`] points.
#[derive(Clone, Copy)]
pub(crate) enum Caret {
    Left,
    Right,
    Down,
}

/// A [`caret`] at rest. A stage's caption draws one on the canvas,
/// which is the catalog's, so it keeps its own colours and not the shell's theme.
const CARET_AT_REST: egui::Color32 = egui::Color32::from_gray(0x6f);

/// A small collapse/expand caret pointing in `dir`, muted until hovered.
/// Returns its click response so the caller owns the toggle.
pub(crate) fn caret(ui: &mut egui::Ui, dir: Caret) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::click());
    let color = if resp.hovered() {
        egui::Color32::WHITE
    } else {
        CARET_AT_REST
    };
    paint_caret(ui.painter(), rect.center(), dir, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_caret(painter: &egui::Painter, c: egui::Pos2, dir: Caret, color: egui::Color32) {
    let pts = match dir {
        Caret::Right => vec![
            egui::pos2(c.x - 2.0, c.y - 3.0),
            egui::pos2(c.x - 2.0, c.y + 3.0),
            egui::pos2(c.x + 3.0, c.y),
        ],
        Caret::Left => vec![
            egui::pos2(c.x + 2.0, c.y - 3.0),
            egui::pos2(c.x + 2.0, c.y + 3.0),
            egui::pos2(c.x - 3.0, c.y),
        ],
        Caret::Down => vec![
            egui::pos2(c.x - 3.0, c.y - 2.0),
            egui::pos2(c.x + 3.0, c.y - 2.0),
            egui::pos2(c.x, c.y + 3.0),
        ],
    };
    painter.add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
}

/// Apply the gallery's style tweaks onto `style`, in place:
/// square (un-rounded) widgets, roomier button padding, and a pointer cursor over buttons.
/// It never touches colours, so each theme keeps its own palette.
///
/// Applied to every theme before the host's `setup` runs; [`run`]
/// documents the extend / replace / drop levels that ordering buys.
pub fn apply_default_style(style: &mut egui::Style) {
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    for widget in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::ZERO;
    }
}

/// Run the gallery as a native eframe window over the given scene source.
/// `setup` runs once with the freshly created egui context, after [`apply_default_style`]
/// has run over every theme — so a host can:
///
/// - **keep** the gallery look — touch nothing (just register asset loaders,
///   e.g. `gallery::egui_extras::install_image_loaders`);
/// - **extend** it — `ctx.all_styles_mut(|style| ...)`, e.g. recolour `visuals.selection.bg_fill`;
/// - **replace** it — `ctx.all_styles_mut(|style| *style = my_style)`;
/// - **drop** it — `ctx.all_styles_mut(|style| *style = egui::Style::default())` for plain egui.
pub fn run<S: SceneSource + 'static>(
    title: &str,
    source: S,
    settings: Settings,
    setup: impl FnOnce(&egui::Context) + 'static,
) -> eframe::Result {
    let name = settings.title.as_deref().unwrap_or(title).to_owned();
    let title = launcher::window_title(&name);
    let options = RunOptions {
        reader: Some(name),
        remembers: true,
        ..RunOptions::default()
    };
    run_with(&title, source, settings, setup, options)
}

/// Everything a fresh egui context needs before a scene draws into it.
/// Shared by the window and the headless renderer — a scene that resolves
/// its glyphs and its asset loaders in one and not the other
/// would make a render a picture of the wrong thing.
///
/// Bundled Noto fallbacks first (so glyphs the default faces lack resolve),
/// then gallery style, then `setup` — which can layer over, replace,
/// or drop either (levels in the [`run`] docs).
fn install_context(cc: &eframe::CreationContext<'_>, setup: impl FnOnce(&egui::Context)) {
    fonts::install(&cc.egui_ctx);
    cc.egui_ctx.all_styles_mut(apply_default_style);
    setup(&cc.egui_ctx);
}

/// What the launcher knows and the shell cannot ask for; an ordinary session sets none of it.
/// `frames` renders exactly that many and exits, which is what makes
/// two profiles comparable; `scene` is the one to measure, already
/// resolved to a whole key — the launcher matches the pattern while
/// it can still report a miss and exit, rather than from inside the first frame.
/// `hot` is the rebuild cycle the launcher's watcher reports into,
/// or the failed build a window was opened again in spite of;
/// `watcher` is the work itself, owned by the app so it can
/// be joined before graphics teardown.
#[derive(Default)]
pub(crate) struct RunOptions {
    pub(crate) frames: Option<u32>,
    pub(crate) scene: Option<String>,
    pub(crate) hot: Option<HotStatus>,
    pub(crate) watcher: Option<HotWatcher>,
    /// As `watcher`, for the `[kotlin]` module.
    pub(crate) kotlin_watcher: Option<HotWatcher>,
    /// The catalog's `[render] prose_scale`.
    pub(crate) prose_scale: Option<f32>,
    /// What names where the catalog's reader's choices are kept: its `id`, or its package's name.
    pub(crate) reader: Option<String>,
    /// Whether the window takes its reader's choice from the last run and keeps it for the next.
    pub(crate) remembers: bool,
    /// `Some` in a window whose parent opens it again after a crash.
    pub(crate) child: Option<crash::Child>,
}

pub(crate) fn run_with<S: SceneSource + 'static>(
    title: &str,
    source: S,
    settings: Settings,
    setup: impl FnOnce(&egui::Context) + 'static,
    options: RunOptions,
) -> eframe::Result {
    let shutdown = Shutdown::install();
    let renderer = match settings.renderer {
        Renderer::Wgpu => eframe::Renderer::Wgpu,
        Renderer::Glow => eframe::Renderer::Glow,
    };
    // Only under wgpu, whose render pass this count is about. glow reads the same field to
    // constrain glutin's search for a config (`with_multisampling` above zero), where asking
    // for one sample is not the same as asking for none — and no wgpu pipeline is built there
    // to match anyway.
    let multisampling = match settings.renderer {
        Renderer::Wgpu => {
            u16::try_from(MSAA_SAMPLES).expect("a sample count is a small power of two")
        }
        Renderer::Glow => 0,
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1280.0, 720.0 + window::TITLE_BAR_H])
        .with_min_inner_size(window::MIN_SIZE)
        .with_decorations(false);
    if let Some(icon) = &settings.window_icon {
        viewport = viewport.with_icon(icon.clone());
    }
    let kept_at = options.reader.as_deref().and_then(reader_storage);
    let remembers = options.remembers && kept_at.is_some();
    // Always a path: given none, eframe makes a directory by the window's title
    // as it starts. A file is made only by a save, which a window that forgets skips.
    let persistence_path = kept_at.or_else(|| reader_storage("unnamed"));
    let warming_up = Cell::new(None);
    let app: eframe::AppCreator<'_> = Box::new(|cc| {
        install_context(cc, setup);
        kotlin::redraw(cc);
        // Only where a parent opens the window again if that ends it.
        warming_up.set(options.child.as_ref().and_then(kotlin::warm_up));
        // `cc.get_proc_address` is `Some` under glow — the version-agnostic GL loader
        // that reaches scenes as `SceneCtx::gl_loader`. `cc.gl` is gallery's
        // own context for `offscreen` FBOs.
        let mut gallery =
            Gallery::new(source, settings, cc.get_proc_address.clone(), cc.gl.clone());
        gallery.frames_left = options.frames;
        if let Some(scale) = options.prose_scale {
            gallery.prose_scale = scale;
        }
        gallery.remembers = remembers;
        let catalogs = gallery.prose_scale;
        gallery.prose_choice = cc
            .storage
            .filter(|_| remembers)
            .and_then(|kept| eframe::get_value::<Option<f32>>(kept, PROSE_CHOICE_KEY))
            .flatten()
            .filter(|scale| prose::SCALES.contains(scale))
            // One the catalog has since made its own is no choice over it.
            .filter(|scale| (scale - catalogs).abs() >= f32::EPSILON);
        gallery.scene_request = options.scene;
        gallery.hot = options.hot;
        gallery.watcher = options.watcher;
        gallery.kotlin_watcher = options.kotlin_watcher;
        gallery.shutdown = Some(shutdown);
        gallery.child = options.child;
        Ok(Box::new(gallery))
    });
    let app = RefCell::new(Some(app));
    let open = |wgpu_setup| {
        let mut native = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer,
            multisampling,
            persist_window: false,
            persistence_path: persistence_path.clone(),
            // A capture has only the catalog's fonts,
            // and the window shows what a capture will.
            system_font_fallback: false,
            ..Default::default()
        };
        native.wgpu_options.wgpu_setup = wgpu_setup;
        let app = |cc: &eframe::CreationContext<'_>| {
            let app = app.take().expect("BUG: a second window");
            app(cc)
        };
        eframe::run_native(title, native, Box::new(app))
    };
    let usual = eframe::egui_wgpu::WgpuSetup::without_display_handle();
    let shared = (renderer == eframe::Renderer::Wgpu)
        .then(|| kotlin::shared_with_skia(&usual))
        .flatten();
    let opened = shared.and_then(|shared| {
        let gpu = shared.adapter.get_info().name;
        match open(shared.into()) {
            // It was picked before there was a window to ask about.
            Err(eframe::Error::Wgpu(why)) if app.borrow().is_some() => {
                kotlin::not_shared(format!("{gpu} can't show the window: {why}"));
                None
            }
            opened => Some(opened),
        }
    });
    let opened = opened.unwrap_or_else(|| open(usual));
    // If the process ends next, its libraries clean up
    // what Kotlin may still be starting with.
    if let Some(warming_up) = warming_up.take() {
        join_within(STARTING_GRACE, warming_up);
    }
    if let Some(asked) = opened.as_ref().err().and_then(asks_for_a_driver) {
        asked.report();
    }
    opened
}

/// What to tell of a window that wgpu found nothing
/// to draw with: its own error, as a host's `main` prints it,
/// doesn't mention drivers.
fn asks_for_a_driver(why: &eframe::Error) -> Option<diagnostic::Diagnostic> {
    use eframe::egui_wgpu::WgpuError;

    let eframe::Error::Wgpu(WgpuError::CreateSurfaceError(_) | WgpuError::RequestAdapterError(_)) =
        why
    else {
        return None;
    };
    let told = diagnostic::Diagnostic::new("wgpu found nothing to draw the window with");
    let told = look_for_a_driver(told)
        .hint("if there is one, check that it can show a window on this display");
    Some(told)
}

/// `failure`, of wgpu finding nothing to draw with, and what to do about it.
fn look_for_a_driver(failure: diagnostic::Diagnostic) -> diagnostic::Diagnostic {
    failure
        .hint("check that there is a graphics driver that it can find")
        .hint(concat!(
            "in a dev shell of Nix's outside NixOS, name the machine's, ",
            r#"as under "Graphics drivers under Nix" in "#,
            "https://github.com/kubijo/rs-gallery/blob/main/docs/window.md",
        ))
}

/// Wait for `thread` to end, for `grace` at most.
fn join_within(grace: Duration, thread: std::thread::JoinHandle<()>) {
    let until = Instant::now() + grace;
    while !thread.is_finished() {
        if Instant::now() >= until {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    _ = thread.join();
}

/// Register one catalog-global type for [`Linked`]. Invoke at crate root.
#[macro_export]
macro_rules! catalog_globals {
    ($globals:ty) => {
        #[doc(hidden)]
        type __GalleryGlobals = $globals;

        $crate::inventory::submit! {
            $crate::GlobalEntry::of::<$globals>()
        }
    };
}

/// Generate a scenes dylib from the discovered `*.scene.rs` files.
///
/// Use `gallery::scenes_dylib!();`, or pass a catalog-global type.
#[macro_export]
macro_rules! scenes_dylib {
    () => {
        include!(concat!(env!("OUT_DIR"), "/gallery_scenes.rs"));

        #[unsafe(no_mangle)]
        pub fn __gallery_manifest() -> $crate::Manifest {
            $crate::__in_scenes_dylib();
            $crate::Manifest {
                scenes: $crate::inventory::iter::<$crate::SceneEntry>()
                    .copied()
                    .collect(),
                groups: $crate::inventory::iter::<$crate::SceneGroupMeta>()
                    .copied()
                    .collect(),
            }
        }

        #[unsafe(no_mangle)]
        pub fn __gallery_globals() -> ::core::option::Option<$crate::GlobalEntry> {
            ::core::option::Option::None
        }

        $crate::__gallery_shared_exports!();
    };
    ($globals:ty) => {
        $crate::catalog_globals!($globals);
        include!(concat!(env!("OUT_DIR"), "/gallery_scenes.rs"));

        #[unsafe(no_mangle)]
        pub fn __gallery_manifest() -> $crate::Manifest {
            $crate::__in_scenes_dylib();
            $crate::Manifest {
                scenes: $crate::inventory::iter::<$crate::SceneEntry>()
                    .copied()
                    .collect(),
                groups: $crate::inventory::iter::<$crate::SceneGroupMeta>()
                    .copied()
                    .collect(),
            }
        }

        #[unsafe(no_mangle)]
        pub fn __gallery_globals() -> ::core::option::Option<$crate::GlobalEntry> {
            ::core::option::Option::Some($crate::GlobalEntry::of::<$globals>())
        }

        $crate::__gallery_shared_exports!();
    };
}

/// A scenes dylib's plays, and the entry points that send its actions and its panics to the host.
#[doc(hidden)]
#[macro_export]
macro_rules! __gallery_shared_exports {
    () => {
        #[unsafe(no_mangle)]
        pub fn __gallery_plays() -> ::std::vec::Vec<$crate::PlayEntry> {
            $crate::inventory::iter::<$crate::PlayEntry>()
                .copied()
                .collect()
        }

        #[unsafe(no_mangle)]
        pub fn __gallery_report_actions_to(host: fn(::std::string::String)) {
            $crate::__report_actions_to(host);
        }

        #[unsafe(no_mangle)]
        pub fn __gallery_report_panics_to(host: fn(::std::option::Option<::std::string::String>)) {
            $crate::__report_panics_to(host);
        }
    };
}

/// Scene fixtures shared by the tests here and in [`tree`].
#[cfg(test)]
pub(crate) mod test_support {
    use crate::{SceneCtx, SceneEntry, SceneGroupMeta};

    fn noop(_: &mut SceneCtx, _: &mut egui::Ui) {}

    pub(crate) fn scene(
        name: &'static str,
        module_path: &'static str,
        default: bool,
    ) -> SceneEntry {
        SceneEntry {
            render: noop,
            name,
            module_path,
            default,
            order: u32::MAX,
            source: "",
        }
    }

    /// A save that lands `MS` milliseconds of the scene's clock after Save is clicked.
    pub(crate) fn saves_after<const MS: u64>(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        let id = ui.make_persistent_id("saving-since");
        let now = ui.input(|input| input.time);
        let mut since = ui.data_mut(|data| data.get_temp::<f64>(id));
        if ui.button("Save").clicked() {
            since = Some(now);
        }
        if let Some(since) = since {
            #[expect(clippy::cast_precision_loss, reason = "a delay of milliseconds")]
            let due = MS as f64 / 1000.0;
            if now - since < due {
                ui.label("Saving");
                ui.ctx().request_repaint();
            } else {
                ui.label("Saved");
            }
            ui.data_mut(|data| data.insert_temp(id, since));
        }
    }

    /// A directory of this test process's own under `GALLERY_TEST_DIR` or the temp dir's
    /// `gallery-tests`, so two test runs at once never clear each other's files.
    ///
    /// Canonical, as the paths reported are: macOS's temp dir is under a `/var` that links to
    /// `/private/var`. Those left by processes that exited and began over an hour ago are cleared
    /// on the way; a failed test's files stay a while to look at.
    pub(crate) fn temp_dir() -> camino::Utf8PathBuf {
        /// What tells a directory's process still runs.
        const LOCK: &str = "lock";
        /// How long a directory stays once its process began.
        const KEPT: std::time::Duration = std::time::Duration::from_secs(60 * 60);
        /// The directory, and the lock on it that tells it is in use: held until the process
        /// exits, however it exits.
        static OWN: std::sync::LazyLock<(camino::Utf8PathBuf, std::fs::File)> =
            std::sync::LazyLock::new(|| {
                let all = std::env::var_os("GALLERY_TEST_DIR").map_or_else(
                    || std::env::temp_dir().join("gallery-tests"),
                    std::path::PathBuf::from,
                );
                std::fs::create_dir_all(&all).expect("the test processes' directory");
                let all = camino::Utf8PathBuf::from_path_buf(
                    all.canonicalize().expect("the test processes' directory"),
                )
                .expect("a UTF-8 test processes' directory");
                let old = |path: &std::path::Path| {
                    std::fs::metadata(path)
                        .and_then(|made| made.modified())
                        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT))
                };
                for left in std::fs::read_dir(&all).into_iter().flatten().flatten() {
                    let dir = left.path();
                    let lock = dir.join(LOCK);
                    let gone = match std::fs::File::open(&lock) {
                        Ok(held) => old(&lock) && held.try_lock().is_ok(),
                        // Being made, or its process died making it.
                        Err(_) => old(&dir),
                    };
                    if gone {
                        _ = std::fs::remove_dir_all(&dir);
                    }
                }
                let dir = tempfile::Builder::new()
                    .prefix("")
                    .tempdir_in(&all)
                    .expect("a directory of this process's own")
                    .keep();
                // Locked before it is in place, so no other process ever finds it unlocked.
                let staged = dir.join("lock-staged");
                let lock = std::fs::File::create(&staged).expect("a lock");
                lock.lock().expect("locked");
                std::fs::rename(&staged, dir.join(LOCK)).expect("in place");
                let dir = camino::Utf8PathBuf::from_path_buf(dir).expect("a UTF-8 directory");
                (dir, lock)
            });
        OWN.0.clone()
    }

    pub(crate) fn ordered(name: &'static str, order: u32) -> SceneEntry {
        SceneEntry {
            order,
            ..scene(name, "m", false)
        }
    }

    pub(crate) fn group(module_path: &'static str, title: &'static str) -> SceneGroupMeta {
        SceneGroupMeta { module_path, title }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::test_support::{group, scene};

    #[test]
    fn window_identity_is_optional_and_set_by_the_builders() {
        let defaults = Settings::new(Renderer::Wgpu);
        assert!(defaults.title.is_none());
        assert!(defaults.window_icon.is_none());

        let icon = Arc::new(egui::IconData {
            rgba: [0x12, 0x34, 0x56, 0xFF].repeat(16),
            width: 4,
            height: 4,
        });
        let settings = Settings::new(Renderer::Wgpu)
            .title("components")
            .window_icon(icon.clone());
        assert_eq!(settings.title.as_deref(), Some("components"));
        assert!(Arc::ptr_eq(
            settings.window_icon.as_ref().expect("configured icon"),
            &icon
        ));
    }

    #[test]
    fn initialised_demo_showcases_a_valid_verbatim_window_icon() {
        let host = include_str!("../template/main.rs");
        assert!(host.contains(".window_icon(window_icon)"));

        let icon =
            eframe::icon_data::from_png_bytes(include_bytes!("../template/assets/window-icon.png"))
                .expect("the scaffold's embedded icon is a valid PNG");
        assert_eq!((icon.width, icon.height), (64, 64));

        let generator = include_str!("../template/cargo-generate.toml");
        assert!(
            generator.contains("assets/window-icon.png"),
            "cargo-generate must copy binary assets without templating them"
        );
    }

    #[test]
    fn template_manifest_is_inert_until_generation() {
        let source = include_str!("../template/Cargo.toml.liquid");
        assert!(source.contains("{{gallery_git}}"));
        assert!(
            !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/template/Cargo.toml"))
                .exists(),
            "Nix vendors recursively parse every Cargo.toml in a Git dependency"
        );
    }

    #[test]
    fn every_guides_examples_are_doctests() {
        let listed = include_str!("guides.rs");
        let docs = camino::Utf8Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        let mut missing: Vec<_> = docs
            .read_dir_utf8()
            .expect("the guides")
            .map(|entry| entry.expect("a guide").file_name().to_owned())
            .filter(|name| name.ends_with(".md"))
            .filter(|name| !listed.contains(&format!(r#""../docs/{name}""#)))
            .collect();
        missing.sort();
        assert!(missing.is_empty(), "src/guides.rs lacks {missing:?}");
    }

    #[test]
    fn a_window_with_nothing_to_draw_with_asks_for_a_driver() {
        use eframe::egui_wgpu::{
            WgpuError,
            wgpu::{self, rwh},
        };

        let nothing = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::empty(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(rwh::XlibDisplayHandle::new(None, 0).into()),
            raw_window_handle: rwh::XlibWindowHandle::new(1).into(),
        };
        // SAFETY: there is no backend to use the handles.
        let surface = unsafe { nothing.create_surface_unsafe(target) };
        let surface = surface.expect_err("there is no backend");
        assert!(format!("{surface:?}").contains("FailedToCreateSurfaceForAnyBackend({})"));
        let adapter = pollster::block_on(nothing.request_adapter(&Default::default()));
        let adapter = adapter.expect_err("there is no backend");

        for why in [
            WgpuError::CreateSurfaceError(surface),
            WgpuError::RequestAdapterError(adapter),
        ] {
            let told = asks_for_a_driver(&eframe::Error::Wgpu(why)).expect("it is told of");
            let told = told.plain();
            assert!(told.contains("a graphics driver"), "{told}");
            assert!(
                told.contains(r#""Graphics drivers under Nix" in https://"#),
                "{told}"
            );
            assert!(told.contains("on this display"), "{told}");
            // Beside the panel's frame and what is set in beneath "help:".
            let fits = |word: &str| word.len() + 12 <= 80;
            assert!(told.split_whitespace().all(fits), "{told}");
        }
        let other = eframe::Error::Wgpu(WgpuError::NoSurfaceFormatsAvailable);
        assert!(asks_for_a_driver(&other).is_none(), "there is a driver");
        let docs = include_str!("../docs/window.md");
        assert!(
            docs.contains("## Graphics drivers under Nix"),
            "it links there"
        );
    }

    #[test]
    fn shutdown_request_wakes_and_closes_the_root_viewport() {
        let shutdown = Shutdown::default();
        let context = egui::Context::default();
        let mut initial = context.run_ui(egui::RawInput::default(), |ui| {
            assert!(!shutdown.begin_frame(ui.ctx()));
        });
        initial.textures_delta.clear();
        for _ in 0..8 {
            if !context.has_requested_repaint_for(&egui::ViewportId::ROOT) {
                break;
            }
            let mut output = context.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
        }
        assert!(!context.has_requested_repaint_for(&egui::ViewportId::ROOT));

        let child = egui::ViewportId::from_hash_of("shutdown-child");
        let mut child_input = egui::RawInput {
            viewport_id: child,
            ..Default::default()
        };
        child_input.viewports.insert(child, Default::default());
        let mut child_output = context.run_ui(child_input, |_| {});
        child_output.textures_delta.clear();

        let (repaints, wakeup) = std::sync::mpsc::channel();
        context.set_request_repaint_callback(move |info| {
            _ = repaints.send(info.viewport_id);
        });
        let signal = shutdown.clone();
        let gave_up = Arc::new(AtomicBool::new(false));
        let given_up = gave_up.clone();
        std::thread::spawn(move || {
            signal.request_within(Duration::ZERO, || given_up.store(true, Ordering::Release));
        })
        .join()
        .expect("signal handler thread");
        assert!(
            gave_up.load(Ordering::Acquire),
            "no frame drew in the time it was given, as for a window nothing asks a frame of"
        );
        assert_eq!(
            wakeup.recv_timeout(Duration::from_secs(1)),
            Ok(egui::ViewportId::ROOT)
        );

        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            assert!(shutdown.begin_frame(ui.ctx()));
        });

        let commands = &output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("root viewport output")
            .commands;
        assert!(
            commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Close))
        );
        output.textures_delta.clear();
        shutdown.request_within(Duration::ZERO, || {
            panic!("a frame saw the request: the window is closing, however long it takes")
        });
        shutdown.detach();
        assert!(shutdown.context.lock().expect("shutdown context").is_none());
    }

    #[test]
    fn a_thread_that_never_ends_is_not_waited_for_beyond_its_grace() {
        let stuck = std::thread::spawn(|| std::thread::sleep(Duration::from_secs(20)));
        let began = Instant::now();
        join_within(Duration::from_millis(20), stuck);
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_thread_that_ends_within_its_grace_is_waited_for() {
        let ended = Arc::new(AtomicBool::new(false));
        let ending = ended.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            ending.store(true, Ordering::Release);
        });
        join_within(Duration::from_mins(1), thread);
        assert!(ended.load(Ordering::Acquire));
    }

    /// Renderer independence lets a scene's GL library keep its own glow version;
    /// only the raw proc-address loader crosses to eframe's glow.
    ///
    /// The femtovg demo leans on that — femtovg 0.29.1 links glow 0.18
    /// against eframe's glow 0.17 — and a test-only `glow = "0.18"` dev-dependency
    /// (the version femtovg pulls) drops it into our lockfile.
    ///
    /// Guard that the two stay distinct: were a bump to align them, cargo would
    /// collapse to a single glow and the demo would quietly stop proving anything.
    #[test]
    fn femtovg_demo_pins_a_glow_version_distinct_from_eframe() {
        let glow_versions = locked_versions("glow");
        assert!(
            glow_versions.len() >= 2,
            "femtovg and eframe should resolve distinct glow versions, but the lockfile has only \
             {glow_versions:?} — a bump may have aligned them, so the femtovg demo no longer \
             demonstrates glow-version independence"
        );
    }

    /// Without eframe's `clipboard` feature, copy and paste
    /// stay inside the window, and nothing says so.
    #[test]
    fn the_window_shares_the_systems_clipboard() {
        assert!(
            !locked_versions("smithay-clipboard").is_empty(),
            "only that feature brings in Wayland's clipboard"
        );
    }

    /// The versions of the crate `name` in our lockfile.
    fn locked_versions(name: &str) -> std::collections::BTreeSet<String> {
        #[derive(serde::Deserialize)]
        struct Lock {
            package: Vec<Package>,
        }
        #[derive(serde::Deserialize)]
        struct Package {
            name: String,
            version: String,
        }

        let lock: Lock = toml::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/Cargo.lock"
        )))
        .expect("Cargo.lock is valid TOML");
        let named = lock.package.into_iter().filter(|pkg| pkg.name == name);
        named.map(|pkg| pkg.version).collect()
    }

    #[test]
    fn apply_default_style_squares_pads_and_points_at_buttons() {
        let mut style = egui::Style::default();
        let egui_default = style.spacing.button_padding;
        apply_default_style(&mut style);
        assert_eq!(
            style.visuals.widgets.inactive.corner_radius,
            egui::CornerRadius::ZERO
        );
        assert_eq!(
            style.visuals.widgets.active.corner_radius,
            egui::CornerRadius::ZERO
        );
        let ours = style.spacing.button_padding;
        assert!(
            ours.x >= egui_default.x && ours.y > egui_default.y,
            "button padding {ours:?} should be roomier than egui's default {egui_default:?}"
        );
        assert_eq!(
            style.visuals.interact_cursor,
            Some(egui::CursorIcon::PointingHand)
        );
    }

    #[test]
    fn a_scene_switched_to_is_never_offered_the_last_scenes_overflow() {
        fn wide(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.allocate_exact_size(egui::vec2(4000.0, 10.0), egui::Sense::hover());
        }
        let scenes = vec![
            SceneEntry {
                render: wide,
                ..scene("wide", "m", true)
            },
            scene("narrow", "m", false),
        ];
        let (wide, narrow) = (scene_key(&scenes[0]), scene_key(&scenes[1]));
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| {
            Gallery::new(
                Fixed(scenes, Vec::new()),
                Settings::new(Renderer::Wgpu),
                None,
                None,
            )
        });
        harness.state_mut().state.selected = Some(wide);
        harness.run();
        assert!(
            harness.query_by_label("Fit width").is_some(),
            "the wide scene is offered the room"
        );
        harness.state_mut().state.selected = Some(narrow);
        harness.step();
        assert!(
            harness.query_by_label("Fit width").is_none(),
            "nor on the first frame after the switch, before the narrow one is measured"
        );
    }

    /// The shell around one scene, in the fonts a window has.
    fn shell_around(
        render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
    ) -> egui_kittest::Harness<'static, Gallery<Fixed>> {
        shell_set_up(|_| {}, render)
    }

    /// [`shell_around`], in a catalog with a setup of its own.
    fn shell_set_up(
        setup: fn(&egui::Context),
        render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
    ) -> egui_kittest::Harness<'static, Gallery<Fixed>> {
        let scenes = vec![SceneEntry {
            render,
            ..scene("shown", "m", true)
        }];
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 750.0))
            .build_eframe(|cc| {
                install_context(cc, setup);
                let source = Fixed(scenes, Vec::new());
                Gallery::new(source, Settings::new(Renderer::Wgpu), None, None)
            });
        harness.run();
        harness
    }

    /// What is drawn in the catalog's face, by its text.
    fn in_the_catalogs_face(harness: &egui_kittest::Harness<'_, Gallery<Fixed>>) -> Vec<String> {
        let texts = harness.output().shapes.iter().filter_map(|clipped| {
            let egui::Shape::Text(text) = &clipped.shape else {
                return None;
            };
            let face = &text.galley.job.sections.first()?.format.font_id.family;
            (*face == egui::FontFamily::Proportional).then(|| text.galley.text().to_owned())
        });
        texts.collect()
    }

    #[test]
    fn what_opens_over_the_shell_is_in_its_face() {
        fn only_knobs(ctx: &mut SceneCtx<'_>, _: &mut egui::Ui) {
            let _ = ctx.select("density", &["Cozy", "Roomy"], 0);
            let _ = ctx.color("accent", egui::Color32::RED);
        }
        let hint = "What the scene reports happening";
        let mut harness = shell_around(only_knobs);
        assert_eq!(in_the_catalogs_face(&harness), [""; 0], "the shell itself");

        harness.get_by_label("Actions").hover();
        harness.run();
        assert!(harness.query_by_label(hint).is_some(), "a tooltip is open");
        assert_eq!(in_the_catalogs_face(&harness), [""; 0], "a tooltip");

        harness.get_by_role(egui::Role::ComboBox).click();
        harness.run();
        assert!(harness.query_by_label("Roomy").is_some(), "a list is open");
        assert_eq!(in_the_catalogs_face(&harness), [""; 0], "a dropdown's list");

        harness.key_press(egui::Key::Escape);
        harness.run();
        harness.get_by_role(egui::Role::ColorWell).click();
        harness.run();
        assert!(
            egui::Popup::is_any_open(&harness.ctx),
            "the colours are open"
        );
        assert_eq!(in_the_catalogs_face(&harness), [""; 0], "a colour's picker");
    }

    #[test]
    fn a_colour_pickers_numbers_stay_as_they_were_switched() {
        fn accent(ctx: &mut SceneCtx<'_>, _: &mut egui::Ui) {
            let _ = ctx.color("accent", egui::Color32::RED);
        }
        let mut harness = shell_around(accent);
        harness.get_by_role(egui::Role::ColorWell).click();
        harness.run();
        harness.get_by_label("U8").click();
        harness.run();
        assert!(harness.query_by_label("F").is_some());
    }

    #[test]
    fn what_opens_over_a_scene_is_in_the_catalogs_face() {
        fn hinted(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.button("hinted").on_hover_text("the scene's own hint");
        }
        let mut harness = shell_around(hinted);
        harness.get_by_label("hinted").hover();
        harness.run();
        assert_eq!(
            in_the_catalogs_face(&harness),
            ["hinted", "the scene's own hint"]
        );
    }

    #[test]
    fn a_catalogs_type_is_on_its_scenes_alone() {
        fn larger(ctx: &egui::Context) {
            ctx.all_styles_mut(|style| {
                for font in style.text_styles.values_mut() {
                    font.size *= 1.5;
                }
            });
        }
        fn forced(ctx: &egui::Context) {
            ctx.all_styles_mut(|style| {
                style.override_font_id = Some(egui::FontId::proportional(17.0));
                style.override_text_style = Some(egui::TextStyle::Small);
            });
        }
        fn kept(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            let (here, catalogs) = (ui.style(), ui.ctx().global_style());
            let kept = here.text_styles == catalogs.text_styles
                && here.override_font_id == catalogs.override_font_id
                && here.override_text_style == catalogs.override_text_style;
            ui.label(if kept { "kept" } else { "lost" });
        }
        for setup in [larger, forced] {
            let harness = shell_set_up(setup, kept);
            assert_eq!(in_the_catalogs_face(&harness), ["kept"]);
        }
    }

    /// A source over a fixed manifest, standing in for the scenes dylib.
    struct Fixed(Vec<SceneEntry>, Vec<SceneGroupMeta>);

    impl SceneSource for Fixed {
        fn manifest(&mut self) -> Manifest {
            Manifest {
                scenes: self.0.clone(),
                groups: self.1.clone(),
            }
        }
    }

    const DARK: GlobalKey<bool> = GlobalKey::new("Theme");

    #[derive(Default, serde::Deserialize, serde::Serialize)]
    struct ToolbarGlobals {
        dark: bool,
    }

    impl CatalogGlobals for ToolbarGlobals {
        fn controls(&mut self, controls: &mut GlobalControls<'_>) {
            static ICON: std::sync::LazyLock<Icon> = std::sync::LazyLock::new(|| {
                Icon::from_svg(include_bytes!("../template/assets/theme-light.svg"))
            });
            self.dark = controls.icon_buttons(
                DARK,
                &[("Light", &ICON, false), ("Dark", &ICON, true)],
                self.dark,
            );
        }
    }

    struct FixedWithGlobals(Fixed);

    impl SceneSource for FixedWithGlobals {
        fn manifest(&mut self) -> Manifest {
            self.0.manifest()
        }

        fn globals(&mut self) -> Option<GlobalEntry> {
            Some(GlobalEntry::of::<ToolbarGlobals>())
        }
    }

    #[test]
    fn the_shell_puts_icon_globals_in_the_window_bar_instead_of_the_knob_panel() {
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| {
            Gallery::new(
                FixedWithGlobals(Fixed(vec![scene("sample", "toolbar", true)], Vec::new())),
                Settings::new(Renderer::Wgpu),
                None,
                None,
            )
        });
        harness.run_steps(2);

        let title = harness.get_by_label("Window title bar").rect();
        for label in ["Theme: Light", "Theme: Dark"] {
            let control = harness.get_by_label(label).rect();
            assert!(
                control.min.y >= title.min.y && control.max.y <= title.max.y,
                "{label} should render in the window bar: {control:?}"
            );
        }
        assert!(
            harness.query_by_label("Global").is_none(),
            "icon globals should not also be repeated in the controls panel"
        );
        assert!(
            harness.query_by_label("Theme").is_none(),
            "the global label belongs in the icon tooltips, not the window bar"
        );

        harness.get_by_label("Theme: Dark").click();
        harness.step();
        assert!(matches!(
            &harness
                .state()
                .globals
                .as_ref()
                .expect("catalog globals")
                .knobs()[0],
            KnobState::IconButtons { value: 1, .. }
        ));
    }

    thread_local! {
        static SEEN_DARK: std::cell::RefCell<Vec<bool>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn switches_to_dark(ctx: &mut SceneCtx<'_>, _: &mut egui::Ui) {
        let globals: ToolbarGlobals = ctx.__gallery_globals();
        SEEN_DARK.with_borrow_mut(|seen| seen.push(globals.dark));
        if !globals.dark {
            assert!(ctx.set_global(DARK, true));
        }
    }

    #[test]
    fn a_scene_write_moves_the_window_bar_control_and_reaches_the_next_frame() {
        SEEN_DARK.with_borrow_mut(Vec::clear);
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| {
            Gallery::new(
                FixedWithGlobals(Fixed(
                    vec![SceneEntry {
                        render: switches_to_dark,
                        ..scene("switch", "toolbar", true)
                    }],
                    Vec::new(),
                )),
                Settings::new(Renderer::Wgpu),
                None,
                None,
            )
        });
        harness.run_steps(3);

        assert!(matches!(
            &harness
                .state()
                .globals
                .as_ref()
                .expect("catalog globals")
                .knobs()[0],
            KnobState::IconButtons { value: 1, .. }
        ));
        let seen = SEEN_DARK.take();
        assert_eq!(
            (seen.first(), seen.last()),
            (Some(&false), Some(&true)),
            "the writing frame still saw the old value, later frames the written one: {seen:?}"
        );
    }

    const MODE: GlobalKey<u8> = GlobalKey::new("Mode");

    #[derive(Default, serde::Deserialize, serde::Serialize)]
    struct NarrowGlobals {
        mode: u8,
    }

    impl CatalogGlobals for NarrowGlobals {
        fn controls(&mut self, controls: &mut GlobalControls<'_>) {
            self.mode = controls.buttons(MODE, &[("One", 1), ("Two", 2)], self.mode);
        }
    }

    struct FixedWithNarrowGlobals(Fixed);

    impl SceneSource for FixedWithNarrowGlobals {
        fn manifest(&mut self) -> Manifest {
            self.0.manifest()
        }

        fn globals(&mut self) -> Option<GlobalEntry> {
            Some(GlobalEntry::of::<NarrowGlobals>())
        }
    }

    fn writes_an_unknown_mode(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        ctx.set_global(MODE, 3);
        ui.label("still rendering");
    }

    #[test]
    fn a_scene_write_that_cannot_land_is_reported_beside_the_scene() {
        let mut gallery = Gallery::new(
            FixedWithNarrowGlobals(Fixed(
                vec![SceneEntry {
                    render: writes_an_unknown_mode,
                    ..scene("narrow", "m", true)
                }],
                vec![group("m", "Group")],
            )),
            Settings::new(Renderer::Wgpu),
            None,
            None,
        );
        gallery.state.show_actions = true;
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| gallery);
        harness.run_steps(3);

        assert!(
            harness
                .query_all_by_label(
                    r#"set_global("Mode"): no option of the control holds the written value"#
                )
                .next()
                .is_some(),
            "the miss is in the Actions panel, once for each frame that wrote it"
        );
        assert!(
            harness.query_by_label("still rendering").is_some(),
            "a miss does not replace the scene with an error"
        );
    }

    #[test]
    fn the_shell_routes_only_title_right_presses_to_the_window_menu() {
        for label in [
            "Window title bar",
            "Minimize window",
            "Maximize window",
            "Close window",
        ] {
            let mut harness = egui_kittest::Harness::builder().build_eframe(|_| {
                Gallery::new(
                    Fixed(vec![scene("sample", "menu", true)], Vec::new()),
                    Settings::new(Renderer::Wgpu),
                    None,
                    None,
                )
            });
            let position = harness.get_by_label(label).rect().center();
            let key = egui::Id::unique((egui::ViewportId::ROOT, "gallery-window-menu-pass"));
            assert_eq!(harness.ctx.data(|data| data.get_temp::<u64>(key)), None);
            let frame = harness.ctx.cumulative_frame_nr();
            harness.input_mut().events.extend([
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            harness.step();
            let expected = (label == "Window title bar").then_some(frame);
            assert_eq!(harness.ctx.data(|data| data.get_temp::<u64>(key)), expected);
            assert!(
                harness.output().viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .is_empty()
            );
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
            assert_eq!(harness.ctx.data(|data| data.get_temp::<u64>(key)), expected);
            assert!(
                harness.output().viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .is_empty()
            );
        }
    }

    #[test]
    fn close_requests_skip_the_last_scene_render() {
        thread_local! {
            static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }

        fn count(_: &mut SceneCtx<'_>, _: &mut egui::Ui) {
            RENDERS.set(RENDERS.get() + 1);
        }

        let gallery = || {
            let mut counted = scene("counted", "close", true);
            counted.render = count;
            Gallery::new(
                Fixed(vec![counted], Vec::new()),
                Settings::new(Renderer::Wgpu),
                None,
                None,
            )
        };

        let renders_during = |label: &str| {
            RENDERS.set(0);
            let mut harness = egui_kittest::Harness::builder().build_eframe(|_| gallery());
            let before = RENDERS.get();
            harness.get_by_label(label).click();
            harness.step();
            RENDERS.get() - before
        };
        assert!(
            renders_during("Close window") < renders_during("Maximize window"),
            "Close should suppress the release frame that an ordinary title-bar action renders"
        );

        RENDERS.set(0);
        let mut native = egui_kittest::Harness::builder().build_eframe(|_| gallery());
        let before = RENDERS.get();
        native
            .input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        native.step();
        assert_eq!(
            RENDERS.get(),
            before,
            "a native close request should not draw one more scene frame"
        );
    }

    #[test]
    fn a_successful_source_reload_advances_the_revision_seen_by_scenes() {
        thread_local! {
            static REVISIONS: std::cell::RefCell<Vec<SceneRevision>> = const {
                std::cell::RefCell::new(Vec::new())
            };
        }

        fn record(ctx: &mut SceneCtx<'_>, _: &mut egui::Ui) {
            REVISIONS.with_borrow_mut(|seen| seen.push(ctx.scene_revision()));
        }

        struct Reloading {
            scene: SceneEntry,
            frames: usize,
            revision: SceneRevision,
        }

        impl SceneSource for Reloading {
            fn before_frame(&mut self, _: &egui::Context) {
                self.frames += 1;
                if self.frames == 3 {
                    self.revision = self.revision.next();
                }
            }

            fn manifest(&mut self) -> Manifest {
                Manifest {
                    scenes: vec![self.scene],
                    groups: Vec::new(),
                }
            }

            fn scene_revision(&self) -> SceneRevision {
                self.revision
            }
        }

        REVISIONS.take();
        let mut scene = scene("revision", "revision", true);
        scene.render = record;
        let gallery = Gallery::new(
            Reloading {
                scene,
                frames: 0,
                revision: SceneRevision::INITIAL,
            },
            Settings::new(Renderer::Wgpu),
            None,
            None,
        );
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| gallery);
        harness.run_steps(4);

        let initial = SceneRevision::INITIAL;
        let revisions = REVISIONS.take();
        assert_eq!(&revisions[..2], [initial, initial]);
        assert!(
            revisions[2..]
                .iter()
                .all(|revision| *revision == initial.next())
        );
    }

    /// `--scene` is resolved by the launcher and reaches the shell as a whole key;
    /// this is the rest of that trip — the key becoming the selection, on the first frame.
    ///
    /// The requested scene is deliberately not the first in the manifest, because the failure being
    /// guarded is quiet: a key that matches nothing leaves `still_here` false and the shell falls back
    /// to the first scene, so `just dev::profile <scene>` would measure the wrong one and say nothing.
    /// Driven headlessly, since a window drawing five frames is gone before anyone can look at it.
    #[test]
    fn a_requested_scene_is_the_one_selected_on_the_first_frame() {
        let scenes = vec![
            scene("first", "m", true),
            scene("wanted", "m", false),
            scene("last", "m", false),
        ];
        let wanted = scene_key(&scenes[1]);
        let mut gallery = Gallery::new(
            Fixed(scenes, vec![group("m", "Group")]),
            Settings::new(Renderer::Wgpu),
            None,
            None,
        );
        gallery.scene_request = Some(wanted.clone());

        let mut harness = egui_kittest::Harness::builder().build_eframe(|_cc| gallery);
        harness.run_steps(1);

        assert_eq!(
            harness.state().state.selected.as_deref(),
            Some(wanted.as_str()),
            "the requested scene is selected, not the first one"
        );
    }

    #[test]
    fn initial_scene_follows_sidebar_order_instead_of_manifest_order() {
        let scenes = vec![scene("last", "z", true), scene("first", "a", true)];
        let expected = scene_key(&scenes[1]);
        let gallery = Gallery::new(
            Fixed(
                scenes,
                vec![group("z", "Zed / Last"), group("a", "Alpha / First")],
            ),
            Settings::new(Renderer::Wgpu).collapsed(true),
            None,
            None,
        );

        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| gallery);
        harness.run_steps(1);

        assert_eq!(
            harness.state().state.selected.as_deref(),
            Some(expected.as_str())
        );
    }

    #[test]
    fn tab_reveals_parent_folders_without_holding_them_open() {
        let gallery = Gallery::new(
            Fixed(
                vec![scene("first", "a", false), scene("second", "b", false)],
                vec![group("a", "Alpha / Nested"), group("b", "Beta / Inner")],
            ),
            Settings::new(Renderer::Wgpu).collapsed(true),
            None,
            None,
        );
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_| gallery);
        harness.run();
        assert!(harness.query_by_label("First").is_some());
        assert!(harness.query_by_label("Second").is_none());

        harness.key_press(egui::Key::Tab);
        harness.run();
        assert!(harness.query_by_label("Second").is_some());
        assert_eq!(harness.state().state.selected.as_deref(), Some("b::second"));

        harness.get_by_label("Beta").click();
        harness.get_by_label("Alpha").click();
        harness.run();
        assert!(harness.query_by_label("Second").is_none());
        assert!(harness.query_by_label("First").is_none());

        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        harness.run();
        assert!(harness.query_by_label("First").is_some());
        assert_eq!(harness.state().state.selected.as_deref(), Some("a::first"));

        harness.state_mut().state.show_scenes = false;
        harness.key_press(egui::Key::Tab);
        harness.run();
        assert_eq!(harness.state().state.selected.as_deref(), Some("b::second"));
        harness.state_mut().state.show_scenes = true;
        harness.run();
        assert!(harness.query_by_label("Second").is_some());
    }

    /// Rendered a frame apart, as switching scenes does — within one frame
    /// the parent's own counter would tell them apart and prove nothing.
    #[test]
    fn two_scenes_of_one_shape_derive_ids_of_their_own() {
        thread_local! {
            static SEEN: std::cell::RefCell<Vec<(&'static str, egui::Id, SceneRevision)>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        fn records(tag: &'static str, ctx: &SceneCtx<'_>, ui: &egui::Ui) {
            SEEN.with_borrow_mut(|seen| {
                seen.push((tag, ui.next_auto_id(), ctx.scene_revision()));
            });
        }
        // Two bodies rather than one: the tag is what tells their ids apart afterwards.
        fn one(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            records("one", ctx, ui);
            ui.label("a widget");
        }
        fn two(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            records("two", ctx, ui);
            ui.label("a widget");
        }

        let scenes = [
            SceneEntry {
                render: one,
                ..scene("one", "m", true)
            },
            SceneEntry {
                render: two,
                ..scene("two", "m", false)
            },
        ];
        let frame = std::cell::Cell::new(0);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            let showing = &scenes[frame.get() % scenes.len()];
            frame.set(frame.get() + 1);
            let mut store = Vec::new();
            render_canvas(ui, showing, &mut store, None, None);
        });
        harness.run_steps(4);

        let seen = SEEN.take();
        let ids = |tag| {
            seen.iter()
                .filter(|(at, _, _)| *at == tag)
                .map(|(_, id, _)| *id)
                .collect::<Vec<egui::Id>>()
        };
        let (one, two) = (ids("one"), ids("two"));
        assert!(
            !one.is_empty() && !two.is_empty(),
            "both scenes drew: {seen:?}"
        );
        assert!(
            one.windows(2).all(|pair| pair[0] == pair[1])
                && two.windows(2).all(|pair| pair[0] == pair[1]),
            "a scene derives the same id on every frame it draws: {seen:?}"
        );
        assert_ne!(
            one[0], two[0],
            "and the other scene's is not the same id: {seen:?}"
        );
        assert!(
            seen.iter()
                .all(|(_, _, revision)| *revision == SceneRevision::INITIAL),
            "the linked/headless revision is stable across frames and scene switches"
        );
    }

    #[test]
    fn scene_paint_cannot_widen_the_canvas_clip() {
        const ESCAPE: egui::Color32 = egui::Color32::from_rgb(255, 0, 255);
        const AREA_ESCAPE: egui::Color32 = egui::Color32::from_rgb(0, 255, 0);
        thread_local! {
            static CANVAS_CLIP: std::cell::Cell<Option<egui::Rect>> = const {
                std::cell::Cell::new(None)
            };
        }

        fn escape(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            let canvas = ui.clip_rect();
            CANVAS_CLIP.set(Some(canvas));
            let rect = egui::Rect::from_min_size(
                egui::pos2(canvas.right() - 8.0, canvas.top()),
                egui::vec2(80.0, 32.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            child.set_clip_rect(rect);
            child.painter().rect_filled(rect, 0.0, ESCAPE);
            egui::Area::new(egui::Id::unique("scene-escape-area"))
                .fixed_pos(rect.min)
                .show(ui.ctx(), |ui| {
                    ui.set_clip_rect(rect);
                    ui.painter().rect_filled(rect, 0.0, AREA_ESCAPE);
                });
        }

        let shown = SceneEntry {
            render: escape,
            ..scene("escape", "clip", true)
        };
        let mut knobs = Vec::new();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            render_canvas(ui, &shown, &mut knobs, None, None);
        });
        harness.run();

        let canvas = CANVAS_CLIP
            .take()
            .expect("the scene records its inherited clip");
        for color in [ESCAPE, AREA_ESCAPE] {
            let escaped = harness
                .output()
                .shapes
                .iter()
                .find(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.fill == color))
                .expect("the scene paints its sentinel");
            assert_eq!(
                escaped.clip_rect.max.x, canvas.max.x,
                "gallery restores the canvas boundary across scene layers"
            );
        }
    }

    #[test]
    fn canvas_overflow_has_no_shell_edge_fade() {
        const FADE_STRENGTH: f32 = 0.73;
        thread_local! {
            static SCENE_FADE: std::cell::Cell<Option<f32>> = const {
                std::cell::Cell::new(None)
            };
        }

        fn oversized(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            SCENE_FADE.set(Some(ui.spacing().scroll.fade.strength));
            ui.allocate_space(egui::vec2(960.0, 600.0));
        }

        let shown = SceneEntry {
            render: oversized,
            ..scene("oversized", "canvas", true)
        };
        let mut knobs = Vec::new();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(320.0, 240.0))
            .build_ui(move |ui| {
                ui.spacing_mut().scroll.fade.strength = FADE_STRENGTH;
                render_canvas(ui, &shown, &mut knobs, None, None);
            });
        harness.run();

        assert_eq!(
            SCENE_FADE.get(),
            Some(FADE_STRENGTH),
            "nested scene scroll areas retain the configured fade"
        );
        assert!(
            harness.output().shapes.iter().all(|shape| {
                !matches!(
                    &shape.shape,
                    egui::Shape::Mesh(mesh)
                        if mesh.vertices.iter().any(|vertex| vertex.color == egui::Color32::TRANSPARENT)
                            && mesh.vertices.iter().any(|vertex| vertex.color != egui::Color32::TRANSPARENT)
                )
            }),
            "the outer canvas scroll area paints no overflow gradient"
        );
    }

    thread_local! {
        static PREVIEW_DARK_MODE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
        static CANVAS_DARK_MODE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    #[derive(Default, serde::Deserialize, serde::Serialize)]
    struct LightPreview;

    impl CatalogGlobals for LightPreview {
        fn controls(&mut self, _controls: &mut GlobalControls<'_>) {}

        fn prepare(&self, ui: &mut egui::Ui) {
            ui.set_style(ui.ctx().style_of(egui::Theme::Light));

            // Verify that context-wide mutations are also restored.
            ui.ctx().set_theme(egui::Theme::Light);
            ui.ctx().style_mut_of(egui::Theme::Dark, |style| {
                style.spacing.button_padding.x = 123.0;
                style.visuals.numeric_color_space = egui::style::NumericColorSpace::Linear;
            });
        }
    }

    fn observes_staged_preview_theme(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        CANVAS_DARK_MODE.set(Some(ui.visuals().dark_mode));
        ctx.stage(
            ui,
            Stage::Fixed(egui::vec2(120.0, 40.0)).checkerboard(Checkerboard::Light),
            |ui| {
                PREVIEW_DARK_MODE.set(Some(ui.visuals().dark_mode));
                ui.label("staged content");
            },
        );
    }

    fn uses_default_checkerboard(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        ctx.stage(ui, (120, 40), |_| {});
    }

    #[test]
    fn catalog_theme_styles_the_story_without_changing_the_gallery_context() {
        PREVIEW_DARK_MODE.set(None);
        CANVAS_DARK_MODE.set(None);
        let context = egui::Context::default();
        context.set_theme(egui::Theme::Dark);
        let original_dark = context.style_of(egui::Theme::Dark);
        let globals = GlobalState::new(GlobalEntry::of::<LightPreview>(), SceneRevision::INITIAL)
            .expect("serializable globals");
        let shown = SceneEntry {
            render: observes_staged_preview_theme,
            ..scene("themed", "preview", true)
        };
        let mut knobs = Vec::new();

        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            render_canvas_at(
                ui,
                &shown,
                &mut knobs,
                None,
                None,
                SceneRevision::INITIAL,
                Some(&globals),
            );
        });
        output.textures_delta.clear();

        assert_eq!(
            PREVIEW_DARK_MODE.get(),
            Some(false),
            "the selected light style reaches staged story content"
        );
        assert_eq!(
            CANVAS_DARK_MODE.get(),
            Some(true),
            "the canvas retains the gallery style"
        );
        assert_eq!(
            context.options(|options| options.theme_preference),
            egui::ThemePreference::Dark,
            "preview setup must not change the shell theme"
        );
        assert!(
            Arc::ptr_eq(&context.style_of(egui::Theme::Dark), &original_dark),
            "preview setup must not replace a shell style"
        );
    }

    #[test]
    fn under_globals_a_colour_pickers_numbers_are_the_readers_not_a_scenes() {
        use egui::style::NumericColorSpace::{self, GammaByte, Linear};

        fn clicked(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.ctx()
                .all_styles_mut(|style| style.visuals.numeric_color_space = Linear);
        }
        fn restyled(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.ctx().set_visuals(egui::Visuals::light());
        }
        let after = |render, numbers: NumericColorSpace| {
            let context = egui::Context::default();
            context.style_mut_of(egui::Theme::Light, |style| {
                style.visuals.numeric_color_space = numbers;
                style.visuals.window_fill = egui::Color32::RED;
            });
            let entry = GlobalEntry::of::<LightPreview>();
            let globals = GlobalState::new(entry, SceneRevision::INITIAL).expect("serializable");
            let shown = SceneEntry {
                render,
                ..scene("shown", "preview", true)
            };
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                let (revision, globals) = (SceneRevision::INITIAL, Some(&globals));
                render_canvas_at(ui, &shown, &mut Vec::new(), None, None, revision, globals);
            });
            output.textures_delta.clear();
            let style = context.style_of(egui::Theme::Light);
            style.visuals.numeric_color_space
        };
        assert_eq!(after(clicked, GammaByte), Linear, "a click stays");
        assert_eq!(after(restyled, Linear), Linear, "a scene's style does not");
    }

    #[test]
    fn catalog_theme_reaches_stage_content_but_not_its_chrome() {
        PREVIEW_DARK_MODE.set(None);
        CANVAS_DARK_MODE.set(None);
        let context = egui::Context::default();
        context.set_theme(egui::Theme::Dark);
        let chrome_color = context
            .style_of(egui::Theme::Dark)
            .visuals
            .weak_text_color();
        let globals = GlobalState::new(GlobalEntry::of::<LightPreview>(), SceneRevision::INITIAL)
            .expect("serializable globals");
        let shown = SceneEntry {
            render: observes_staged_preview_theme,
            ..scene("themed-stage", "preview", true)
        };
        let mut knobs = Vec::new();

        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            render_canvas_at(
                ui,
                &shown,
                &mut knobs,
                None,
                None,
                SceneRevision::INITIAL,
                Some(&globals),
            );
        });
        output.textures_delta.clear();

        assert_eq!(
            PREVIEW_DARK_MODE.get(),
            Some(false),
            "the light consumer style reaches the staged content"
        );
        let caption = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "120×40" => Some(text),
                _ => None,
            })
            .expect("the stage paints its size caption");
        assert_eq!(
            caption.fallback_color, chrome_color,
            "the caption retains the gallery color"
        );
        assert!(
            output.shapes.iter().all(|shape| {
                !matches!(&shape.shape, egui::Shape::Text(text) if matches!(text.galley.text(), "▾" | "▸"))
            }),
            "the fold control is not a font glyph"
        );
        let caret = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Path(path) if path.fill == CARET_AT_REST => Some(path),
                _ => None,
            })
            .expect("the fold control is painted with the gallery icon color");
        let center_delta = (caption.visual_bounding_rect().center().y
            - caret.visual_bounding_rect().center().y)
            .abs();
        assert!(
            center_delta <= 1.0,
            "caption and fold icon centers differ by {center_delta} points"
        );
        let caption_gap =
            caption.visual_bounding_rect().left() - caret.visual_bounding_rect().right();
        assert!(
            (0.0..=4.0).contains(&caption_gap),
            "caption starts {caption_gap} points after the fold icon"
        );
        let light_tiles = checkerboard_colors(Checkerboard::Light);
        let checkerboard = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Vec(tiles)
                    if light_tiles.iter().all(|color| {
                        tiles.iter().any(
                            |tile| matches!(tile, egui::Shape::Rect(rect) if rect.fill == *color),
                        )
                    }) =>
                {
                    Some(tiles)
                }
                _ => None,
            })
            .expect("a light checkerboard backs light preview content");
        assert!(
            checkerboard.len() > 2,
            "the backdrop contains alternating tiles"
        );
    }

    #[test]
    fn catalog_theme_does_not_choose_a_stage_checkerboard() {
        let context = egui::Context::default();
        context.set_theme(egui::Theme::Dark);
        let globals = GlobalState::new(GlobalEntry::of::<LightPreview>(), SceneRevision::INITIAL)
            .expect("serializable globals");
        let shown = SceneEntry {
            render: uses_default_checkerboard,
            ..scene("default-checkerboard", "preview", true)
        };
        let mut knobs = Vec::new();

        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            render_canvas_at(
                ui,
                &shown,
                &mut knobs,
                None,
                None,
                SceneRevision::INITIAL,
                Some(&globals),
            );
        });
        output.textures_delta.clear();

        let dark_tiles = checkerboard_colors(Checkerboard::Dark);
        assert!(
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Vec(tiles) if dark_tiles.iter().all(|color| {
                    tiles.iter().any(
                        |tile| matches!(tile, egui::Shape::Rect(rect) if rect.fill == *color),
                    )
                }))
            }),
            "a light consumer theme leaves the stage's dark default alone"
        );
    }

    #[test]
    fn what_a_scene_reports_reaches_the_actions_panel() {
        // Once, as an event would — a scene reporting every frame is the misuse the docs warn of.
        fn reports(_ctx: &mut SceneCtx<'_>, _ui: &mut egui::Ui) {
            static REPORTED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::action("saved to disk");
            }
        }
        let scenes = vec![SceneEntry {
            render: reports,
            name: "view",
            module_path: "m",
            default: true,
            order: u32::MAX,
            source: "",
        }];
        let mut gallery = Gallery::new(
            Fixed(scenes, vec![group("m", "Group")]),
            Settings::new(Renderer::Wgpu),
            None,
            None,
        );
        gallery.state.show_actions = true;

        let mut harness = egui_kittest::Harness::builder().build_eframe(|_cc| gallery);
        // The first frame selects the scene; the second is the one it renders in.
        harness.run_steps(2);

        assert!(
            harness.query_by_label("saved to disk").is_some(),
            "the line the scene reported is on screen"
        );
    }

    /// The families egui has loaded: it asks a provider for its fonts of each.
    #[derive(Clone, Default)]
    struct Loaded(Arc<std::sync::Mutex<Vec<egui::FontFamily>>>);

    impl egui::epaint::text::FontProvider for Loaded {
        fn fonts_for_family(
            &self,
            family: &egui::FontFamily,
        ) -> Vec<egui::epaint::text::FontInsert> {
            self.0.lock().unwrap().push(family.clone());
            Vec::new()
        }
    }

    #[test]
    fn every_font_family_is_loaded_before_a_scene_draws() {
        fn keeps_what_is_loaded(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.data_mut(|data| {
                let loaded: Loaded = data.get_temp(egui::Id::unique("loaded")).unwrap();
                let now = loaded.0.lock().unwrap().clone();
                data.get_temp_mut_or_insert_with(egui::Id::unique("at first"), || now);
            });
        }
        let shown = SceneEntry {
            render: keeps_what_is_loaded,
            ..scene("view", "m", true)
        };
        let recording = |ctx: &egui::Context| {
            fonts::install(ctx);
            let loaded = Loaded::default();
            ctx.data_mut(|data| data.insert_temp(egui::Id::unique("loaded"), loaded.clone()));
            ctx.set_font_providers(vec![Arc::new(loaded)]);
        };
        let check = |ctx: &egui::Context, by: &str| {
            let mut at_first: Vec<egui::FontFamily> = ctx
                .data(|data| data.get_temp(egui::Id::unique("at first")))
                .expect("the scene was drawn");
            at_first.sort();
            let mut families = ctx.fonts(|fonts| fonts.families());
            families.sort();
            assert_eq!(at_first, families, "by {by}");
        };

        let window = Gallery::new(
            Fixed(vec![shown], vec![group("m", "Group")]),
            Settings::new(Renderer::Wgpu),
            None,
            None,
        );
        let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
            recording(&cc.egui_ctx);
            window
        });
        harness.run_steps(2);
        check(&harness.ctx, "the window");

        let ctx = egui::Context::default();
        recording(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            render_canvas_pinned(ui, &shown, &mut Vec::new(), &[], None, None, None, None);
        });
        output.textures_delta.clear();
        check(&ctx, "a capture");
    }

    /// A shell over one scene, for the tests that only want a window to look at.
    fn shell() -> Gallery<Fixed> {
        Gallery::new(
            Fixed(vec![scene("view", "m", true)], vec![group("m", "Group")]),
            Settings::new(Renderer::Wgpu),
            None,
            None,
        )
    }

    /// The whole point: a build that failed is on screen, not only in the terminal the gallery was
    /// launched from — and the scene it broke is still there to look at behind it.
    #[test]
    fn a_failed_build_says_so_in_the_window_and_shows_what_cargo_said() {
        let mut gallery = shell();
        gallery.hot = Some(HotStatus::failing(2, "error[E0308]: mismatched types"));
        // Open, as a click on the bar leaves it.
        gallery.state.show_build = true;

        let mut harness = egui_kittest::Harness::builder().build_eframe(|_cc| gallery);
        harness.run_steps(2);

        assert!(
            harness.query_by_label("Build failed").is_some(),
            "the chip over the canvas, painted but still named"
        );
        assert!(
            harness.query_by_label("Build failed — 2 errors").is_some(),
            "the bar over the canvas, counting the errors"
        );
        assert!(
            harness
                .query_by_label("error[E0308]: mismatched types")
                .is_some(),
            "and the report itself, without going back to the terminal"
        );
    }

    /// Nothing is rebuilding the scenes without `--hot`, so there is no cycle to report on.
    #[test]
    fn a_run_with_no_watcher_behind_it_says_nothing_about_one() {
        let mut harness = egui_kittest::Harness::builder().build_eframe(|_cc| shell());
        harness.run_steps(2);

        assert!(
            harness.query_by_label("Watching").is_none(),
            "no chip where nothing is watching"
        );
    }

    // Structural (egui_kittest + AccessKit): the rendered sidebar, queried by label.

    /// A sidebar with nothing folded and no filter — what most of these tests want.
    fn sidebar<'a>(scenes: &'a [SceneEntry], icons: &'a crate::svg::Icons) -> Sidebar<'a> {
        Sidebar {
            scenes,
            icons,
            filter: "",
            collapsed: &Collapsed::Nothing,
            reveal: None,
        }
    }

    #[test]
    fn a_folder_row_lights_under_the_pointer_across_the_sidebar_as_a_scene_row_does() {
        let scenes = vec![scene("first", "m", false), scene("second", "m", false)];
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "Components / Nested")],
        });
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            ui.set_width(240.0);
            render_node(ui, &tree, &sidebar(&scenes, &icons), &mut None, false, true);
        });
        harness.run();
        let lit = theme::state::HOVER;
        // The fill painted under the row at `label` with the pointer on it.
        let mut lights = |label: &str| {
            let row = harness.get_by_label(label).rect();
            harness.hover_at(row.center());
            harness.run();
            harness
                .output()
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(fill)
                        if fill.fill == lit && fill.rect.y_range().contains(row.center().y) =>
                    {
                        Some(fill.rect)
                    }
                    _ => None,
                })
        };
        let scene_row = lights("Second").expect("a scene row lights");
        let folder_row = lights("Nested").expect("and a folder's");
        assert_eq!(
            folder_row.x_range(),
            scene_row.x_range(),
            "the one as wide as the other"
        );
    }

    #[test]
    fn a_sidebar_row_tabbed_to_lights_as_one_under_the_pointer_does() {
        let scenes = vec![scene("first", "m", false), scene("second", "m", false)];
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "Components / Nested")],
        });
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            ui.set_width(240.0);
            render_node(ui, &tree, &sidebar(&scenes, &icons), &mut None, false, true);
        });
        harness.run();
        harness.hover_at(egui::pos2(-10.0, -10.0));
        let mut lit = |label: &str| {
            let row = harness.get_by_label(label).rect();
            harness.get_by_label(label).focus();
            harness.run();
            harness.output().shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(fill)
                    if fill.fill == theme::state::HOVER
                        && fill.rect.y_range().contains(row.center().y))
            })
        };
        assert!(lit("Second"), "a scene row with the focus");
        assert!(lit("Nested"), "and a folder's");
    }

    #[test]
    fn sidebar_rows_include_icons_labels_and_trailing_space() {
        let scenes = vec![scene("first", "m", false), scene("second", "m", false)];
        let expected = scene_key(&scenes[1]);
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "Components / Nested")],
        });
        let icons = Icons::load();
        let mut harness = egui_kittest::Harness::new_ui_state(
            move |ui, (selected, filter)| {
                ui.set_width(240.0);
                let mut sidebar = sidebar(&scenes, &icons);
                sidebar.filter = filter;
                render_node(ui, &tree, &sidebar, selected, false, true);
            },
            (None, String::new()),
        );
        harness.run();
        for offset in [6.0, 45.0, 220.0] {
            harness.state_mut().0 = None;
            let row = harness.get_by_label("Second").rect();
            assert!(row.width() > 180.0);
            let pos = egui::pos2((row.left() + offset).min(row.right() - 2.0), row.center().y);
            harness.hover_at(pos);
            harness.step();
            assert_eq!(
                harness.output().platform_output.cursor_icon,
                egui::CursorIcon::PointingHand
            );
            for pressed in [true, false] {
                harness.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            harness.run();
            assert_eq!(harness.state().0.as_deref(), Some(expected.as_str()));
        }
        let folder = harness.get_by_label("Nested").rect();
        let pos = egui::pos2(folder.right() - 2.0, folder.center().y);
        harness.hover_at(pos);
        harness.step();
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        assert!(harness.query_by_label("Second").is_none());
        harness.state_mut().1 = "second".into();
        harness.state_mut().0 = None;
        harness.run();
        assert!(harness.query_by_label("First").is_none());
        let row = harness.get_by_label("Second").rect();
        let pos = egui::pos2(row.right() - 2.0, row.center().y);
        harness.hover_at(pos);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        assert_eq!(harness.state().0.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn panel_headers_toggle_from_caret_title_and_empty_space() {
        for (label, dir, right) in [
            ("Scenes", Caret::Left, true),
            ("Controls", Caret::Right, false),
        ] {
            for x in [14.0, 40.0, 180.0] {
                let mut harness = egui_kittest::Harness::new_ui_state(
                    move |ui, changes| {
                        ui.set_width(240.0);
                        if panel_toggle(ui, label, dir, right).clicked() {
                            *changes += 1;
                        }
                    },
                    0,
                );
                harness.run();
                let row = harness.get_by_label(label).rect();
                let pos = egui::pos2(row.left() + x, row.center().y);
                harness.hover_at(pos);
                harness.step();
                assert_eq!(
                    harness.output().platform_output.cursor_icon,
                    egui::CursorIcon::PointingHand
                );
                for pressed in [true, false] {
                    harness.event(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                harness.run();
                assert_eq!(*harness.state(), 1);
            }
        }
        let mut harness = egui_kittest::Harness::new_ui_state(
            |ui, open| {
                collapsed_panel(ui, "test-cap", "Controls", false, "Expand controls", open);
            },
            false,
        );
        harness.run();
        harness.get_by_label("Expand controls").click();
        harness.run();
        assert!(*harness.state());
    }

    #[test]
    fn a_folded_rail_opens_from_its_name_as_from_its_caret() {
        let mut harness = egui_kittest::Harness::new_ui_state(
            |ui, open| {
                collapsed_panel(ui, "test-rail", "Controls", false, "Expand controls", open);
            },
            false,
        );
        harness.run();
        harness.get_by_label("Controls").click();
        harness.run();
        assert!(*harness.state(), "the name opens it");
    }

    #[test]
    fn sidebar_labels_a_default_scene_by_its_title_not_its_fn_name() {
        let scenes = vec![scene("view", "m", true)];
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "MyCar / Map")],
        });
        let icons = crate::svg::Icons::load();
        let mut selected = None;
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            render_node(
                ui,
                &tree,
                &sidebar(&scenes, &icons),
                &mut selected,
                false,
                true,
            );
        });
        harness.run();
        assert!(
            harness.query_by_label("Map").is_some(),
            "the title node labels the entry"
        );
        assert!(
            harness.query_by_label("view").is_none(),
            "the fn name is not shown"
        );
    }

    #[test]
    fn sidebar_shows_additional_named_scenes_under_the_title_folder() {
        // Distinct from the "Map" title node, so the leaf queries below stay unambiguous.
        let scenes = vec![scene("grid", "m", true), scene("aerial", "m", false)];
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "MyCar / Map")],
        });
        let icons = crate::svg::Icons::load();
        let mut selected = None;
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            render_node(
                ui,
                &tree,
                &sidebar(&scenes, &icons),
                &mut selected,
                false,
                true,
            );
        });
        harness.run();
        assert!(harness.query_by_label("Grid").is_some());
        assert!(harness.query_by_label("Aerial").is_some());
    }

    /// Two roots, each with one scene under it.
    /// Every name is distinct: a label shared by a folder and a leaf would match twice,
    /// and `query_by_label` takes that as the test's own mistake.
    fn two_roots() -> (Vec<SceneEntry>, TreeNode) {
        let scenes = vec![scene("grid", "m", false), scene("spin", "n", false)];
        let tree = build_tree(&Manifest {
            scenes: scenes.clone(),
            groups: vec![group("m", "Components / Map"), group("n", "Motion / Orbit")],
        });
        (scenes, tree)
    }

    /// A folded header draws none of its children, so a label from inside one
    /// is absent from the tree AccessKit reports.
    fn labels_under(collapsed: Collapsed, filter: &'static str) -> Vec<bool> {
        let (scenes, tree) = two_roots();
        let icons = crate::svg::Icons::load();
        let mut selected = None;
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            let sidebar = Sidebar {
                scenes: &scenes,
                icons: &icons,
                filter,
                collapsed: &collapsed,
                reveal: None,
            };
            render_node(ui, &tree, &sidebar, &mut selected, false, true);
        });
        harness.run();
        ["Grid", "Spin"]
            .into_iter()
            .map(|label| harness.query_by_label(label).is_some())
            .collect()
    }

    #[test]
    fn every_folder_starts_folded_when_the_setting_says_so() {
        assert_eq!(
            labels_under(Collapsed::Everything, ""),
            [false, false],
            "neither root shows its scenes"
        );
        assert_eq!(
            labels_under(Collapsed::Nothing, ""),
            [true, true],
            "and the default leaves both open"
        );
    }

    #[test]
    fn a_selected_scene_is_revealed_inside_folded_ancestors() {
        let (scenes, tree) = two_roots();
        let reveal = scene_key(&scenes[0]);
        let icons = crate::svg::Icons::load();
        let mut selected = Some(reveal.clone());
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            let sidebar = Sidebar {
                scenes: &scenes,
                icons: &icons,
                filter: "",
                collapsed: &Collapsed::Everything,
                reveal: Some(&reveal),
            };
            render_node(ui, &tree, &sidebar, &mut selected, false, true);
        });
        harness.run();

        assert!(harness.query_by_label("Grid").is_some());
        assert!(
            harness.query_by_label("Spin").is_none(),
            "unselected folders retain their configured state"
        );
    }

    #[test]
    fn only_the_named_roots_start_folded_and_the_name_ignores_case() {
        assert_eq!(
            labels_under(Collapsed::from(["components"]), ""),
            [false, true],
            "the named root folds however it was capitalised; the other is untouched"
        );
        assert_eq!(
            labels_under(Collapsed::from(["Nothing By That Name"]), ""),
            [true, true],
            "a name matching no root folds nothing"
        );
    }

    /// Folding is a starting state, and a filter is a search — a match has to show
    /// even when it lives inside a folder that started folded.
    #[test]
    fn a_filter_reaches_into_a_folder_that_started_folded() {
        assert_eq!(
            labels_under(Collapsed::Everything, "spin"),
            [false, true],
            "the match shows and the folder that doesn't match stays out of the way"
        );
    }

    #[test]
    fn a_bool_and_a_list_of_roots_both_convert() {
        assert_eq!(Collapsed::from(true), Collapsed::Everything);
        assert_eq!(Collapsed::from(false), Collapsed::Nothing);
        let roots = Collapsed::Roots(vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(Collapsed::from(["a", "b"]), roots, "an array literal");
        assert_eq!(Collapsed::from(vec!["a", "b"]), roots, "a vec of strs");
        assert_eq!(
            Collapsed::from(vec!["a".to_owned(), "b".to_owned()]),
            roots,
            "and a vec of owned strings"
        );
    }

    /// Only the top level: `Roots` names the folders the sidebar opens with,
    /// so a nested folder of the same name keeps its own state.
    #[test]
    fn a_nested_folder_is_not_folded_by_a_root_of_the_same_name() {
        let collapsed = Collapsed::from(["deep"]);
        assert!(collapsed.folds("deep", true));
        assert!(!collapsed.folds("deep", false));
        assert!(Collapsed::Everything.folds("deep", false), "unlike all");
    }
}

/// Scaffold scenes, compiled into tests so shipped examples stay compatible with the API.
/// Their `#[scene]` registrations are visible through [`Linked`]. The femtovg example in
/// `scripts/offscreen.scene.rs` has extra dependencies and is checked separately.
///
/// The directory comes off the module rather than each file: inside a child's `#[path]`,
/// a `..` resolves against `src/scaffold_scenes/`, which is not a directory that exists.
#[cfg(test)]
#[path = "../template"]
mod scaffold_scenes {
    #[path = "animation.scene.rs"]
    mod animation;
    #[path = "badge.scene.rs"]
    mod badge;
    #[path = "canvas_clip.scene.rs"]
    mod canvas_clip;
    #[path = "example.scene.rs"]
    mod example;
    #[path = "form.scene.rs"]
    mod form;
    #[path = "globals.scene.rs"]
    pub(crate) mod globals;
    #[path = "keyboard.scene.rs"]
    mod keyboard;
    #[path = "knobs.scene.rs"]
    mod knobs;
    #[path = "matrix.scene.rs"]
    mod matrix;
    #[path = "notices.scene.rs"]
    mod notices;
    #[path = "padding.scene.rs"]
    mod padding;
    #[path = "studio.scene.rs"]
    mod studio;
    #[path = "tasks.scene.rs"]
    mod tasks;
    // `pub(crate)` unlike its siblings, so its colour constants can be asserted on.
    #[path = "wgpu.scene.rs"]
    pub(crate) mod wgpu;
}

// Stand in for the alias emitted by `scenes_dylib!` in generated catalogs.
#[cfg(test)]
#[doc(hidden)]
type __GalleryGlobals = scaffold_scenes::globals::Globals;

#[cfg(test)]
mod keyboard_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod play_tests;
