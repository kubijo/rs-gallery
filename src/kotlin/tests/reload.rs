//! `--hot` for Kotlin from an edit to the stage,
//! with a real Gradle and JVM in a window that isn't shown.

use std::{
    fs::{self, File},
    io::Write as _,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use camino::Utf8Path;

use super::*;
use crate::{
    Gallery, Manifest, Renderer, SceneEntry, SceneSource, Settings,
    watch::{self, HotStatus, Watching},
};

/// How wide the composable was last drawn,
/// and how often one was composed from the start.
static DRAWN: Mutex<(Option<f32>, u32)> = Mutex::new((None, 0));

/// What the scene's knob is at.
static KNOB: AtomicBool = AtomicBool::new(false);

struct One;

impl SceneSource for One {
    fn manifest(&mut self) -> Manifest {
        Manifest {
            scenes: vec![SceneEntry {
                render: |ctx, ui| {
                    KNOB.store(ctx.toggle("a knob", false).get(), Ordering::Relaxed);
                    let shown = ctx.compose_stage(ui, Stage::Fit, "reloaded", Args::new());
                    let mut drawn = DRAWN.lock().unwrap();
                    drawn.0 = shown.response.as_ref().map(|image| image.rect.width());
                    drawn.1 += u32::from(shown.called("onStart"));
                },
                name: "reloaded",
                module_path: "app",
                default: true,
                order: 0,
                source: "",
            }],
            groups: Vec::new(),
        }
    }
}

struct Window {
    harness: Harness<'static, Gallery<One>>,
    hot: HotStatus,
}

impl Window {
    /// Draw until the composable is `side` wide and was started
    /// `starts` times, with `bar` in the one over the canvas.
    fn comes_to(&mut self, side: f32, starts: u32, bar: Option<&str>) {
        let began = Instant::now();
        loop {
            self.harness.step();
            let drawn = *DRAWN.lock().unwrap();
            let failures = self.hot.failures();
            let said = bar.is_none_or(|bar| self.harness.query_all_by_label(bar).next().is_some());
            if drawn == (Some(side), starts) && said && failures.is_empty() == bar.is_none() {
                return;
            }
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "not {side} wide, started {starts} times and told {bar:?}, \
                 but {drawn:?} and {failures:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn click(&mut self, label: &str) {
        self.harness.get_by_label(label).click();
        self.harness.run_steps(3);
    }
}

/// Have the composable be `side` wide, in Kotlin.
fn edit(module: &Utf8Path, side: &str) {
    let source = indoc::formatdoc! {r#"
        package demo

        import androidx.compose.foundation.layout.Box
        import androidx.compose.foundation.layout.size
        import androidx.compose.runtime.Composable
        import androidx.compose.runtime.LaunchedEffect
        import androidx.compose.ui.Modifier
        import androidx.compose.ui.unit.dp
        import gallery.Embed

        @Embed("reloaded")
        @Composable
        fun Reloaded(onStart: () -> Unit) {{
            LaunchedEffect(Unit) {{ onStart() }}
            Box(Modifier.size({side}))
        }}
    "#};
    fs::write(module.join("src/main/kotlin/demo/Reloaded.kt"), source).unwrap();
}

/// Have the module in `ui/catalog` depend on another in `ui/library`.
fn add_library(ui: &Utf8Path) {
    let library = ui.join("library");
    if library.exists() {
        return;
    }
    let append = |file: &str, text: &str| {
        let mut file = File::options().append(true).open(ui.join(file)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    };
    append("settings.gradle.kts", r#"include(":library")"#);
    append(
        "catalog/build.gradle.kts",
        r#"dependencies { implementation(project(":library")) }"#,
    );
    fs::create_dir(&library).unwrap();
    fs::write(
        library.join("build.gradle.kts"),
        "plugins { `java-library` }",
    )
    .unwrap();
}

/// Of a catalog that `GALLERY_TEST_CATALOG` names, and that this edits.
#[test]
#[ignore = "needs a scaffolded catalog: `just demo::embeds`"]
fn an_edited_composable_is_drawn_in_place_of_the_last() {
    let folder = std::env::var("GALLERY_TEST_CATALOG").expect("a catalog's folder");
    let folder = Utf8Path::new(&folder);
    let ui = folder.join("ui");
    let module = ui.join("catalog");
    add_library(&ui);
    edit(&module, "40.dp");

    let config = gallery_build::Config::read(&folder.join("gallery.toml")).unwrap();
    let catalog = open(&config).unwrap().expect("a `[kotlin]` table");
    let copies = catalog.go_live().unwrap();
    let watching = Watching::of(&[catalog.project().to_owned()]);
    catalog.build(None).unwrap();

    let hot = HotStatus::new();
    let builds = hot.kotlin.clone();
    let watcher = watch::spawn(watching, &hot.kotlin, move |watcher, by_hand| {
        catalog.rebuild(None, &builds, watcher, by_hand);
    });
    let mut gallery = Gallery::new(One, Settings::new(Renderer::Wgpu), None, None);
    gallery.hot = Some(hot.clone());
    gallery.kotlin_watcher = Some(watcher.clone());
    let harness = Harness::builder().build_eframe(|cc| {
        crate::install_context(cc, |_| {});
        gallery
    });
    let mut window = Window { harness, hot };

    window.comes_to(40.0, 1, None);
    window.click("a knob");
    edit(&module, "60.dp");
    window.comes_to(60.0, 2, None);
    edit(&module, "\"wide\"");
    window.comes_to(60.0, 2, Some("Build failed"));
    edit(&module, "80.dp");
    window.comes_to(80.0, 3, None);

    // Gradle hands over the library as a jar
    // and the module's own as a directory.
    for of in [ui.join("library"), module] {
        let resources = of.join("src/main/resources");
        fs::create_dir_all(&resources).unwrap();
        fs::write(resources.join("note.txt"), "read once").unwrap();
        window.comes_to(80.0, 3, Some("Restart needed"));
        fs::remove_dir_all(&resources).unwrap();
        window.comes_to(80.0, 3, None);
    }

    catalog.rebuild(None, &window.hot.kotlin, &watcher, true);
    let mut made: Vec<_> = walkdir::WalkDir::new(copies.path())
        .into_iter()
        .map(Result::unwrap)
        .filter(|file| file.file_name() == "ReloadedKt.class")
        .collect();
    made.sort_by_key(|file| file.metadata().unwrap().modified().unwrap());
    let [_first, _replaced, _drawn, waiting] = made.as_slice() else {
        panic!("what was drawn stays, and nothing else does: {made:?}");
    };
    fs::remove_file(waiting.path()).unwrap();
    window.comes_to(80.0, 3, Some("Load failed"));
    let told = &window.hot.failures()[0].messages[0].text;
    assert!(
        told.contains("ClassNotFoundException: demo.ReloadedKt"),
        "{told}"
    );

    window.click("Kotlin");
    window.click("Reload Kotlin");
    window.comes_to(80.0, 4, None);
    assert!(KNOB.load(Ordering::Relaxed), "a reload leaves the knobs be");
    watcher.stop_and_join();
}
