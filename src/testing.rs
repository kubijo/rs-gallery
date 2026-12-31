//! A catalog's own tests: every scene drawn and every play run,
//! as trials for `cargo test` or nextest.
//!
//! The scenes come from the same dylib the window loads,
//! built the same way, so a test crosses the boundary the window does.

mod threads;

use std::{cell::RefCell, mem::ManuallyDrop, panic::resume_unwind, process::ExitCode, sync::Arc};

use camino::Utf8Path;
use libtest_mimic::{Arguments, Conclusion, Failed, Trial};

use crate::{
    GlobalEntry, Manifest, PlayEntry, Renderer, SceneSource as _,
    diagnostic::Diagnostic,
    hot::HotDylib,
    play::log::Entry,
    render::{
        self, Checked, DEFAULT_PROSE_SCALE, DEFAULT_SCALE, DEFAULT_SIZE, Films, Overrides, Session,
        Shot, ShotPlay, Snapshots, Testing, Trace, Update,
    },
    style::Stream,
    tree::scene_key,
    verdicts::{self, Results, Tested},
};
use threads::Threads;

/// A catalog's test binary:
///  - `smoke::<scene>` for every scene
///  - `play::<scene>::<name>` for every play
///
/// In `tests/scenes.rs`, declared with `harness = false`:
///
/// ```no_run
/// gallery::test_main!(gallery::Renderer::Wgpu);
/// ```
///
/// A second argument is the setup the window gets,
/// e.g. fonts: `test_main!(renderer, |ctx| …)`.
#[macro_export]
macro_rules! test_main {
    ($renderer:expr) => {
        $crate::test_main!($renderer, |_| {});
    };
    ($renderer:expr, $setup:expr) => {
        fn main() -> ::std::process::ExitCode {
            $crate::__test_main(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_MANIFEST_DIR"),
                $renderer,
                $setup,
            )
        }
    };
}

/// [`test_main!`](macro@crate::test_main)'s body:
/// build and load the scenes dylib, then run the trials.
///
/// # Panics
/// If `gallery.toml` can't be read, or the scenes
/// dylib can't be built or loaded.
#[doc(hidden)]
pub fn __test_main(
    package: &str,
    manifest_dir: &str,
    renderer: Renderer,
    setup: fn(&egui::Context),
) -> ExitCode {
    let args = Arguments::from_args();
    crate::render::built_for(Utf8Path::new(manifest_dir));
    let config = gallery_build::Config::read(&Utf8Path::new(manifest_dir).join("gallery.toml"))
        .unwrap_or_else(|e| panic!("{e}"));
    crate::render::use_cursor(config.record.cursor.as_ref());
    let prose_scale = config.render.prose_scale.unwrap_or(DEFAULT_PROSE_SCALE);
    crate::render::check_prose_scale(prose_scale).unwrap_or_else(|e| panic!("{e}"));
    // The `[kotlin]` module is built by the first scene
    // to stage a composable, so a listing,
    // or a run without one, doesn't wait for Gradle.
    crate::kotlin::open(&config).unwrap_or_else(|e| panic!("{e}"));
    let dylib = crate::launcher::build_lib(package, manifest_dir, &config.path, true, false);
    // `name` in cargo's target directory.
    let in_target = |name: &str| {
        let profile = dylib.parent().unwrap_or(&dylib);
        profile.with_file_name(name)
    };
    let mut source =
        HotDylib::at(dylib.clone(), false).expect("load the freshly built scenes dylib");
    let manifest = Arc::new(source.manifest());
    let globals = source.globals();
    let plays: Arc<[PlayEntry]> = source.plays().into();
    let update = Update::from_env().unwrap_or_else(|e| panic!("{e}"));
    let output = config.tests.output.unwrap_or_else(|| in_target("gallery"));
    let krate = package.replace('-', "_");
    let testing = Testing {
        snapshots: Snapshots::new(&config.snapshots, renderer, update),
        films: Films::new(
            output.clone(),
            in_target("gallery-recordings"),
            config.tests.video,
            krate.clone(),
        )
        .recorded_as(crate::render::RecordDefaults::from(&config.record)),
        warn: Diagnostic::report,
        styled: styled_for(&args, crate::style::coloured(Stream::Stdout)),
    };
    let tests = tests_of(&manifest, &plays);
    let names = tests.iter().map(|test| test.name.clone());
    let tested = Tested {
        output,
        krate,
        manifest_dir: manifest_dir.into(),
        renderer: renderer.name(),
    };
    let results = Results::new(tested, names, testing.warn);
    let catalog = Arc::new(Catalog {
        manifest,
        globals,
        plays,
        renderer,
        setup,
        testing,
        results,
        prose_scale,
    });

    let conclusion = run(&args, tests, &catalog);
    let page = catalog.results.close();
    // Under nextest every test is a process, and would say so.
    if let Some(page) = page
        && std::env::var_os("NEXTEST").is_none()
        && !args.quiet
    {
        anstream::eprintln!("report: {}", crate::style::path_on_stderr(&page));
    }
    conclusion.exit_code()
}

fn run(args: &Arguments, tests: Vec<Test>, catalog: &Arc<Catalog>) -> Conclusion {
    let threads = Arc::new(Threads::default());
    let trials = tests
        .into_iter()
        .map(|test| {
            let (catalog, threads) = (Arc::clone(catalog), Arc::clone(&threads));
            let (name, kind) = (test.name.clone(), test.kind());
            let run = move || {
                threads
                    .run(move || catalog.run(&test))
                    .unwrap_or_else(|panic| resume_unwind(panic))
            };
            Trial::test(name, run).with_kind(kind)
        })
        .collect();
    let conclusion = libtest_mimic::run(args, trials);
    threads.join();
    conclusion
}

/// The references a play that passed has taken, for the terminal:
/// a failed one's log says so itself.
fn taken(test: &str, checked: &Checked) -> Option<String> {
    if checked.failure.is_some() {
        return None;
    }
    let taken = checked.log.iter().filter_map(Entry::taken);
    let paths: Vec<_> = taken.map(crate::style::path_on_stderr).collect();
    (!paths.is_empty()).then(|| format!("{test} took as its reference: {}", paths.join(", ")))
}

/// One test of a catalog.
struct Test {
    name: String,
    scene: String,
    /// The play it runs, if it does not just draw the scene.
    play: Option<PlayEntry>,
}

impl Test {
    fn kind(&self) -> &'static str {
        match self.play {
            Some(_) => "play",
            None => "smoke",
        }
    }
}

/// A test for each scene of `manifest`, and one for each of `plays`.
fn tests_of(manifest: &Manifest, plays: &[PlayEntry]) -> Vec<Test> {
    let smoke = manifest.scenes.iter().map(|scene| {
        let scene = scene_key(scene);
        Test {
            name: format!("smoke::{scene}"),
            scene,
            play: None,
        }
    });
    let played = plays.iter().map(|play| {
        let scene = play.scene.to_string();
        Test {
            name: format!("play::{scene}::{}", play.name),
            scene,
            play: Some(*play),
        }
    });
    smoke.chain(played).collect()
}

/// Whether failures are printed in colour, with links, when stdout is `coloured`:
/// a log file takes stdout's place.
fn styled_for(args: &Arguments, coloured: bool) -> bool {
    args.logfile.is_none() && coloured
}

/// What every trial draws from,
/// shared between the test threads.
struct Catalog {
    manifest: Arc<Manifest>,
    globals: Option<GlobalEntry>,
    plays: Arc<[PlayEntry]>,
    renderer: Renderer,
    setup: fn(&egui::Context),
    testing: Testing,
    results: Results,
    /// The catalog's `[render] prose_scale`: its prose is its look, whoever draws it.
    prose_scale: f32,
}

thread_local! {
    /// One per test thread, opened by its first trial: a glow session is not `Send`.
    ///
    /// Never dropped: dropping it while the thread's locals are torn down reaches for others
    /// already gone, and the test binary aborts with "thread local panicked on drop".
    /// The process ends soon after the thread, and reclaims it.
    static SESSION: RefCell<Option<ManuallyDrop<Session>>> = const { RefCell::new(None) };
}

impl Catalog {
    fn run(&self, test: &Test) -> Result<(), Failed> {
        let trial = verdicts::Trial {
            name: &test.name,
            scene: &test.scene,
            play: test.play.as_ref(),
        };
        let shot = Shot {
            prose_scale: self.prose_scale,
            ..shot(test.scene.clone(), test.play.map(|play| play.name))
        };
        let checked = self.results.of(trial, || self.shoot(&shot, Session::open));
        if let Some(taken) = taken(&test.name, &checked) {
            anstream::eprintln!("{taken}");
        }
        checked.outcome(self.testing.styled).map_err(Failed::from)
    }

    /// Draw `shot` in the thread's session, which it is to `open` if there is none.
    fn shoot(
        &self,
        shot: &Shot,
        open: impl FnOnce(Renderer) -> Result<Session, Diagnostic>,
    ) -> Checked {
        let setup = |ctx: &egui::Context| {
            (self.setup)(ctx);
            crate::context::hide_captions(ctx);
        };
        SESSION.with_borrow_mut(|session| {
            let session = match session {
                Some(session) => session,
                None => match open(self.renderer) {
                    Ok(opened) => session.insert(ManuallyDrop::new(opened)),
                    Err(failure) => return Checked::failed(failure),
                },
            };
            render::check_shot(
                &self.manifest,
                self.globals,
                &self.plays,
                session,
                &setup,
                shot,
                &self.testing,
            )
        })
    }
}

/// The scene at its defaults, running `play` when there is one;
/// drawn, settled, and written nowhere.
fn shot(scene: String, play: Option<&str>) -> Shot {
    Shot {
        scene,
        out: None,
        size: DEFAULT_SIZE,
        scale: DEFAULT_SCALE,
        knobs: Overrides::default(),
        globals: Overrides::default(),
        frames: None,
        trim: true,
        prose_scale: DEFAULT_PROSE_SCALE,
        settle: true,
        list: false,
        template: false,
        play: play.map(|name| ShotPlay {
            name: name.to_owned(),
            trace: Trace::Failing,
            steps: false,
        }),
        record: None,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };

    use gallery_build::Video;

    use super::*;
    use crate::{Play, PlayResult, SceneCtx, SceneEntry, SceneKey};

    /// A catalog of one scene, with a play that passes and one that fails;
    /// and what its report warns of.
    fn catalog(dir: &Utf8Path) -> (Catalog, Vec<Test>, Arc<Mutex<Vec<String>>>) {
        fn says_hello(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            ui.label("Hello");
        }
        fn passes(p: &mut Play<'_>) -> PlayResult {
            p.expect("Hello").to_exist()
        }
        fn fails(p: &mut Play<'_>) -> PlayResult {
            p.expect("Goodbye").within(0).to_exist()
        }
        let manifest = Manifest {
            scenes: vec![SceneEntry {
                render: says_hello,
                name: "Greeting",
                module_path: "plays",
                default: true,
                order: 0,
                source: "",
            }],
            groups: Vec::new(),
        };
        let play = |name, run| PlayEntry {
            scene: SceneKey {
                module_path: "plays",
                name: "Greeting",
            },
            name,
            module_path: "plays",
            file: file!(),
            video: None,
            run,
        };
        let plays = [play("passes", passes), play("fails", fails)];
        let tests = tests_of(&manifest, &plays);
        let manifest_of_plays = toml::toml! {
            [package]
            name = "plays"
        };
        std::fs::write(dir.join("Cargo.toml"), manifest_of_plays.to_string()).expect("written");
        let tested = Tested {
            output: dir.join("out"),
            krate: "plays".to_owned(),
            manifest_dir: dir.to_owned(),
            renderer: "glow",
        };
        let warn: fn(&Diagnostic) = |warning| panic!("{}", warning.plain());
        let warned = Arc::new(Mutex::new(Vec::new()));
        let warnings = Arc::clone(&warned);
        let names = tests.iter().map(|test| test.name.clone());
        let catalog = Catalog {
            manifest: Arc::new(manifest),
            globals: None,
            plays: Arc::new(plays),
            renderer: Renderer::Glow,
            setup: |_| {},
            prose_scale: DEFAULT_PROSE_SCALE,
            testing: Testing {
                snapshots: Snapshots::default(),
                films: Films::new(
                    dir.join("out"),
                    dir.join("recordings"),
                    Video::Off,
                    "plays".to_owned(),
                ),
                warn,
                styled: false,
            },
            results: Results::new(tested, names, move |warning: &Diagnostic| {
                warnings.lock().expect("no panic").push(warning.plain());
            }),
        };
        (catalog, tests, warned)
    }

    /// [`catalog`], with `render` for its scene and `run` for its play "passes".
    fn catalog_of(
        dir: &Utf8Path,
        render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
        run: fn(&mut Play<'_>) -> PlayResult,
    ) -> (Catalog, Vec<Test>) {
        let (mut catalog, tests, _) = catalog(dir);
        let scene = catalog.manifest.scenes[0];
        catalog.manifest = Arc::new(Manifest {
            scenes: vec![SceneEntry { render, ..scene }],
            groups: Vec::new(),
        });
        catalog.plays = Arc::new([PlayEntry {
            run,
            ..catalog.plays[0]
        }]);
        (catalog, tests)
    }

    /// What `run` on a scene drawn by `render` comes to in a test.
    fn played(
        dir: &Utf8Path,
        render: fn(&mut SceneCtx<'_>, &mut egui::Ui),
        run: fn(&mut Play<'_>) -> PlayResult,
    ) -> Result<(), String> {
        let (catalog, tests) = catalog_of(dir, render, run);
        let shot = shot(tests[1].scene.clone(), Some("passes"));
        catalog.shoot(&shot, Session::open).outcome(false)
    }

    fn staged(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        ctx.stage(ui, crate::Stage::Fit, |ui| {
            ui.label("Hello");
        });
    }

    #[test]
    fn a_test_passes_or_fails_as_its_scene_and_play_do() {
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let (catalog, tests, warned) = catalog(dir);
        let outcomes: Vec<_> = tests
            .iter()
            .map(|test| (test.name.as_str(), catalog.run(test).is_ok()))
            .collect();
        assert_eq!(
            outcomes,
            [
                ("smoke::plays::Greeting", true),
                ("play::plays::Greeting::passes", true),
                ("play::plays::Greeting::fails", false),
            ]
        );
        let page = catalog.results.close().expect("the report");
        assert_eq!(*warned.lock().expect("no panic"), Vec::<String>::new());
        let page = std::fs::read_to_string(page).expect("read");
        assert!(page.contains("<title>1 failed"), "{page}");
    }

    #[test]
    fn a_stage_has_no_caption_in_a_test_but_is_the_tab_stop_it_is_in_a_window() {
        fn looks(p: &mut Play<'_>) -> PlayResult {
            p.expect_value(|p| p.get("Collapse stage").rect.height(), 0.0)?;
            // The scene's margin of 16 and the stage's padding of 16.
            p.expect_value(|p| p.get("Hello").rect.top(), 32.0)?;
            p.press("Tab")?;
            p.expect("Collapse stage").to_be_focused()
        }
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        played(dir, staged, looks).expect("it looks as said");
    }

    #[test]
    fn a_failure_lists_no_button_that_is_not_drawn_as_on_screen() {
        fn looks(p: &mut Play<'_>) -> PlayResult {
            p.expect("Goodbye").within(0).to_exist()
        }
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let failure = played(dir, staged, looks).expect_err("there is no such label");
        assert!(failure.contains("Hello"), "{failure}");
        assert!(!failure.contains("Collapse stage"), "{failure}");
    }

    #[test]
    fn an_accessibility_reference_leaves_out_gallerys_button_and_nothing_of_the_scenes() {
        fn sizeless(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            let nowhere = egui::Rect::from_min_size(ui.cursor().min, egui::Vec2::ZERO);
            let sense = egui::Sense::focusable_noninteractive();
            ui.interact(nowhere, ui.scope_id().with("skip"), sense)
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Skip"));
            staged(ctx, ui);
        }
        fn looks(p: &mut Play<'_>) -> PlayResult {
            p.expect(crate::Canvas).to_match_accesskit_snapshot("tree")
        }
        let dir = tempfile::tempdir().expect("a directory");
        let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
        let (mut catalog, tests) = catalog_of(dir, sizeless, looks);
        catalog.testing.snapshots = Snapshots {
            update: Update::All,
            dir: Some(dir.join("refs")),
            ..Snapshots::default()
        };
        let shot = shot(tests[1].scene.clone(), Some("passes"));
        let checked = catalog.shoot(&shot, Session::open);
        checked.outcome(false).expect("the reference is taken");
        let taken = dir.join("refs/passes/tree.accesskit.json");
        let taken = std::fs::read_to_string(taken).expect("the reference");
        let taken: serde_json::Value = serde_json::from_str(&taken).expect("JSON");
        assert_eq!(
            taken,
            serde_json::json!([
                { "role": "Button", "label": "Skip" },
                { "role": "Label", "value": "Hello" },
            ])
        );
    }

    #[test]
    fn a_run_ends_only_once_its_threads_have_cleaned_up() {
        static CLEANED_UP: AtomicBool = AtomicBool::new(false);
        struct Slow;
        impl Drop for Slow {
            fn drop(&mut self) {
                thread::sleep(Duration::from_millis(300));
                CLEANED_UP.store(true, Ordering::SeqCst);
            }
        }
        thread_local! {
            static KEPT: Slow = const { Slow };
        }
        fn keeps(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
            KEPT.with(|_| ui.label("Hello"));
        }
        for threads in [2, 1] {
            CLEANED_UP.store(false, Ordering::SeqCst);
            let dir = tempfile::tempdir().expect("a directory");
            let dir = Utf8Path::from_path(dir.path()).expect("UTF-8");
            let (catalog, _) = catalog_of(dir, keeps, |p| p.expect("Hello").to_exist());
            let tests = tests_of(&catalog.manifest, &[]);
            let args = Arguments {
                test_threads: Some(threads),
                quiet: true,
                ..Arguments::default()
            };
            assert!(!run(&args, tests, &Arc::new(catalog)).has_failed());
            assert!(
                CLEANED_UP.load(Ordering::SeqCst),
                "with {threads} at a time, the run ended first"
            );
        }
    }

    #[test]
    fn a_test_fails_that_there_is_nothing_to_draw_on_for() {
        let dir = tempfile::tempdir().expect("a directory");
        let (catalog, tests, _) = catalog(Utf8Path::from_path(dir.path()).expect("UTF-8"));
        let shot = shot(tests[0].scene.clone(), None);
        let checked = catalog.shoot(&shot, |_| Err(Diagnostic::new("no EGL device")));
        let failure = checked.outcome(false).expect_err("it was not drawn");
        assert!(failure.contains("no EGL device"), "{failure}");
    }

    #[test]
    fn a_log_file_takes_no_colour_whatever_the_terminal_does() {
        let args = |logfile: Option<&str>| Arguments {
            logfile: logfile.map(str::to_owned),
            ..Arguments::default()
        };
        assert!(styled_for(&args(None), true));
        assert!(!styled_for(&args(None), false));
        assert!(!styled_for(&args(Some("log.txt")), true));
    }
}
