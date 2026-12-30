//! The window in a process of its own,
//! and a parent that opens it again when it crashes.
//!
//! The two share a directory. The window writes there what is up
//! before a scene draws, so that after a crash nothing is needed
//! of a process that can't be trusted any more.

mod jvm;
pub(crate) mod parent;
#[cfg(test)]
mod tests;
pub(crate) mod view;

use std::{
    collections::HashMap,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    thread::ThreadId,
};

use camino::Utf8PathBuf;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    KnobState,
    render::{KnobOverride, restore},
};

/// The scene that is up, and what it is drawn with.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Up {
    /// Its key.
    pub(crate) scene: String,
    pub(crate) knobs: Vec<KnobOverride>,
    pub(crate) globals: Vec<KnobOverride>,
    /// The play running on it.
    pub(crate) play: Option<String>,
}

/// What the window tells its parent.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
struct Told {
    /// Whether it has drawn any scene.
    drew: bool,
    up: Up,
    /// The scenes it still holds back.
    held: Vec<String>,
}

/// Why a window ends that didn't crash.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Leaving {
    Closed,
    /// To be opened again as it is.
    Restart,
}

/// What a window says of its own end, where it can.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct Said {
    why: String,
    stack: Option<String>,
}

/// What the parent opens a window with.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
struct Resume {
    up: Option<Up>,
    crashes: Vec<Crash>,
    /// Whether Kotlin is to start with the first composable,
    /// as a window ended while it started in the background.
    kotlin_waits: bool,
}

/// What a window was last opened from, for the next to open from
/// where the catalog doesn't build any more.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) struct LastBuild {
    /// The catalog's `gallery.toml`, canonicalised.
    pub(crate) config: Utf8PathBuf,
    /// What it read then.
    pub(crate) text: String,
    pub(crate) dylib: Utf8PathBuf,
    /// The local packages it was built from, under `--hot`:
    /// a broken manifest names none.
    pub(crate) packages: Vec<Utf8PathBuf>,
}

/// A crash, and the scene held back for it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Crash {
    pub(crate) up: Up,
    /// What the window did, as in "ended with signal 11 (SIGSEGV)".
    pub(crate) how: String,
    /// What is known of the cause, such as a panic's message
    /// or the native frame it crashed in.
    pub(crate) why: Option<String>,
    pub(crate) stack: Option<String>,
    /// The JVM's whole report.
    pub(crate) log: Option<Utf8PathBuf>,
}

const RESUME: &str = "resume.json";
const LAST_BUILD: &str = "last-build.json";
const TOLD: &str = "window.json";
const LEAVING: &str = "leaving.json";
const SAID: &str = "said.json";
/// There while Kotlin starts.
const STARTING: &str = "starting.json";
/// There once a JVM runs.
const RUNNING: &str = "running.json";
const JVM: &str = "jvm.log";

/// The exit code of a window with a composable
/// that could not be stopped, as `timeout` has it.
pub(crate) const STUCK: i32 = 124;

/// The directory shared with the parent, in a window that has one.
static SHARED: OnceLock<PathBuf> = OnceLock::new();

/// The thread the window draws on.
static WINDOW: OnceLock<ThreadId> = OnceLock::new();

/// The last panics that aren't known to be caught, each with its thread.
static PANICS: Mutex<Vec<(ThreadId, String)>> = Mutex::new(Vec::new());

/// Set in a scenes dylib's copy of gallery to the host's [`panicked`].
static HOST: OnceLock<fn(Option<String>)> = OnceLock::new();

/// Have this process share `dir` with a parent.
/// The calling thread is the one its window draws on.
pub(crate) fn share(dir: &Path) {
    _ = SHARED.set(dir.to_owned());
    _ = WINDOW.set(std::thread::current().id());
}

/// Tell this copy's panics to `host`, which has the parent.
#[doc(hidden)]
pub fn report_panics_to(host: fn(Option<String>)) {
    _ = HOST.set(host);
}

/// Leave word of a panic, for the parent
/// if it turns out to end the window.
///
/// `None` takes back this thread's, which were caught:
/// one of another thread can be ending the window meanwhile.
/// The window's own thread takes back all, as what it caught
/// can come from a thread that a scene has joined.
pub(crate) fn panicked(why: Option<String>) {
    /// A scene's own, one in a `Drop` as that unwinds,
    /// and `std`'s to say that this can't go on.
    const MOST: usize = 3;
    if let Some(host) = HOST.get() {
        return host(why);
    }
    let Some(dir) = SHARED.get() else { return };
    let thread = std::thread::current().id();
    if why.is_none() && WINDOW.get() == Some(&thread) {
        return outlived(dir);
    }
    let mut panics = PANICS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(why) = why {
        if panics.len() == MOST {
            panics.remove(0);
        }
        panics.push((thread, why));
    } else {
        let before = panics.len();
        panics.retain(|(of, _)| *of != thread);
        if panics.len() == before {
            return;
        }
    }
    if panics.is_empty() {
        _ = std::fs::remove_file(dir.join(SAID));
    } else {
        let whys: Vec<_> = panics.iter().map(|(_, why)| why.as_str()).collect();
        say(whys.join("\n"), None);
    }
}

pub(crate) fn say(why: String, stack: Option<String>) {
    if let Some(dir) = SHARED.get() {
        write(dir, SAID, &Said { why, stack });
    }
}

/// Take back the word of any panic: the window outlived it,
/// and what ends it later is something else.
fn outlived(dir: &Path) {
    let mut panics = PANICS.lock().unwrap_or_else(PoisonError::into_inner);
    if !panics.is_empty() {
        panics.clear();
        _ = std::fs::remove_file(dir.join(SAID));
    }
}

/// Leave word that the window ends on purpose; the first reason stands.
pub(crate) fn leave(leaving: Leaving) {
    if let Some(dir) = SHARED.get()
        && !dir.join(LEAVING).exists()
    {
        write(dir, LEAVING, &leaving);
    }
}

/// Where the JVM is to write its report of a crash,
/// in a window with a parent to read it.
#[cfg(feature = "kotlin")]
pub(crate) fn jvm_report() -> Option<PathBuf> {
    SHARED.get().map(|dir| dir.join(JVM))
}

/// Leave word that a JVM runs, which reports crashes from now on.
#[cfg(feature = "kotlin")]
pub(crate) fn jvm_runs() {
    if let Some(dir) = SHARED.get() {
        write(dir, RUNNING, &());
    }
}

/// Word for the parent that Kotlin is starting, until it is dropped:
/// a JVM that can't start may end the process itself.
#[cfg(feature = "kotlin")]
pub(crate) struct Starting(PathBuf);

#[cfg(feature = "kotlin")]
impl Starting {
    /// `None` without a parent, or where word is left already.
    pub(crate) fn tell() -> Option<Self> {
        Self::tell_in(SHARED.get()?)
    }

    fn tell_in(dir: &Path) -> Option<Self> {
        let word = dir.join(STARTING);
        if word.exists() {
            return None;
        }
        write(dir, STARTING, &());
        Some(Self(word))
    }
}

#[cfg(feature = "kotlin")]
impl Drop for Starting {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.0);
    }
}

/// Whole or not at all, as a crash can come at any time.
fn write<T: Serialize>(dir: &Path, name: &str, message: &T) {
    let written = tempfile::NamedTempFile::new_in(dir).and_then(|mut file| {
        serde_json::to_writer(&mut file, message)?;
        file.flush()?;
        file.persist(dir.join(name))?;
        Ok(())
    });
    if let Err(e) = written {
        eprintln!("gallery: `{name}` for a crash report: {e}");
    }
}

fn read<T: DeserializeOwned>(dir: &Path, name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(dir.join(name)).ok()?).ok()
}

/// The window's side of it.
pub(crate) struct Child {
    dir: PathBuf,
    /// What its parent opens another window with.
    executable: Option<PathBuf>,
    told: Told,
    crashes: Vec<Crash>,
    /// Each scene's knobs from the window before,
    /// until the scene has declared them.
    knobs: HashMap<String, Vec<KnobOverride>>,
    globals: Vec<KnobOverride>,
}

impl Child {
    /// This process is the window whose parent shares `dir`.
    pub(crate) fn start(dir: &Path) -> Self {
        share(dir);
        crate::play::hook_panics();
        std::thread::spawn(|| {
            // Nothing is ever written to it. It ends
            // when the parent has the window close, or dies.
            _ = std::io::stdin().read_to_end(&mut Vec::new());
            crate::interrupt();
        });
        Self::resume(dir)
    }

    fn resume(dir: &Path) -> Self {
        let Resume { up, crashes, .. } = read(dir, RESUME).unwrap_or_default();
        let up = up.unwrap_or_default();
        let crashed = crashes.iter().map(|crash| &crash.up);
        let knobs = crashed.chain([&up]);
        let knobs = knobs.map(|up| (up.scene.clone(), up.knobs.clone()));
        Self {
            dir: dir.to_owned(),
            executable: std::env::current_exe().ok(),
            knobs: knobs.collect(),
            globals: up.globals.clone(),
            crashes,
            told: Told {
                up,
                ..Told::default()
            },
        }
    }

    /// Whether the window can be closed for another to open:
    /// `cargo clean` deletes gallery's executable.
    pub(crate) fn can_restart(&self) -> bool {
        self.executable.as_ref().is_some_and(|file| file.is_file())
    }

    /// What the window before was opened from, if there was one.
    pub(crate) fn last_build(&self) -> Option<LastBuild> {
        read(&self.dir, LAST_BUILD)
    }

    pub(crate) fn opened_from(&self, build: &LastBuild) {
        write(&self.dir, LAST_BUILD, build);
    }

    /// The scene to open on, if this isn't the first window.
    pub(crate) fn scene(&self) -> Option<String> {
        Some(self.told.up.scene.clone()).filter(|scene| !scene.is_empty())
    }

    /// `start` Kotlin on a thread, unless a window before ended during that.
    #[cfg(feature = "kotlin")]
    pub(crate) fn start_kotlin(
        &self,
        start: impl FnOnce() + Send + 'static,
    ) -> Option<std::thread::JoinHandle<()>> {
        if read::<Resume>(&self.dir, RESUME)?.kotlin_waits {
            return None;
        }
        let starting = Starting::tell_in(&self.dir);
        Some(std::thread::spawn(move || {
            let _starting = starting;
            start();
        }))
    }

    /// The crash the scene `key` is held back for.
    pub(crate) fn held(&self, key: &str) -> Option<&Crash> {
        self.crashes.iter().find(|crash| crash.up.scene == key)
    }

    /// Let the scene `key` draw again.
    pub(crate) fn release(&mut self, key: &str, run: view::Run) {
        self.crashes.retain(|crash| crash.up.scene != key);
        if run == view::Run::WithDefaults {
            self.forget(key);
        }
    }

    /// The scene `key` starts over, from its own defaults.
    pub(crate) fn forget(&mut self, key: &str) {
        self.knobs.remove(key);
    }

    /// Give the scene `key` the knobs it had,
    /// and say whether that changed any.
    pub(crate) fn restore(&mut self, key: &str, knobs: &mut [KnobState]) -> bool {
        let kept = self.knobs.get_mut(key);
        kept.is_some_and(|kept| restore(knobs, kept))
    }

    pub(crate) fn restore_globals(&mut self, globals: &mut [KnobState]) {
        restore(globals, &mut self.globals);
    }

    /// Tell the parent what is up, before it `draws`.
    pub(crate) fn tell(
        &mut self,
        key: &str,
        knobs: &[KnobState],
        globals: &[KnobState],
        play: Option<&str>,
        draws: bool,
    ) {
        outlived(&self.dir);
        let with = |controls: &[KnobState], waiting: &[KnobOverride]| {
            let waits = |of: &KnobOverride| waiting.iter().any(|over| over.key == of.key);
            let set = controls.iter().filter_map(KnobOverride::of);
            let mut all: Vec<_> = set.filter(|set| !waits(set)).collect();
            all.extend_from_slice(waiting);
            all
        };
        let waiting = self.knobs.get(key).map_or(&[][..], Vec::as_slice);
        let held = self.crashes.iter().map(|crash| crash.up.scene.clone());
        let told = Told {
            drew: self.told.drew || draws,
            up: Up {
                scene: key.to_owned(),
                knobs: with(knobs, waiting),
                globals: with(globals, &self.globals),
                play: play.map(str::to_owned),
            },
            held: held.collect(),
        };
        if told != self.told {
            write(&self.dir, TOLD, &told);
            self.told = told;
        }
    }
}
