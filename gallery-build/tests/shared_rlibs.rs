//! Exercise Cargo's actual artifact layout and build-script freshness, not just fake fingerprints.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

use indoc::{formatdoc, indoc};
use toml::toml;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "gallery-build-cargo-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let fixture = Self { root };
        let widget = toml! {
            [package]
            name = "review-widget"
            version = "0.1.0"
            edition = "2024"

            [lib]
            crate-type = ["cdylib", "rlib"]

            [features]
            scene = []

            [workspace]
        };
        fixture.write("widget/Cargo.toml", &widget.to_string());
        fixture.write(
            "widget/src/lib.rs",
            indoc! {r#"
                #[cfg(feature = "scene")] pub fn scene() {}
                pub fn ordinary() {}
            "#},
        );
        let helper = toml::Value::String(env!("CARGO_MANIFEST_DIR").to_owned());
        for (name, dependency, source) in [
            (
                "scenes",
                toml! { path = "../widget" features = ["scene"] },
                "pub fn scene() { review_widget::scene(); }",
            ),
            (
                "optional",
                toml! { path = "../widget" optional = true },
                "pub fn ordinary() {}",
            ),
        ] {
            let dependency = toml::Value::Table(dependency);
            fixture.write(
                &format!("{name}/Cargo.toml"),
                &formatdoc! {r#"
                    [package]
                    name = "review-{name}"
                    version = "0.1.0"
                    edition = "2024"

                    [dependencies]
                    review-widget = {dependency}

                    [build-dependencies]
                    gallery-build = {{ path = {helper} }}

                    [workspace]
                "#},
            );
            fixture.write(
                &format!("{name}/build.rs"),
                "fn main() { gallery_build::discover_from_env(); }",
            );
            fixture.write(&format!("{name}/gallery.toml"), "scene_globs = []");
            fixture.write(&format!("{name}/src/lib.rs"), source);
            // Resolve against the versions already fetched for this test run, even when
            // the local registry also contains newer releases. Cargo prunes unused entries.
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.lock"),
                fixture.root.join(name).join("Cargo.lock"),
            )
            .unwrap();
        }
        fixture
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn cargo(&self, package: &str, args: &[&str]) -> Output {
        // Each fixture owns its artifacts, so nested Cargo never waits on the outer
        // test runner's target lock. Keep its toolchain, but isolate gallery inputs and
        // coverage flags from the parent process.
        Command::new(env!("CARGO"))
            .current_dir(&self.root)
            .args(args)
            .args([
                "--offline",
                "--color",
                "never",
                "-vv",
                "--message-format",
                "json",
            ])
            .arg("--manifest-path")
            .arg(self.root.join(package).join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", self.root.join("target"))
            .env("CARGO_BUILD_BUILD_DIR", self.root.join("target"))
            .env_remove("GALLERY_CONFIG")
            .env_remove("GALLERY_SCENE_GLOBS")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
            .expect("run Cargo fixture")
    }

    /// The layout before Cargo 1.100, whose one flat `deps/` the warning is for.
    fn is_flat(&self, rlib: &Path) -> bool {
        rlib == self.root.join("target/debug/deps/libreview_widget.rlib")
    }
}

/// The widget rlib a build linked, where Cargo says it put it rather than where its layout had it.
fn linked_rlib(output: &Output) -> Option<PathBuf> {
    cargo_metadata::Message::parse_stream(output.stdout.as_slice())
        .filter_map(Result::ok)
        .filter_map(|message| match message {
            cargo_metadata::Message::CompilerArtifact(artifact)
                if artifact.target.name == "review_widget" =>
            {
                Some(artifact.filenames)
            }
            _ => None,
        })
        .flatten()
        .find(|file| file.extension() == Some("rlib"))
        .map(PathBuf::from)
}

/// What the build script printed is in `output`, so its silence about rlibs and warnings means something.
fn assert_script_heard(output: &str) {
    assert!(
        output.contains("cargo:rerun-if-env-changed=GALLERY_CONFIG"),
        "{output}"
    );
}

fn watches_an_rlib(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.contains("cargo:rerun-if-changed=") && line.ends_with(".rlib"))
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn success(output: Output) -> String {
    let text = output_text(&output);
    assert!(output.status.success(), "{text}");
    text
}

fn assert_fresh(output: &str, package: &str) {
    assert!(
        output.contains(&format!("Fresh review-{package}")),
        "{output}"
    );
    assert!(
        !output.contains(&format!("Dirty review-{package}")),
        "{output}"
    );
}

#[test]
fn checks_and_disabled_optional_dependencies_stay_fresh_without_an_rlib() {
    let fixture = Fixture::new("missing");
    for (package, mode) in [("scenes", "check"), ("optional", "build")] {
        let output = fixture.cargo(package, &[mode]);
        assert_eq!(linked_rlib(&output), None);
        let first = success(output);
        assert_script_heard(&first);
        assert!(!watches_an_rlib(&first), "{first}");
        assert!(!first.contains("cargo:warning="), "{first}");
        assert_fresh(&success(fixture.cargo(package, &[mode])), package);
    }
}

#[test]
fn a_cold_build_succeeds_without_warning() {
    let fixture = Fixture::new("cold");
    let output = fixture.cargo("scenes", &["build"]);
    let rlib = linked_rlib(&output).expect("the scenes build links the widget's rlib");
    assert!(rlib.is_file(), "{}", rlib.display());
    let output = success(output);
    assert_script_heard(&output);
    assert!(!output.contains("cargo:warning="), "{output}");
}

#[test]
fn an_overwrite_warns_but_checks_and_unused_optional_dependencies_do_not() {
    let fixture = Fixture::new("overwrite");
    // Warm the scenes' dependency graph, then rerun discovery with an existing rlib.
    // Building the widget as a workspace root can leave a different fingerprint even
    // with the same features, so use the scenes' own build for the one-library baseline.
    let built = fixture.cargo("scenes", &["build"]);
    let rlib = linked_rlib(&built).expect("the scenes build links the widget's rlib");
    success(built);
    let flat = fixture.is_flat(&rlib);
    success(fixture.cargo("widget", &["check", "--features", "scene"]));
    fixture.write(
        "scenes/gallery.toml",
        indoc! {"
            scene_globs = []
            # rerun discovery
        "},
    );
    let first = success(fixture.cargo("scenes", &["build"]));
    assert_script_heard(&first);
    if flat {
        let watch = format!("cargo:rerun-if-changed={}", rlib.display());
        assert!(first.contains(&watch), "{first}");
    } else {
        assert!(!watches_an_rlib(&first), "{first}");
    }
    assert!(!first.contains("cargo:warning="), "{first}");
    assert_fresh(&success(fixture.cargo("scenes", &["build"])), "scenes");

    let linked = fs::read(&rlib).unwrap();
    success(fixture.cargo("widget", &["build"]));
    let after = fixture.cargo("scenes", &["build"]);
    let text = output_text(&after);
    if flat {
        assert!(!after.status.success(), "{text}");
        assert!(text.contains("cannot find function `scene`"), "{text}");
        assert!(text.contains("cargo:warning=`review-widget`"), "{text}");
        assert!(text.contains("library builds that may share"), "{text}");
        assert!(text.contains(&rlib.display().to_string()), "{text}");
    } else {
        assert_eq!(
            fs::read(&rlib).unwrap(),
            linked,
            "the widget's own build rewrote the rlib the scenes link"
        );
        assert!(after.status.success(), "{text}");
        assert!(!text.contains("cargo:warning="), "{text}");
        assert_fresh(&text, "scenes");
    }

    let optional = success(fixture.cargo("optional", &["build"]));
    assert!(!optional.contains("cargo:warning="), "{optional}");
    assert!(!watches_an_rlib(&optional), "{optional}");
    assert_fresh(&success(fixture.cargo("optional", &["build"])), "optional");
}
