//! Scenes read from a dylib the launcher builds, and — under `--hot` — rebuilds and swaps live.
//!
//! The opening is gallery's own for one reason: a library a scene has drawn from can never be
//! closed. See [`HotDylib`].

use std::{
    fs, io,
    mem::ManuallyDrop,
    time::{Duration, Instant, SystemTime},
};

use camino::{Utf8Path, Utf8PathBuf};
use libloading::Library;
use tempfile::{Builder, NamedTempFile};

use crate::{GlobalEntry, Manifest, SceneRevision, SceneSource, watch::HotStatus};

/// What the platform calls a dynamic library.
#[cfg(target_os = "windows")]
const PREFIX: &str = "";
#[cfg(not(target_os = "windows"))]
const PREFIX: &str = "lib";
#[cfg(target_os = "windows")]
const EXTENSION: &str = "dll";
#[cfg(target_os = "macos")]
const EXTENSION: &str = "dylib";
#[cfg(all(unix, not(target_os = "macos")))]
const EXTENSION: &str = "so";

/// How often a watching shell looks for a rebuilt dylib.
const POLL: Duration = Duration::from_millis(200);

/// How often it draws while the cycle is moving,
/// an elapsed count being unreadable at [`POLL`].
const LIVE: Duration = Duration::from_millis(100);

/// How long the dylib has to stand still before it is opened:
/// cargo copies the artifact into place where it cannot
/// hard-link it, and a copy is not atomic.
const SETTLE: Duration = Duration::from_millis(200);

/// What the dylib of the library `lib_name` is called.
pub(crate) fn dylib_file(lib_name: &str) -> String {
    format!("{PREFIX}{lib_name}.{EXTENSION}")
}

/// The directory cargo builds the running executable's
/// profile into, where the scenes dylib lands.
///
/// # Errors
/// If the executable path can't be read, has no parent, or is not UTF-8.
pub(crate) fn profile_dir() -> Result<camino::Utf8PathBuf, Box<dyn std::error::Error>> {
    let exe = camino::Utf8PathBuf::from_path_buf(std::env::current_exe()?)
        .map_err(|_| "executable path is not UTF-8")?;
    let dir = exe
        .parent()
        .ok_or("current executable has no parent directory")?;
    Ok(profile_above(dir).to_owned())
}

/// The profile directory over `dir`, where cargo put an executable.
///
/// A binary sits in the profile directory itself, and a test binary below it:
/// in `deps/` before Cargo 1.100, in `build/<package>/<hash>/out/` from 1.100.
/// Cargo calls its build directory's layout unstable, and a running test is told nothing else.
fn profile_above(dir: &Utf8Path) -> &Utf8Path {
    let up = |levels| dir.ancestors().nth(levels);
    let named = |levels, name| up(levels).and_then(Utf8Path::file_name) == Some(name);
    let profile = if named(0, "deps") {
        up(1)
    } else if named(0, "out") && named(3, "build") {
        up(4)
    } else {
        None
    };
    profile.unwrap_or(dir)
}

/// A [`SceneSource`] reading scenes from the dylib the launcher
/// builds: it exports `__gallery_manifest() -> Manifest`,
/// and a rebuild is opened over it.
///
/// The dylib directory comes from the running executable,
/// so it follows any `CARGO_TARGET_DIR`.
///
/// Both sides must share one gallery/egui version
/// — a single workspace lock guarantees it.
pub struct HotDylib {
    /// Every library opened, the last being the scenes on screen.
    ///
    /// None is ever closed, hence `ManuallyDrop`.
    ///
    /// A widget's `ui.data_mut(..)` state is a `Box<dyn Any>` whose vtable lives in the library
    /// that boxed it, and egui's `Memory` holds those boxes as long as its `Context` lives.
    /// Closing one a scene had drawn from left them dangling, and the virtual `type_id` call
    /// inside `downcast_ref` then jumped into unmapped memory on the first frame after a swap
    /// — a `Grid` in `SceneCtx::matrix_with` was enough. The destructors did the same on close.
    /// Keeping the mappings costs address space.
    loaded: ManuallyDrop<Vec<Library>>,
    /// Where cargo writes the dylib: the file a rebuild is noticed by.
    dylib: Utf8PathBuf,
    /// The guarded copy backing the current mapping, kept for backtraces.
    copy: Option<NamedTempFile>,
    /// What the dylib looked like when it was opened.
    from: Option<Written>,
    /// A writing noticed but not yet opened.
    seen: Option<Seen>,
    revision: SceneRevision,
    /// The cycle a swap is reported into, `Some` exactly
    /// when something is rebuilding this dylib.
    ///
    /// The launcher puts the one its watcher and window
    /// share here, over the one made below — what a host
    /// driving [`run`](crate::run) itself is left with.
    pub(crate) hot: Option<HotStatus>,
}

/// Enough of a file to notice that it was written again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Written {
    at: SystemTime,
    len: u64,
}

/// A writing, and when it was noticed.
#[derive(Clone, Copy, Debug)]
struct Seen {
    written: Written,
    at: Instant,
}

impl HotDylib {
    /// Load `lib<lib_name>.<dylib-ext>` from the current executable's
    /// directory — the same `<target>/<profile>/` cargo drops both
    /// the host binary and the dylib into.
    ///
    /// `watching` says whether a watcher is rebuilding that dylib (`--hot`).
    /// Only then is there anything to poll for.
    ///
    /// # Errors
    /// If the executable path can't be read,
    /// or the dylib can't be opened from that directory.
    pub fn new(lib_name: &str, watching: bool) -> Result<Self, Box<dyn std::error::Error>> {
        Self::at(profile_dir()?.join(dylib_file(lib_name)), watching)
    }

    /// As [`new`](Self::new), from `dylib`.
    pub(crate) fn at(
        dylib: Utf8PathBuf,
        watching: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut scenes = Self::unopened(dylib, watching);
        // What the launcher just built.
        // Nothing there is not a failure: a run waiting on
        // its first build has an empty manifest until one lands.
        if let Some(written) = written(&scenes.dylib) {
            scenes.open(written)?;
        }
        Ok(scenes)
    }

    /// No scenes until `dylib` is written again, whatever is there now.
    pub(crate) fn unopened(dylib: Utf8PathBuf, watching: bool) -> Self {
        Self {
            loaded: ManuallyDrop::new(Vec::new()),
            from: written(&dylib),
            dylib,
            copy: None,
            seen: None,
            revision: SceneRevision::INITIAL,
            hot: watching.then(HotStatus::new),
        }
    }

    /// Copy the dylib aside and open it,
    /// keeping open whatever it replaces.
    ///
    /// The copy is what gets opened, so the next rebuild writes
    /// the original rather than a file this process has mapped.
    fn open(&mut self, written: Written) -> Result<(), String> {
        let copy = copy_dylib(&self.dylib)?;
        let copy_path = Utf8Path::from_path(copy.path()).ok_or("dylib copy path is not UTF-8")?;
        codesign(copy_path);

        // SAFETY: the file is the scenes dylib gallery built, and opening one runs
        // its initialisers — the `inventory` registrations behind `__gallery_manifest`.
        let library =
            unsafe { Library::new(copy.path()) }.map_err(|e| format!("open `{copy_path}`: {e}"))?;
        // SAFETY: emitted by `scenes_dylib!` from the same gallery version as the manifest.
        let report = unsafe { library.get::<fn(fn(String))>(b"__gallery_report_actions_to\0") };
        if let Ok(report) = report {
            report(crate::actions::host_sink());
        }
        // SAFETY: as above.
        let report =
            unsafe { library.get::<fn(fn(Option<String>))>(b"__gallery_report_panics_to\0") };
        if let Ok(report) = report {
            report(crate::crash::panicked);
        }

        self.loaded.push(library);
        self.from = Some(written);
        self.copy = Some(copy);
        Ok(())
    }

    /// Open a rebuilt dylib once it has stood still,
    /// and say when the one opened was written.
    fn swap_if_rebuilt(&mut self) -> Option<SystemTime> {
        let written = written(&self.dylib)?;
        if self.from == Some(written) {
            return None;
        }
        if !settled(self.seen, written) {
            if self.seen.map(|seen| seen.written) != Some(written) {
                self.seen = Some(Seen {
                    written,
                    at: Instant::now(),
                });
            }
            return None;
        }

        self.seen = None;
        if let Err(e) = self.open(written) {
            let why = format!("The rebuilt scenes can't be loaded: {e}");
            eprintln!("gallery: {why}");
            if let Some(hot) = &self.hot {
                hot.scenes.not_loaded(why);
            }
            // Taken as opened all the same,
            // or every frame would retry it and say so again.
            self.from = Some(written);
            return None;
        }
        self.revision = self.revision.next();
        Some(written.at)
    }
}

/// Copy the dylib to an atomically unique, guarded path beside it.
fn copy_dylib(dylib: &Utf8Path) -> Result<NamedTempFile, String> {
    let dir = dylib
        .parent()
        .ok_or_else(|| format!("dylib `{dylib}` has no parent directory"))?;
    let stem = dylib.file_stem().unwrap_or("scenes");
    let prefix = format!("{stem}-hot-");
    let suffix = format!(".{EXTENSION}");
    let mut copy = Builder::new()
        .prefix(&prefix)
        .suffix(&suffix)
        .tempfile_in(dir)
        .map_err(|e| format!("create a copy beside `{dylib}`: {e}"))?;
    let mut source =
        fs::File::open(dylib).map_err(|e| format!("open `{dylib}` to copy it: {e}"))?;
    io::copy(&mut source, copy.as_file_mut()).map_err(|e| format!("copy `{dylib}`: {e}"))?;
    Ok(copy)
}

/// Whether a dylib that has changed since
/// it was opened has stood still long enough to open.
fn settled(seen: Option<Seen>, written: Written) -> bool {
    seen.is_some_and(|seen| seen.written == written && seen.at.elapsed() >= SETTLE)
}

/// What the file looks like now, or `None` where there is no file to look at.
fn written(path: &Utf8Path) -> Option<Written> {
    let file = fs::metadata(path).ok()?;
    Some(Written {
        at: file.modified().ok()?,
        len: file.len(),
    })
}

/// Sign the copy ad-hoc, which is what lets macOS open a library that has moved
/// (<https://github.com/rksm/hot-lib-reloader-rs/issues/15>).
#[cfg(target_os = "macos")]
fn codesign(copy: &Utf8Path) {
    let signed = std::process::Command::new("codesign")
        .args(["--sign", "-", "--force", copy.as_str()])
        .status();
    if !signed.is_ok_and(|status| status.success()) {
        eprintln!("gallery: `codesign` did not run — macOS will refuse the rebuilt scenes");
    }
}

#[cfg(not(target_os = "macos"))]
fn codesign(_copy: &Utf8Path) {}

impl SceneSource for HotDylib {
    fn before_frame(&mut self, ctx: &egui::Context) {
        // Only hot runs poll; ordinary runs can remain idle.
        let Some(hot) = self.hot.clone() else { return };
        // Swap in a rebuilt dylib, then keep polling
        // so edits show without user input.
        if let Some(written) = self.swap_if_rebuilt() {
            hot.scenes.swapped(written);
        }
        hot.settle();
        // Wake from the UI thread: the watcher must
        // never contend on egui locks with a dylib.
        ctx.request_repaint_after(if hot.is_moving() { LIVE } else { POLL });
    }

    fn manifest(&mut self) -> Manifest {
        let nothing = || Manifest {
            scenes: Vec::new(),
            groups: Vec::new(),
        };
        let Some(library) = self.loaded.last() else {
            return nothing();
        };
        // SAFETY: `__gallery_manifest` is exported by the scenes dylib,
        // built against the same gallery (one workspace lock),
        // so `Manifest`/`SceneEntry` layouts match.
        //
        // Its `&'static str`s point into a library never closed,
        // so they last as long as the run.
        let entry = unsafe { library.get::<fn() -> Manifest>(b"__gallery_manifest\0") };
        match entry {
            Ok(manifest) => manifest(),
            Err(_) => nothing(),
        }
    }

    fn scene_revision(&self) -> SceneRevision {
        self.revision
    }

    fn globals(&mut self) -> Option<GlobalEntry> {
        let library = self.loaded.last()?;
        // SAFETY: emitted by `scenes_dylib!`
        // from the same gallery version as the manifest.
        let entry = unsafe { library.get::<fn() -> Option<GlobalEntry>>(b"__gallery_globals\0") };
        entry.ok().and_then(|globals| globals())
    }

    fn plays(&mut self) -> Vec<crate::PlayEntry> {
        let Some(library) = self.loaded.last() else {
            return Vec::new();
        };
        // SAFETY: emitted by `scenes_dylib!`
        // from the same gallery version as the manifest.
        let entry = unsafe { library.get::<fn() -> Vec<crate::PlayEntry>>(b"__gallery_plays\0") };
        entry.map_or_else(|_| Vec::new(), |plays| plays())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written_at(len: u64) -> Written {
        Written {
            at: SystemTime::UNIX_EPOCH,
            len,
        }
    }

    #[test]
    fn a_test_binary_finds_its_profile_in_either_build_layout() {
        let profile = Utf8Path::new("/work/target/debug");
        for (dir, why) in [
            ("/work/target/debug", "a binary sits in its profile"),
            (
                "/work/target/debug/deps",
                "a test binary before Cargo 1.100",
            ),
            (
                "/work/target/debug/build/app/0123456789abcdef/out",
                "a test binary from Cargo 1.100",
            ),
        ] {
            assert_eq!(profile_above(Utf8Path::new(dir)), profile, "{why}");
        }
        let custom = Utf8Path::new("/work/target/out");
        assert_eq!(
            profile_above(custom),
            custom,
            "a binary built under a profile named `out`"
        );
    }

    #[test]
    fn a_dylib_is_opened_only_once_it_has_stopped_being_written() {
        let written = written_at(100);
        let seen = |written, ago| {
            Some(Seen {
                written,
                at: Instant::now() - ago,
            })
        };

        assert!(
            !settled(None, written),
            "a change noticed this instant has not stood still yet"
        );
        assert!(
            !settled(seen(written, Duration::ZERO), written),
            "nor has one still inside the settling time"
        );
        assert!(
            !settled(seen(written_at(60), SETTLE), written),
            "a file that is still growing starts the wait over"
        );
        assert!(
            settled(seen(written, SETTLE), written),
            "the same file, still, for long enough: cargo has finished writing it"
        );
    }

    /// Two loaders sharing a cargo target must never share a copy path.
    #[test]
    fn each_open_copies_the_dylib_to_a_name_of_its_own() {
        let dir = tempfile::tempdir().expect("a temporary target directory");
        let dylib =
            Utf8PathBuf::from_path_buf(dir.path().join(format!("{PREFIX}app_gallery.{EXTENSION}")))
                .expect("a UTF-8 temporary path");
        let contents = b"a dylib standing in for the test";
        fs::write(&dylib, contents).expect("write the source");

        let first = copy_dylib(&dylib).expect("the first loader's copy");
        let second = copy_dylib(&dylib).expect("the second loader's copy");
        let first_path = first.path().to_owned();
        let second_path = second.path().to_owned();

        assert_ne!(first_path, second_path);
        assert_ne!(first_path, dylib.as_std_path());
        assert_ne!(second_path, dylib.as_std_path());
        assert!(
            first_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with(&format!("{PREFIX}app_gallery-hot-"))
                        && name.ends_with(&format!(".{EXTENSION}"))
                }),
            "{first_path:?}"
        );
        assert_eq!(fs::read(&first_path).expect("read the copy"), contents);

        drop(first);
        drop(second);
        assert!(!first_path.exists(), "the first copy was cleaned up");
        assert!(!second_path.exists(), "the second copy was cleaned up");
    }

    #[test]
    fn a_dylib_that_does_not_open_leaves_no_copy_and_can_be_gone_without() {
        let dir = tempfile::tempdir().expect("a temporary target directory");
        let dylib =
            Utf8PathBuf::from_path_buf(dir.path().join(format!("{PREFIX}not_a_dylib.{EXTENSION}")))
                .expect("a UTF-8 temporary path");
        fs::write(&dylib, b"not a dynamic library").expect("write the source");

        assert!(HotDylib::at(dylib.clone(), true).is_err());
        let mut source = HotDylib::unopened(dylib, true);
        assert!(source.manifest().scenes.is_empty());
        assert_eq!(source.swap_if_rebuilt(), None);
        assert!(source.seen.is_none(), "it isn't tried again");

        fs::write(&source.dylib, b"nor is this one").expect("write it again");
        source.seen = written(&source.dylib).map(|written| Seen {
            written,
            at: Instant::now() - SETTLE,
        });
        assert_eq!(source.swap_if_rebuilt(), None);
        let failures = source.hot.as_ref().expect("a cycle").failures();
        assert_eq!(failures.len(), 1, "the window says so");
        let paths: Vec<_> = fs::read_dir(dir.path())
            .expect("read the target directory")
            .map(|entry| entry.expect("read a target entry").path())
            .collect();
        assert_eq!(paths, [source.dylib.as_std_path()]);
    }
}
