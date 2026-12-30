//! Build-time scene discovery for gallery. A scenes `build.rs` calls [`discover_from_env`]; it globs
//! for `*.scene.rs`, writes their `#[path] mod …;` includes to `OUT_DIR` (mod named after the file
//! stem, so `module_path!()` is the tree node), and reruns when the set changes. The crate `include!`s it.
//!
//! [`Config`] is here rather than in the launcher because both read it,
//! and the globs they arrive at have to be the same strings:
//! cargo compares the environment it built with, so two spellings of one glob
//! rebuild the dylib on every alternation.

use std::{collections::HashSet, env, fmt::Write as _, fs};

use camino::{Utf8Path, Utf8PathBuf};

/// What the directory of the references plays' snapshots are compared with is called.
pub const SNAPSHOTS: &str = "__snapshots__";

/// A `gallery.toml`, canonicalised and resolved — the reading both the launcher
/// and a scenes `build.rs` go through.
pub struct Config {
    /// The file itself, canonicalised.
    pub path: Utf8PathBuf,
    /// What the window is called.
    pub title: String,
    /// What names where the catalog's reader's choices are kept, when the package's name is not to.
    pub id: Option<String>,
    /// Every `scene_globs` entry as an absolute pattern.
    pub globs: Vec<String>,
    /// Extra hot-reload paths.
    pub hot_watch_paths: Vec<Utf8PathBuf>,
    pub snapshots: Snapshots,
    pub tests: Tests,
    pub record: Record,
    pub render: Render,
    pub plays: Plays,
    pub kotlin: Option<Kotlin>,
}

/// `[kotlin]`: the Gradle module a catalog's composables are in,
/// and the runtimes that build and draw them, both the catalog's own.
///
/// Its paths are relative to the config, and whether they
/// or `module` name anything is not checked here:
/// a scenes `build.rs` reads them too,
/// and builds without needing either.
#[derive(Clone, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kotlin {
    /// The Gradle build's directory.
    pub project: Utf8PathBuf,
    /// The module's Gradle path, such as `:catalog`.
    pub module: String,
    /// The home of the JDK that runs Gradle,
    /// compiles the module and draws its composables.
    pub jdk: Runtime,
    /// The `gradle` or `gradlew` to build with.
    pub gradle: Runtime,
    /// Each `{config_dir}` in them stands
    /// for the directory the config is in.
    #[serde(default)]
    pub jvm_args: Vec<String>,
    /// Seconds a composable has to return
    /// in before it is stopped; 0 for ever.
    #[serde(default = "Kotlin::hang")]
    pub hang: u32,
}

impl Kotlin {
    const fn hang() -> u32 {
        10
    }
}

/// Where a catalog says one of its runtimes is.
#[derive(Clone, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    /// The environment variable that holds its path.
    Env(String),
    Path(Utf8PathBuf),
}

/// `[render]`: how every shot is drawn,
/// unless a recipe, a shot or a flag says otherwise.
#[derive(Clone, Default, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Render {
    /// `WxH`, as `--size` takes it.
    pub size: Option<String>,
    pub scale: Option<f32>,
    pub trim: Option<bool>,
    /// Frames a headless shot draws before it is taken; never a window's.
    pub frames: Option<u32>,
    /// What prose's type is multiplied by; a window's too, until its reader picks their own.
    pub prose_scale: Option<f32>,
}

/// `[plays]`: how plays report as they run,
/// unless a recipe or a flag says otherwise.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plays {
    /// Keep each play's whole log,
    /// not one line for a play that passed.
    pub steps: Option<bool>,
    pub log: Option<Log>,
}

/// How a run shows its plays as they go.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Log {
    Live,
    Linear,
    Off,
}

/// `[record]`: how every recording of the catalog
/// is made, unless a shot or a flag says otherwise.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Record {
    /// One format, or several recorded from
    /// the same frames; unset leaves it to gallery.
    pub format: Option<Vec<Format>>,
    /// Seconds a play's recording pauses
    /// at each step's end; unset leaves it to gallery.
    pub hold: Option<f32>,
    /// The keys and mouse panel.
    pub input: Input,
    /// The catalog's own, else gallery's.
    pub cursor: Option<Cursor>,
    pub glide: Glide,
}

/// How a play's recording moves the pointer to each gesture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glide {
    /// `None` leaves the pointer to jump.
    pub easing: Option<Easing>,
    /// Points a second.
    pub speed: f32,
    /// The fewest and most seconds
    /// one takes, whatever the distance.
    pub time: [f32; 2],
    /// Seconds the pointer rests after a glide before it acts.
    pub dwell: f32,
}

impl Default for Glide {
    fn default() -> Self {
        Self {
            easing: None,
            speed: 1200.0,
            time: [0.15, 0.6],
            dwell: 0.2,
        }
    }
}

/// The most seconds `glide_time` and `glide_dwell` take.
const LONGEST_GLIDE: f32 = 5.0;

/// How a glide speeds up and slows down along its way.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Easing {
    Linear,
    #[default]
    CubicInOut,
    CubicOut,
}

impl Easing {
    /// # Errors
    /// When `name` is none of them, listing those there are.
    pub fn named(name: &str) -> Result<Self, String> {
        match name {
            "linear" => Ok(Self::Linear),
            "cubic-in-out" => Ok(Self::CubicInOut),
            "cubic-out" => Ok(Self::CubicOut),
            _ => Err(format!(
                "`{name}` is no easing: `linear`, `cubic-in-out` or `cubic-out`"
            )),
        }
    }

    /// The easing `name`d, or `None` for `off`.
    ///
    /// # Errors
    /// When `name` is neither, listing what it can be.
    pub fn or_off(name: &str) -> Result<Option<Self>, String> {
        match name {
            "off" => Ok(None),
            _ => Self::named(name)
                .map(Some)
                .map_err(|e| format!("{e}, or `off`")),
        }
    }
}

/// What a recording is written as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Mp4,
    Apng,
    Gif,
}

impl Format {
    fn named(name: &str) -> Result<Self, String> {
        match name {
            "mp4" => Ok(Self::Mp4),
            "apng" => Ok(Self::Apng),
            "gif" => Ok(Self::Gif),
            _ => Err(format!(
                "[record] `{name}` is no format: `mp4`, `apng`, `gif`, or a list of them"
            )),
        }
    }
}

/// Whether a recording shows the keys and mouse, and in which corner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Off,
    In(Corner),
}

impl Default for Input {
    fn default() -> Self {
        Self::In(Corner::default())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Corner {
    #[default]
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

impl Corner {
    fn named(name: &str) -> Result<Self, String> {
        match name {
            "bottom-left" => Ok(Self::BottomLeft),
            "bottom-right" => Ok(Self::BottomRight),
            "top-left" => Ok(Self::TopLeft),
            "top-right" => Ok(Self::TopRight),
            _ => Err(format!(
                "[record] `{name}` is no corner: `bottom-left`, `bottom-right`, `top-left` or \
                 `top-right`, or `false`"
            )),
        }
    }
}

// Names read as strings and matched by hand, so a misspelt one is told the names there are,
// which serde's untagged enums would not say.

/// `input` as written: on or off, or the corner's name.
#[derive(serde::Deserialize)]
#[serde(untagged, expecting = "a corner such as `bottom-left`, or `false`")]
enum DeclaredInput {
    On(bool),
    In(String),
}

/// `glide` as written, in `[record]`, a recipe's shot or `--record-glide`:
/// on or off, or the easing's name.
#[derive(Clone, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(untagged, expecting = "an easing such as `cubic-in-out`, or `false`")]
pub enum GlideSetting {
    On(bool),
    Eased(String),
}

impl GlideSetting {
    /// Its easing, `None` for off; on is `catalog`'s, else [`Easing::default`].
    ///
    /// # Errors
    /// For a name that is no easing.
    pub fn easing(&self, catalog: Option<Easing>) -> Result<Option<Easing>, String> {
        match self {
            Self::On(on) => Ok(on.then(|| catalog.unwrap_or_default())),
            Self::Eased(name) => Easing::or_off(name),
        }
    }
}

/// `format` as written: one name, or a list.
#[derive(serde::Deserialize)]
#[serde(untagged, expecting = "`mp4`, `apng`, `gif`, or a list of them")]
enum DeclaredFormat {
    One(String),
    Many(Vec<String>),
}

/// A pointer drawn from SVGs, which scale to any recording.
#[derive(Clone, PartialEq, Debug)]
pub struct Cursor {
    /// Absolute, as the one below; read only when a play is recorded.
    pub image: Utf8PathBuf,
    /// While a mouse button is held.
    pub pressed: Utf8PathBuf,
    /// The point of both that sits on the pointer, in their own units.
    pub hotspot: [f32; 2],
}

/// `[record]` as written.
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclaredRecord {
    format: Option<DeclaredFormat>,
    hold: Option<f32>,
    input: Option<DeclaredInput>,
    cursor_default: Option<Utf8PathBuf>,
    cursor_pressed: Option<Utf8PathBuf>,
    cursor_hotspot: Option<[f32; 2]>,
    glide: Option<GlideSetting>,
    glide_speed: Option<f32>,
    glide_time: Option<[f32; 2]>,
    glide_dwell: Option<f32>,
}

impl DeclaredRecord {
    fn glide(&self) -> Result<Glide, String> {
        let unset = Glide::default();
        let easing = match &self.glide {
            None => None,
            Some(glide) => glide.easing(None).map_err(|e| format!("[record] {e}"))?,
        };
        let speed = self.glide_speed.unwrap_or(unset.speed);
        if !speed.is_finite() || speed <= 0.0 {
            return Err(format!(
                "[record] glide_speed is {speed}; it is points a second, more than 0"
            ));
        }
        let time = self.glide_time.unwrap_or(unset.time);
        let [fewest, most] = time;
        if !(0.0 <= fewest && fewest <= most && most <= LONGEST_GLIDE) {
            return Err(format!(
                "[record] glide_time is {time:?}; it is the fewest and most seconds, \
                 0 to {LONGEST_GLIDE}"
            ));
        }
        let dwell = self.glide_dwell.unwrap_or(unset.dwell);
        if !(0.0..=LONGEST_GLIDE).contains(&dwell) {
            return Err(format!(
                "[record] glide_dwell is {dwell}; it is seconds, 0 to {LONGEST_GLIDE}"
            ));
        }
        Ok(Glide {
            easing,
            speed,
            time,
            dwell,
        })
    }

    fn resolve(self, dir: &Utf8Path) -> Result<Record, String> {
        let glide = self.glide()?;
        let cursor = match (self.cursor_default, self.cursor_pressed) {
            (Some(image), Some(pressed)) => Some(Cursor {
                image: dir.join(image),
                pressed: dir.join(pressed),
                hotspot: self.cursor_hotspot.unwrap_or_default(),
            }),
            (None, None) if self.cursor_hotspot.is_some() => {
                return Err("[record] `cursor_hotspot` is of a cursor, and none is set".to_owned());
            }
            (None, None) => None,
            _ => {
                return Err(
                    "[record] `cursor_default` and `cursor_pressed` go together: set both or neither"
                        .to_owned(),
                );
            }
        };
        if let Some(hotspot) = self
            .cursor_hotspot
            .filter(|hotspot| !hotspot.iter().all(|at| at.is_finite()))
        {
            return Err(format!(
                "[record] cursor_hotspot is {hotspot:?}; it is a point in the cursor's units"
            ));
        }
        if let Some(hold) = self.hold.filter(|hold| !hold.is_finite() || *hold < 0.0) {
            return Err(format!("[record] hold is {hold}; it is seconds, 0 or more"));
        }
        let names = self.format.map(|format| match format {
            DeclaredFormat::One(one) => vec![one],
            DeclaredFormat::Many(many) => many,
        });
        if names.as_ref().is_some_and(Vec::is_empty) {
            return Err("[record] format names none; give `mp4`, `apng`, or both".to_owned());
        }
        let format = names
            .map(|names| names.iter().map(|name| Format::named(name)).collect())
            .transpose()?;
        Ok(Record {
            glide,
            format,
            hold: self.hold,
            input: match self.input {
                None | Some(DeclaredInput::On(true)) => Input::default(),
                Some(DeclaredInput::On(false)) => Input::Off,
                Some(DeclaredInput::In(name)) => Input::In(Corner::named(&name)?),
            },
            cursor,
        })
    }
}

/// `[tests]`: what a catalog's tests leave to look at.
#[derive(Clone, Default, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    #[serde(default)]
    pub video: Video,
    /// Where it goes, absolute;
    /// unset leaves it to `gallery/` in cargo's target directory.
    pub output: Option<Utf8PathBuf>,
}

/// Which videos a catalog's tests keep: as `[tests] video` in `gallery.toml`
/// says, unless a play says otherwise by `#[play(scene_fn, video = "off")]`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Video {
    /// None: nothing is recorded.
    Off,
    /// Those of plays that fail.
    #[default]
    Failing,
    Always,
}

/// `[snapshots]`: how far a screenshot check lets a frame stray
/// from its reference, with a table per renderer over the catalog's own.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshots {
    pub threshold: Option<f32>,
    pub tolerance: Option<u32>,
    #[serde(default)]
    pub wgpu: Budget,
    #[serde(default)]
    pub glow: Budget,
}

/// What a screenshot check lets through; unset leaves it to the table above.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// How far apart two pixels' colours may be
    /// and still count as alike, from 0 to 1.
    pub threshold: Option<f32>,
    /// How many pixels may differ.
    pub tolerance: Option<u32>,
}

impl Snapshots {
    /// The catalog's own budget, under any renderer's.
    #[must_use]
    pub fn budget(&self) -> Budget {
        Budget {
            threshold: self.threshold,
            tolerance: self.tolerance,
        }
    }

    fn check(&self) -> Result<(), String> {
        for (table, budget) in [
            ("[snapshots]", self.budget()),
            ("[snapshots.wgpu]", self.wgpu),
            ("[snapshots.glow]", self.glow),
        ] {
            if let Some(threshold) = budget.threshold
                && !(0.0..=1.0).contains(&threshold)
            {
                return Err(format!(
                    "{table} threshold is {threshold}; it is a colour distance from 0 to 1"
                ));
            }
        }
        Ok(())
    }
}

/// The file's own shape, before the paths in it mean anything.
#[derive(serde::Deserialize)]
struct Declared {
    scene_globs: Vec<String>,
    #[serde(default)]
    hot_watch_paths: Vec<Utf8PathBuf>,
    #[serde(default = "default_title")]
    title: String,
    id: Option<String>,
    #[serde(default)]
    snapshots: Snapshots,
    #[serde(default)]
    tests: Tests,
    #[serde(default)]
    record: DeclaredRecord,
    #[serde(default)]
    render: Render,
    #[serde(default)]
    plays: Plays,
    kotlin: Option<Kotlin>,
}

fn default_title() -> String {
    "Gallery".to_owned()
}

impl Config {
    /// # Errors
    /// If the path cannot be canonicalised, read, or parsed — each naming the path.
    pub fn read(path: &Utf8Path) -> Result<Self, String> {
        let (path, text) = Self::text(path)?;
        Self::parse(path, &text)
    }

    /// What the file at `path` reads, and its canonical path:
    /// what [`parse`](Self::parse) takes.
    ///
    /// # Errors
    /// If the path cannot be canonicalised or read, naming it.
    pub fn text(path: &Utf8Path) -> Result<(Utf8PathBuf, String), String> {
        let path = path
            .canonicalize_utf8()
            .map_err(|e| format!("config `{path}`: {e}"))?;
        let text = fs::read_to_string(&path).map_err(|e| format!("read `{path}`: {e}"))?;
        Ok((path, text))
    }

    /// The config that the file at `path` holds when it reads `text`.
    /// `path` is taken as canonical.
    ///
    /// # Errors
    /// If it cannot be parsed, naming the path.
    pub fn parse(path: Utf8PathBuf, text: &str) -> Result<Self, String> {
        let declared: Declared =
            toml::from_str(text).map_err(|e| format!("parse `{path}`: {e}"))?;
        let dir = path.parent().unwrap_or(Utf8Path::new("."));
        let globs = declared
            .scene_globs
            .iter()
            .map(|glob| resolve_glob(dir, glob))
            .collect();
        let mut hot_watch_paths = declared
            .hot_watch_paths
            .iter()
            .map(|watch| {
                let watch = dir.join(watch);
                watch
                    .canonicalize_utf8()
                    .map_err(|e| format!("hot watch path `{watch}`: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        hot_watch_paths.sort();
        hot_watch_paths.dedup();
        declared
            .snapshots
            .check()
            .map_err(|e| format!("`{path}`: {e}"))?;
        let tests = Tests {
            output: declared
                .tests
                .output
                .map(|output| canonical(&dir.join(output))),
            ..declared.tests
        };
        let record = declared
            .record
            .resolve(dir)
            .map_err(|e| format!("`{path}`: {e}"))?;
        if let Some(id) = &declared.id {
            // One file's name on every system: no two that differ by case alone,
            // and none Windows keeps for a device or would trim, which the launcher's
            // own sanitizing would otherwise turn into another catalog's.
            let plain = |letter: char| {
                letter.is_ascii_lowercase() || letter.is_ascii_digit() || "-_.".contains(letter)
            };
            let anywhere = sanitize_filename::OptionsForCheck {
                windows: true,
                truncate: true,
            };
            if id.is_empty()
                || id.starts_with('.')
                || !id.chars().all(plain)
                || !sanitize_filename::is_sanitized_with_options(id, anywhere)
            {
                return Err(format!(
                    "`{path}`: `id = \"{id}\"` names a file: lower-case letters, digits, `-`, \
                     `_` and `.`, no `.` first or last, and no name Windows keeps for a device"
                ));
            }
        }
        Ok(Self {
            title: declared.title,
            id: declared.id,
            globs,
            hot_watch_paths,
            snapshots: declared.snapshots,
            tests,
            record,
            render: declared.render,
            plays: declared.plays,
            kotlin: declared.kotlin,
            path,
        })
    }
}

/// `path` as far as it is there canonicalised, and the rest as it is.
#[must_use]
pub fn canonical(path: &Utf8Path) -> Utf8PathBuf {
    let found = path.ancestors().find_map(|there| {
        let rest = path.strip_prefix(there).ok()?;
        let mut whole = there.canonicalize_utf8().ok()?;
        whole.extend(rest);
        Some(whole)
    });
    found.unwrap_or_else(|| path.to_owned())
}

/// Resolve a config-relative glob to an absolute one.
/// Canonicalizes the directory prefix — up to the first wildcard — so `..` is gone
/// before it reaches `glob`, which walks components literally.
fn resolve_glob(config_dir: &Utf8Path, glob: &str) -> String {
    let wildcard = glob.find(['*', '?', '[']).unwrap_or(glob.len());
    let split = glob[..wildcard].rfind('/').map_or(0, |slash| slash + 1);
    let (dir, pattern) = glob.split_at(split);
    let base = config_dir.join(dir);
    let base = base.canonicalize_utf8().unwrap_or(base);
    base.join(pattern).into_string()
}

/// The whole of a scenes crate's `build.rs`: `gallery_build::discover_from_env()`.
///
/// The globs come from `gallery.toml` — the one `GALLERY_CONFIG` names when the launcher was pointed
/// elsewhere, otherwise the one beside `CARGO_MANIFEST_DIR` — so a bare `cargo build` finds the scenes
/// a launcher run finds.
///
/// Where there is no config, there are no scenes. One that can't be read fails the build:
/// a dylib without scenes would replace the last good one.
/// Neither matters where `GALLERY_SCENE_GLOBS` has the globs.
pub fn discover_from_env() {
    println!("cargo:rerun-if-env-changed=GALLERY_CONFIG");
    println!("cargo:rerun-if-env-changed=GALLERY_SCENE_GLOBS");
    let path = config_path();
    let given = env_globs();
    let config = if given.is_some() {
        Config::read(&path).ok()
    } else {
        println!("cargo:rerun-if-changed={path}");
        config_at(&path).unwrap_or_else(|why| {
            eprintln!("gallery: {why}");
            // A host in the scenes' crate can't be built to run `--check-updates`.
            eprintln!(
                "This is gallery {}. A newer one may accept it: {}/blob/main/CHANGELOG.md",
                env!("CARGO_PKG_VERSION"),
                env!("CARGO_PKG_REPOSITORY")
            );
            std::process::exit(1)
        })
    };
    let (globs, output) = config
        .map(|config| (config.globs, config.tests.output))
        .unwrap_or_default();
    discover_beside(output.as_deref(), given.unwrap_or(globs));
    warn_on_shared_rlibs();
}

/// The config at `path`, if there is one.
fn config_at(path: &Utf8Path) -> Result<Option<Config>, String> {
    if path.exists() {
        Config::read(path).map(Some)
    } else {
        Ok(None)
    }
}

/// Warns when historical builds suggest a `cdylib` path dependency's rlib may be shared.
///
/// Cargo before 1.100 leaves the hash out of linked output names of a crate that is also a `cdylib`,
/// so each build of it in one target directory writes the same rlib, whatever its features.
/// Another workspace building it there without the features the scenes enable overwrites it,
/// and cargo, trusting its fingerprints, links the scenes against that copy:
/// the error names an item "configured out" of a crate that plainly has it.
/// From 1.100 each build has a directory of its own, so this finds no `deps/` and says nothing.
/// This is best effort: Cargo's artifact layout is internal, the dependency may not have
/// finished building when this script runs, and old fingerprints don't prove a bad overwrite.
fn warn_on_shared_rlibs() {
    let (Ok(manifest_dir), Ok(out_dir)) = (env::var("CARGO_MANIFEST_DIR"), env::var("OUT_DIR"))
    else {
        return;
    };
    // `OUT_DIR` is `<profile>/build/<unit>/out`, and `deps/` and `.fingerprint/` sit in `<profile>`.
    let Some(profile) = Utf8Path::new(&out_dir).ancestors().nth(3) else {
        return;
    };
    if !profile.join("deps").is_dir() {
        return;
    }
    for dep in cdylib_path_deps(&Utf8Path::new(&manifest_dir).join("Cargo.toml")) {
        let rlib = profile.join("deps").join(format!("lib{}.rlib", dep.lib));
        // Checks and not-yet-built dependencies have no rlib. Watching a missing file
        // would make every subsequent invocation dirty, even when nothing changed.
        if !rlib.is_file() {
            continue;
        }
        // If the rlib is already present, an overwrite reruns this diagnostic.
        println!("cargo:rerun-if-changed={rlib}");
        let builds = rlib_builds(profile, &dep);
        if builds > 1 {
            println!(
                "cargo:warning=`{}` is also a cdylib, so its rlib has no hash in its name: \
                 found fingerprints for {builds} library builds that may share `{rlib}`. \
                 Another build may overwrite it with different features. \
                 Use a separate Cargo build directory for the scenes \
                 (normally selected with --target-dir).",
                dep.package
            );
        }
    }
}

/// A path dependency built as a `cdylib` as well as a library.
#[derive(Debug, PartialEq, Eq)]
struct Cdylib {
    /// The package name, which its fingerprint directories are named after.
    package: String,
    /// The crate name, which its outputs are named after.
    lib: String,
}

/// Direct, nonoptional `path` dependencies declaring both a `cdylib` and a Rust library.
/// Optional dependencies are skipped rather than guessing whether features activate them.
/// A manifest that doesn't read or parse is skipped: this only ever feeds a warning.
fn cdylib_path_deps(manifest: &Utf8Path) -> Vec<Cdylib> {
    let Some(table) = read_toml(manifest) else {
        return Vec::new();
    };
    let dir = manifest.parent().unwrap_or(Utf8Path::new("."));
    table
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        .filter(|(_, spec)| spec.get("optional").and_then(toml::Value::as_bool) != Some(true))
        .filter_map(|(_, spec)| spec.get("path")?.as_str())
        .filter_map(|path| cdylib_at(&dir.join(path).join("Cargo.toml")))
        .collect()
}

fn cdylib_at(manifest: &Utf8Path) -> Option<Cdylib> {
    let table = read_toml(manifest)?;
    let package = table.get("package")?.get("name")?.as_str()?.to_owned();
    let lib = table.get("lib")?;
    let crate_types = lib.get("crate-type")?.as_array()?;
    let has_cdylib = crate_types
        .iter()
        .any(|kind| kind.as_str() == Some("cdylib"));
    let has_rlib = crate_types
        .iter()
        .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib")));
    if !has_cdylib || !has_rlib {
        return None;
    }
    let lib = lib
        .get("name")
        .and_then(toml::Value::as_str)
        .map_or_else(|| package.replace('-', "_"), str::to_owned);
    Some(Cdylib { package, lib })
}

fn read_toml(path: &Utf8Path) -> Option<toml::Table> {
    toml::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// Count historical library fingerprints that appear to be linked builds of `dep`.
///
/// Each leaves a fingerprint directory named after the package and its build's hash.
/// A check-only build leaves one too, but writes a hashed `.rmeta` rather than the rlib,
/// so those don't count.
fn rlib_builds(profile: &Utf8Path, dep: &Cdylib) -> usize {
    let Ok(entries) = profile.join(".fingerprint").read_dir_utf8() else {
        return 0;
    };
    let prefix = format!("{}-", dep.package);
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let Some(hash) = entry.file_name().strip_prefix(&prefix) else {
                return false;
            };
            hash.len() == 16
                && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
                && entry.path().join(format!("lib-{}", dep.lib)).is_file()
                && !profile
                    .join("deps")
                    .join(format!("lib{}-{hash}.rmeta", dep.lib))
                    .is_file()
        })
        .count()
}

/// The globs of `GALLERY_SCENE_GLOBS`, which win over the config's where something sets it:
/// a pinned consumer by hand, or a launcher from before `GALLERY_CONFIG`.
fn env_globs() -> Option<Vec<String>> {
    let raw = env::var("GALLERY_SCENE_GLOBS").ok()?;
    let globs = raw.lines().filter(|line| !line.is_empty());
    (!raw.trim().is_empty()).then(|| globs.map(str::to_owned).collect())
}

fn config_path() -> Utf8PathBuf {
    match env::var("GALLERY_CONFIG") {
        Ok(named) => Utf8PathBuf::from(named),
        Err(_) => {
            let dir = env::var("CARGO_MANIFEST_DIR")
                .expect("discover_from_env() must run from a build script");
            Utf8PathBuf::from(dir).join("gallery.toml")
        }
    }
}

/// Discover scene files matching `globs`, write the module-include file to `OUT_DIR`, and return its
/// path (to `include!`). Registers each matched file and each glob's base dir with `rerun-if-changed`.
///
/// # Panics
/// If `OUT_DIR` is unset, a glob is malformed, or the generated file can't be written.
pub fn discover<I, S>(globs: I) -> Utf8PathBuf
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    discover_beside(None, globs)
}

/// [`discover`], where tests write to `tests_output`.
fn discover_beside<I, S>(tests_output: Option<&Utf8Path>, globs: I) -> Utf8PathBuf
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let out_dir = env::var("OUT_DIR").expect("discover() must run from a build script");
    let out_dir = Utf8PathBuf::from(out_dir);
    let generated = out_dir.join("gallery_scenes.rs");
    let written = tests_output.into_iter().chain([out_dir.as_path()]);
    let modules = includes(globs, &written.collect::<Vec<_>>());
    // Left alone when it would say the same thing: the crate `include!`s this file,
    // so a fresh mtime recompiles it even where not a byte moved.
    if fs::read_to_string(&generated).is_ok_and(|current| current == modules) {
        return generated;
    }
    fs::write(&generated, modules).expect("write generated scene includes");
    generated
}

/// The `#[path] mod …;` line for every scene file the globs match,
/// and the `rerun-if-changed` directives that go with them.
fn includes<I, S>(globs: I, written: &[&Utf8Path]) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let found = scan(globs, written);
    for path in &found.watch {
        println!("cargo:rerun-if-changed={path}");
    }
    found.modules
}

/// What a discovery came to: the module lines to write, and what cargo should watch for the set
/// to be discovered again.
struct Discovered {
    modules: String,
    watch: Vec<Utf8PathBuf>,
}

/// Every scene file the globs match, and the directories holding them.
///
/// Cargo takes a watched directory's newest descendant,
/// so the build dirties any directory it writes into.
/// A glob's static prefix is a repo root where scenes sit beside their components,
/// `target/` and `.git` under it, so a `git status` between two builds rebuilt the dylib.
/// A scene's own directory is not that — unless what is `written` sits beneath it, as the scaffold's
/// build does, or [a run writes there](is_written_into).
/// Skipping that one costs notice of a scene *added* there; the files are watched either way.
fn scan<I, S>(globs: I, written: &[&Utf8Path]) -> Discovered
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut modules = String::new();
    let mut used = HashSet::new();
    let mut watch = Vec::new();
    let mut seen = HashSet::new();
    for pattern in globs {
        let pattern = pattern.as_ref();
        let matches =
            glob::glob(pattern).unwrap_or_else(|e| panic!("invalid scene glob `{pattern}`: {e}"));
        for entry in matches {
            // A walk races with whatever else is writing under the tree: cargo creates
            // and removes temp files in `target/` as it builds, so an entry can go missing
            // between being listed and being read.
            // Skipping loses nothing — what cannot be read cannot be a scene.
            let Ok(path) = entry else { continue };
            let path = Utf8PathBuf::from_path_buf(path)
                .unwrap_or_else(|p| panic!("scene path is not UTF-8: {}", p.display()));
            if build_output(&path) {
                continue;
            }
            let abs = path.canonicalize_utf8().unwrap_or(path);
            if let Some(dir) = abs.parent()
                && seen.insert(dir.to_owned())
                && !written.iter().any(|written| written.starts_with(dir))
                && !is_written_into(dir)
            {
                watch.push(dir.to_owned());
            }
            watch.push(abs.clone());
            let module = unique_module(&abs, &mut used);
            writeln!(modules, "#[path = {:?}]", abs.as_str()).expect("write to String");
            writeln!(modules, "mod {module};").expect("write to String");
        }
    }
    Discovered { modules, watch }
}

/// Whether a run writes beneath `dir`: to a tagged cache,
/// or what a failed snapshot check saw beside its reference.
fn is_written_into(dir: &Utf8Path) -> bool {
    let dir = glob::Pattern::escape(dir.as_str());
    ["CACHEDIR.TAG", SNAPSHOTS].iter().any(|name| {
        let found = glob::glob(&format!("{dir}/**/{name}"));
        found.is_ok_and(|mut found| found.any(|path| path.is_ok()))
    })
}

/// Whether a path came out of a build directory rather than a source tree.
///
/// A `**` glob from a crate root walks straight into `target/`, where a scene file is cargo's own
/// copy — compiling it in would declare the same scenes twice.
/// The launcher's watcher asks the same of every file event,
/// a directory the build writes into being one it would rebuild for forever.
///
/// What marks it is the `CACHEDIR.TAG` cargo writes there, not the name:
/// a source directory called `target` keeps its scenes, and any other cache
/// that tags itself is skipped too.
///
/// The walk still descends either way, which only costs time
/// — `glob` takes no directory to prune.
#[must_use]
pub fn build_output(path: &Utf8Path) -> bool {
    path.ancestors()
        .any(|dir| dir.join("CACHEDIR.TAG").is_file())
}

/// A unique module name derived from a scene file's stem (`greeting.scene.rs` → `greeting`), suffixed
/// on collision so two files with the same stem don't clash.
fn unique_module(path: &Utf8Path, used: &mut HashSet<String>) -> String {
    let file = path.file_name().unwrap_or("scene");
    let stem = file.strip_suffix(".scene.rs").unwrap_or(file);
    let base = sanitize(stem);
    let mut name = base.clone();
    let mut n = 1;
    while !used.insert(name.clone()) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// Turn a file stem into a valid module identifier: non-alphanumerics become `_`, and a leading digit
/// is prefixed so the result is a legal identifier.
fn sanitize(stem: &str) -> String {
    let mut out: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if out.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch tree of `files`, each written with enough to be a plausible scene, removed once
    /// dropped. Named for this process too, so two test runs at once each write their own.
    fn tree(name: &str, files: &[&str]) -> Tree {
        // Canonical, as the paths found are: macOS's temp dir
        // is under a `/var` that links to `/private/var`.
        let temp = env::temp_dir().canonicalize().expect("the temp dir");
        let root = Utf8PathBuf::from_path_buf(temp)
            .expect("a UTF-8 temp dir")
            .join(format!("gallery-build-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
            fs::write(&path, "// scene").expect("write scene");
        }
        Tree(root)
    }

    /// Where [`tree`] wrote, until dropped.
    struct Tree(Utf8PathBuf);

    impl std::ops::Deref for Tree {
        type Target = Utf8PathBuf;

        fn deref(&self) -> &Utf8PathBuf {
            &self.0
        }
    }

    impl std::fmt::Display for Tree {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.fmt(f)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_scene_file_under_a_tagged_cache_is_build_output_and_stays_out_of_the_includes() {
        let root = tree(
            "cache",
            &[
                "good.scene.rs",
                "target/CACHEDIR.TAG",
                "target/debug/stale.scene.rs",
            ],
        );
        let modules = scan([format!("{root}/**/*.scene.rs")], &[]).modules;
        assert!(modules.contains("mod good;"), "the source scene: {modules}");
        assert!(
            !modules.contains("stale"),
            "nothing out of the build dir: {modules}"
        );
    }

    #[test]
    fn a_source_directory_named_target_keeps_its_scenes() {
        // Cargo tags its own build directory, so the name alone decides nothing
        // — a crate laid out under `targets/` or `target/` is source like any other.
        let root = tree(
            "named",
            &["crates/targets/dial.scene.rs", "target/mine.scene.rs"],
        );
        let modules = scan([format!("{root}/**/*.scene.rs")], &[]).modules;
        assert!(modules.contains("mod dial;"), "under `targets/`: {modules}");
        assert!(modules.contains("mod mine;"), "under `target/`: {modules}");
    }

    #[test]
    fn resolve_glob_joins_the_config_dir_and_keeps_the_wildcard_tail() {
        let resolved = resolve_glob(Utf8Path::new("cfg"), "a/b/*.scene.rs");
        assert!(resolved.contains("a/b"));
        assert!(resolved.ends_with("*.scene.rs"));
    }

    /// Cargo takes a watched directory's newest descendant, so watching a glob's static prefix
    /// watches the crate's own `target/` wherever scenes live outside the crate — and every build
    /// dirties the next. `.git` under the same prefix did it on a `git status`.
    #[test]
    fn the_watched_directories_are_the_scenes_own_not_the_tree_they_were_found_in() {
        let root = tree(
            "watched",
            &[
                "components/dial.scene.rs",
                "target/CACHEDIR.TAG",
                "target/debug/stale.scene.rs",
                ".git/HEAD",
            ],
        );
        let found = scan([format!("{root}/**/*.scene.rs")], &[]);

        assert!(
            found.watch.contains(&root.join("components")),
            "the directory a scene is in, so one added beside it is noticed: {:?}",
            found.watch
        );
        assert!(
            found.watch.contains(&root.join("components/dial.scene.rs")),
            "and the scene itself, so an edit to it is: {:?}",
            found.watch
        );
        for unwatched in [root.clone(), root.join("target"), root.join(".git")] {
            assert!(
                !found.watch.contains(&unwatched),
                "`{unwatched}` holds build output or churns on its own: {:?}",
                found.watch
            );
        }
    }

    /// The scaffold's own layout: scenes in the crate root, `target/` beside them.
    /// The directory holding a scene is then the one the build writes into,
    /// so it goes unwatched and only the scene files are.
    #[test]
    fn a_scene_directory_the_build_writes_into_is_not_watched() {
        let root = tree("writes-into", &["loose.scene.rs", "target/CACHEDIR.TAG"]);
        let out = root.join("target/debug/build/app-gallery-1234/out");

        let found = scan([format!("{root}/**/*.scene.rs")], &[&out]);

        assert!(
            !found.watch.contains(&root),
            "the crate root holds `out`, so watching it would dirty every next build: {:?}",
            found.watch
        );
        assert!(
            found.watch.contains(&root.join("loose.scene.rs")),
            "the scene is still watched, so editing it still rebuilds: {:?}",
            found.watch
        );
    }

    /// With cargo's `build-dir` set apart `out` is elsewhere,
    /// and the dylib still lands in the target directory.
    #[test]
    fn a_scene_directory_with_a_cache_beneath_it_is_not_watched() {
        let root = tree(
            "cache-beneath",
            &[
                "crate/loose.scene.rs",
                "crate/target/CACHEDIR.TAG",
                "deep/loose.scene.rs",
                "deep/down/cache/CACHEDIR.TAG",
                "elsewhere/dial.scene.rs",
                "elsewhere/target/plain.rs",
            ],
        );
        let found = scan([format!("{root}/**/*.scene.rs")], &[]);
        let watched = |path: &str| found.watch.contains(&root.join(path));
        assert!(!watched("crate") && !watched("deep"), "{:?}", found.watch);
        assert!(watched("crate/loose.scene.rs"), "{:?}", found.watch);
        assert!(watched("elsewhere"), "its `target` is a source directory");
    }

    /// A check that fails leaves what it saw beside the reference.
    #[test]
    fn a_scene_directory_with_snapshots_beneath_it_is_not_watched() {
        let root = tree(
            "snapshots-beneath",
            &[
                "played/form.scene.rs",
                "played/__snapshots__/form/saves/saved.wgpu.png",
                "deep/loose.scene.rs",
                "deep/down/form.scene.rs",
                "deep/down/__snapshots__/form/saves/saved.wgpu.png",
                "[odd]/loose.scene.rs",
                "[odd]/__snapshots__/form/saves/saved.wgpu.png",
                "drawn/dial.scene.rs",
            ],
        );
        let found = scan([format!("{root}/**/*.scene.rs")], &[]);
        let watched = |path: &str| found.watch.contains(&root.join(path));
        for dir in ["played", "deep", "deep/down", "[odd]"] {
            assert!(!watched(dir), "{dir}: {:?}", found.watch);
        }
        assert!(watched("played/form.scene.rs"), "{:?}", found.watch);
        assert!(watched("drawn"), "{:?}", found.watch);
    }

    /// Under nextest every test is a process that builds the scenes,
    /// and every test writes to the tests' output.
    #[test]
    fn a_scene_directory_the_tests_write_into_is_not_watched() {
        let root = tree(
            "tests-write-into",
            &["crate/loose.scene.rs", "elsewhere/dial.scene.rs"],
        );
        let globs = [format!("{root}/**/*.scene.rs")];
        let watches = |output: &Utf8Path, dir: &str| {
            let out = Utf8Path::new("/build/out");
            let found = scan(&globs, &[out, output]);
            assert!(found.watch.contains(&root.join("crate/loose.scene.rs")));
            found.watch.contains(&root.join(dir))
        };
        for inside in ["crate", "crate/target/tests"] {
            assert!(!watches(&root.join(inside), "crate"), "{inside}");
            assert!(watches(&root.join(inside), "elsewhere"), "{inside}");
        }
        assert!(watches(&root.join("crate-tests"), "crate"));
    }

    #[test]
    fn the_tests_output_is_one_path_however_it_is_spelled() {
        let root = tree("output-spelled", &["crate/gallery.toml", "out/kept"]);
        let output = |declared: &str| {
            let path = root.join("crate/gallery.toml");
            let toml = indoc::formatdoc! {r#"
                scene_globs = []
                [tests]
                output = "{declared}"
            "#};
            fs::write(&path, toml).expect("write the config");
            let config = Config::read(&path).expect("a config");
            config.tests.output.expect("an output")
        };
        for (declared, resolved) in [
            ("target/tests", "crate/target/tests"),
            ("../out/kept", "out/kept"),
            ("../out/new/tests", "out/new/tests"),
            ("../new", "new"),
            ("../crate/./tests", "crate/tests"),
        ] {
            assert_eq!(output(declared), root.join(resolved), "{declared}");
        }
    }

    #[test]
    fn a_catalogs_id_is_one_a_file_can_be_named_by() {
        let root = tree("id-named", &["gallery.toml"]);
        let path = root.join("gallery.toml");
        let read = |id: &str| {
            let toml = indoc::formatdoc! {r#"
                scene_globs = []
                id = "{id}"
            "#};
            fs::write(&path, toml).expect("write the config");
            Config::read(&path).map(|config| config.id)
        };
        assert_eq!(
            read("deck.widgets-2"),
            Ok(Some("deck.widgets-2".to_owned()))
        );
        for refused in [
            "", "../deck", "my deck", ".hidden", "a/b", "Deck", "con", "nul.x", "deck.",
        ] {
            let why = read(refused).expect_err("no file's name");
            assert!(why.contains("names a file"), "`{refused}`: {why}");
        }
    }

    /// A bare `cargo build` has no environment from the launcher, and has to find the same scenes
    /// anyway — the config is the one place the globs are written down.
    #[test]
    fn a_config_finds_the_scenes_its_globs_name() {
        let root = tree(
            "config",
            &[
                "crate/gallery.toml",
                "scenes/dial.scene.rs",
                "loose.scene.rs",
            ],
        );
        // Relative and reaching outside the crate, as a scenes crate's own config does.
        let globs = toml::toml! { scene_globs = ["../**/*.scene.rs"] };
        fs::write(root.join("crate/gallery.toml"), globs.to_string()).expect("write the config");

        let config = Config::read(&root.join("crate/gallery.toml")).expect("a readable config");
        assert_eq!(
            config.title, "Gallery",
            "an omitted title has a useful default"
        );
        let modules = scan(&config.globs, &[]).modules;
        assert!(modules.contains("mod dial;"), "under a subdir: {modules}");
        assert!(modules.contains("mod loose;"), "beside it: {modules}");
        assert!(
            config.globs.iter().all(|glob| !glob.contains("..")),
            "resolved absolute, so `glob` never walks `..` literally: {:?}",
            config.globs
        );
        assert!(
            config.hot_watch_paths.is_empty(),
            "the escape hatch is optional"
        );
    }

    #[test]
    fn configured_hot_watch_paths_are_config_relative_canonical_and_deduped() {
        let root = tree(
            "hot-watch-paths",
            &["crate/scene.rs", "shared/assets/palette.json"],
        );
        let watching = toml::toml! {
            scene_globs = ["scene.rs"]
            hot_watch_paths = [
                "../shared/assets",
                "../shared/./assets",
                "../shared/assets/palette.json",
            ]
        };
        fs::write(root.join("crate/gallery.toml"), watching.to_string()).expect("write the config");

        let config = Config::read(&root.join("crate/gallery.toml")).expect("a readable config");

        assert_eq!(
            config.hot_watch_paths,
            [
                root.join("shared/assets"),
                root.join("shared/assets/palette.json")
            ],
            "both directories and files are retained, with duplicate spellings collapsed"
        );
    }

    /// The config `toml` reads as, in a fresh tree of its own.
    fn read_config(name: &str, toml: &str) -> Result<Config, String> {
        let root = tree(name, &["scene.rs"]);
        fs::write(root.join("gallery.toml"), toml).expect("write the config");
        Config::read(&root.join("gallery.toml"))
    }

    /// The config of a tree holding `scene.rs` and `files`,
    /// globbing that scene, with `tables` beside it.
    fn config_with(name: &str, files: &[&str], tables: toml::Table) -> Result<Config, String> {
        let mut toml = toml::toml! { scene_globs = ["scene.rs"] };
        toml.extend(tables);
        let root = tree(name, &[&["scene.rs"], files].concat());
        let text = toml::to_string(&toml).expect("BUG: a table writes as TOML");
        fs::write(root.join("gallery.toml"), text).expect("write the config");
        Config::read(&root.join("gallery.toml"))
    }

    /// `record` as a config's `[record]`.
    fn with_record(record: toml::Table) -> toml::Table {
        toml::Table::from_iter([("record".to_owned(), record.into())])
    }

    /// [`config_with`] no more files than the scene, `record` its `[record]`.
    fn record_config(name: &str, record: toml::Table) -> Result<Config, String> {
        config_with(name, &[], with_record(record))
    }

    #[test]
    fn a_kotlin_table_takes_a_runtime_from_a_variable_or_a_path() {
        let kotlin = toml::toml! {
            project = "ui"
            module = ":catalog"
            jdk.env = "JAVA_HOME"
            gradle.path = "ui/gradlew"
        };
        let tables = toml::Table::from_iter([("kotlin".to_owned(), kotlin.into())]);
        let config = config_with("kotlin", &[], tables).expect("a readable config");
        let expected = Kotlin {
            project: "ui".into(),
            module: ":catalog".to_owned(),
            jdk: Runtime::Env("JAVA_HOME".to_owned()),
            gradle: Runtime::Path("ui/gradlew".into()),
            jvm_args: Vec::new(),
            hang: 10,
        };
        assert_eq!(config.kotlin, Some(expected));
    }

    #[test]
    fn a_snapshots_table_sets_the_budget_and_one_per_renderer_over_it() {
        let config = read_config(
            "snapshots",
            indoc::indoc! {r#"
                scene_globs = ["scene.rs"]

                [snapshots]
                threshold = 0.2
                tolerance = 10

                [snapshots.wgpu]
                tolerance = 400
            "#},
        )
        .expect("a readable config");
        assert_eq!(
            config.snapshots,
            Snapshots {
                threshold: Some(0.2),
                tolerance: Some(10),
                wgpu: Budget {
                    threshold: None,
                    tolerance: Some(400),
                },
                glow: Budget::default(),
            }
        );
    }

    #[test]
    fn a_misspelt_snapshots_key_is_refused() {
        let error = read_config(
            "snapshots-misspelt",
            indoc::indoc! {r#"
                scene_globs = ["scene.rs"]

                [snapshots]
                tolerence = 10
            "#},
        )
        .err()
        .expect("an unknown key is an error");
        assert!(error.contains("tolerence"), "{error}");
    }

    #[test]
    fn a_tests_table_says_which_videos_to_keep_and_where() {
        let unset = config_with("tests-unset", &[], toml::Table::new())
            .expect("a readable config")
            .tests;
        assert_eq!((unset.video, unset.output), (Video::Failing, None));

        let config = config_with(
            "tests-set",
            &[],
            toml::toml! {
                [tests]
                video = "always"
                output = "out/tests"
            },
        )
        .expect("a readable config");
        assert_eq!(config.tests.video, Video::Always);
        let dir = config.path.parent().expect("a directory");
        assert_eq!(config.tests.output, Some(dir.join("out/tests")));

        let error = config_with(
            "tests-misspelt",
            &[],
            toml::toml! {
                [tests]
                video = "on"
            },
        )
        .err()
        .expect("an unknown value is an error");
        assert!(error.contains("`off`, `failing`, `always`"), "{error}");
    }

    #[test]
    fn a_record_table_names_both_cursors_and_where_they_point() {
        let read = |name, record| {
            config_with(
                name,
                &["art/cursor.svg", "art/pressed.svg"],
                with_record(record),
            )
        };
        let unset = read("record-unset", toml::Table::new()).expect("a readable config");
        assert_eq!(unset.record.cursor, None);

        let config = read(
            "record-set",
            toml::toml! {
                cursor_default = "art/cursor.svg"
                cursor_pressed = "art/pressed.svg"
                cursor_hotspot = [1, 2.5]
            },
        )
        .expect("a readable config");
        let dir = config.path.parent().expect("a directory");
        assert_eq!(
            config.record.cursor,
            Some(Cursor {
                image: dir.join("art/cursor.svg"),
                pressed: dir.join("art/pressed.svg"),
                hotspot: [1.0, 2.5],
            })
        );

        let gone = read(
            "record-gone",
            toml::toml! {
                cursor_default = "art/gone.svg"
                cursor_pressed = "art/pressed.svg"
            },
        )
        .expect("a missing cursor fails the recording that draws it, not the config");
        let dir = gone.path.parent().expect("a directory");
        assert_eq!(
            gone.record.cursor.map(|cursor| cursor.image),
            Some(dir.join("art/gone.svg"))
        );

        for (name, record, says) in [
            (
                "record-half",
                toml::toml! { cursor_default = "art/cursor.svg" },
                "`cursor_default` and `cursor_pressed` go together",
            ),
            (
                "record-hotspot-nan",
                toml::toml! {
                    cursor_default = "art/cursor.svg"
                    cursor_pressed = "art/pressed.svg"
                    // toml 1.2's `nan` expands to the deprecated `std::f64::NAN`.
                    cursor_hotspot = [(f64::NAN), 1]
                },
                "[record] cursor_hotspot is [NaN, 1.0]",
            ),
            (
                "record-hotspot-alone",
                toml::toml! { cursor_hotspot = [1, 1] },
                "`cursor_hotspot` is of a cursor",
            ),
            (
                "record-unrenamed",
                toml::toml! { cursor = "art/cursor.svg" },
                "unknown field `cursor`",
            ),
        ] {
            let error = read(name, record).err().expect("an error");
            assert!(error.contains(says), "{name}: {error}");
        }
    }

    #[test]
    fn a_record_table_sets_how_every_recording_is_made() {
        let read = |name, record| {
            record_config(name, record)
                .map(|config| config.record)
                .expect("a readable config")
        };
        let unset = read("record-defaults", toml::Table::new());
        assert_eq!(
            (unset.format, unset.hold, unset.input),
            (None, None, Input::In(Corner::BottomLeft))
        );

        let set = read(
            "record-settings",
            toml::toml! {
                format = ["apng", "mp4"]
                hold = 0.25
                input = "top-right"
            },
        );
        assert_eq!(set.format, Some(vec![Format::Apng, Format::Mp4]));
        assert_eq!(set.hold, Some(0.25));
        assert_eq!(set.input, Input::In(Corner::TopRight));

        let one = read(
            "record-one-format",
            toml::toml! {
                format = "apng"
                input = false
            },
        );
        assert_eq!(
            (one.format, one.input),
            (Some(vec![Format::Apng]), Input::Off)
        );
        let on = read("record-input-on", toml::toml! { input = true });
        assert_eq!(on.input, Input::In(Corner::BottomLeft));

        for (name, record, says) in [
            (
                "record-hold-negative",
                toml::toml! { hold = -1 },
                "[record] hold is -1",
            ),
            (
                "record-corner",
                toml::toml! { input = "middle" },
                "`middle` is no corner: `bottom-left`, `bottom-right`, `top-left` or `top-right`, or `false`",
            ),
            (
                "record-format-both",
                toml::toml! { format = "both" },
                "`both` is no format: `mp4`, `apng`, `gif`, or a list of them",
            ),
            (
                "record-format-unknown-in-list",
                toml::toml! { format = ["mp4", "webm"] },
                "`webm` is no format: `mp4`, `apng`, `gif`, or a list of them",
            ),
            (
                "record-no-format",
                toml::toml! { format = [] },
                "[record] format names none",
            ),
            (
                "record-format-number",
                toml::toml! { format = 4 },
                "`mp4`, `apng`, `gif`, or a list of them",
            ),
            (
                "record-input-number",
                toml::toml! { input = 4 },
                "a corner such as `bottom-left`, or `false`",
            ),
        ] {
            let error = record_config(name, record).err().expect("an error");
            assert!(error.contains(says), "{name}: {error}");
        }
    }

    #[test]
    fn a_record_table_sets_how_the_pointer_glides() {
        let read = |name, record| record_config(name, record).map(|config| config.record.glide);
        let unset = read("glide-unset", toml::Table::new()).expect("a readable config");
        assert_eq!(
            unset,
            Glide {
                easing: None,
                speed: 1200.0,
                time: [0.15, 0.6],
                dwell: 0.2,
            },
            "off unless set, and how it would go"
        );
        for (name, record, easing) in [
            (
                "glide-on",
                toml::toml! { glide = true },
                Some(Easing::CubicInOut),
            ),
            ("glide-off", toml::toml! { glide = false }, None),
            ("glide-off-named", toml::toml! { glide = "off" }, None),
            (
                "glide-linear",
                toml::toml! { glide = "linear" },
                Some(Easing::Linear),
            ),
            (
                "glide-cubic-out",
                toml::toml! { glide = "cubic-out" },
                Some(Easing::CubicOut),
            ),
        ] {
            let read = read(name, record).expect("a readable config");
            assert_eq!(read.easing, easing, "{name}");
        }
        let paced = read(
            "glide-paced",
            toml::toml! {
                glide_speed = 600
                glide_time = [0.1, 0.4]
                glide_dwell = 0
            },
        )
        .expect("a readable config");
        assert_eq!(
            (paced.speed, paced.time, paced.dwell),
            (600.0, [0.1, 0.4], 0.0)
        );

        for (name, record, says) in [
            (
                "glide-unknown",
                toml::toml! { glide = "bounce" },
                "[record] `bounce` is no easing: `linear`, `cubic-in-out` or `cubic-out`, or `off`",
            ),
            (
                "glide-number",
                toml::toml! { glide = 3 },
                "an easing such as `cubic-in-out`, or `false`",
            ),
            (
                "glide-still",
                toml::toml! { glide_speed = 0 },
                "[record] glide_speed is 0; it is points a second, more than 0",
            ),
            (
                "glide-backwards",
                toml::toml! { glide_time = [0.5, 0.1] },
                "[record] glide_time is [0.5, 0.1]; it is the fewest and most seconds, 0 to 5",
            ),
            (
                "glide-endless",
                toml::toml! { glide_time = [1e9, 1e9] },
                "0 to 5",
            ),
            (
                "glide-dwelling-for-ever",
                toml::toml! { glide_dwell = 60 },
                "[record] glide_dwell is 60; it is seconds, 0 to 5",
            ),
            (
                "glide-negative",
                toml::toml! { glide_time = [-1, 1] },
                "[record] glide_time is [-1.0, 1.0]",
            ),
        ] {
            let error = read(name, record).expect_err("an error");
            assert!(error.contains(says), "{name}: {error}");
        }
    }

    #[test]
    fn render_and_plays_tables_set_how_shots_are_drawn_and_plays_report() {
        let unset =
            config_with("render-unset", &[], toml::Table::new()).expect("a readable config");
        assert_eq!(
            (unset.render, unset.plays),
            (Render::default(), Plays::default())
        );
        let set = config_with(
            "render-set",
            &[],
            toml::toml! {
                [render]
                size = "640x360"
                scale = 2
                trim = false
                frames = 3
                prose_scale = 1.25

                [plays]
                steps = true
                log = "linear"
            },
        )
        .expect("a readable config");
        assert_eq!(
            set.render,
            Render {
                size: Some("640x360".to_owned()),
                scale: Some(2.0),
                trim: Some(false),
                frames: Some(3),
                prose_scale: Some(1.25),
            }
        );
        assert_eq!(
            set.plays,
            Plays {
                steps: Some(true),
                log: Some(Log::Linear),
            }
        );
        for (name, tables, says) in [
            (
                "render-unknown",
                toml::toml! { [render] sizes = "1x1" },
                "unknown field `sizes`",
            ),
            (
                "plays-unknown-log",
                toml::toml! { [plays] log = "loud" },
                "unknown variant `loud`",
            ),
        ] {
            let error = config_with(name, &[], tables).err().expect("an error");
            assert!(error.contains(says), "{name}: {error}");
        }
    }

    #[test]
    fn a_threshold_past_one_names_its_table() {
        let error = read_config(
            "snapshots-threshold",
            indoc::indoc! {r#"
                scene_globs = ["scene.rs"]

                [snapshots.glow]
                threshold = 1.5
            "#},
        )
        .err()
        .expect("a threshold past 1 is an error");
        assert!(
            error.contains("[snapshots.glow] threshold is 1.5"),
            "{error}"
        );
    }

    #[test]
    fn a_build_goes_without_a_config_but_not_with_a_broken_one() {
        let root = tree("no-config", &["placeholder"]);
        let path = root.join("gallery.toml");
        assert!(config_at(&path).is_ok_and(|config| config.is_none()));
        fs::write(&path, "scene_globs = [").expect("written");
        let error = config_at(&path).err().expect("a config that can't be read");
        assert!(error.contains("gallery.toml"), "{error}");
    }

    /// The generated file is `include!`d, so rewriting it with identical bytes recompiles the crate
    /// — and `discover` runs on every build, launcher or not.
    #[test]
    fn an_unchanged_discovery_leaves_the_generated_file_alone() {
        let root = tree("rewrite", &["one.scene.rs"]);
        let out = root.join("out");
        fs::create_dir_all(&out).expect("an OUT_DIR");
        // SAFETY: single-threaded test; `discover` reads `OUT_DIR` and nothing else here does.
        unsafe { env::set_var("OUT_DIR", out.as_str()) };

        let globs = [format!("{root}/**/*.scene.rs")];
        let generated = discover(&globs);
        let first = fs::metadata(&generated)
            .expect("the file")
            .modified()
            .expect("a mtime");

        // Coarse filesystem timestamps would hide a rewrite that lands in the same tick.
        std::thread::sleep(std::time::Duration::from_millis(20));
        discover(&globs);

        let second = fs::metadata(&generated)
            .expect("the file")
            .modified()
            .expect("a mtime");
        assert_eq!(first, second, "nothing changed, so nothing was written");
    }

    /// The reported build failure: cargo writes and removes temp files
    /// under `target/` as it builds, so the walk hits entries it cannot read.
    ///
    /// An unreadable directory stands in for that race,
    /// which is otherwise a matter of timing.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_cannot_be_read_is_skipped_rather_than_fatal() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tree("unreadable", &["good.scene.rs", "locked/hidden.scene.rs"]);
        let locked = root.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("lock the dir");

        // Caught rather than left to unwind: not panicking is the whole property, and the directory
        // has to be readable again either way or every later run trips over it instead.
        let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan([format!("{root}/**/*.scene.rs")], &[]).modules
        }));
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock the dir");

        let modules = walked.expect("an entry that cannot be read is skipped, not fatal");
        assert!(
            modules.contains("mod good;"),
            "the readable scene still arrives: {modules}"
        );
    }

    fn ticker_list() -> Cdylib {
        Cdylib {
            package: "ticker-list".to_owned(),
            lib: "ticker_list".to_owned(),
        }
    }

    /// Only a crate that is also a `cdylib` loses the hash from its rlib's name,
    /// and its outputs go by the crate name — `[lib] name` where one is set.
    #[test]
    fn only_cdylib_path_dependencies_are_checked() {
        let root = tree("cdylib-deps", &[]);
        let write = |path: &str, manifest: toml::Table| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
            fs::write(path, manifest.to_string()).expect("write a manifest");
        };
        write(
            "scenes/Cargo.toml",
            toml::toml! {
                [package]
                name = "scenes"

                [dependencies]
                widget = { path = "../widget", features = ["scene"] }
                renamed = { path = "../renamed" }
                plain = { path = "../plain" }
                optional = { path = "../optional", optional = true }
                cdylib_only = { path = "../cdylib-only" }
                serde = "1"
            },
        );
        write(
            "widget/Cargo.toml",
            toml::toml! {
                [package]
                name = "ticker-list"

                [lib]
                crate-type = ["cdylib", "lib"]
            },
        );
        write(
            "renamed/Cargo.toml",
            toml::toml! {
                [package]
                name = "clock"

                [lib]
                name = "deck_clock"
                crate-type = ["cdylib", "rlib"]
            },
        );
        write(
            "plain/Cargo.toml",
            toml::toml! {
                [package]
                name = "plain"
            },
        );
        write(
            "optional/Cargo.toml",
            toml::toml! {
                [package]
                name = "optional"

                [lib]
                crate-type = ["cdylib", "rlib"]
            },
        );
        write(
            "cdylib-only/Cargo.toml",
            toml::toml! {
                [package]
                name = "cdylib-only"

                [lib]
                crate-type = ["cdylib"]
            },
        );

        let mut found = cdylib_path_deps(&root.join("scenes/Cargo.toml"));
        found.sort_by(|a, b| a.package.cmp(&b.package));

        assert_eq!(
            found,
            [
                Cdylib {
                    package: "clock".to_owned(),
                    lib: "deck_clock".to_owned(),
                },
                ticker_list(),
            ]
        );
    }

    /// The reported failure's target directory: the scenes and another workspace both built
    /// the widget there, with different features, beside a check and a test build of it.
    #[test]
    fn two_builds_writing_one_rlib_are_both_counted() {
        let root = tree(
            "contested",
            &[
                ".fingerprint/ticker-list-1ef796bcbdaff7c6/lib-ticker_list",
                ".fingerprint/ticker-list-5b919031d9cb3c55/lib-ticker_list",
                ".fingerprint/ticker-list-2a11dd0765db6c71/lib-ticker_list",
                "deps/libticker_list-2a11dd0765db6c71.rmeta",
                ".fingerprint/ticker-list-2e2051a169a52476/test-lib-ticker_list",
                ".fingerprint/ticker-list-extra-0123456789abcdef/lib-ticker_list_extra",
            ],
        );

        assert_eq!(rlib_builds(&root, &ticker_list()), 2);
    }

    /// An editor checks the widget constantly, but a check writes a hashed `.rmeta`,
    /// so a target directory of the scenes' own still holds a single build of the rlib.
    #[test]
    fn a_check_beside_the_one_build_is_no_contest() {
        let root = tree(
            "dedicated",
            &[
                ".fingerprint/ticker-list-1ef796bcbdaff7c6/lib-ticker_list",
                ".fingerprint/ticker-list-2a11dd0765db6c71/lib-ticker_list",
                "deps/libticker_list-2a11dd0765db6c71.rmeta",
            ],
        );

        assert_eq!(rlib_builds(&root, &ticker_list()), 1);
    }
}
