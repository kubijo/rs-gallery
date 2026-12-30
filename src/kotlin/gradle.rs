//! A catalog's Gradle module, built
//! with the catalog's own Gradle and JDK.

use std::{
    collections::BTreeMap,
    fs::{self, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime},
};

use camino::{Utf8Path, Utf8PathBuf};
use gallery_build::Kotlin;

use super::wire::Classes;
use crate::watch::HotWatcher;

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
    /// A digest of each file that is no class, by its path.
    ///
    /// Some would be read from the first build whichever is drawn:
    /// a `Dispatchers.IO` thread looks in the class loader of coroutines
    /// (`CoroutineScheduler.kt` of kotlinx.coroutines 1.9.0),
    /// and Compose's resource library in its own, keeping what it has read
    /// (`ResourceReader.desktop.kt` and `ImageResources.kt` of Compose 1.13.0).
    resources: BTreeMap<String, String>,
    /// The rest of the classpath, as it was when this was read.
    #[serde(skip)]
    libraries: Vec<Library>,
}

/// A directory or jar of the classpath that the build didn't make,
/// with the size of each file it is and when that was written:
/// one can be replaced under the same name.
#[derive(Clone, Debug, PartialEq)]
struct Library {
    path: Utf8PathBuf,
    files: Vec<(PathBuf, u64, SystemTime)>,
}

impl Library {
    fn at(path: &Utf8Path) -> Self {
        let walk = walkdir::WalkDir::new(path)
            .follow_links(true)
            .sort_by_file_name();
        let files = walk.into_iter().filter_map(|file| {
            let file = file.ok()?;
            let about = file.metadata().ok().filter(|about| about.is_file())?;
            Some((file.into_path(), about.len(), about.modified().ok()?))
        });
        Self {
            path: path.to_owned(),
            files: files.collect(),
        }
    }
}

impl Built {
    pub(super) fn classes(&self) -> Classes {
        Classes {
            own: self.made().map(ToString::to_string).collect(),
            facades: self.facades.clone(),
        }
    }

    /// What of the classpath the build made, in the classpath's order.
    fn made(&self) -> impl Iterator<Item = &Utf8PathBuf> {
        self.classpath.iter().filter(|path| self.own.contains(path))
    }

    /// Whether it draws just what `other` does.
    ///
    /// Neither [needs a restart](Self::needs_restart) after the first build,
    /// so their libraries, resources and Compose are the same.
    pub(super) fn is_same(&self, other: &Self) -> std::io::Result<bool> {
        Ok(self.facades == other.facades && self.files(|_| true)? == other.files(|_| true)?)
    }

    /// Why a JVM that runs `other` can't go on with this:
    /// it replaces the module's own classes, and nothing they use.
    pub(super) fn needs_restart(&self, other: &Self) -> std::io::Result<Option<String>> {
        if self.compose != other.compose {
            return Ok(Some(format!(
                "Compose is now {}, and gallery runs {}",
                self.compose, other.compose
            )));
        }
        if self.libraries != other.libraries {
            return Ok(Some("The module's libraries changed".to_owned()));
        }
        if self.files(is_gallerys)? != other.files(is_gallerys)? {
            return Ok(Some("Gallery's own Kotlin side changed".to_owned()));
        }
        if self.resources != other.resources {
            return Ok(Some("The module's resources changed".to_owned()));
        }
        Ok(None)
    }

    /// Every file the build made that is `among` those asked for,
    /// by its path in the directory of the classpath it is in.
    ///
    /// Not by which directory that is: a module's first
    /// resource adds one, and moves those after it.
    fn files(&self, among: impl Fn(&Path) -> bool) -> std::io::Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut files = Vec::new();
        for made in self.made() {
            for entry in walkdir::WalkDir::new(made)
                .follow_links(true)
                .sort_by_file_name()
            {
                let entry = entry?;
                let within = entry.path().strip_prefix(made).expect("a path below it");
                if entry.file_type().is_file() && among(within) {
                    files.push((within.to_owned(), fs::read(entry.path())?));
                }
            }
        }
        Ok(files)
    }
}

/// Whether the class file is one that `Module.kt` never loads anew.
fn is_gallerys(file: &Path) -> bool {
    ["gallery/host", "gallery/wire", "gallery/Embed.class"]
        .iter()
        .any(|kept| file.starts_with(kept))
}

/// Why there is no new build.
#[derive(Debug)]
pub(super) struct Failed {
    pub(super) why: String,
    /// Gradle's own output, if it ran.
    pub(super) said: String,
}

impl Failed {
    /// All there is to tell of it.
    pub(super) fn told(&self) -> String {
        let Self { why, said } = self;
        format!("{said}\n\n{why}").trim_start().to_owned()
    }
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

/// Build the module, leaving the report in `dir`,
/// for `take` to copy what it needs of it:
/// another gallery's build may write over it from then on.
///
/// nextest gives every test a process of its own,
/// so there the first builds it for its whole run.
/// One for a `watcher` is always anew,
/// and ends early when that is stopped.
/// If the run is `hot`, there may be more of those.
///
/// # Errors
/// When Gradle can't be run or fails;
/// what it said is on stderr by then.
pub(super) fn build<T>(
    kotlin: &Kotlin,
    jdk: &Utf8Path,
    gradle: &Utf8Path,
    dir: &Utf8Path,
    hot: bool,
    watcher: Option<&HotWatcher>,
    take: impl FnOnce(Built) -> T,
) -> Result<T, Failed> {
    fs::create_dir_all(dir).map_err(|e| format!("create `{dir}`: {e}"))?;
    let lock = dir.join("lock");
    let held = fs::File::create(&lock).and_then(|file| {
        // Another gallery's build can hold it for minutes,
        // which a window that closes doesn't wait out.
        while let Some(watcher) = watcher {
            match file.try_lock() {
                Err(TryLockError::WouldBlock) if watcher.going() => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => return Err(ErrorKind::Interrupted.into()),
                Err(TryLockError::Error(e)) => return Err(e),
                Ok(()) => return Ok(file),
            }
        }
        file.lock().map(|()| file)
    });
    let _held = held.map_err(|e| format!("lock `{lock}`: {e}"))?;

    let report = dir.join(REPORT);
    // The run it was last built in, and how it failed if it did.
    let last = dir.join("run");
    let kept = fs::read_to_string(&last).unwrap_or_default();
    let (built_in, failure) = kept.split_once('\n').unwrap_or_default();
    let run = std::env::var("NEXTEST_RUN_ID").unwrap_or_default();
    if watcher.is_some() || run.is_empty() || run != built_in {
        let ran = run_gradle(kotlin, jdk, gradle, &report, hot, watcher);
        let failure = ran.as_ref().err().map_or("", |failed| &failed.why);
        fs::write(&last, format!("{run}\n{failure}"))
            .map_err(|e| format!("write `{last}`: {e}"))?;
        ran?;
    } else if !failure.is_empty() {
        return Err(format!("{failure}, in the first test to need it").into());
    }
    Ok(take(last_built(dir)?))
}

/// Copy what `built` is made of to `dir`,
/// over any build kept there before.
///
/// The original won't do: the next build, if it fails
/// half way, leaves some of its modules new and some old.
pub(super) fn keep(built: &Built, dir: &Utf8Path) {
    if let Err(e) = copied(built, dir) {
        anstream::eprintln!("gallery: could not keep a copy of the Kotlin build: {e}");
    }
}

/// As [`keep`]; `built` as it is there.
pub(super) fn copied(built: &Built, dir: &Utf8Path) -> std::io::Result<Built> {
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    let mut kept = built.clone();
    kept.own.clear();
    for (at, path) in kept.classpath.iter_mut().enumerate() {
        if built.own.contains(path) {
            // Two modules can each have a `main`.
            let to = dir.join(at.to_string());
            fs::create_dir_all(&to)?;
            let to = to.join(path.file_name().unwrap_or("classes"));
            copy(path, &to)?;
            path.clone_from(&to);
            kept.own.push(to);
        }
    }
    fs::create_dir_all(dir)?;
    // Last, as it is what makes a build of the rest.
    fs::write(dir.join(REPORT), serde_json::to_vec(&kept)?)?;
    Ok(kept)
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
    let mut built: Built = serde_json::from_str(&text).map_err(|e| format!("`{report}`: {e}"))?;
    let others = built
        .classpath
        .iter()
        .filter(|path| !built.own.contains(path));
    built.libraries = others.map(|path| Library::at(path)).collect();
    Ok(built)
}

/// How many milliseconds Gradle's daemon waits for another build.
const IDLE_TIME: &str = "org.gradle.daemon.idletimeout";

/// Whether Gradle finds an [`IDLE_TIME`] for `project`
/// in a `gradle.properties` or the environment,
/// which an argument would override.
pub(super) fn sets_idle_time(
    project: &Utf8Path,
    variable: impl Fn(&str) -> Option<String>,
) -> bool {
    let option = format!("-D{IDLE_TIME}=");
    let mut options = ["GRADLE_OPTS", "JAVA_OPTS"]
        .into_iter()
        .filter_map(&variable);
    if options.any(|options| options.contains(&option)) {
        return true;
    }
    let of_user = variable("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".gradle")));
    [Some(project.into()), of_user]
        .into_iter()
        .flatten()
        .filter_map(|dir| fs::read_to_string(dir.join("gradle.properties")).ok())
        .any(|properties| {
            let mut lines = properties.lines();
            lines.any(|line| line.trim_start().starts_with(IDLE_TIME))
        })
}

fn run_gradle(
    kotlin: &Kotlin,
    jdk: &Utf8Path,
    gradle: &Utf8Path,
    report: &Utf8Path,
    hot: bool,
    watcher: Option<&HotWatcher>,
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
    if !hot && !sets_idle_time(project, |name| std::env::var(name).ok()) {
        // Ten minutes: Gradle's own three hours
        // hold over a gigabyte after a single test run.
        command.arg(format!("-D{IDLE_TIME}=600000"));
    }
    // On stderr, as stdout is for the paths a headless run writes.
    let listen = || crate::watch::forward_output(said, SAID_LINES);
    // Either way the command is dropped before it is listened to,
    // as it holds the pipe's other end open.
    let (said, succeeded) = if let Some(watcher) = watcher {
        watcher.start(command).map_err(failed)?;
        (listen(), watcher.finish())
    } else {
        let mut running = command.spawn().map_err(failed)?;
        drop(command);
        (listen(), running.wait().map_err(failed)?.success())
    };
    if succeeded {
        return Ok(());
    }
    let why = format!("Gradle failed to build `{module}` of `{project}`; what it said is above");
    Err(Failed { why, said })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_time_is_found_wherever_gradle_takes_one_from() {
        let scratch = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(scratch.path()).unwrap();
        let (project, home) = (root.join("project"), root.join("home"));
        let found = |in_project: &str, in_home: &str, options: (&str, &str)| {
            for (dir, properties) in [(&project, in_project), (&home, in_home)] {
                fs::create_dir_all(dir).unwrap();
                fs::write(dir.join("gradle.properties"), properties).unwrap();
            }
            sets_idle_time(&project, |name| match name {
                "GRADLE_USER_HOME" => Some(home.to_string()),
                name => (name == options.0).then(|| options.1.to_owned()),
            })
        };
        let none = ("", "");
        let set = "org.gradle.daemon.idletimeout = 5000";
        let option = "-Xmx64m -Dorg.gradle.daemon.idletimeout=5000";
        assert!(!found("", "", none));
        assert!(!found("# org.gradle.daemon.idletimeout=5000", "", none));
        assert!(!found("", "", ("GRADLE_OPTS", "-Xmx64m")));
        assert!(found(set, "", none), "the project's");
        assert!(found("", set, none), "the user's");
        assert!(found("", "", ("GRADLE_OPTS", option)));
        assert!(found("", "", ("JAVA_OPTS", option)));
    }
}
