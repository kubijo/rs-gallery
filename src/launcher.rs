//! The config-driven entry point: read `gallery.toml`, build the scenes dylib from its globs, load
//! it, and open the window — plus the cargo plumbing that does the building and the watching.

use std::{
    collections::{HashMap, HashSet},
    io::{IsTerminal as _, Write as _},
    process::{Command, Stdio},
};

use camino::{Utf8Path, Utf8PathBuf};
use clap::Parser;
use gallery_build::canonical;

use crate::{
    HotDylib, RunOptions, SceneEntry, SceneSource, Settings,
    crash::{self, LastBuild, parent},
    diagnostic::Diagnostic,
    render, run_with,
    tree::{resolve_scene, scene_key},
    update::check_updates,
    watch::{self, BuildFailure, Failures, HotStatus, RebuildCommand, Watching},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const DEFAULT_WINDOW_TITLE: &str = "Gallery";

/// The consumer's entire `main`. Both arguments are required
/// — a `setup` closure and [`Settings`], which names
/// the [`Renderer`](crate::Renderer):
///
/// ```no_run
/// fn main() -> gallery::eframe::Result {
///     gallery::launch!(|_| {}, gallery::Settings::new(gallery::Renderer::Wgpu))
/// }
/// ```
///
/// Expands to [`launch()`] with the calling crate's name and manifest dir filled in.
/// `setup` runs against the fresh egui context
/// (e.g. `|ctx| gallery::egui_extras::install_image_loaders(ctx)`).
#[macro_export]
macro_rules! launch {
    ($setup:expr, $settings:expr) => {
        $crate::launch(
            env!("CARGO_PKG_NAME"),
            env!("CARGO_MANIFEST_DIR"),
            $settings,
            $setup,
        )
    };
}

/// Read the config, build the scenes dylib from its globs, load it,
/// and open the window — or, headlessly, render scenes to PNGs instead.
///
/// Prefer the [`launch!`](macro@crate::launch) macro, which fills `package`/`manifest_dir` from the calling crate.
/// `--help` lists the arguments.
///
/// # Panics
/// If the scenes dylib can't be built.
/// A bad argument or config, an unmatched scene
/// or knob, a `[kotlin]` module that can't be built,
/// scenes that can't be loaded or a failed render
/// exits with a message instead.
pub fn launch(
    package: &str,
    manifest_dir: &str,
    settings: Settings,
    setup: impl Fn(&egui::Context) + 'static,
) -> eframe::Result {
    let cli = Cli::parse();
    crate::render::built_for(Utf8Path::new(manifest_dir));
    // A window's parent has said it already.
    if cli.window_of.is_none() {
        anstream::eprintln!("{}", version_banner());
    }
    // Before the config is read, so that one `--config` names can't stop you
    // finding out that the pinned version is the reason it is refused.
    if cli.check_updates {
        check_updates();
        return Ok(());
    }
    if has_parent(&cli)
        && let Some(result) = parent::run(package)
    {
        return result;
    }
    let child = cli
        .window_of
        .as_ref()
        .map(|dir| crash::Child::start(dir.as_std_path()));
    let config_path = cli
        .config
        .clone()
        .unwrap_or_else(|| Utf8Path::new(manifest_dir).join("gallery.toml"));
    let krate = Crate {
        package,
        manifest_dir,
    };
    let last = child.as_ref().and_then(crash::Child::last_build);
    // Where the window's parent keeps
    // the Kotlin build that last worked.
    let kept = cli.window_of.as_ref().map(|dir| dir.join("kotlin"));
    let declared = match &last {
        Some(last) => Declared::read_or_last(&config_path, last),
        None => Declared::read(&config_path),
    };
    let declared = declared.unwrap_or_else(|reason| fail(&reason.into()));
    // Before the builds, so that what is edited
    // while they run is built after them.
    let module = declared.kotlin.filter(|_| cli.hot);
    let watching = cli.hot.then(|| {
        let packages = packages(manifest_dir, last.as_ref());
        let project = module.map(|module| module.project());
        let scenes = watch_scenes(packages.clone(), &declared.config, project);
        (packages, scenes)
    });
    let (packages, watching) = watching.unzip();
    // Kept until the window has closed.
    let _copies = module.map(|module| module.go_live().unwrap_or_else(|e| fail(&e.into())));
    let watching_module = module.map(|module| Watching::of(&[module.project().to_owned()]));
    let kotlin = declared.config.kotlin.clone();
    let built = match (&last, &kept) {
        (Some(last), Some(kept)) => Ok(build_again(krate, declared, last, kept)),
        _ => first_build(krate, declared, headless(&cli), kept.as_deref()),
    };
    let catalog = built.unwrap_or_else(|reason| fail(&reason.into()));
    let build = catalog.last_build(packages.unwrap_or_default());
    let Declared {
        config, defaults, ..
    } = catalog.declared;
    crate::render::use_cursor(config.record.cursor.as_ref());
    let mut failed = catalog.failed;
    let mut source = HotDylib::at(build.dylib.clone(), cli.hot).unwrap_or_else(|e| {
        let why = format!("There are no scenes to show: the ones built can't be loaded: {e}");
        if last.is_none() {
            fail(&why.into())
        }
        anstream::eprintln!("gallery: {why}");
        failed.load = Some(BuildFailure::not_loaded(why));
        HotDylib::unopened(build.dylib.clone(), cli.hot)
    });
    // Made here because both sides are handed it from here:
    // the watcher reports into it, and the shell draws from it.
    let hot = HotStatus::opened(failed);
    let shows_builds = cli.hot || !hot.failures().is_empty();
    if cli.hot {
        source.hot = Some(hot.clone());
    }
    let manifest = source.manifest();
    let globals = source.globals();
    let plays = source.plays();
    if let Some(child) = &child {
        child.opened_from(&build);
    }

    // Everything above is how scenes get here at all, so a headless run branches only where the window
    // would have opened — before any watcher, which nothing would be left to shut down.
    if let Some(capture) = shots(&cli, &config.path, &defaults) {
        return match render::render_with_globals(
            &manifest,
            globals,
            &plays,
            settings.renderer,
            &setup,
            &capture,
            render::LogMode::detect(cli.log, defaults.log)
                .unwrap_or_else(|reason| fail(&reason.into())),
        ) {
            Ok(()) => Ok(()),
            Err(reason) => fail(&reason),
        };
    }

    // Matched here rather than mid-frame:
    // a miss can still be reported and exited on.
    let asked = cli.scene.as_deref();
    let up = child.as_ref().and_then(crash::Child::scene);
    let scene = opens_on(&manifest.scenes, asked, up, last.is_none());
    let scene = scene.unwrap_or_else(|reason| fail(&reason));
    let watcher = watching.map(|watching| {
        let rebuild = rebuild(manifest_dir, &config.path, kotlin, &hot);
        watch::spawn_scenes(watching, rebuild, &hot.scenes)
    });
    let kotlin_watcher = module.zip(watching_module).map(|(module, watching)| {
        let builds = hot.kotlin.clone();
        watch::spawn(watching, &hot.kotlin, move |watcher, by_hand| {
            module.rebuild(kept.as_deref(), &builds, watcher, by_hand);
        })
    });
    let options = RunOptions {
        frames: cli.frames,
        scene,
        child,
        hot: shows_builds.then_some(hot),
        watcher: watcher.clone(),
        kotlin_watcher: kotlin_watcher.clone(),
        prose_scale: defaults.render.prose_scale,
        reader: Some(config.id.clone().unwrap_or_else(|| package.to_owned())),
        // A run of counted frames is measured, not read: it takes the catalog's own scale.
        remembers: cli.frames.is_none(),
    };
    let title = window_title(settings.title.as_deref().unwrap_or(&config.title));
    let result = run_with(&title, source, settings, setup, options);
    // Also covers a native-startup failure before
    // the app could take ownership of the watchers.
    for watcher in [watcher, kotlin_watcher].into_iter().flatten() {
        watcher.stop_and_join();
    }
    result
}

/// The key of the scene to open a window on: the one `up` in the window before,
/// or else what `asked`, the pattern of `--scene`, matches.
///
/// # Errors
/// As [`resolve_scene`], and only in the `first` window:
/// what the pattern matched may be gone since.
fn opens_on(
    scenes: &[SceneEntry],
    asked: Option<&str>,
    up: Option<String>,
    first: bool,
) -> Result<Option<String>, Diagnostic> {
    let asked = asked.map(|pattern| resolve_scene(scenes, pattern).map(scene_key));
    match asked.transpose() {
        Err(reason) if first => Err(reason),
        asked => Ok(up.or(asked.unwrap_or_default())),
    }
}

/// The crate a catalog's scenes are in.
#[derive(Clone, Copy)]
struct Crate<'a> {
    package: &'a str,
    manifest_dir: &'a str,
}

/// What a `gallery.toml` comes to.
struct Declared {
    config: gallery_build::Config,
    /// The text of it.
    text: String,
    defaults: render::Defaults,
    kotlin: Option<&'static crate::kotlin::Catalog>,
    /// Why it isn't what the file now reads, where it isn't.
    refused: Option<BuildFailure>,
}

impl Declared {
    fn read(path: &Utf8Path) -> Result<Self, String> {
        let (path, text) = gallery_build::Config::text(path)?;
        Self::of(path, text)
    }

    /// As [`read`](Self::read), or what
    /// the `last` build had where that is refused.
    ///
    /// # Errors
    /// When not even that is accepted any more.
    fn read_or_last(path: &Utf8Path, last: &LastBuild) -> Result<Self, String> {
        Self::read(path).or_else(|why| {
            anstream::eprintln!("gallery: {why}");
            let last = Self::of(last.config.clone(), last.text.clone())?;
            Ok(Self {
                refused: Some(BuildFailure::refused(why)),
                ..last
            })
        })
    }

    fn of(path: Utf8PathBuf, text: String) -> Result<Self, String> {
        let config = gallery_build::Config::parse(path, &text)?;
        let defaults = render::Defaults::of(&config)?;
        // Last, as the process keeps the first it opens.
        let kotlin = crate::kotlin::open(&config)?;
        Ok(Self {
            config,
            text,
            defaults,
            kotlin,
            refused: None,
        })
    }
}

/// A catalog, built.
struct Catalog {
    declared: Declared,
    dylib: Utf8PathBuf,
    failed: Failures,
}

impl Catalog {
    fn last_build(&self, packages: Vec<Utf8PathBuf>) -> LastBuild {
        LastBuild {
            config: self.declared.config.path.clone(),
            text: self.declared.text.clone(),
            dylib: self.dylib.clone(),
            packages,
        }
    }
}

/// Build the scenes and the Kotlin module, side by side.
fn both<D, M: Send>(
    kotlin: Option<&'static crate::kotlin::Catalog>,
    module: impl FnOnce(&'static crate::kotlin::Catalog) -> M + Send,
    dylib: impl FnOnce() -> D,
) -> (D, Option<M>) {
    std::thread::scope(|scope| {
        let module = kotlin.map(|catalog| scope.spawn(|| module(catalog)));
        let dylib = dylib();
        let module = module.map(|module| {
            if !module.is_finished() {
                anstream::eprintln!("gallery: building the Kotlin module…");
            }
            module.join().expect("the Kotlin build reports its errors")
        });
        (dylib, module)
    })
}

/// Build the catalog as `declared`, with a copy
/// of the Kotlin module to be `kept` for [`build_again`].
///
/// # Errors
/// When the Kotlin module doesn't build.
///
/// # Panics
/// As [`build_lib`].
fn first_build(
    krate: Crate<'_>,
    declared: Declared,
    quiet: bool,
    kept: Option<&Utf8Path>,
) -> Result<Catalog, String> {
    let (path, gradle) = (&declared.config.path, declared.kotlin.is_some());
    let (dylib, module) = both(
        declared.kotlin,
        |kotlin| kotlin.build(kept),
        || build_lib(krate.package, krate.manifest_dir, path, quiet, gradle),
    );
    module.transpose()?;
    Ok(Catalog {
        declared,
        dylib,
        failed: Failures::default(),
    })
}

/// Build it for a window opened again, from the `last` build
/// and the module `kept` wherever there is no new one:
/// the window is not to be lost to an edit.
fn build_again(
    krate: Crate<'_>,
    mut declared: Declared,
    last: &LastBuild,
    kept: &Utf8Path,
) -> Catalog {
    let refused = declared.refused.take();
    let config = &declared.config.path;
    let scenes = || {
        // Cargo would say the same of it. One refused
        // for its JDK, say, is no concern of the scenes.
        if refused.is_some() && gallery_build::Config::read(config).is_err() {
            return Err(None);
        }
        rebuild_lib(krate, config).map_err(Some)
    };
    let (scenes, module) = both(declared.kotlin, |kotlin| kotlin.build_again(kept), scenes);
    let (dylib, scenes) = match scenes {
        Ok(dylib) => (dylib, None),
        Err(failure) => (last.dylib.clone(), on_last(&last.dylib, failure)),
    };
    let kotlin = module.and_then(Result::err).map(BuildFailure::told);
    Catalog {
        declared,
        dylib,
        failed: Failures {
            config: refused,
            scenes,
            load: None,
            kotlin,
        },
    }
}

/// The `failure` of the scenes to show over those
/// of the last `dylib`, which cargo may have cleaned away.
fn on_last(dylib: &Utf8Path, failure: Option<BuildFailure>) -> Option<BuildFailure> {
    if dylib.is_file() {
        anstream::eprintln!("gallery: the scenes are the last ones that built");
        return failure;
    }
    let gone = format!("There are no scenes to show: `{dylib}`, the last build, is gone");
    anstream::eprintln!("gallery: {gone}");
    Some(match failure {
        Some(mut failure) => {
            failure.add(gone);
            failure
        }
        None => BuildFailure::told(gone),
    })
}

/// As [`build_lib`], with all cargo said where that fails.
fn rebuild_lib(krate: Crate<'_>, config: &Utf8Path) -> Result<Utf8PathBuf, BuildFailure> {
    let made = watch::build_once(build_command(krate.manifest_dir, config))?;
    dylib_among(made, krate.package).map_err(BuildFailure::told)
}

fn version_banner() -> String {
    format!("gallery {VERSION}")
}

pub(crate) fn window_title(title: &str) -> String {
    let title = if title.trim().is_empty() {
        DEFAULT_WINDOW_TITLE
    } else {
        title
    };
    format!("{title} · {VERSION}")
}

/// Report a headless failure the way clap reports a bad argument — on stderr, then a non-zero exit —
/// rather than a panic, which buries the part the caller has to act on under a backtrace notice.
fn fail(problem: &Diagnostic) -> ! {
    problem.report();
    std::process::exit(1)
}

/// `--record`'s recording,
/// with the flags' format, hold and glide, else the catalog's.
fn rendered_record(
    record: render::Record,
    cli: &Cli,
    defaults: &render::RecordDefaults,
) -> Result<render::Record, String> {
    let has_play = cli.play.is_some();
    let record = render::Record {
        formats: cli.record_format.or(defaults.formats).unwrap_or_default(),
        hold: cli.record_hold,
        input: defaults.input,
        glide: render::glide_with(
            cli.record_glide
                .as_ref()
                .map(|GlideFlag(glide)| glide.easing(defaults.glide.easing))
                .transpose()?,
            defaults.glide,
            has_play,
        )?,
        ..record
    };
    record.check(has_play)?;
    Ok(record.holding(defaults.hold, has_play))
}

/// `--record-glide` as given, an easing's name checked.
#[derive(Clone, Debug)]
struct GlideFlag(render::GlideSetting);

impl GlideFlag {
    fn parse(name: &str) -> Result<Self, String> {
        let setting = match name {
            "true" => render::GlideSetting::On(true),
            "false" => render::GlideSetting::On(false),
            _ => render::GlideSetting::Eased(name.to_owned()),
        };
        setting.easing(None)?;
        Ok(Self(setting))
    }
}

/// Whether this run opens its window in a process
/// of its own, to outlive a crash of it.
///
/// Not to draw a counted number of frames: such a run is measured.
fn has_parent(cli: &Cli) -> bool {
    !headless(cli) && cli.frames.is_none() && !cli.one_process && cli.window_of.is_none()
}

/// Whether this run writes to stdout and exits instead of opening a window.
fn headless(cli: &Cli) -> bool {
    cli.capture.is_some() || cli.render.is_some() || cli.list_knobs || cli.init_capture
}

/// The shots this invocation asks for, or `None` when it wants the window.
///
/// A recipe describes its own. The single-scene flags describe one shot between them,
/// so asking for several at once stays coherent — a listing
/// or a generated recipe then says what the image beside it was set to.
fn shots(cli: &Cli, config: &Utf8Path, defaults: &render::Defaults) -> Option<render::Capture> {
    if !headless(cli) {
        return None;
    }
    if let Some(recipe) = &cli.capture {
        // Relative to the config, like the scene globs:
        // both describe the instance, not the shell.
        let recipe = config.parent().unwrap_or(Utf8Path::new(".")).join(recipe);
        let mut capture = render::read_recipe(&recipe, cli.out.as_deref(), defaults)
            .unwrap_or_else(|reason| fail(&reason));
        for shot in &mut capture.shots {
            shot.globals.extend(cli.global.iter().cloned());
            if let Some(play) = &mut shot.play {
                play.steps = cli.steps || defaults.steps.unwrap_or(false);
            }
        }
        return Some(capture);
    }
    let scene = cli.scene.clone().expect("clap requires --scene for these");
    // `--frames` also drives a windowed profiling run, where any count is meaningful,
    // so it is checked here rather than by clap.
    render::check_frames(cli.frames).unwrap_or_else(|reason| fail(&reason.into()));
    let render = &defaults.render;
    let scale = cli.scale.or(render.scale).unwrap_or(render::DEFAULT_SCALE);
    render::check_scale(scale).unwrap_or_else(|reason| fail(&reason.into()));
    let size = match &cli.size {
        Some(size) => render::parse_size(size).unwrap_or_else(|reason| fail(&reason.into())),
        None => render.size.unwrap_or(render::DEFAULT_SIZE),
    };
    Some(render::Capture {
        shots: vec![render::Shot {
            scene,
            out: cli.render.clone(),
            size,
            scale,
            knobs: cli.knob.iter().cloned().collect(),
            globals: cli.global.iter().cloned().collect(),
            frames: cli.frames.or(render.frames),
            trim: !cli.no_trim && render.trim.unwrap_or(true),
            prose_scale: render.prose_scale.unwrap_or(render::DEFAULT_PROSE_SCALE),
            // A recipe option: one shot on the command line is drawn as asked.
            settle: false,
            list: cli.list_knobs,
            template: cli.init_capture,
            play: cli.play.clone().map(|name| render::ShotPlay {
                name,
                trace: render::Trace::default(),
                steps: true,
            }),
            record: cli.record.map(|record| {
                rendered_record(record, cli, &defaults.record)
                    .unwrap_or_else(|reason| fail(&reason.into()))
            }),
        }],
        // Both gather a recipe's shots; one shot on the command line has nothing to gather.
        sheet: None,
        report: None,
    })
}

/// An egui component gallery: browse scenes in a window, or render them to PNGs headlessly.
///
/// `--render` takes `--knob`; `--capture` sets knobs in its recipe. Both take `--global`.
/// `--list-knobs` prints the control labels and their current values.
#[derive(Parser)]
#[command(version)]
#[command(group(clap::ArgGroup::new("headless").args(["render", "capture", "list_knobs", "init_capture"]).multiple(true)))]
struct Cli {
    /// The catalog's config: its scene globs and every default [default: <manifest-dir>/gallery.toml]
    #[arg(long, value_name = "PATH")]
    config: Option<Utf8PathBuf>,

    /// Rebuild and hot-swap scenes and Kotlin composables as they are edited
    #[arg(long, conflicts_with_all = ["render", "capture", "list_knobs", "init_capture"])]
    hot: bool,

    /// Report whether a newer gallery is out, and what changed since this one
    #[arg(long)]
    check_updates: bool,

    /// The scene to render or list, or to open the window on:
    /// a whole key, else a case-insensitive regex. Must match exactly one
    #[arg(long, value_name = "PATTERN")]
    scene: Option<String>,

    /// Frames to draw before exiting (windowed) or capturing (headless)
    /// [default: none windowed; headless, gallery.toml's `[render] frames`, else 4]
    #[arg(long, value_name = "N")]
    frames: Option<u32>,

    /// Render one scene's canvas to a PNG and exit
    #[arg(long, value_name = "PATH", requires = "scene")]
    render: Option<Utf8PathBuf>,

    /// Set a catalog global; repeat for more controls (overrides recipe globals)
    #[arg(long, value_name = "LABEL=VALUE", value_parser = render::parse_assignment, requires = "headless")]
    global: Vec<render::KnobOverride>,

    /// Set a scene knob; repeat for more controls (capture knobs belong in the recipe)
    #[arg(long, value_name = "LABEL=VALUE", value_parser = render::parse_assignment, requires = "headless", conflicts_with = "capture")]
    knob: Vec<render::KnobOverride>,

    /// Run one of the scene's plays before rendering it (capture plays belong in the recipe)
    #[arg(
        long,
        value_name = "NAME",
        requires = "render",
        conflicts_with_all = ["init_capture", "capture"]
    )]
    play: Option<String>,

    /// Record beside the render: `FPS:SECONDS`
    /// once the scene settles, or `FPS` with `--play` to record the play
    #[arg(
        long,
        value_name = "FPS[:SECONDS]",
        value_parser = render::parse_record,
        requires = "render",
        conflicts_with_all = ["init_capture", "capture"]
    )]
    record: Option<render::Record>,

    /// The recording's format: `mp4` (small, seekable), `apng` (lossless, comparable)
    /// or `gif` (shows anywhere; 256 colours, at most 50 fps), or several from one run as `apng,gif`
    /// [default: gallery.toml's `[record] format`, else mp4]
    #[arg(long, value_name = "FORMAT[,FORMAT]", requires = "record")]
    record_format: Option<render::VideoFormats>,

    /// Seconds a play's recording pauses at each step's end, so a step can be followed;
    /// 0 for none [default: gallery.toml's `[record] hold`, else 0.5]
    #[arg(long, value_name = "SECONDS", requires = "record")]
    record_hold: Option<f32>,

    /// Glide a play's recorded pointer to each gesture:
    ///  - `linear`, `cubic-in-out` or `cubic-out`
    ///  - `true` (bare), gallery.toml's easing, else `cubic-in-out`
    ///  - `false` or `off`, whatever gallery.toml says
    ///
    /// [default: gallery.toml's `[record] glide`, else off]
    #[arg(
        long,
        verbatim_doc_comment,
        value_name = "EASING",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = GlideFlag::parse,
        requires = "record"
    )]
    record_glide: Option<GlideFlag>,

    /// Canvas size to render at [default: gallery.toml's
    /// `[render] size`, else 1280x720]
    #[arg(long, value_name = "WxH")]
    size: Option<String>,

    /// Device pixels to the point, as a display's scale factor
    /// would set it — the same picture at that many times
    /// the pixels [default: gallery.toml's `[render] scale`, else 1]
    #[arg(long, value_name = "N")]
    scale: Option<f32>,

    /// Keep the whole canvas, rather than cropping the PNG
    /// to what the scene drew, whatever gallery.toml's `[render] trim` says
    #[arg(long)]
    no_trim: bool,

    /// Print the scene's knobs,
    /// their kinds and their values, and exit
    #[arg(long, requires = "scene")]
    list_knobs: bool,

    /// Print a capture recipe for the scene,
    /// its knobs filled in at their current values, and exit
    #[arg(long, requires = "scene")]
    init_capture: bool,

    /// Render every shot in a capture recipe
    /// (TOML, relative to the config) and exit
    #[arg(long, value_name = "PATH", conflicts_with_all = ["render", "scene", "list_knobs", "init_capture", "size", "scale", "no_trim"])]
    capture: Option<Utf8PathBuf>,

    /// Keep each play's whole log as it ran, rather than one line
    /// for a play that passed (a single `--play` always does)
    /// [default: gallery.toml's `[plays] steps`, else off]
    #[arg(long, requires = "capture")]
    steps: bool,

    /// How plays are shown as they run: `live`, redrawn in place;
    /// `linear`, each play printed once it is over;
    /// or `off` [default: GALLERY_LOG, else gallery.toml's `[plays] log`,
    /// else live on a terminal and linear otherwise]
    #[arg(long, value_name = "MODE")]
    log: Option<render::LogMode>,

    /// Where --capture writes, overriding the recipe's own `out`
    #[arg(long, value_name = "DIR", requires = "capture")]
    out: Option<Utf8PathBuf>,

    /// Open the window in this very process, for a debugger to follow.
    /// A crash then ends it, where the window otherwise opens again with a report
    #[arg(long)]
    one_process: bool,

    /// This process is a window, whose parent shares this directory with it
    #[arg(long = parent::WINDOW_OF, value_name = "DIR", hide = true)]
    window_of: Option<Utf8PathBuf>,
}

/// Build the scenes dylib of `package` once, blocking, so the loader
/// finds it on first launch; where it is, which only cargo knows:
/// its `build-dir` may be apart from where it puts it.
///
/// A headless run's entire output is the paths it wrote,
/// which a screen of `Compiling` lines buries.
///
/// `--quiet` drops that progress and still lets errors through.
///
/// `gradle` is whether it builds a module at the same time.
pub(crate) fn build_lib(
    package: &str,
    manifest_dir: &str,
    config: &Utf8Path,
    quiet: bool,
    gradle: bool,
) -> Utf8PathBuf {
    let mut command = build_command(manifest_dir, config);
    if quiet {
        command.arg("--quiet");
    }
    command
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit());
    let progress = Progress::start(quiet, gradle);
    let built = command.output().ok();
    progress.clear();
    let built = built.filter(|built| built.status.success());
    let built = built.expect("`cargo build --lib` for the scenes dylib failed");
    let made = watch::files_made(&built.stdout);
    dylib_among(made, package).unwrap_or_else(|e| panic!("{e}"))
}

/// The scenes dylib of `package` among the files a build `made`.
fn dylib_among(made: Vec<Utf8PathBuf>, package: &str) -> Result<Utf8PathBuf, String> {
    let file = crate::hot::dylib_file(&package.replace('-', "_"));
    let mut dylibs = made.into_iter().filter(|path| path.is_file());
    let dylib = dylibs.find(|path| path.file_name() == Some(&file));
    dylib.ok_or_else(|| format!("`cargo build --lib` made no `{file}`; is it a dylib's crate?"))
}

/// A line saying the scenes are compiling,
/// rubbed out again once they have.
///
/// A quiet build prints nothing for as long
/// as it takes, which reads as a hang.
///
/// This goes on stderr, so `--init-capture`'s TOML
/// on stdout stays pipeable, and only to a terminal,
/// since a CI log has no cursor to move back over.
///
/// It stays when Gradle builds at the same time,
/// whose first error would go on the end of it.
struct Progress(bool);

impl Progress {
    const LINE: &'static str = "gallery: compiling scenes…";

    fn start(quiet: bool, gradle: bool) -> Self {
        let shown = quiet && std::io::stderr().is_terminal();
        if shown {
            eprint!("{}{}", Self::LINE, if gradle { "\n" } else { "" });
            let _ = std::io::stderr().flush();
        }
        Self(shown && !gradle)
    }

    fn clear(self) {
        if self.0 {
            eprint!("\r{:width$}\r", "", width = Self::LINE.chars().count());
            let _ = std::io::stderr().flush();
        }
    }
}

/// The build the first one and every rebuild both run,
/// so they write the one dylib the loader reads.
fn build_command(manifest_dir: &str, config: &Utf8Path) -> Command {
    let mut command = cargo(manifest_dir, config);
    command.args(["build", "--lib"]);
    if let Some(profile) = host_profile() {
        command.args(["--profile", &profile]);
    }
    command
}

/// The cargo profile this binary was built under,
/// read off its own path: cargo drops the host binary
/// in `<target>/<profile-dir>/`, and every profile's
/// directory is its own name — `dev` alone differs,
/// building into `debug`.
///
/// The scenes dylib has to match, because [`HotDylib`]
/// loads it from the executable's directory.
///
/// Built under any other profile it lands somewhere
/// nothing reads, and the cold compile that produced
/// it is pure cost.
fn host_profile() -> Option<String> {
    let dir = crate::hot::profile_dir().ok()?;
    let dir = dir.file_name()?;
    Some(if dir == "debug" { "dev" } else { dir }.to_owned())
}

/// How the scenes dylib is rebuilt on every scene change;
/// each fresh `.so` is what [`HotDylib`] reloads,
/// and the cycle between the two is what `hot`
/// carries to the shell.
///
/// A build runs as a process group (unix) / job object (windows),
/// so orderly shutdown takes down its whole tree before eframe
/// tears down the graphics backends.
///
/// It isn't while `config` doesn't parse, as cargo would say the same of it.
/// A config refused for anything else, such as its JDK,
/// is told of and doesn't keep the scenes from building.
///
/// Nor does another `[kotlin]` than `running`,
/// which only a restart can take up.
fn rebuild(
    manifest_dir: &str,
    config: &Utf8Path,
    running: Option<gallery_build::Kotlin>,
    hot: &HotStatus,
) -> RebuildCommand {
    let manifest_dir = manifest_dir.to_owned();
    let (config, hot) = (config.to_owned(), hot.clone());
    Box::new(move || {
        let read = gallery_build::Config::read(&config);
        let checked = read.as_ref().map_err(Clone::clone).and_then(|config| {
            render::Defaults::of(config)?;
            crate::kotlin::check(config)?;
            Ok(config.kotlin != running)
        });
        let changed = matches!(checked, Ok(true));
        let refused = checked.err();
        if let Some(why) = &refused {
            anstream::eprintln!("gallery: {why}");
        }
        let restart = changed.then(|| BuildFailure::restart("`[kotlin]` changed in gallery.toml"));
        restart.iter().for_each(BuildFailure::print);
        hot.kotlin.config_waits(restart);
        hot.scenes.config_waits(refused.map(BuildFailure::refused));
        read.is_ok().then(|| build_command(&manifest_dir, &config))
    })
}

/// A cargo command in the crate dir, naming the config
/// only where `build.rs` would not find it.
///
/// The path rather than the globs it declares, so a bare `cargo build`
/// and this one read the same file rather than restating each other's globs.
///
/// And nothing at all for the usual config: a variable named
/// in `rerun-if-env-changed` is part of the build script's
/// fingerprint, so one appearing and disappearing as you alternate
/// rebuilds the dylib whatever the globs say.
fn cargo(manifest_dir: &str, config: &Utf8Path) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(manifest_dir);
    for name in inherited_from_cargo() {
        command.env_remove(name);
    }
    if config != default_config(manifest_dir) {
        command.env("GALLERY_CONFIG", config.as_str());
    }
    command
}

/// The variables cargo set for *this* binary,
/// which describe the package the shell was launched
/// from and mean nothing to the build it is asking for.
///
/// They are inherited otherwise, and a build script
/// that reads one has it in its fingerprint.
///
/// `ring` reads `CARGO_MANIFEST_DIR`: cargo saw it
/// present under the launcher and absent under a bare
/// `cargo build`, so `ring` rebuilt on every alternation
/// and took the dylib with it.
///
/// `CARGO_HOME`, `CARGO_TARGET_DIR` and the rest
/// of the settings are the user's, and stay.
fn inherited_from_cargo() -> Vec<String> {
    std::env::vars()
        .map(|(name, _)| name)
        .filter(|name| {
            name.starts_with("CARGO_PKG_")
                || matches!(
                    name.as_str(),
                    "CARGO_MANIFEST_DIR"
                        | "CARGO_MANIFEST_PATH"
                        | "CARGO_CRATE_NAME"
                        | "CARGO_BIN_NAME"
                        | "CARGO_PRIMARY_PACKAGE"
                        | "OUT_DIR"
                )
        })
        .collect()
}

/// The `gallery.toml` a scenes `build.rs` reads
/// when nothing points it elsewhere, canonicalised
/// as [`gallery_build::Config`] canonicalises the one it is given.
fn default_config(manifest_dir: &str) -> Utf8PathBuf {
    let path = Utf8Path::new(manifest_dir).join("gallery.toml");
    path.canonicalize_utf8().unwrap_or(path)
}

/// The local packages the scenes are built from,
/// or those of the `last` build where cargo can't say.
fn packages(manifest_dir: &str, last: Option<&LastBuild>) -> Vec<Utf8PathBuf> {
    local_package_roots(manifest_dir).unwrap_or_else(|e| {
        eprintln!("gallery: file watcher: {e}");
        let last = last.map(|last| last.packages.clone());
        last.filter(|packages| !packages.is_empty())
            .unwrap_or_else(|| vec![canonical(Utf8Path::new(manifest_dir))])
    })
}

/// Watch what the scenes in `packages` are built from,
/// which the sources of the Gradle `project` aren't, unless listed.
fn watch_scenes(
    packages: Vec<Utf8PathBuf>,
    config: &gallery_build::Config,
    project: Option<&Utf8Path>,
) -> Result<Watching, String> {
    let watching = Watching::of(&watch_paths(packages, config))?;
    Ok(match project {
        Some(project) => watching.but_kotlin_of(project, &config.hot_watch_paths),
        None => watching,
    })
}

fn watch_paths(mut paths: Vec<Utf8PathBuf>, config: &gallery_build::Config) -> Vec<Utf8PathBuf> {
    paths.extend(config.hot_watch_paths.iter().cloned());
    // `--config` can name one outside the packages.
    paths.push(config.path.clone());
    paths.sort();
    paths.dedup();
    paths.into_iter().fold(Vec::new(), |mut roots, path| {
        if !roots
            .iter()
            .any(|root: &Utf8PathBuf| root.is_dir() && crate::watch::covers(root, &path))
        {
            roots.push(path);
        }
        roots
    })
}

fn local_package_roots(manifest_dir: &str) -> Result<Vec<Utf8PathBuf>, String> {
    let manifest_dir = canonical(Utf8Path::new(manifest_dir));
    let manifest = manifest_dir.join("Cargo.toml");
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(&manifest_dir)
        .manifest_path(&manifest)
        .exec()
        .map_err(|e| format!("cannot read Cargo metadata for `{manifest}`: {e}"))?;
    let package = metadata
        .packages
        .iter()
        .find(|package| package.manifest_path.parent() == Some(manifest_dir.as_path()))
        .ok_or_else(|| format!("Cargo metadata has no package at `{manifest_dir}`"))?;
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| format!("Cargo metadata did not resolve `{manifest}`"))?;
    let nodes: HashMap<_, _> = resolve.nodes.iter().map(|node| (&node.id, node)).collect();
    let packages: HashMap<_, _> = metadata
        .packages
        .iter()
        .map(|package| (&package.id, package))
        .collect();
    let mut pending = vec![package.id.clone()];
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if !reached.insert(id.clone()) {
            continue;
        }
        if let Some(node) = nodes.get(&id) {
            pending.extend(node.dependencies.iter().cloned());
        }
    }

    let mut roots: Vec<Utf8PathBuf> = reached
        .iter()
        .filter_map(|id| packages.get(id))
        .filter(|package| package.source.is_none())
        .filter_map(|package| package.manifest_path.parent().map(canonical))
        .collect();
    roots.sort();
    roots.dedup();
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use indoc::indoc;
    use toml::toml;

    use super::*;
    use crate::test_support::scene;

    #[test]
    fn a_window_opens_on_the_scene_before_it_or_the_one_asked_for() {
        let scenes = [scene("dial", "app", false), scene("list", "app", false)];
        let list = || Some("app::list".to_owned());
        let on = |asked, up, first| opens_on(&scenes, asked, up, first).ok();
        assert_eq!(on(None, None, true), Some(None));
        assert_eq!(on(Some("list"), None, true), Some(list()));
        assert_eq!(on(Some("gone"), None, true), None, "a miss is reported");
        assert_eq!(on(Some("dial"), list(), false), Some(list()));
        assert_eq!(
            on(Some("list"), None, false),
            Some(list()),
            "the window before ended without a scene"
        );
        assert_eq!(on(Some("gone"), None, false), Some(None));
        assert_eq!(on(Some("gone"), list(), false), Some(list()));
    }

    #[test]
    fn a_catalogs_hold_reaches_a_rendered_play_and_leaves_a_timed_recording_be() {
        let catalog = render::RecordDefaults {
            hold: Some(0.25),
            ..render::RecordDefaults::default()
        };
        let hold = |args: &[&str]| {
            let cli = Cli::parse_from(args);
            let record = cli.record.expect("a recording");
            rendered_record(record, &cli, &catalog)
                .unwrap_or_else(|e| panic!("{args:?}: {e}"))
                .hold
        };
        let base = ["gallery", "--scene", "s", "--render", "s.png"];
        assert_eq!(hold(&[&base[..], &["--record", "30:2"]].concat()), None);
        let played = [&base[..], &["--play", "p", "--record", "30"]].concat();
        assert_eq!(hold(&played), Some(0.25));
        let own = [&played[..], &["--record-hold", "0"]].concat();
        assert_eq!(hold(&own), Some(0.0), "the flag outranks the catalog");
    }

    #[test]
    fn a_catalogs_format_and_panel_reach_a_rendered_recording_and_the_flag_outranks_its_format() {
        let apng = render::VideoFormats::from(render::VideoFormat::Apng);
        let catalog = render::RecordDefaults {
            formats: Some(apng),
            input: Some(render::Corner::TopRight),
            ..render::RecordDefaults::default()
        };
        let rendered = |args: &[&str]| {
            let cli = Cli::parse_from(args);
            let record = cli.record.expect("a recording");
            rendered_record(record, &cli, &catalog).unwrap_or_else(|e| panic!("{args:?}: {e}"))
        };
        let base = [
            "gallery", "--scene", "s", "--render", "s.png", "--play", "p", "--record", "30",
        ];
        let record = rendered(&base);
        assert_eq!(record.formats, apng);
        assert_eq!(record.input, Some(render::Corner::TopRight));
        let flagged = [&base[..], &["--record-format", "mp4"]].concat();
        assert_eq!(
            rendered(&flagged).formats,
            render::VideoFormat::Mp4.into(),
            "the flag outranks the catalog"
        );
    }

    #[test]
    fn a_catalogs_glide_reaches_a_rendered_play_and_the_flag_outranks_it() {
        let paced = render::Glide {
            speed: 600.0,
            ..render::Glide::default()
        };
        let glide = |catalog: render::Glide, flags: &[&str]| {
            let catalog = render::RecordDefaults {
                glide: catalog,
                ..render::RecordDefaults::default()
            };
            let args = [
                &[
                    "gallery", "--scene", "s", "--render", "s.png", "--play", "p", "--record", "30",
                ][..],
                flags,
            ]
            .concat();
            let cli = Cli::parse_from(&args);
            let record = cli.record.expect("a recording");
            rendered_record(record, &cli, &catalog)
                .unwrap_or_else(|e| panic!("{args:?}: {e}"))
                .glide
        };
        assert_eq!(glide(paced, &[]), paced, "the catalog's, off");
        assert_eq!(
            glide(paced, &["--record-glide"]),
            render::Glide {
                easing: Some(render::Easing::CubicInOut),
                ..paced
            },
            "on, at the catalog's pace"
        );
        let linear = render::Glide {
            easing: Some(render::Easing::Linear),
            ..paced
        };
        assert_eq!(glide(linear, &[]), linear, "the catalog's, on");
        assert_eq!(
            glide(linear, &["--record-glide", "cubic-out"]).easing,
            Some(render::Easing::CubicOut),
            "the flag outranks the catalog"
        );
        for on in [&["--record-glide"][..], &["--record-glide", "true"]] {
            assert_eq!(
                glide(linear, on).easing,
                Some(render::Easing::Linear),
                "{on:?} keeps the catalog's easing"
            );
        }
        for off in ["off", "false"] {
            assert_eq!(
                glide(linear, &["--record-glide", off]).easing,
                None,
                "`{off}` turns the catalog's glide off for the run"
            );
        }
        let error = Cli::try_parse_from([
            "gallery",
            "--scene",
            "s",
            "--render",
            "s.png",
            "--record",
            "30",
            "--record-glide",
            "bounce",
        ])
        .err()
        .expect("an unknown easing is refused")
        .to_string();
        assert!(error.contains("or `off`"), "{error}");
        let args = [
            "gallery",
            "--scene",
            "s",
            "--render",
            "s.png",
            "--record",
            "30:1",
            "--record-glide",
        ];
        let cli = Cli::parse_from(args);
        let error = rendered_record(cli.record.expect("a recording"), &cli, &Default::default())
            .expect_err("a recording without a play is refused a glide");
        assert!(error.contains("takes no `glide`"), "{error}");
        let off = Cli::parse_from(args.iter().copied().chain(["off"]));
        let record = off.record.expect("a recording");
        let unglided = rendered_record(record, &off, &Default::default())
            .expect("turning the glide off is no harm without a play");
        assert_eq!(unglided.glide.easing, None);
    }

    #[test]
    fn the_dylib_is_where_cargo_says_it_put_it() {
        let artifact = |files: &[&str]| {
            let fields = serde_json::json!({ "reason": "compiler-artifact", "fresh": true, "filenames": files });
            fields.to_string()
        };
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let apart = dir.join(crate::hot::dylib_file("app_gallery"));
        fs::write(&apart, "").expect("written");
        let other = "/target/debug/libserde.rlib";
        let said = [
            artifact(&[other]),
            "a line of something else's".to_owned(),
            artifact(&["/target/debug/libapp_gallery.rlib", apart.as_str()]),
            serde_json::json!({ "reason": "build-finished", "success": true }).to_string(),
        ];
        let made = watch::files_made(said.join("\n").as_bytes());
        assert_eq!(dylib_among(made, "app-gallery"), Ok(apart));
        let error = dylib_among(vec![other.into()], "app-gallery").expect_err("no dylib");
        assert!(error.contains("is it a dylib's crate?"), "{error}");
    }

    #[test]
    fn a_window_opens_again_on_the_last_build_when_there_is_no_new_one() {
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let krate = Crate {
            package: "app",
            manifest_dir: dir.as_str(),
        };
        let last = LastBuild {
            config: dir.join("gallery.toml"),
            text: r#"scene_globs = ["*.scene.rs"]"#.to_owned(),
            dylib: dir.join("libapp.so"),
            packages: vec![dir.to_owned()],
        };
        fs::write(&last.dylib, "").expect("written");
        let manifest = indoc! {r#"
            [package]
            name = "app"
            edition = "2024"
            [workspace]
        "#};
        fs::create_dir(dir.join("src")).expect("a directory");
        fs::write(dir.join("src/lib.rs"), "").expect("written");
        let again = |config: &str, manifest: &str| {
            fs::write(&last.config, config).expect("written");
            fs::write(dir.join("Cargo.toml"), manifest).expect("written");
            let declared = Declared::read_or_last(&last.config, &last);
            let declared = declared.unwrap_or_else(|e| panic!("{e}"));
            let catalog = build_again(krate, declared, &last, &dir.join("kotlin"));
            assert_eq!(
                catalog.last_build(last.packages.clone()),
                last,
                "and the window after it can too"
            );
            assert_eq!(catalog.declared.config.globs.len(), 1);
            let said = |failure: Option<BuildFailure>| {
                let messages = failure.into_iter().flat_map(|failure| failure.messages);
                messages
                    .map(|message| message.text)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            (said(catalog.failed.config), said(catalog.failed.scenes))
        };

        let (toml, cargo) = again("scene_globs = [", manifest);
        assert!(toml.contains("gallery.toml"), "{toml}");
        assert_eq!(cargo, "");
        assert!(!dir.join("Cargo.lock").exists(), "cargo wasn't run");
        assert!(
            Declared::read(&last.config).is_err(),
            "a first window has nothing to open on"
        );

        let (toml, cargo) = again(&last.text, "[package");
        assert_eq!(toml, "");
        assert!(cargo.contains("Cargo.toml"), "{cargo}");

        let no_jdk = indoc! {r#"
            scene_globs = []
            [kotlin]
            project = "ui"
            module = ":catalog"
            jdk.path = "/not/a/jdk"
            gradle.path = "/not/gradle"
        "#};
        let (toml, cargo) = again(no_jdk, "[package");
        assert!(toml.contains("[kotlin]"), "{toml}");
        assert!(cargo.contains("Cargo.toml"), "the scenes were built too");

        fs::remove_file(&last.dylib).expect("removed");
        let (toml, gone) = again("scene_globs = [", manifest);
        assert!(toml.contains("gallery.toml"), "{toml}");
        assert!(gone.contains("no scenes to show"), "{gone}");
    }

    #[test]
    fn assignments_parse_like_recipe_scalars() {
        for (assignment, key, value) in [
            ("Language=zh-Hans", "Language", "zh-Hans"),
            ("Enabled=true", "Enabled", "true"),
            ("Scale=2", "Scale", "2"),
            ("Scale=1.5", "Scale", "1.5"),
            (r#"Text="quoted""#, "Text", "quoted"),
            ("Flat backdrop=true", "Flat backdrop", "true"),
            (r#"Text="\u0007""#, "Text", "\u{7}"),
            ("Text=one=two", "Text", "one=two"),
            (r#"Text="one=two""#, "Text", "one=two"),
        ] {
            let parsed = render::parse_assignment(assignment).expect("an assignment");
            assert_eq!(parsed.key, key);
            assert_eq!(parsed.value, value);
        }
        assert!(
            render::parse_assignment("Language")
                .unwrap_err()
                .contains("LABEL=VALUE")
        );
        for assignment in ["Value=[1, 2]", "Value={ x = 1 }", "Value=2026-09-20"] {
            assert!(
                render::parse_assignment(assignment)
                    .unwrap_err()
                    .contains("takes a string, number or boolean")
            );
        }
    }

    #[test]
    fn override_flags_require_headless_modes_and_preserve_capture_conflicts() {
        for args in [
            vec!["gallery", "--global", "Language=Finnish"],
            vec!["gallery", "--scene", "orbit", "--knob", "Scale=2"],
            vec!["gallery", "--capture", "capture.toml", "--knob", "Scale=2"],
            vec!["gallery", "--capture", "capture.toml", "--size", "100x100"],
            vec!["gallery", "--capture", "capture.toml", "--scale", "2"],
            vec!["gallery", "--capture", "capture.toml", "--no-trim"],
            vec!["gallery", "--capture", "capture.toml", "--scene", "orbit"],
        ] {
            assert!(Cli::try_parse_from(&args).is_err(), "{args:?}");
        }
        let error = Cli::try_parse_from([
            "gallery", "--scene", "orbit", "--render", "o.png", "--global", "Language",
        ])
        .err()
        .expect("a malformed assignment")
        .to_string();
        assert!(error.contains("LABEL=VALUE"), "{error}");
        let shot = one_shot(&[
            "gallery",
            "--scene",
            "orbit",
            "--init-capture",
            "--knob",
            "Scale=bad",
            "--knob",
            "Scale=2",
            "--global",
            "Language=Finnish",
        ]);
        assert_eq!(
            shot.knobs[..],
            [render::parse_assignment("Scale=2").unwrap()]
        );
        assert_eq!(
            shot.globals[..],
            [render::parse_assignment("Language=Finnish").unwrap()]
        );
    }

    // Exercise process exits without rebuilding a consumer crate.
    #[test]
    fn headless_cli_fixture() {
        let Ok(args) = std::env::var("GALLERY_TEST_CLI_ARGS") else {
            return;
        };
        let args: Vec<String> = serde_json::from_str(&args).expect("fixture arguments");
        let cli = Cli::parse_from(args);
        let capture = shots(&cli, Utf8Path::new("gallery.toml"), &Default::default())
            .expect("headless fixture");
        let manifest = crate::Linked.manifest();
        render::render_with_globals(
            &manifest,
            Some(crate::GlobalEntry::of::<
                crate::scaffold_scenes::globals::Globals,
            >()),
            &crate::Linked.plays(),
            crate::Renderer::Wgpu,
            &|_| {},
            &capture,
            render::LogMode::Off,
        )
        .unwrap_or_else(|reason| fail(&reason));
    }

    fn run_cli(args: &[&str]) -> std::process::Output {
        Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "launcher::tests::headless_cli_fixture",
                "--nocapture",
            ])
            .env(
                "GALLERY_TEST_CLI_ARGS",
                serde_json::to_string(args).unwrap(),
            )
            .output()
            .expect("run the CLI fixture")
    }

    fn succeeds(args: &[&str]) -> std::process::Output {
        let output = run_cli(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    #[test]
    fn cli_globals_reach_render_capture_reports_and_generated_recipes() {
        let temp = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(temp.path()).unwrap();
        let english = dir.join("english.png");
        let finnish = dir.join("finnish.png");
        let scene = "scaffold_scenes::globals";
        succeeds(&["gallery", "--scene", scene, "--render", english.as_str()]);
        succeeds(&[
            "gallery",
            "--scene",
            scene,
            "--render",
            finnish.as_str(),
            "--global",
            "Language=Finnish",
        ]);
        let pixels = |path: &Utf8Path| image::open(path).unwrap().to_rgba8();
        assert_ne!(pixels(&english), pixels(&finnish));
        for (assignment, message) in [
            ("Language=Klingon", "--list-knobs"),
            ("Missing=true", "--list-knobs"),
            ("Language=true", "has no option"),
        ] {
            let output = run_cli(&[
                "gallery",
                "--scene",
                scene,
                "--render",
                finnish.as_str(),
                "--global",
                assignment,
            ]);
            assert!(!output.status.success());
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains(message), "{error}");
        }
        let recipe = dir.join("capture.toml");
        fs::write(
            &recipe,
            format!(
                r#"
out = "captures"
size = "1280x720"
report = "capture.json"
[globals]
Language = "English"
[[shot]]
name = "inherited"
scene = "{scene}"
[[shot]]
name = "pinned"
scene = "{scene}"
[shot.globals]
Language = "English"
"#
            ),
        )
        .unwrap();
        succeeds(&[
            "gallery",
            "--capture",
            recipe.as_str(),
            "--global",
            "Language=Klingon",
            "--global",
            "Language=Finnish",
        ]);
        for name in ["inherited", "pinned"] {
            assert_eq!(
                pixels(&dir.join(format!("captures/{name}.png"))),
                pixels(&finnish)
            );
        }
        let report: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("captures/capture.json")).unwrap())
                .unwrap();
        assert_eq!(report["complete"], true);
        for shot in report["shots"].as_array().unwrap() {
            assert_eq!(shot["globals"]["Language"], "Finnish");
            assert_eq!(
                shot["globals"]["Theme"], "Light",
                "defaults are recorded too"
            );
        }
        let mut broken_recipe = fs::read_to_string(&recipe).unwrap();
        broken_recipe.push_str(indoc! {r#"

            [[shot]]
            name = "bad"
            scene = "no-such-scene"
        "#});
        fs::write(&recipe, broken_recipe).unwrap();
        let output = run_cli(&[
            "gallery",
            "--capture",
            recipe.as_str(),
            "--global",
            "Language=Finnish",
        ]);
        assert!(!output.status.success());
        let report: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("captures/capture.json")).unwrap())
                .unwrap();
        assert_eq!(report["complete"], false);
        assert_eq!(report["requested"], 3);
        assert_eq!(report["shots"].as_array().unwrap().len(), 2);
        for shot in report["shots"].as_array().unwrap() {
            assert_eq!(shot["globals"]["Language"], "Finnish");
        }
        let output = succeeds(&[
            "gallery",
            "--scene",
            scene,
            "--init-capture",
            "--global",
            "Language=Finnish",
        ]);
        assert!(String::from_utf8_lossy(&output.stdout).contains(r#"Language = "Finnish""#));
        let output = succeeds(&[
            "gallery",
            "--scene",
            "scaffold_scenes::knobs::toggle",
            "--init-capture",
            "--knob",
            "enabled=false",
            "--global",
            "Language=Finnish",
        ]);
        let generated = String::from_utf8_lossy(&output.stdout);
        assert!(generated.contains("enabled = false"), "{generated}");
        assert!(generated.contains(r#"Language = "Finnish""#), "{generated}");
        let output = run_cli(&[
            "gallery",
            "--scene",
            "scaffold_scenes::knobs::toggle",
            "--list-knobs",
            "--knob",
            "enabled=wrong",
        ]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("is a toggle"));
    }

    #[test]
    fn combined_headless_modes_keep_generated_recipes_on_stdout() {
        let temp = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(temp.path()).unwrap();
        let original = dir.join("original.png");
        let output = succeeds(&[
            "gallery",
            "--scene",
            "scaffold_scenes::knobs::text",
            "--render",
            original.as_str(),
            "--init-capture",
            "--list-knobs",
            "--knob",
            "label=a=b",
            "--global",
            "Language=Finnish",
        ]);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stdout.contains("Gallery wrote"), "{stdout}");
        assert!(!stdout.contains("Global controls:"), "{stdout}");
        assert!(stderr.contains("Gallery wrote"), "{stderr}");
        assert!(stderr.contains("Global controls:"), "{stderr}");
        let start = stdout.find("# Generated").unwrap();
        let end = stdout
            .find("\ntest launcher::tests::headless_cli_fixture")
            .unwrap();
        let generated = &stdout[start..end];
        let recipe: toml::Value = toml::from_str(generated).expect("stdout contains valid TOML");
        assert_eq!(recipe["shot"][0]["knobs"]["label"].as_str(), Some("a=b"));
        assert_eq!(recipe["globals"]["Language"].as_str(), Some("Finnish"));
        let path = dir.join("capture.toml");
        fs::write(&path, generated).unwrap();
        succeeds(&["gallery", "--capture", path.as_str()]);
        assert_eq!(
            fs::read(original).unwrap(),
            fs::read(dir.join("renders/text.png")).unwrap()
        );
    }

    #[test]
    fn the_running_version_is_visible_in_the_terminal_and_window_title() {
        assert_eq!(version_banner(), format!("gallery {VERSION}"));
        assert_eq!(
            window_title("components"),
            format!("components · {VERSION}")
        );
        assert_eq!(
            window_title(""),
            format!("{DEFAULT_WINDOW_TITLE} · {VERSION}")
        );
        assert_eq!(
            window_title("  \t"),
            format!("{DEFAULT_WINDOW_TITLE} · {VERSION}")
        );
    }

    /// Through clap rather than a hand-built `Cli`,
    /// so the flags themselves are part of what is tested.
    fn cli(args: &[&str]) -> Cli {
        Cli::parse_from(args)
    }

    fn one_shot(args: &[&str]) -> render::Shot {
        let capture = shots(
            &cli(args),
            Utf8Path::new("gallery.toml"),
            &Default::default(),
        )
        .expect("a headless run");
        assert!(capture.sheet.is_none(), "one shot has nothing to gather");
        assert_eq!(capture.shots.len(), 1, "one scene is one shot");
        capture.shots.into_iter().next().expect("the one shot")
    }

    #[test]
    fn a_run_is_headless_only_when_it_asks_for_something_written() {
        for (args, headless_run) in [
            (&["gallery"][..], false),
            (
                &["gallery", "--scene", "orbit", "--render", "o.png"][..],
                true,
            ),
            (&["gallery", "--scene", "orbit", "--list-knobs"][..], true),
            (&["gallery", "--scene", "orbit", "--init-capture"][..], true),
            (&["gallery", "--capture", "capture.toml"][..], true),
        ] {
            assert_eq!(headless(&cli(args)), headless_run, "{args:?}");
        }
        assert!(
            shots(
                &cli(&["gallery"]),
                Utf8Path::new("gallery.toml"),
                &Default::default()
            )
            .is_none(),
            "a windowed run asks for no shots"
        );
    }

    #[test]
    fn one_scene_on_the_command_line_becomes_one_shot_at_the_defaults() {
        let shot = one_shot(&["gallery", "--scene", "orbit", "--render", "orbit.png"]);
        assert_eq!(shot.scene, "orbit");
        assert_eq!(shot.out.as_deref(), Some(Utf8Path::new("orbit.png")));
        assert_eq!(shot.size, render::DEFAULT_SIZE);
        assert!(shot.trim, "a command-line render crops like a recipe does");
        assert!(!shot.list && !shot.template, "a render only renders");
    }

    /// A recipe-less run has nowhere to write `trim = false`,
    /// so the flag is the only way to keep the canvas.
    #[test]
    fn no_trim_keeps_the_whole_canvas_that_a_render_would_otherwise_crop() {
        let shot = one_shot(&[
            "gallery",
            "--scene",
            "orbit",
            "--render",
            "orbit.png",
            "--no-trim",
            "--size",
            "800x600",
        ]);
        assert!(!shot.trim, "--no-trim leaves the size asked for");
        assert_eq!(
            shot.size,
            egui::vec2(800.0, 600.0),
            "--size replaces the default"
        );
    }

    #[test]
    fn a_rendered_shot_takes_the_catalogs_render_table_and_each_flag_outranks_it() {
        let catalog = render::Defaults {
            render: render::RenderDefaults {
                size: Some(egui::vec2(320.0, 200.0)),
                scale: Some(2.0),
                trim: Some(false),
                prose_scale: Some(1.25),
                frames: Some(4),
            },
            ..render::Defaults::default()
        };
        let shot = |flags: &[&str]| {
            let args = [&["gallery", "--scene", "s", "--render", "s.png"][..], flags].concat();
            shots(&cli(&args), Utf8Path::new("gallery.toml"), &catalog)
                .expect("a headless run")
                .shots
                .remove(0)
        };
        let caught = shot(&[]);
        assert_eq!(
            (caught.size, caught.scale, caught.trim, caught.frames),
            (egui::vec2(320.0, 200.0), 2.0, false, Some(4)),
            "the catalog's"
        );
        assert!(
            (caught.prose_scale - 1.25).abs() < f32::EPSILON,
            "the catalog's prose scale, which no flag sets: {}",
            caught.prose_scale
        );
        let flagged = shot(&["--size", "100x100", "--scale", "1", "--frames", "6"]);
        assert_eq!(
            (flagged.size, flagged.scale, flagged.frames),
            (egui::vec2(100.0, 100.0), 1.0, Some(6)),
            "the flags'"
        );
    }

    fn local_package(path: &Utf8Path, name: &str, dependencies: toml::Table, source: &str) {
        fs::create_dir_all(path.join("src")).expect("package source directory");
        let mut package = toml! {
            version = "0.1.0"
            edition = "2024"
        };
        package.insert("name".to_owned(), name.into());
        let mut manifest = toml::Table::new();
        manifest.insert("package".to_owned(), package.into());
        manifest.insert("dependencies".to_owned(), dependencies.into());
        fs::write(path.join("Cargo.toml"), manifest.to_string()).expect("package manifest");
        fs::write(path.join("src/lib.rs"), source).expect("package source");
    }

    #[test]
    fn hot_watch_reaches_every_transitive_local_path_dependency_and_explicit_path() {
        // Canonical, as cargo reports package directories.
        let root = crate::test_support::temp_dir().join("gallery-local-dependencies");
        let _ = fs::remove_dir_all(&root);
        let app = root.join("gallery");
        let feature = root.join("feature");
        let ui = root.join("ui");
        let unrelated = root.join("unrelated");
        local_package(
            &app,
            "app-gallery",
            toml! { feature = { path = "../feature" } },
            r#"include!("example.scene.rs");"#,
        );
        fs::write(
            app.join("src/example.scene.rs"),
            "pub fn scene() { feature::draw(); }",
        )
        .expect("scene calling the sibling component crate");
        fs::create_dir(app.join(".cargo")).expect("fixture Cargo config directory");
        let offline = toml! {
            [net]
            offline = true
        };
        fs::write(app.join(".cargo/config.toml"), offline.to_string())
            .expect("fixture Cargo config");
        local_package(
            &feature,
            "feature",
            toml! { ui = { path = "../ui" } },
            "pub fn draw() { ui::draw(); }",
        );
        local_package(&ui, "ui", toml! { serde = "1" }, "pub fn draw() {}");
        local_package(
            &unrelated,
            "unrelated",
            toml::Table::new(),
            "pub fn draw() {}",
        );
        let asset = root.join("shared/palette.json");
        fs::create_dir_all(asset.parent().expect("asset directory")).expect("asset directory");
        fs::write(&asset, "{}").expect("asset");

        let packages_now = packages(app.as_str(), None);
        let config = root.join("configs/gallery.toml");
        let text = indoc! {r#"
            scene_globs = []
            hot_watch_paths = ["../shared/palette.json"]
        "#};
        fs::create_dir(root.join("configs")).expect("a directory");
        fs::write(&config, text).expect("written");
        let declared = gallery_build::Config::read(&config).expect("a config");
        let watched = watch_paths(packages_now.clone(), &declared);

        for path in [&app, &feature, &ui, &asset, &config] {
            assert!(watched.contains(path), "`{path}` is watched: {watched:?}");
        }
        assert!(
            !watched.contains(&unrelated),
            "a local package outside the resolved graph is not watched: {watched:?}"
        );
        assert_eq!(
            watched.len(),
            5,
            "registry dependencies have a source and stay out: {watched:?}"
        );

        let last = LastBuild {
            config: app.join("gallery.toml"),
            text: String::new(),
            dylib: app.join("libapp.so"),
            packages: packages_now.clone(),
        };
        fs::write(ui.join("Cargo.toml"), "[package").expect("written");
        assert_eq!(packages(app.as_str(), Some(&last)), packages_now);
        assert_eq!(packages(app.as_str(), None), [app]);
    }

    #[test]
    fn a_composable_is_no_source_of_the_scenes_beside_it_unless_listed() {
        let dir = tempfile::tempdir().expect("a directory");
        let dir = canonical(Utf8Path::from_path(dir.path()).expect("UTF-8"));
        let source = dir.join("ui/src/main/kotlin/Dial.kt");
        fs::create_dir_all(source.parent().expect("a parent")).expect("a directory");
        fs::write(&source, "").expect("written");
        let config = dir.join("gallery.toml");
        let rebuilds = |listed: &str, project: Option<&str>| {
            let text = indoc::formatdoc! {"
                scene_globs = []
                hot_watch_paths = [{listed}]
            "};
            fs::write(&config, text).expect("written");
            let config = gallery_build::Config::read(&config).expect("a config");
            let project = project.map(|project| dir.join(project));
            let watching = watch_scenes(vec![dir.clone()], &config, project.as_deref());
            watching.expect("watched").rebuilds_for(&source)
        };
        assert!(!rebuilds("", Some("ui")));
        assert!(rebuilds(&format!("'{source}'"), Some("ui")));
        assert!(rebuilds("", None), "without `[kotlin]` it is like any file");
    }

    #[test]
    fn a_crate_in_gradles_home_fixture() {
        let Ok(outer) = std::env::var("GALLERY_TEST_OUTER") else {
            return;
        };
        let outer = canonical(Utf8Path::new(&outer));
        let config = outer.join("gallery.toml");
        let config = gallery_build::Config::read(&config).expect("a config");
        let inner = outer.join("cache/demo");
        let watching = watch_scenes(vec![outer.clone(), inner], &config, None);
        let watching = watching.expect("watched");
        let edits = ["lib.rs", "cache/demo/lib.rs", "cache/palette.json"];
        for edit in edits {
            assert!(watching.rebuilds_for(&outer.join(edit)), "{edit}");
        }
        for gradles in ["cache/profile", "cache/native/lib.so"] {
            assert!(!watching.rebuilds_for(&outer.join(gradles)), "{gradles}");
        }
    }

    #[test]
    fn a_crate_in_gradles_home_is_watched_though_another_is_around_both() {
        let outer = tempfile::tempdir().expect("a directory");
        let home = outer.path().join("cache");
        fs::create_dir_all(home.join("demo")).expect("a directory");
        fs::write(home.join("palette.json"), "{}").expect("written");
        let config = indoc! {r#"
            scene_globs = []
            hot_watch_paths = ["cache/palette.json"]
        "#};
        fs::write(outer.path().join("gallery.toml"), config).expect("written");

        let fixture = "launcher::tests::a_crate_in_gradles_home_fixture";
        let ran = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", fixture])
            .env("GALLERY_TEST_OUTER", outer.path())
            .env("GRADLE_USER_HOME", &home)
            .output()
            .expect("the fixture");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{ran:?}");
        assert!(said.contains("1 passed"), "no `{fixture}`: {said}");
    }

    #[test]
    fn a_rebuild_runs_no_cargo_on_a_config_it_cannot_read() {
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let config = dir.join("gallery.toml");
        let hot = HotStatus::new();
        let rebuild = rebuild(dir.as_str(), &config, None, &hot);
        let rebuilt = |text: &str| {
            fs::write(&config, text).expect("written");
            (rebuild().is_some(), hot.failures().len())
        };
        assert_eq!(rebuilt("scene_globs = ["), (false, 1));
        assert_eq!(rebuilt("scene_globs = []"), (true, 0));
        let refused = indoc! {r#"
            scene_globs = []
            [kotlin]
            project = "ui"
            module = ":catalog"
            jdk.path = "/not/a/jdk"
            gradle.path = "/not/gradle"
        "#};
        assert_eq!(rebuilt(refused), (true, 1), "the scenes don't need it");
    }

    #[cfg(feature = "kotlin")]
    #[test]
    fn another_kotlin_table_asks_for_a_restart_until_it_is_as_it_was() {
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        for library in ["lib/server/libjvm.so", "lib/server/libjvm.dylib"] {
            let library = dir.join("jdk").join(library);
            fs::create_dir_all(library.parent().expect("a parent")).expect("a directory");
            fs::write(library, "").expect("written");
        }
        fs::write(dir.join("gradle"), "").expect("written");
        let config = dir.join("gallery.toml");
        let write = |hang: u32| {
            let text = indoc::formatdoc! {r#"
                scene_globs = []
                [kotlin]
                project = "ui"
                module = ":catalog"
                jdk.path = "jdk"
                gradle.path = "gradle"
                hang = {hang}
            "#};
            fs::write(&config, text).expect("written");
        };
        write(10);
        let running = gallery_build::Config::read(&config).expect("a config");
        let hot = HotStatus::new();
        let rebuild = rebuild(dir.as_str(), &config, running.kotlin, &hot);
        let restarts = |hang| {
            write(hang);
            assert!(rebuild().is_some(), "the scenes are built all the same");
            let failures = hot.failures();
            assert!(failures.iter().all(|failure| failure.needs_restart()));
            failures.len()
        };
        assert_eq!(restarts(10), 0);
        assert_eq!(restarts(20), 1);
        assert_eq!(restarts(10), 0);
    }

    /// Cargo sets these for the shell binary it launched.
    ///
    /// Inherited into the build the shell asks for,
    /// they reach every build script cargo runs and land
    /// in its fingerprint — `ring` reads `CARGO_MANIFEST_DIR`,
    /// so it rebuilt whenever a launcher run and a bare `cargo build`
    /// alternated, and the scenes dylib came with it.
    #[test]
    fn a_cargo_command_drops_what_cargo_set_for_the_shell_itself() {
        let command = cargo("/work/app", Utf8Path::new("/work/app/gallery.toml"));
        let dropped: Vec<&str> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .filter_map(|(name, _)| name.to_str())
            .collect();

        assert!(
            dropped.contains(&"CARGO_MANIFEST_DIR"),
            "the one that was observed rebuilding: {dropped:?}"
        );
        assert!(
            dropped.iter().any(|name| name.starts_with("CARGO_PKG_")),
            "and the rest describing this package: {dropped:?}"
        );
        assert!(
            !dropped.contains(&"CARGO_HOME") && !dropped.contains(&"CARGO_TARGET_DIR"),
            "settings are the user's, not ours to drop: {dropped:?}"
        );
    }

    #[test]
    fn a_cargo_command_runs_in_the_crate_and_names_only_a_config_of_its_own() {
        let carried = |command: &Command| {
            command
                .get_envs()
                .find(|(key, _)| key.to_str() == Some("GALLERY_CONFIG"))
                .map(|(_, value)| {
                    value
                        .and_then(std::ffi::OsStr::to_str)
                        .unwrap_or("")
                        .to_owned()
                })
        };

        // The one `build.rs` finds by itself. Saying it anyway
        // would put the variable in the build script's fingerprint,
        // and a bare `cargo build` in between would then rebuild the dylib.
        let usual = cargo("/work/app", Utf8Path::new("/work/app/gallery.toml"));
        assert_eq!(carried(&usual), None, "the default goes unsaid");

        let command = cargo("/work/app", Utf8Path::new("/elsewhere/gallery.toml"));

        assert_eq!(command.get_program(), "cargo");
        assert_eq!(
            command.get_current_dir(),
            Some(std::path::Path::new("/work/app")),
            "cargo runs in the scenes crate, not wherever the shell was"
        );
        assert_eq!(
            carried(&command).as_deref(),
            Some("/elsewhere/gallery.toml"),
            "a config from elsewhere is named — the file itself, for `build.rs` to read the globs \
             out of rather than be told them"
        );
    }

    #[test]
    fn list_knobs_asks_for_a_listing_rather_than_a_png() {
        let shot = one_shot(&["gallery", "--scene", "orbit", "--list-knobs"]);
        assert!(shot.list, "the listing is what was asked for");
        assert!(shot.out.is_none(), "and it writes no image");
    }
}
