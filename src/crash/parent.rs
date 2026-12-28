//! The process that opens the window, and opens it again after a crash.
//! It draws nothing and loads none of the catalog, so it outlives both.

use std::{
    fs,
    io::Error,
    path::{Path, PathBuf},
    process::{ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, PoisonError},
};

use camino::Utf8PathBuf;

use super::{
    Crash, JVM, LEAVING, Leaving, RESUME, RUNNING, Resume, SAID, STARTING, STUCK, Said, TOLD, Told,
    Up, jvm::Report, read, write,
};

/// The flag that makes a process the window
/// of a parent sharing the directory it names.
pub(crate) const WINDOW_OF: &str = "window-of";

/// Run the catalog of `package` in a window
/// of its own process, until that is closed.
///
/// `None` when there can be no such process,
/// and the window has to open in this one.
pub(crate) fn run(package: &str) -> Option<eframe::Result> {
    let this = |e: Error| {
        anstream::eprintln!("gallery: a crash will end this run, as it has no parent process: {e}");
    };
    let window = std::env::current_exe().map_err(this).ok()?;
    let dir = tempfile::Builder::new().prefix("gallery-").tempdir();
    let dir = dir.map_err(this).ok()?;
    let parent = Parent::new(dir.path(), logs(package));

    let input = parent.input.clone();
    let handled = ctrlc::set_handler(move || input.close());
    if let Err(error) = handled {
        eprintln!("gallery: could not install the SIGINT/SIGTERM/SIGHUP handler: {error}");
    }
    let mut opened = false;
    let status = parent.keep(|| {
        let mut command = Command::new(&window);
        command.args(std::env::args_os().skip(1));
        command.arg(format!("--{WINDOW_OF}")).arg(dir.path());
        let child = command.stdin(Stdio::piped()).spawn();
        opened |= child.is_ok();
        child
    });
    let status = match status {
        Ok(status) => status,
        Err(e) if !opened => {
            this(e);
            return None;
        }
        Err(e) => {
            anstream::eprintln!("gallery: could not open the window again: {e}");
            // `exit` drops nothing.
            drop(dir);
            std::process::exit(1)
        }
    };
    if status.success() {
        return Some(Ok(()));
    }
    drop(dir);
    std::process::exit(code(status))
}

/// Where the JVM's reports of a catalog
/// are kept, one for each scene.
fn logs(package: &str) -> Option<PathBuf> {
    let readers = eframe::storage_dir("gallery-readers")?;
    let package = sanitize_filename::sanitize(package);
    Some(readers.join("crashes").join(package))
}

/// The window's stdin, which it closes at the end of.
#[derive(Clone, Default)]
struct Input(Arc<Mutex<Pipe>>);

#[derive(Default)]
struct Pipe {
    open: Option<ChildStdin>,
    /// Whether the run is over,
    /// whatever becomes of the window.
    over: bool,
}

impl Input {
    fn of(&self, window: Option<ChildStdin>) {
        let mut pipe = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // One asked to close as it was being opened closes at once.
        pipe.open = window.filter(|_| !pipe.over);
    }

    fn close(&self) {
        let mut pipe = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *pipe = Pipe {
            open: None,
            over: true,
        };
    }

    fn is_over(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).over
    }
}

pub(super) struct Parent<'a> {
    dir: &'a Path,
    logs: Option<PathBuf>,
    input: Input,
}

impl<'a> Parent<'a> {
    pub(super) fn new(dir: &'a Path, logs: Option<PathBuf>) -> Self {
        Self {
            dir,
            logs,
            input: Input::default(),
        }
    }

    #[cfg(all(test, unix))]
    pub(super) fn close(&self) {
        self.input.close();
    }

    /// Open a window, and another for as long
    /// as one crashes: how the last one ended.
    ///
    /// # Errors
    /// When one can't be opened.
    pub(super) fn keep(
        &self,
        mut open: impl FnMut() -> Result<std::process::Child, Error>,
    ) -> Result<ExitStatus, Error> {
        let mut resume = Resume::default();
        loop {
            for last in [TOLD, LEAVING, SAID, STARTING, RUNNING, JVM] {
                _ = fs::remove_file(self.dir.join(last));
            }
            write(self.dir, RESUME, &resume);
            let mut window = open()?;
            self.input.of(window.stdin.take());
            let status = window.wait()?;
            match self.next(status, resume) {
                Some(next) => resume = next,
                None => return Ok(status),
            }
        }
    }

    /// What to open the next window with,
    /// or `None` when there is to be none.
    ///
    /// `last` is what the one that ended was opened with.
    fn next(&self, status: ExitStatus, last: Resume) -> Option<Resume> {
        if self.input.is_over() {
            return None;
        }
        let leaving = read(self.dir, LEAVING);
        if leaving == Some(Leaving::Closed) {
            return None;
        }
        let mut next = last;
        // One with no scenes has nothing to tell.
        let told = read::<Told>(self.dir, TOLD);
        if let Some(told) = &told {
            let held = |crash: &Crash| told.held.contains(&crash.up.scene);
            next.crashes.retain(held);
            next.up = Some(told.up.clone());
        }
        if leaving == Some(Leaving::Restart) {
            return Some(next);
        }
        let told = told.unwrap_or_default();
        let known = self.is_told_why(status) || told.drew && self.overflowed(status);
        let starting = self.left(STARTING) && !known;
        let in_background = starting && !next.kotlin_waits;
        next.kotlin_waits |= in_background;
        // A JVM that can't start exits.
        //
        // Any other end can also be the scene's,
        // drawn while Kotlin was starting.
        let refused =
            status.code().is_some() && !self.left(RUNNING) && self.jvm().1.signal.is_none();
        if in_background && (refused || !told.drew) {
            let crash = self.crash(status, Up::default());
            anstream::eprintln!(
                "gallery: as Kotlin started in the background, the window {}; \
                 opening it again, to start Kotlin with the first composable",
                crash.how
            );
            say_where(crash.log);
            return Some(next);
        }
        let mut crash = self.crash(status, told.up);
        if starting {
            let kotlin = if in_background {
                "Kotlin was starting in the background, and may be what crashed"
            } else {
                "Kotlin could not start; what the JVM said is in the terminal"
            };
            let why = [Some(kotlin.to_owned()), crash.why];
            crash.why = Some(why.into_iter().flatten().collect::<Vec<_>>().join("\n"));
        }
        let how = &crash.how;
        if !told.drew {
            // A config it can't read or scenes that don't
            // build are told by the window itself.
            if !matches!(status.code(), Some(0 | 1 | 101)) {
                anstream::eprintln!("gallery: before it drew a scene, the window {how}");
            }
            say_where(crash.log);
            return None;
        }
        let scene = &crash.up.scene;
        anstream::eprintln!(
            "gallery: while it showed `{scene}`, the window {how}; \
             opening it again with that scene held back"
        );
        next.crashes.retain(|held| held.up.scene != *scene);
        next.crashes.push(crash);
        Some(next)
    }

    /// Whether the window has left `word`.
    fn left(&self, word: &str) -> bool {
        self.dir.join(word).exists()
    }

    /// Whether a panic ended the window, also one
    /// that can't unwind, or a composable that was stuck.
    fn is_told_why(&self, status: ExitStatus) -> bool {
        let aborts = aborted(status) && self.left(SAID) && !self.left(JVM);
        aborts || matches!(status.code(), Some(101 | STUCK))
    }

    /// Whether a stack probably overflowed.
    /// A running JVM has taken the signal over from Rust,
    /// which would say so, and reports every crash but this.
    fn overflowed(&self, status: ExitStatus) -> bool {
        faulted(status) && self.left(RUNNING) && !self.left(JVM)
    }

    /// The JVM's report, whole and as read.
    fn jvm(&self) -> (Option<String>, Report) {
        let text = fs::read(self.dir.join(JVM)).ok();
        let text = text.map(|text| String::from_utf8_lossy(&text).into_owned());
        let report = text.as_deref().map(Report::read).unwrap_or_default();
        (text, report)
    }

    fn crash(&self, status: ExitStatus, up: Up) -> Crash {
        let (text, jvm) = self.jvm();
        // A panic something else caught leaves word too,
        // and says nothing of a later crash.
        let said = read::<Said>(self.dir, SAID).filter(|_| ended_itself(status));
        let how = match (&jvm.signal, status.code()) {
            (Some(signal), _) => format!("ended with {signal}"),
            (None, Some(STUCK)) => "was ended, as a composable was stuck".to_owned(),
            (None, Some(101)) if said.is_some() => "panicked".to_owned(),
            (None, Some(code)) => {
                format!("ended with exit code {code}, without having been closed")
            }
            // `signal: 11 (SIGSEGV) (core dumped)`
            (None, None) => format!("ended with {}", status.to_string().replacen(": ", " ", 1)),
        };
        let calls = (!jvm.calls.is_empty()).then(|| jvm.calls.join("\n"));
        let (why, stack) = match said {
            Some(said) if jvm.frame.is_none() => (Some(said.why), said.stack),
            _ if self.overflowed(status) => {
                let why = "probably a stack overflow, as the JVM reports other crashes";
                (Some(why.to_owned()), None)
            }
            _ => (jvm.frame, calls),
        };
        Crash {
            log: text.and_then(|text| self.kept(&up.scene, &text)),
            up,
            how,
            why,
            stack,
        }
    }

    /// The JVM's report for `scene`, put where it outlasts this run.
    /// It is a `.txt`, for whatever opens a link to it to show it.
    fn kept(&self, scene: &str, text: &str) -> Option<Utf8PathBuf> {
        let logs = self.logs.as_ref()?;
        let name = if scene.is_empty() { "start" } else { scene };
        let name = sanitize_filename::sanitize(name.replace("::", "."));
        let path = logs.join(format!("{name}.txt"));
        let kept = fs::create_dir_all(logs).and_then(|()| fs::write(&path, text));
        match kept {
            Ok(()) => Utf8PathBuf::from_path_buf(path).ok(),
            Err(e) => {
                eprintln!("gallery: keep the JVM's report: {e}");
                None
            }
        }
    }
}

fn say_where(log: Option<Utf8PathBuf>) {
    if let Some(log) = log {
        anstream::eprintln!("gallery: the JVM's report is `{log}`");
    }
}

/// Whether a process ended by its own doing: a panic,
/// an abort, or [`STUCK`].
fn ended_itself(status: ExitStatus) -> bool {
    aborted(status) || matches!(status.code(), Some(101 | STUCK))
}

fn aborted(status: ExitStatus) -> bool {
    /// The same on every system that has it.
    const SIGABRT: i32 = 6;
    signal(status) == Some(SIGABRT)
}

/// Whether a process touched memory it doesn't have.
fn faulted(status: ExitStatus) -> bool {
    const SIGSEGV: i32 = 11;
    const SIGBUS: i32 = if cfg!(target_vendor = "apple") { 10 } else { 7 };
    matches!(signal(status), Some(SIGSEGV | SIGBUS))
}

/// The exit code to pass on, a shell's for a signal.
fn code(status: ExitStatus) -> i32 {
    let signalled = signal(status).map(|signal| 128 + signal);
    signalled.or(status.code()).unwrap_or(1)
}

fn signal(status: ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    let signal = None;
    signal
}
