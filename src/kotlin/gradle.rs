//! A catalog's Gradle module, built
//! with the catalog's own Gradle and JDK.

use std::{
    fs,
    process::{Command, Stdio},
};

use camino::{Utf8Path, Utf8PathBuf};
use gallery_build::Kotlin;

/// What the module came to,
/// as `kotlin/gallery.gradle.kts` reports it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Built {
    /// Its classes and everything they need, in order.
    pub(super) classpath: Vec<Utf8PathBuf>,
    /// Those of them the build made itself,
    /// which the next one overwrites.
    own: Vec<Utf8PathBuf>,
    /// The classes with a composable marked `@Embed`.
    pub(super) facades: Vec<String>,
    /// The version of Compose they were built against.
    pub(super) compose: String,
}

/// Why there is no new build.
#[derive(Debug)]
pub(super) struct Failed {
    pub(super) why: String,
    /// Gradle's own output, if it ran.
    pub(super) said: String,
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        let said = String::new();
        Self { why, said }
    }
}

const REPORT: &str = "report.json";

/// As much of Gradle's output as a window shows:
/// it ends with some 20 lines of advice,
/// after the compiler's errors.
const SAID_LINES: usize = 500;

/// Build the module, leaving the report in `dir`.
///
/// nextest gives every test a process of its own,
/// so there the first builds it for its whole run.
///
/// # Errors
/// When Gradle can't be run or fails;
/// what it said is on stderr by then.
pub(super) fn build(
    kotlin: &Kotlin,
    jdk: &Utf8Path,
    gradle: &Utf8Path,
    dir: &Utf8Path,
) -> Result<Built, Failed> {
    fs::create_dir_all(dir).map_err(|e| format!("create `{dir}`: {e}"))?;
    let lock = dir.join("lock");
    let _held = fs::File::create(&lock)
        .and_then(|file| file.lock().map(|()| file))
        .map_err(|e| format!("lock `{lock}`: {e}"))?;

    let report = dir.join(REPORT);
    // The run it was last built in, and how it failed if it did.
    let last = dir.join("run");
    let kept = fs::read_to_string(&last).unwrap_or_default();
    let (built_in, failure) = kept.split_once('\n').unwrap_or_default();
    let run = std::env::var("NEXTEST_RUN_ID").unwrap_or_default();
    if run.is_empty() || run != built_in {
        let ran = run_gradle(kotlin, jdk, gradle, &report);
        let failure = ran.as_ref().err().map_or("", |failed| &failed.why);
        fs::write(&last, format!("{run}\n{failure}"))
            .map_err(|e| format!("write `{last}`: {e}"))?;
        ran?;
    } else if !failure.is_empty() {
        return Err(format!("{failure}, in the first test to need it").into());
    }
    Ok(last_built(dir)?)
}

/// What a build came to, `kept` from then on; or when it failed,
/// what was kept before it, if anything, and why it did
/// with all Gradle said.
pub(super) fn or_kept(
    build: Result<Built, Failed>,
    kept: &Utf8Path,
) -> (Result<Built, String>, Option<String>) {
    match build {
        Ok(built) => {
            keep(&built, kept);
            (Ok(built), None)
        }
        Err(Failed { why, said }) => {
            anstream::eprintln!("gallery: {why}");
            let failure = format!("{said}\n\n{why}").trim_start().to_owned();
            (last_built(kept).map_err(|_| failure.clone()), Some(failure))
        }
    }
}

/// Copy what `built` is made of to `dir`,
/// over any build kept there before.
///
/// The original won't do: the next build, if it fails
/// half way, leaves some of its modules new and some old.
pub(super) fn keep(built: &Built, dir: &Utf8Path) {
    if let Err(e) = try_keep(built, dir) {
        anstream::eprintln!("gallery: could not keep a copy of the Kotlin build: {e}");
    }
}

fn try_keep(built: &Built, dir: &Utf8Path) -> std::io::Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    let mut kept = built.clone();
    for (at, path) in kept.classpath.iter_mut().enumerate() {
        if built.own.contains(path) {
            // Two modules can each have a `main`.
            let to = dir.join(at.to_string());
            fs::create_dir_all(&to)?;
            let to = to.join(path.file_name().unwrap_or("classes"));
            copy(path, &to)?;
            *path = to;
        }
    }
    fs::create_dir_all(dir)?;
    // Last, as it is what makes a build of the rest.
    fs::write(dir.join(REPORT), serde_json::to_vec(&kept)?)
}

/// Copy a file, or a directory with all that is in it.
fn copy(from: &Utf8Path, to: &Utf8Path) -> std::io::Result<()> {
    if from.is_file() {
        return fs::copy(from, to).map(drop);
    }
    for entry in walkdir::WalkDir::new(from).follow_links(true) {
        let entry = entry?;
        let within = entry.path().strip_prefix(from);
        let to = to.as_std_path().join(within.expect("a path below it"));
        if entry.file_type().is_dir() {
            fs::create_dir_all(to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// What the last build into `dir`,
/// or [kept](keep) there, came to.
///
/// # Errors
/// When there is none.
pub(super) fn last_built(dir: &Utf8Path) -> Result<Built, String> {
    let report = dir.join(REPORT);
    let text = fs::read_to_string(&report).map_err(|e| format!("read `{report}`: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("`{report}`: {e}"))
}

fn run_gradle(
    kotlin: &Kotlin,
    jdk: &Utf8Path,
    gradle: &Utf8Path,
    report: &Utf8Path,
) -> Result<(), Failed> {
    let (project, module) = (&kotlin.project, &kotlin.module);
    let failed = |e: std::io::Error| format!("run `{gradle}`: {e}");
    let (said, says) = std::io::pipe().map_err(failed)?;
    let mut command = Command::new(gradle);
    command
        .args(["--quiet", "--console=plain", "--project-dir"])
        .arg(project)
        .arg(format!("{}:galleryReport", module.trim_end_matches(':')))
        .arg(format!("-Pgallery.report={report}"))
        .arg(format!("-Dorg.gradle.java.home={jdk}"))
        .env("JAVA_HOME", jdk)
        .stdin(Stdio::null())
        .stdout(says.try_clone().map_err(failed)?)
        .stderr(says);
    let mut running = command.spawn().map_err(failed)?;
    // It holds the pipe's other end open.
    drop(command);
    // On stderr, as stdout is for the paths a headless run writes.
    let said = crate::watch::forward_output(said, SAID_LINES);
    if running.wait().map_err(failed)?.success() {
        return Ok(());
    }
    let why = format!("Gradle failed to build `{module}` of `{project}`; what it said is above");
    Err(Failed { why, said })
}
