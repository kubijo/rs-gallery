//! Both sides of a crash, neither with the other:
//! a parent over a shell script, and a window over a directory.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use egui_kittest::{Harness, kittest::Queryable as _};
use tempfile::TempDir;

use super::{view::Run, *};
use crate::{
    Gallery, Manifest, Renderer, SceneCtx, SceneEntry, SceneSource, Settings,
    play::{Play, PlayEntry, PlayResult, SceneKey},
    watch::{BuildFailure, HotStatus},
};

fn dir() -> TempDir {
    tempfile::tempdir().expect("a directory")
}

fn over(key: &str, value: &str) -> KnobOverride {
    KnobOverride {
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

/// A window that drew `scene` with a knob off its default.
fn drew(scene: &str) -> Told {
    Told {
        drew: true,
        up: Up {
            scene: scene.to_owned(),
            knobs: vec![over("size", "7")],
            ..Up::default()
        },
        held: Vec::new(),
    }
}

fn crash(scene: &str) -> Crash {
    Crash {
        up: drew(scene).up,
        how: "ended with SIGSEGV".to_owned(),
        why: Some("sse2::rect_memset32".to_owned()),
        stack: Some("demo.DialKt.Dial".to_owned()),
        log: None,
    }
}

#[cfg(unix)]
mod parents {
    use std::process::{Command, ExitStatus, Stdio};

    use super::{super::parent::Parent, *};

    /// Open windows that are `scripts` in turn, each `told` its state,
    /// and return what each was opened with and how the last one ended.
    fn windows(dir: &TempDir, scripts: &[(Option<Told>, &str)]) -> (Vec<Resume>, ExitStatus) {
        let mut opened = Vec::new();
        let logs = dir.path().join("logs");
        let ended = Parent::new(dir.path(), Some(logs)).keep(|| {
            opened.push(read(dir.path(), RESUME).expect("what to open with"));
            let (told, script) = &scripts[opened.len() - 1];
            if let Some(told) = told {
                write(dir.path(), TOLD, told);
            }
            let mut window = Command::new("sh");
            // Those that crash would each leave a core dump.
            let script = format!("ulimit -c 0; {script}");
            window.args(["-c", &script]).current_dir(dir.path());
            window.stdin(Stdio::piped()).spawn()
        });
        (opened, ended.expect("windows that open"))
    }

    fn the_crash(resume: &Resume) -> &Crash {
        let [crash] = resume.crashes.as_slice() else {
            panic!("one crash: {:?}", resume.crashes);
        };
        crash
    }

    #[test]
    fn a_window_that_crashed_is_opened_again_with_its_scene_held_back() {
        let dir = dir();
        let closes = "echo '\"Closed\"' > leaving.json";
        let (opened, ended) = windows(
            &dir,
            &[(Some(drew("app::dial")), "kill -SEGV $$"), (None, closes)],
        );
        assert!(ended.success());
        assert_eq!(opened[0], Resume::default());
        assert_eq!(opened[1].up, Some(drew("app::dial").up));
        let crash = the_crash(&opened[1]);
        assert_eq!(crash.up, drew("app::dial").up);
        assert!(crash.how.contains("signal 11 (SIGSEGV)"), "{}", crash.how);
        assert_eq!((&crash.why, &crash.log), (&None, &None));
    }

    #[test]
    fn a_window_that_crashed_before_it_drew_is_not_opened_again() {
        let dir = dir();
        let (opened, ended) = windows(&dir, &[(None, "kill -SEGV $$")]);
        assert_eq!(opened.len(), 1);
        assert!(!ended.success());
    }

    #[test]
    fn a_window_that_kotlins_start_ended_is_opened_again_without_it() {
        let starts = "echo null > starting.json; ";
        let dies = format!("{starts}printf 'fatal' > jvm.log; exit 1");
        let closes = format!("{starts}echo '\"Closed\"' > leaving.json");
        for told in [None, Some(drew("app::dial"))] {
            let dir = dir();
            let up = told.as_ref().map(|told| told.up.clone());
            let (opened, ended) = windows(&dir, &[(told, &dies), (None, &closes)]);
            assert!(ended.success());
            let again = Resume {
                up,
                crashes: Vec::new(),
                kotlin_waits: true,
            };
            assert_eq!(opened[1], again, "no scene is held back for it");
            let log = dir.path().join("logs/start.txt");
            assert_eq!(std::fs::read_to_string(log).expect("a report"), "fatal");
        }
    }

    #[test]
    fn a_window_that_says_why_it_ended_is_not_blamed_on_kotlins_start() {
        let panics = "echo null > starting.json; exit 101";
        let (opened, ended) = windows(&dir(), &[(None, panics)]);
        assert_eq!((opened.len(), ended.code()), (1, Some(101)));

        for end in ["exit 101", "kill -ABRT $$", "exit 124"] {
            let script = format!(
                r#"echo null > starting.json;
                echo '{{"why":"told","stack":null}}' > said.json; {end}"#
            );
            let (opened, _) = windows(&dir(), &[(Some(drew("app::dial")), &script), (None, "")]);
            let crash = the_crash(&opened[1]);
            assert_eq!(crash.up.scene, "app::dial");
            assert_eq!(crash.why.as_deref(), Some("told"), "{end}");
            assert!(!opened[1].kotlin_waits, "{end}");
        }
    }

    #[test]
    fn a_crash_as_kotlin_started_holds_its_scene_back_and_kotlin_too() {
        let faults = "echo null > starting.json; kill -SEGV $$";
        // As with `-XX:-CreateCoredumpOnCrash`.
        let reports = "echo null > starting.json; \
                       echo '#  SIGSEGV (0xb) at pc=0x0' > jvm.log; exit 1";
        let exits = "echo null | tee starting.json > running.json; exit 3";
        for crashes in [faults, reports, exits] {
            let (opened, _) = windows(&dir(), &[(Some(drew("app::dial")), crashes), (None, "")]);
            assert!(opened[1].kotlin_waits, "{crashes}");
            let crash = the_crash(&opened[1]);
            assert_eq!(crash.up.scene, "app::dial");
            let why = crash.why.as_deref();
            assert!(why.is_some_and(|why| why.contains("may be")), "{why:?}");

            let (opened, _) = windows(&dir(), &[(None, crashes), (None, "")]);
            assert!(opened[1].kotlin_waits && opened[1].crashes.is_empty());
        }
    }

    #[test]
    fn a_fault_that_a_running_jvm_did_not_report_is_told_as_a_stack_overflow() {
        let why = |script: &str| {
            let script = format!("echo null > running.json; {script}");
            let (opened, _) = windows(&dir(), &[(Some(drew("app::dial")), &script), (None, "")]);
            assert!(!opened[1].kotlin_waits, "{script}");
            the_crash(&opened[1]).why.clone()
        };
        for overflows in ["kill -SEGV $$", "echo null > starting.json; kill -SEGV $$"] {
            let why = why(overflows);
            assert!(
                why.as_ref()
                    .is_some_and(|why| why.starts_with("probably a stack overflow")),
                "{overflows}: {why:?}"
            );
        }
        assert_eq!(why("kill -KILL $$"), None);
        assert_eq!(why("echo '#' > jvm.log; kill -SEGV $$"), None);

        let undrawn = "echo null | tee starting.json > running.json; kill -SEGV $$";
        let (opened, _) = windows(&dir(), &[(None, undrawn), (None, "")]);
        assert!(opened[1].kotlin_waits, "no scene's");
    }

    #[test]
    fn a_composable_that_kotlin_can_not_start_for_says_so() {
        let dies = "echo null > starting.json; exit 1";
        let list = Some(drew("app::list"));
        let (opened, _) = windows(&dir(), &[(None, dies), (list, dies), (None, "")]);
        let crash = the_crash(&opened[2]);
        assert_eq!(crash.up.scene, "app::list");
        let why = crash.why.as_deref();
        assert!(
            why.is_some_and(|why| why.starts_with("Kotlin could not start")),
            "{why:?}"
        );
    }

    #[test]
    fn kotlin_goes_on_waiting_for_the_rest_of_the_run() {
        let dir = dir();
        let restarts = "echo '\"Restart\"' > leaving.json";
        let (opened, _) = windows(
            &dir,
            &[
                (None, "echo null > starting.json; exit 1"),
                (Some(drew("app::dial")), "kill -SEGV $$"),
                (Some(drew("app::list")), restarts),
                (None, ""),
            ],
        );
        let waits = opened.iter().map(|resume| resume.kotlin_waits);
        assert_eq!(waits.collect::<Vec<_>>(), [false, true, true, true]);
    }

    #[test]
    fn a_window_that_was_closed_passes_on_its_exit_code() {
        let dir = dir();
        let closes = "echo '\"Closed\"' > leaving.json; exit 3";
        let (opened, ended) = windows(&dir, &[(Some(drew("app::dial")), closes)]);
        assert_eq!((opened.len(), ended.code()), (1, Some(3)));
    }

    #[test]
    fn a_window_that_ended_without_being_closed_crashed() {
        let dir = dir();
        let (opened, _) = windows(&dir, &[(Some(drew("app::dial")), "exit 0"), (None, "")]);
        let how = &opened[1].crashes[0].how;
        assert_eq!(how, "ended with exit code 0, without having been closed");
    }

    #[test]
    fn a_restart_keeps_the_scene_and_holds_back_nothing_new() {
        let dir = dir();
        let restarts = "echo '\"Restart\"' > leaving.json";
        let (opened, _) = windows(&dir, &[(Some(drew("app::dial")), restarts), (None, "")]);
        let again = Resume {
            up: Some(drew("app::dial").up),
            ..Resume::default()
        };
        assert_eq!(opened[1], again);
    }

    #[test]
    fn a_scene_stays_held_back_until_the_window_has_released_it() {
        let dir = dir();
        let second = Told {
            held: vec!["app::dial".to_owned()],
            ..drew("app::list")
        };
        let dies = "kill -SEGV $$";
        let (opened, _) = windows(
            &dir,
            &[
                (Some(drew("app::dial")), dies),
                (Some(second), dies),
                (Some(drew("app::list")), dies),
                (None, ""),
            ],
        );
        let held = opened.iter().map(|resume| {
            let scenes = resume.crashes.iter();
            scenes
                .map(|crash| crash.up.scene.as_str())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            held.collect::<Vec<_>>(),
            [
                vec![],
                vec!["app::dial"],
                vec!["app::dial", "app::list"],
                vec!["app::list"],
            ]
        );
    }

    #[test]
    fn a_window_with_no_scene_to_tell_of_passes_on_what_it_was_opened_with() {
        let dir = dir();
        let restarts = "echo '\"Restart\"' > leaving.json";
        let (opened, _) = windows(
            &dir,
            &[
                (Some(drew("app::dial")), "kill -SEGV $$"),
                (None, restarts),
                (None, ""),
            ],
        );
        assert_eq!(opened[1].crashes.len(), 1);
        assert_eq!(opened[2], opened[1]);
    }

    #[test]
    fn a_panic_is_told_only_of_a_window_it_ended() {
        let dir = dir();
        let said = r#"echo '{"why":"panicked at dial.rs:3:5","stack":null}' > said.json; "#;
        let after = |end: &str| {
            let script = format!("{said}{end}");
            let (opened, _) = windows(&dir, &[(Some(drew("app::dial")), &script), (None, "")]);
            opened[1].crashes[0].clone()
        };
        let panicked = Some("panicked at dial.rs:3:5".to_owned());
        let shell = after("exit 101");
        assert_eq!((shell.how.as_str(), &shell.why), ("panicked", &panicked));
        let aborted = after("kill -ABRT $$");
        assert_eq!(aborted.why, panicked, "where a panic can't unwind");
        let crashed = after("kill -SEGV $$");
        assert_eq!(crashed.why, None, "caught, long before the crash");
    }

    #[test]
    fn the_jvms_report_is_read_and_outlasts_the_run() {
        let dir = dir();
        let report = "#  SIGSEGV (0xb) at pc=0x0\\n# Problematic frame:\\n# C  [libskia.so] fill\\n\
                      Java frames:\\nj  demo.DialKt.Dial(I)V+1\\n";
        let dies = format!("printf '{report}' > jvm.log; kill -ABRT $$");
        let (opened, _) = windows(&dir, &[(Some(drew("app::dial")), &dies), (None, "")]);
        let crash = &opened[1].crashes[0];
        assert_eq!(crash.how, "ended with SIGSEGV", "and not with the abort");
        assert_eq!(crash.why.as_deref(), Some("C  [libskia.so] fill"));
        assert_eq!(crash.stack.as_deref(), Some("demo.DialKt.Dial"));
        let log = crash.log.as_ref().expect("a report that is kept");
        assert_eq!(log.file_name(), Some("app.dial.txt"));
        let kept = std::fs::read_to_string(log).expect("the report");
        assert!(kept.starts_with("#  SIGSEGV"));
    }

    #[test]
    fn a_window_ends_with_its_parents_side_of_the_pipe() {
        let dir = dir();
        let parent = Parent::new(dir.path(), None);
        let ended = std::thread::scope(|scope| {
            scope.spawn(|| {
                let up = dir.path().join("up");
                while !up.exists() {
                    std::thread::yield_now();
                }
                parent.close();
            });
            let mut opened = false;
            parent.keep(|| {
                assert!(!opened, "it isn't opened again");
                opened = true;
                write(dir.path(), TOLD, &drew("app::dial"));
                let mut window = Command::new("sh");
                window.args(["-c", "touch up; cat; exit 130"]);
                window.current_dir(dir.path());
                window.stdin(Stdio::piped()).spawn()
            })
        });
        let ended = ended.expect("a window that opens");
        assert_eq!(ended.code(), Some(130));
    }

    #[test]
    fn what_a_window_opened_from_is_there_for_the_next() {
        let dir = dir();
        let last = LastBuild {
            config: "/ui/gallery.toml".into(),
            text: "scene_globs = []".to_owned(),
            dylib: "/ui/target/debug/libui.so".into(),
            packages: vec!["/ui".into()],
        };
        let mut found = Vec::new();
        let ended = Parent::new(dir.path(), None).keep(|| {
            let child = Child::resume(dir.path());
            found.push(child.last_build());
            child.opened_from(&last);
            let leaves = if found.len() == 1 {
                "Restart"
            } else {
                "Closed"
            };
            let mut window = Command::new("sh");
            window.args(["-c", &format!("echo '\"{leaves}\"' > leaving.json")]);
            window.current_dir(dir.path()).spawn()
        });
        assert!(ended.expect("windows that open").success());
        assert_eq!(found, [None, Some(last)]);
    }
}

thread_local! {
    /// The size `dial` was last drawn at.
    static DRAWN: Cell<Option<f32>> = const { Cell::new(None) };
}

fn dial(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    let size = ctx.slider("size", 1.0, 0.0, 9.0, 1.0).get();
    DRAWN.set(Some(size));
    ui.label("the dial");
}

/// Goes on for as long as its window does, and then panics.
fn waits(play: &mut Play<'_>) -> PlayResult {
    play.step("wait", |play| {
        _ = play.expect("another dial").within(u32::MAX).to_exist();
        panic!("in the play");
    })
}

struct Dial;

impl SceneSource for Dial {
    fn manifest(&mut self) -> Manifest {
        let entry = SceneEntry {
            render: dial,
            ..crate::test_support::scene("dial", "app", false)
        };
        Manifest {
            scenes: vec![entry],
            groups: Vec::new(),
        }
    }

    fn plays(&mut self) -> Vec<PlayEntry> {
        vec![PlayEntry {
            scene: SceneKey {
                module_path: "app",
                name: "dial",
            },
            name: "waits",
            module_path: "app",
            file: file!(),
            video: None,
            run: waits,
        }]
    }
}

/// A window over `dir`, opened with `resume`.
fn window(dir: &TempDir, resume: &Resume) -> Harness<'static, Gallery<Dial>> {
    write(dir.path(), RESUME, resume);
    let mut gallery = Gallery::new(Dial, Settings::new(Renderer::Wgpu), None, None);
    let child = Child::resume(dir.path());
    gallery.scene_request = child.scene();
    gallery.child = Some(child);
    DRAWN.set(None);
    let mut window = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            crate::install_context(cc, |_| {});
            gallery
        });
    window.run_steps(4);
    window
}

fn told(dir: &TempDir) -> Told {
    read(dir.path(), TOLD).expect("what the window told")
}

const DIAL: &str = "app::dial";

#[test]
fn a_restart_is_offered_while_there_is_an_executable_for_it() {
    let dir = dir();
    let mut window = window(&dir, &Resume::default());
    let hot = HotStatus::new();
    let restart = BuildFailure::restart("`[kotlin]` changed in gallery.toml");
    hot.kotlin.config_waits(Some(restart));
    window.state_mut().hot = Some(hot);
    window.run_steps(2);
    window.get_by_label("Restart gallery");

    let child = window.state_mut().child.as_mut().expect("a child");
    child.executable = Some(dir.path().join("cleaned"));
    window.run_steps(2);
    let told = window.query_all_by_label("Restart needed").count();
    assert_eq!(told, 2, "on the chip and the bar");
    assert!(window.query_by_label("Restart gallery").is_none());
}

#[test]
fn a_window_tells_what_is_up_before_it_draws_it() {
    let dir = dir();
    let mut window = window(&dir, &Resume::default());
    let up = told(&dir);
    assert!(up.drew);
    assert_eq!(up.up.scene, DIAL);
    assert_eq!(up.up.knobs, [over("size", "1")]);

    let knobs = window.state_mut().state.knobs.get_mut(DIAL);
    let Some([KnobState::Slider { value, .. }]) = knobs.map(Vec::as_mut_slice) else {
        panic!("the dial has one slider");
    };
    *value = 4.0;
    window.step();
    assert_eq!(told(&dir).up.knobs, [over("size", "4")]);
}

#[test]
fn a_window_opens_with_the_knobs_of_the_one_before() {
    let dir = dir();
    let resume = Resume {
        up: Some(drew(DIAL).up),
        ..Resume::default()
    };
    let _window = window(&dir, &resume);
    assert_eq!(DRAWN.get(), Some(7.0));
}

#[test]
fn a_scene_held_back_is_drawn_for_its_button_alone() {
    let resume = Resume {
        up: Some(drew(DIAL).up),
        crashes: vec![crash(DIAL)],
        ..Resume::default()
    };
    for (button, size) in [("Run again", 7.0), ("Run with its defaults", 1.0)] {
        let dir = dir();
        let mut window = window(&dir, &resume);
        window.get_by_label("The window crashed on this scene");
        window.get_by_label("demo.DialKt.Dial");
        assert_eq!(DRAWN.get(), None);
        let held = told(&dir);
        assert_eq!((held.drew, held.held), (false, vec![DIAL.to_owned()]));
        assert_eq!(held.up.knobs, drew(DIAL).up.knobs, "for the next crash");

        window.get_by_label(button).click();
        window.run_steps(4);
        assert_eq!(DRAWN.get(), Some(size), "{button}");
        window.get_by_label("the dial");
        let released = told(&dir);
        assert!(released.drew && released.held.is_empty(), "{released:?}");
    }
}

#[test]
fn knobs_that_crash_a_scene_are_told_before_it_has_declared_any() {
    let dir = dir();
    write(
        dir.path(),
        RESUME,
        &Resume {
            up: Some(drew(DIAL).up),
            crashes: vec![crash(DIAL)],
            ..Resume::default()
        },
    );
    let mut child = Child::resume(dir.path());
    child.release(DIAL, Run::Again);
    child.tell(DIAL, &[], &[], None, true);
    assert_eq!(told(&dir).up.knobs, [over("size", "7")]);
}

#[cfg(feature = "kotlin")]
#[test]
fn word_of_kotlins_start_is_there_until_it_has_started() {
    let dir = dir();
    let starting = dir.path().join(STARTING);
    write(dir.path(), RESUME, &Resume::default());
    let (started, meanwhile) = std::sync::mpsc::channel();
    let start = Child::resume(dir.path()).start_kotlin(move || _ = meanwhile.recv());
    assert!(starting.exists());
    drop(Starting::tell_in(dir.path()));
    assert!(starting.exists(), "the JVM's start is a part of it");
    started.send(()).expect("Kotlin starts");
    start.expect("a thread").join().expect("no panic");
    assert!(!starting.exists());

    let start = Child::resume(dir.path()).start_kotlin(|| panic!("on purpose"));
    assert!(start.expect("a thread").join().is_err());
    assert!(!starting.exists(), "it isn't starting any more");
}

#[cfg(feature = "kotlin")]
#[test]
fn kotlin_is_not_started_again_where_that_ended_a_window() {
    let dir = dir();
    let resume = Resume {
        kotlin_waits: true,
        ..Resume::default()
    };
    write(dir.path(), RESUME, &resume);
    let start = Child::resume(dir.path()).start_kotlin(|| panic!("it was to wait"));
    assert!(start.is_none() && !dir.path().join(STARTING).exists());
}

/// Run by the test below, in a process it ends.
#[cfg(unix)]
#[test]
fn a_drop_that_panics_fixture() {
    struct Panics;
    impl Drop for Panics {
        fn drop(&mut self) {
            panic!("in the drop");
        }
    }
    let Some(dir) = std::env::var_os("GALLERY_TEST_PANICS") else {
        return;
    };
    let dir = PathBuf::from(dir);
    share(&dir);
    let catches = || {
        for _ in 0..5 {
            assert!(std::panic::catch_unwind(|| panic!("caught")).is_err());
        }
    };
    assert!(crate::play::caught(|| panic!("caught")).is_err());
    assert!(!dir.join(SAID).exists(), "gallery caught it");
    assert!(crate::play::caught(catches).is_ok());
    assert!(!dir.join(SAID).exists(), "the scene caught them");
    let on_a_thread = || std::thread::scope(|scope| _ = scope.spawn(|| panic!("caught")));
    assert!(crate::play::caught(on_a_thread).is_err());
    assert!(!dir.join(SAID).exists(), "the scene joined its thread");
    let play = std::thread::spawn(|| crate::play::caught(|| panic!("caught")).is_err());
    assert!(play.join().expect("no panic"));
    assert!(!dir.join(SAID).exists(), "the play caught its own");
    _ = crate::play::caught(|| {
        catches();
        let _panics = Panics;
        panic!("in the scene");
    });
}

#[cfg(unix)]
#[test]
fn a_panic_that_can_not_be_caught_is_told_with_the_one_before_it() {
    use std::os::unix::process::ExitStatusExt as _;

    let dir = dir();
    let ran = std::process::Command::new("sh")
        .args(["-c", r#"ulimit -c 0; exec "$0" "$@""#])
        .arg(std::env::current_exe().expect("test executable"))
        .args(["--exact", "crash::tests::a_drop_that_panics_fixture"])
        .env("GALLERY_TEST_PANICS", dir.path())
        .output()
        .expect("the fixture");
    let printed = String::from_utf8_lossy(&ran.stdout);
    assert_eq!(ran.status.signal(), Some(6), "{printed}");
    let why = read::<Said>(dir.path(), SAID).expect("word of it").why;
    let at = |words| why.find(words).unwrap_or_else(|| panic!("{words}: {why}"));
    assert!(at("in the scene") < at("in the drop"), "{why}");
    assert!(!why.contains("caught"), "{why}");
}

#[test]
fn a_panic_the_window_outlived_is_taken_back() {
    let dir = dir();
    let mut child = Child::resume(dir.path());
    let said = dir.path().join(SAID);
    std::fs::write(&said, "{}").expect("a file");
    let another = std::thread::spawn(|| {}).thread().id();
    let panic = (another, "never joined".to_owned());
    PANICS.lock().expect("no panic").push(panic);
    child.tell(DIAL, &[], &[], None, true);
    assert!(!said.exists());
}

#[test]
fn a_panic_that_ends_the_window_is_told_though_a_play_ends_with_it() {
    let dir = dir();
    share(dir.path());
    crate::play::hook_panics();
    let mut window = window(&dir, &Resume::default());
    window.state_mut().state.plays.run(DIAL, "waits");
    let play = window.state().state.plays.bridge();
    let began = Instant::now();
    while play.log().is_empty() {
        assert!(began.elapsed().as_secs() < 30, "the play never began");
        window.step();
    }
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _window = window;
        panic!("in the window");
    }));
    assert!(ended.is_err());
    let stopped = Instant::now();
    while play.running() {
        assert!(stopped.elapsed().as_secs() < 30, "the play never ended");
        std::thread::sleep(Duration::from_millis(1));
    }
    let said = read::<Said>(dir.path(), SAID).expect("word of it");
    assert!(said.why.contains("in the window"), "{said:?}");
    assert!(!said.why.contains("in the play"), "{said:?}");
}

#[test]
fn a_crash_is_copied_with_all_that_was_shown_of_it() {
    let dir = dir();
    let resume = Resume {
        crashes: vec![crash(DIAL)],
        ..Resume::default()
    };
    let mut window = window(&dir, &resume);
    window.get_by_label("Copy report").click();
    window.step();
    let mut commands = window.output().platform_output.commands.iter();
    let copied = commands.find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let copied = copied.expect("text on the clipboard");
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        copied,
        indoc::formatdoc! {"
            gallery {version}: while it showed `app::dial`, the window ended with SIGSEGV
            sse2::rect_memset32
            knob: size = 7

            demo.DialKt.Dial
        "}
    );
}
