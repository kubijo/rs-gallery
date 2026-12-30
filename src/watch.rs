//! `--hot`: rebuilding what a catalog draws as its sources change,
//! and saying where that has got to.
//!
//! Gallery watches and builds for itself: a build it started
//! is one it can read as it happens, through `--message-format=json`.
//!
//! `cargo watch` kept the cycle to itself and the terminal.

use std::{
    collections::VecDeque,
    io::{self, BufRead as _, BufReader, Read},
    process::{ChildStderr, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use camino::{Utf8Path, Utf8PathBuf};
use gallery_build::canonical;
use notify::{EventKind, RecursiveMode, event::ModifyKind};
use process_wrap::std::{ChildWrapper, CommandWrap};

use crate::theme::status;

/// Where the rebuild cycle has got to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HotPhase {
    /// Nothing in flight.
    Watching,
    /// An edit landed; the quiet before a build has not run down.
    Changed,
    /// Cargo or Gradle is building;
    /// the chip counts from `since`.
    Building { since: Instant },
    /// The build came out; what it made is not loaded yet.
    Swapping { since: Instant },
    /// What is on screen is the edit's.
    /// `took` is zero where nothing was waiting for it.
    Reloaded { at: Instant, took: Duration },
    /// The build failed, and everything it said.
    Failed(Arc<BuildFailure>),
    /// Edits can't be watched for, and why.
    Stopped { why: String },
}

/// Why what is on disk is not on screen:
/// everything a failed build said,
/// and how many errors that came to.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct BuildFailure {
    pub(crate) kind: FailureKind,
    /// Every message cargo rendered, escapes stripped.
    pub(crate) messages: Vec<BuildMessage>,
    /// Errors with a site of their own; zero where nothing rendered
    /// a diagnostic, as an unparseable manifest does — which is why
    /// the bar reads the count rather than states it.
    pub(crate) errors: usize,
}

/// What failed. Several are headed by the last one here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FailureKind {
    /// Nothing, but it takes a restart.
    Restart,
    /// What `gallery.toml` says is refused.
    Config,
    /// What was built can't be loaded.
    Load,
    #[default]
    Build,
}

impl BuildFailure {
    /// A build's that is all in `text`.
    pub(crate) fn told(text: impl Into<String>) -> Self {
        let mut failure = Self::default();
        failure.add(text);
        failure
    }

    /// What `gallery.toml` says can't be used, and `why`.
    pub(crate) fn refused(why: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Config,
            ..Self::told(why)
        }
    }

    /// What was built can't be loaded, and `why`.
    pub(crate) fn not_loaded(why: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Load,
            ..Self::told(why)
        }
    }

    /// What changed is not in use without a restart, and `why`.
    pub(crate) fn restart(why: &str) -> Self {
        Self {
            kind: FailureKind::Restart,
            ..Self::told(format!("{why}: this takes a restart of gallery"))
        }
    }

    pub(crate) fn needs_restart(&self) -> bool {
        self.kind == FailureKind::Restart
    }

    /// Tell the terminal too.
    pub(crate) fn print(&self) {
        for message in &self.messages {
            anstream::eprintln!("gallery: {}", message.text);
        }
    }

    pub(crate) fn add(&mut self, text: impl Into<String>) {
        self.messages.push(BuildMessage {
            level: MessageLevel::Error,
            text: text.into(),
        });
    }
}

/// One message rustc rendered, as the window shows it.
#[derive(Debug, PartialEq)]
pub(crate) struct BuildMessage {
    pub(crate) level: MessageLevel,
    pub(crate) text: String,
}

/// What a message weighs; anything rustc
/// says that is neither is a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MessageLevel {
    Error,
    Warning,
    Note,
}

/// Where the rebuilds have got to, published
/// by the watchers and polled by the UI.
#[derive(Clone)]
pub(crate) struct HotStatus {
    pub(crate) scenes: Rebuilds,
    /// Of the `[kotlin]` module, in a cycle of its own:
    /// neither waits for the other, or mends it.
    pub(crate) kotlin: Rebuilds,
}

/// The rebuild cycle of one of the two.
#[derive(Clone)]
pub(crate) struct Rebuilds(Arc<Mutex<Cycle>>);

struct Cycle {
    phase: HotPhase,
    /// When the first of the last edits was noticed,
    /// or a build began without one.
    began: Instant,
    /// Why what `gallery.toml` now says is not
    /// in use, whatever the builds come to.
    config: Option<Arc<BuildFailure>>,
    /// How the last build failed, until one comes out.
    build: Option<Arc<BuildFailure>>,
    /// When it did, as what was written
    /// since is of a build that came out.
    failed_at: SystemTime,
    /// Why what did build can't be loaded,
    /// until something is.
    load: Option<Arc<BuildFailure>>,
}

/// What a window was opened in spite of,
/// each with the last that worked in its place.
#[derive(Default)]
pub(crate) struct Failures {
    pub(crate) config: Option<BuildFailure>,
    pub(crate) scenes: Option<BuildFailure>,
    pub(crate) load: Option<BuildFailure>,
    pub(crate) kotlin: Option<BuildFailure>,
}

/// How long a finished cycle stays on the chip.
const LINGER: Duration = Duration::from_secs(4);

/// How long to wait for a swap when Cargo
/// finishes without rewriting the scenes dylib.
const SWAP_WAIT: Duration = Duration::from_millis(1_500);

/// The quiet before a build: an editor writes
/// a file in several steps, and a save-all touches many.
const QUIET: Duration = Duration::from_millis(500);

/// Bounds how long the watcher can remain asleep
/// after the UI begins an orderly shutdown.
const STOP_POLL: Duration = Duration::from_millis(50);

/// Lines of cargo's own output kept back,
/// for a failure no diagnostic tells.
const TAIL_LINES: usize = 20;

impl HotStatus {
    pub(crate) fn new() -> Self {
        Self::opened(Failures::default())
    }

    pub(crate) fn opened(failures: Failures) -> Self {
        let Failures {
            config,
            scenes,
            load,
            kotlin,
        } = failures;
        Self {
            scenes: Rebuilds::opened(config, scenes, load),
            kotlin: Rebuilds::opened(None, kotlin, None),
        }
    }

    /// What failed and has not come out since,
    /// but for what is being built again.
    pub(crate) fn failures(&self) -> Vec<Arc<BuildFailure>> {
        let of = [&self.scenes, &self.kotlin];
        of.into_iter().flat_map(Rebuilds::failures).collect()
    }

    /// Let a finished cycle lapse back to watching,
    /// and give up on a swap that is not coming.
    pub(crate) fn settle(&self) {
        self.scenes.give_up(SWAP_WAIT);
        self.scenes.settle();
        self.kotlin.settle();
    }

    /// Whether a phase moves on its own, and so has to be redrawn.
    pub(crate) fn is_moving(&self) -> bool {
        [&self.scenes, &self.kotlin].into_iter().any(|rebuilds| {
            let phase = rebuilds.phase();
            phase.is_busy() || matches!(phase, HotPhase::Reloaded { .. })
        })
    }

    /// The one chip there is room for, and the phase to mark it with:
    /// first what is under way, then a reload, which soon lapses,
    /// then a half that isn't watched, which the bar doesn't say,
    /// and then the trouble that the bar is headed by.
    fn chip(&self) -> (HotPhase, HotChip) {
        let halves = [(&self.scenes, Half::Scenes), (&self.kotlin, Half::Kotlin)];
        let phases = halves.map(|(rebuilds, of)| (rebuilds.phase(), of));
        let first = |is: fn(&HotPhase) -> bool| phases.iter().find(|(phase, _)| is(phase));
        let busy = first(HotPhase::is_busy);
        let reloaded = first(|phase| matches!(phase, HotPhase::Reloaded { .. }));
        let stopped = first(HotPhase::is_stopped);
        let failures = halves.iter().flat_map(|(rebuilds, of)| {
            let failures = rebuilds.failures().into_iter();
            failures.map(move |failure| (failure, *of))
        });
        // Reversed, as `max_by_key` takes the last
        // of several alike, and the scenes' goes first.
        let worst = failures.rev().max_by_key(|(failure, _)| failure.kind);
        let worst = worst.map(|(failure, of)| (HotPhase::Failed(failure), of));
        let shown = busy.or(reloaded).or(stopped).cloned().or(worst);
        let (phase, of) = shown.unwrap_or((HotPhase::Watching, Half::Scenes));
        let mut chip = hot_chip(&phase, of);
        if phase.is_stopped() {
            // Both can be, each for its own reason.
            let stopped = phases.iter().filter(|(phase, _)| phase.is_stopped());
            let hovers = stopped.map(|(phase, of)| hot_chip(phase, *of).hover);
            chip.hover = hovers.collect::<Vec<_>>().join("\n");
        }
        (phase, chip)
    }
}

impl HotPhase {
    fn is_stopped(&self) -> bool {
        matches!(self, Self::Stopped { .. })
    }

    fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Changed | Self::Building { .. } | Self::Swapping { .. }
        )
    }
}

impl Rebuilds {
    fn opened(
        config: Option<BuildFailure>,
        build: Option<BuildFailure>,
        load: Option<BuildFailure>,
    ) -> Self {
        let mut cycle = Cycle {
            phase: HotPhase::Watching,
            began: Instant::now(),
            config: config.map(Arc::new),
            build: build.map(Arc::new),
            failed_at: SystemTime::now(),
            load: load.map(Arc::new),
        };
        cycle.rest();
        Self(Arc::new(Mutex::new(cycle)))
    }

    fn cycle(&self) -> MutexGuard<'_, Cycle> {
        self.0.lock().expect("the hot cycle")
    }

    pub(crate) fn phase(&self) -> HotPhase {
        self.cycle().phase.clone()
    }

    fn failures(&self) -> Vec<Arc<BuildFailure>> {
        let cycle = self.cycle();
        let at_rest = matches!(cycle.phase, HotPhase::Failed(_) | HotPhase::Stopped { .. });
        let build = cycle.build.clone().filter(|_| at_rest);
        let failures = [cycle.config.clone(), build, cycle.load.clone()];
        failures.into_iter().flatten().collect()
    }

    /// Whether what `gallery.toml` now says is not in use, and why.
    pub(crate) fn config_waits(&self, why: Option<BuildFailure>) {
        self.cycle().config = why.map(Arc::new);
    }

    /// Publish without touching egui: a background wait on its
    /// parking_lot locks can miss an unlock from the separately
    /// linked scene dylib. HotDylib polls this on the UI thread.
    pub(crate) fn set(&self, phase: HotPhase) {
        self.cycle().set(phase);
    }

    /// A build came out that can be loaded,
    /// whatever was the matter with the one before.
    #[cfg(feature = "kotlin")]
    pub(crate) fn swapping(&self) {
        let mut cycle = self.cycle();
        cycle.load = None;
        cycle.set(HotPhase::Swapping {
            since: Instant::now(),
        });
    }

    /// A build came out as what is loaded already.
    #[cfg(feature = "kotlin")]
    pub(crate) fn unchanged(&self) {
        let mut cycle = self.cycle();
        cycle.load = None;
        cycle.set(HotPhase::Watching);
    }

    /// A build came out that only a restart can load, and `why`.
    #[cfg(feature = "kotlin")]
    pub(crate) fn needs_restart(&self, why: &str) {
        let failure = BuildFailure::restart(why);
        failure.print();
        let mut cycle = self.cycle();
        cycle.load = Some(Arc::new(failure));
        cycle.set(HotPhase::Watching);
    }

    /// What was built can't be loaded, and `why`.
    pub(crate) fn not_loaded(&self, why: String) {
        let mut cycle = self.cycle();
        cycle.load = Some(Arc::new(BuildFailure::not_loaded(why)));
        // Another build may be under way by now.
        if matches!(cycle.phase, HotPhase::Swapping { .. }) {
            cycle.set(HotPhase::Watching);
        }
    }

    /// What was `written` then was swapped in.
    ///
    /// It isn't always the last build's: a hidden window
    /// swaps nothing in until it is shown again.
    pub(crate) fn swapped(&self, written: SystemTime) {
        let mut cycle = self.cycle();
        cycle.load = None;
        if written > cycle.failed_at {
            cycle.build = None;
        }
        let took = match cycle.phase {
            HotPhase::Swapping { .. } => cycle.began.elapsed(),
            // A bare `cargo build` elsewhere rebuilt it; it reloaded all the same.
            HotPhase::Watching | HotPhase::Reloaded { .. } => Duration::ZERO,
            HotPhase::Failed(_) if cycle.build.is_none() => Duration::ZERO,
            // Newer than what was swapped in, or true whatever is.
            HotPhase::Changed
            | HotPhase::Building { .. }
            | HotPhase::Failed(_)
            | HotPhase::Stopped { .. } => return,
        };
        cycle.set(HotPhase::Reloaded {
            at: Instant::now(),
            took,
        });
    }

    fn settle(&self) {
        let mut cycle = self.cycle();
        if matches!(cycle.phase, HotPhase::Reloaded { at, .. } if at.elapsed() >= LINGER) {
            cycle.set(HotPhase::Watching);
        }
    }

    /// Stop waiting for a swap that has not come `after` this long.
    pub(crate) fn give_up(&self, after: Duration) {
        let mut cycle = self.cycle();
        if matches!(cycle.phase, HotPhase::Swapping { since } if since.elapsed() >= after) {
            cycle.set(HotPhase::Watching);
        }
    }
}

impl Cycle {
    fn set(&mut self, phase: HotPhase) {
        // `Changed` is set again for as long as edits go on.
        let begins = matches!(phase, HotPhase::Changed | HotPhase::Building { .. });
        if begins && self.phase != HotPhase::Changed {
            self.began = Instant::now();
        }
        match &phase {
            HotPhase::Failed(failure) => {
                self.build = Some(failure.clone());
                self.failed_at = SystemTime::now();
            }
            HotPhase::Watching | HotPhase::Swapping { .. } | HotPhase::Reloaded { .. } => {
                self.build = None;
            }
            HotPhase::Changed | HotPhase::Building { .. } | HotPhase::Stopped { .. } => {}
        }
        self.phase = phase;
    }

    /// Back to how the last build came out, with nothing built.
    fn rest(&mut self) {
        let failed = self.build.clone().map(HotPhase::Failed);
        self.phase = failed.unwrap_or(HotPhase::Watching);
    }
}

#[cfg(any(test, feature = "shell-scenes"))]
impl HotStatus {
    /// The scenes' cycle held at `phase`, for a test
    /// or a shell scene: neither has a cargo.
    pub(crate) fn posed(phase: HotPhase) -> Self {
        let hot = Self::new();
        hot.scenes.set(phase);
        hot
    }
}

#[cfg(test)]
impl HotStatus {
    /// Stopped on a failed build of `errors`,
    /// with `said` as the whole of what it said.
    pub(crate) fn failing(errors: usize, said: &str) -> Self {
        Self::posed(HotPhase::Failed(Arc::new(BuildFailure {
            messages: vec![BuildMessage {
                level: MessageLevel::Error,
                text: said.to_owned(),
            }],
            errors,
            ..BuildFailure::default()
        })))
    }
}

/// How to start a rebuild: a [`Command`] cannot be
/// run twice, so each build makes a fresh one.
/// `None` when there is nothing to build.
pub(crate) type RebuildCommand = Box<dyn Fn() -> Option<Command> + Send>;

/// The build in flight, so that closing the window takes it down too.
type BuildInFlight = Arc<Mutex<Option<Box<dyn ChildWrapper>>>>;

/// A running watcher: the thread that builds, and the build it is running.
#[derive(Clone, Default)]
pub(crate) struct HotWatcher {
    building: BuildInFlight,
    stopped: Arc<AtomicBool>,
    /// Whether to build with nothing edited.
    asked: Arc<AtomicBool>,
    thread: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
}

/// All that were [spawned](spawn), for [`stop_all`].
static WATCHERS: Mutex<Vec<HotWatcher>> = Mutex::new(Vec::new());

/// Take down any build in flight: it is in a process group
/// of its own, and would outlive a process that just ends.
pub(crate) fn stop_all() {
    for watcher in &*WATCHERS.lock().expect("the watchers") {
        watcher.stop();
    }
}

/// What is watched, its edits kept
/// until [`spawn`] rebuilds for them.
pub(crate) struct Watching {
    events: mpsc::Receiver<notify::Result<notify::Event>>,
    notify: notify::RecommendedWatcher,
    roots: Vec<WatchRoot>,
}

impl Watching {
    /// Watch `paths` from now on.
    ///
    /// # Errors
    /// When the system refuses to.
    pub(crate) fn of(paths: &[Utf8PathBuf]) -> Result<Self, String> {
        let (tx, events) = mpsc::channel();
        let mut notify =
            notify::recommended_watcher(tx).map_err(|e| format!("no file watcher: {e}"))?;
        let roots: Vec<_> = paths.iter().map(|path| WatchRoot::of(path)).collect();
        for root in &roots {
            root.watch(&roots, &mut notify)
                .map_err(|e| format!("cannot watch `{}`: {e}", root.path))?;
        }
        Ok(Self {
            events,
            notify,
            roots,
        })
    }

    /// All but the sources of the Gradle build in `project`:
    /// cargo has nothing to build for them,
    /// except for those `listed` as something a scene reads.
    pub(crate) fn but_kotlin_of(mut self, project: &Utf8Path, listed: &[Utf8PathBuf]) -> Self {
        let listed = listed.iter().filter(|path| path.starts_with(project));
        let gradles = Gradles {
            project: project.to_owned(),
            listed: listed.cloned().collect(),
        };
        for root in &mut self.roots {
            root.gradles = Some(gradles.clone());
        }
        self
    }

    #[cfg(test)]
    pub(crate) fn rebuilds_for(&self, path: &Utf8Path) -> bool {
        is_edit(&self.roots, path)
    }
}

/// The sources of a Gradle build, but for some of them.
#[derive(Clone)]
struct Gradles {
    project: Utf8PathBuf,
    listed: Vec<Utf8PathBuf>,
}

impl Gradles {
    fn includes(&self, path: &Utf8Path) -> bool {
        matches!(path.extension(), Some("kt" | "kts" | "java"))
            && path.starts_with(&self.project)
            && !self.listed.iter().any(|listed| path.starts_with(listed))
    }
}

/// Rebuild the dylib for each edit
/// to what is `watching`, and tell `scenes` how it goes.
pub(crate) fn spawn_scenes(
    watching: Result<Watching, String>,
    rebuild: RebuildCommand,
    scenes: &Rebuilds,
) -> HotWatcher {
    let hot = scenes.clone();
    spawn(watching, scenes, move |watcher, _| {
        build(&rebuild, &hot, watcher);
    })
}

/// Call `rebuild` for each edit to what is `watching`,
/// and with `true` when [asked to](HotWatcher::rebuild).
pub(crate) fn spawn(
    watching: Result<Watching, String>,
    hot: &Rebuilds,
    mut rebuild: impl FnMut(&HotWatcher, bool) + Send + 'static,
) -> HotWatcher {
    let watcher = HotWatcher::default();
    let mut watching = match watching {
        Ok(watching) => watching,
        Err(why) => {
            hot.set(HotPhase::Stopped { why });
            return watcher;
        }
    };
    let running = watcher.clone();
    let reporting = hot.clone();
    let handle = thread::spawn(move || {
        WatchLoop {
            events: &watching.events,
            notify: &mut watching.notify,
            roots: &watching.roots,
            watcher: &running,
            hot: &reporting,
            rebuild: &mut |by_hand| rebuild(&running, by_hand),
            quiet: QUIET,
        }
        .run();
    });
    *watcher.thread.lock().expect("the watcher thread") = Some(handle);
    let mut watchers = WATCHERS.lock().expect("the watchers");
    watchers.push(watcher.clone());
    watcher
}

impl HotWatcher {
    /// Build again with nothing edited,
    /// after any build under way.
    pub(crate) fn rebuild(&self) {
        self.asked.store(true, Ordering::Release);
    }

    /// Whether there is a thread to build,
    /// as there isn't where nothing can be watched.
    pub(crate) fn is_running(&self) -> bool {
        self.thread.lock().expect("the watcher thread").is_some()
    }

    /// Start a build that [`stop`](Self::stop) can take down;
    /// its output, where the `command` pipes it.
    pub(crate) fn start(
        &self,
        command: Command,
    ) -> io::Result<(Option<ChildStdout>, Option<ChildStderr>)> {
        let mut wrapped = CommandWrap::from(command);
        #[cfg(unix)]
        wrapped.wrap(process_wrap::std::ProcessGroup::leader());
        #[cfg(windows)]
        wrapped.wrap(process_wrap::std::JobObject);
        // Held until the child is in it: a stop meanwhile
        // would find nothing to take down.
        let mut building = self.building.lock().expect("the build in flight");
        if !self.going() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut child = wrapped.spawn()?;
        let output = (child.stdout().take(), child.stderr().take());
        *building = Some(child);
        Ok(output)
    }

    /// Wait for what was [started](Self::start)
    /// to end, and whether it succeeded.
    pub(crate) fn finish(&self) -> bool {
        // Taken out before it is waited on: holding the lock across
        // the wait leaves [`stop`](Self::stop) blocking on the child
        // it is killing, and hangs the window on close.
        //
        // A statement of its own, an `if let` scrutinee's guard living
        // to the end of its body — the shape `stopping_does_not_wait…` catches.
        let child = self.building.lock().expect("the build in flight").take();
        let ended = child.map(|mut child| child.wait());
        matches!(ended, Some(Ok(status)) if status.success())
    }

    /// Stop watching and take down any build
    /// in flight without waiting for its thread.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(building) = self.building.lock().expect("the build in flight").as_mut() {
            let _ = building.kill();
        }
    }

    /// Stop all watcher work and wait until neither
    /// it nor a build of its can touch what is loaded.
    pub(crate) fn stop_and_join(&self) {
        self.stop();
        let handle = self.thread.lock().expect("the watcher thread").take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    pub(crate) fn going(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
}

/// What the loop runs against. `rebuild` and `quiet`
/// are handed in so a test can drive the loop from a channel
/// it fills by hand, rather than through a real kernel and a real cargo.
struct WatchLoop<'a, W: notify::Watcher> {
    events: &'a mpsc::Receiver<notify::Result<notify::Event>>,
    notify: &'a mut W,
    roots: &'a [WatchRoot],
    watcher: &'a HotWatcher,
    hot: &'a Rebuilds,
    rebuild: &'a mut dyn FnMut(bool),
    quiet: Duration,
}

impl<W: notify::Watcher> WatchLoop<'_, W> {
    /// Wait for an edit, wait for the edits to stop, rebuild, and go round again.
    ///
    /// What the build writes comes back through the same channel and is dropped there, so an edit
    /// landing mid-build is the next thing waiting — never a restart, never a killed build.
    fn run(&mut self) {
        while self.watcher.going() {
            // A watcher whose sender is gone has nothing left to say.
            let event = loop {
                if self.take_asked() {
                    (self.rebuild)(true);
                }
                match self.events.recv_timeout(STOP_POLL) {
                    Ok(event) => break event,
                    Err(RecvTimeoutError::Timeout) if self.watcher.going() => {}
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
                }
            };
            let mut edited = edit_landed(event, self.roots, self.notify);

            let mut quiet = Instant::now() + self.quiet;
            while let Some(wait) = quiet.checked_duration_since(Instant::now()) {
                if edited {
                    self.hot.set(HotPhase::Changed);
                }
                match self.events.recv_timeout(wait.min(STOP_POLL)) {
                    Ok(event) => {
                        if edit_landed(event, self.roots, self.notify) {
                            edited = true;
                            quiet = Instant::now() + self.quiet;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) if !self.watcher.going() => return,
                    Err(RecvTimeoutError::Timeout) if Instant::now() >= quiet => break,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }

            if edited && self.watcher.going() {
                let by_hand = self.take_asked();
                (self.rebuild)(by_hand);
            }
        }
    }

    fn take_asked(&self) -> bool {
        self.watcher.asked.swap(false, Ordering::AcqRel)
    }
}

/// Whether one event is an edit to rebuild for, and where
/// what has just appeared starts being watched: a root that was gone,
/// or a directory in one, which is itself watched shallowly.
fn edit_landed<W: notify::Watcher>(
    event: notify::Result<notify::Event>,
    roots: &[WatchRoot],
    notify: &mut W,
) -> bool {
    // An overflowed queue arrives as an error;
    // rebuilding on one would answer a flood
    // of events with the build that caused it.
    let event = match event {
        Ok(event) => event,
        Err(e) => {
            eprintln!("gallery: file watcher: {e}");
            return false;
        }
    };

    // Access events describe opens, reads and closes, not filesystem mutations.
    // Cargo opens the manifest and lockfile during every rebuild, so treating
    // those reads as edits makes each build trigger another one.
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    ) {
        return false;
    }
    let came_or_went = matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
    );
    let mut edited = false;
    let mut rewatched = false;
    // Everything gallery builds from is named in UTF-8,
    // so one that cannot be spelled is not one to rebuild for.
    for path in event
        .paths
        .iter()
        .filter_map(|path| Utf8Path::from_path(path))
    {
        let is_edit = is_edit(roots, path);
        edited |= is_edit;
        if !came_or_went {
            continue;
        }
        for root in roots {
            let watching = if root.path.starts_with(path) {
                // The root itself, or a directory it is in.
                edited = true;
                root.watch(roots, notify)
            } else if is_edit && path.parent() == Some(&root.path) && path.is_dir() {
                watch(notify, path, RecursiveMode::Recursive)
            } else {
                continue;
            };
            rewatched = true;
            if let Err(e) = watching {
                eprintln!("gallery: file watcher: {e}");
            }
        }
    }
    // For a new watch, notify starts its FSEvents stream again,
    // and loses what was yet to say that another root went away:
    // that has no event ID to resume from (`resume_id` in notify 9.0.1).
    if rewatched && W::kind() == notify::WatcherKind::Fsevent {
        for root in roots {
            if let Err(e) = root.watch(roots, notify) {
                eprintln!("gallery: file watcher: {e}");
            }
        }
    }
    edited
}

/// Whether what is watched has the `path`, and it is one to rebuild for.
fn is_edit(roots: &[WatchRoot], path: &Utf8Path) -> bool {
    roots.iter().any(|root| root.includes(path)) && rebuilds_for(path)
}

/// Watch `path`, unless it is gone by now.
fn watch(
    notify: &mut impl notify::Watcher,
    path: &Utf8Path,
    mode: RecursiveMode,
) -> notify::Result<()> {
    match notify.watch(path.as_std_path(), mode) {
        Err(e) if matches!(e.kind, notify::ErrorKind::PathNotFound) => Ok(()),
        watching => watching,
    }
}

/// A file whose edits to hear of, or a directory
/// and all that is in it. It can be gone for a while.
struct WatchRoot {
    path: Utf8PathBuf,
    /// What is under it whose edits don't count.
    gradles: Option<Gradles>,
    gradle_home: Option<GradleHome>,
}

impl WatchRoot {
    fn of(path: &Utf8Path) -> Self {
        Self {
            path: path.to_owned(),
            gradles: None,
            gradle_home: GradleHome::apart_from(path),
        }
    }

    fn includes(&self, path: &Utf8Path) -> bool {
        let (gradles, home) = (self.gradles.as_ref(), self.gradle_home.as_ref());
        path.starts_with(&self.path)
            && !gradles.is_some_and(|of| of.includes(path))
            && !home.is_some_and(|home| home.includes(path))
    }

    /// Watching a crate root recursively takes its `target/` with it
    /// — a watch descriptor per directory and an event per file a build writes.
    ///
    /// So a directory is watched by itself, its children recursively,
    /// minus any that is a build's, a repository or Gradle's home.
    ///
    /// One further down still costs churn, its events dropped
    /// by [`is_edit`] rather than never arriving.
    ///
    /// # Errors
    /// The first there is, with all watched that can be.
    fn watch(&self, roots: &[Self], notify: &mut impl notify::Watcher) -> notify::Result<()> {
        let above = self.watch_above(roots, notify);
        if self.path.read_dir_utf8().is_err() {
            // A file is heard of through its directory, and so is
            // what is gone, but what a link leads to is elsewhere.
            let link = self.path.is_symlink();
            let link = link.then(|| watch(notify, &self.path, RecursiveMode::NonRecursive));
            return above.and(link.unwrap_or(Ok(())));
        }
        // Where `above` failed, a directory
        // is heard of all the same, until it is gone.
        //
        // Before its children are listed,
        // to hear of one that turns up meanwhile.
        let mut watching = watch(notify, &self.path, RecursiveMode::NonRecursive);
        for child in self.path.read_dir_utf8().into_iter().flatten().flatten() {
            let child = child.path();
            if child.is_dir() && self.includes(child) && rebuilds_for(child) {
                watching = watching.and(watch(notify, child, RecursiveMode::Recursive));
            }
        }
        watching
    }

    /// Watch the directories it is in, to hear of what
    /// takes it away, brings it back or replaces it.
    ///
    /// # Errors
    /// When the one right above it can't be watched.
    fn watch_above(&self, roots: &[Self], notify: &mut impl notify::Watcher) -> notify::Result<()> {
        // FSEvents says so itself of a directory that is no link,
        // and notify has room for about twenty paths there in all.
        let is_told_of =
            |path: &Utf8Path| cfg!(target_os = "macos") && path.is_dir() && !path.is_symlink();
        let untold = self.path.ancestors().filter(|path| !is_told_of(path));
        let mut above: Vec<_> = untold.filter_map(Utf8Path::parent).collect();
        // Another root watches what is in it by itself, and maybe
        // more than shallowly, which this would put an end to.
        above.retain(|dir| !roots.iter().any(|root| root.includes(dir)));
        // From the top: one that turns up meanwhile
        // is heard of through the one it is in.
        let mut watching = Ok(());
        for dir in above.into_iter().rev() {
            watching = watch(notify, dir, RecursiveMode::NonRecursive);
        }
        watching
    }
}

/// Gradle's user home, where `GRADLE_USER_HOME`
/// puts it: every one of its builds writes there.
/// The usual `~/.gradle` is [known by its name](gradle_output).
struct GradleHome(Utf8PathBuf);

impl GradleHome {
    /// None if `dir` is in there itself.
    fn apart_from(dir: &Utf8Path) -> Option<Self> {
        let home = std::env::var("GRADLE_USER_HOME").ok()?;
        let home = canonical(&camino::absolute_utf8(home).ok()?);
        (!canonical(dir).starts_with(&home)).then_some(Self(home))
    }

    fn includes(&self, path: &Utf8Path) -> bool {
        canonical(path).starts_with(&self.0)
    }
}

/// Whether `path` is under `dir`, and not in a home
/// of Gradle's there, which isn't watched with it.
pub(crate) fn covers(dir: &Utf8Path, path: &Utf8Path) -> bool {
    WatchRoot::of(dir).includes(path)
}

/// Whether a changed path is one to rebuild for.
///
/// Out: what cargo wrote (a directory the build writes into is one it would rebuild for ever),
/// a repository's bookkeeping, which `git status` alone stirs, the references plays' snapshots
/// are compared with and what tests report, which no build reads, and what an editor
/// leaves beside the file it is saving.
///
/// Everything else rebuilds, `.rs` or not: a shader or an `include_bytes!` asset is a source too,
/// a spare build costs a moment, and an edit that silently does nothing is what this exists to end.
fn rebuilds_for(path: &Utf8Path) -> bool {
    !gallery_build::build_output(path)
        && !gradle_output(path)
        && !repository(path)
        && !references(path)
        && !reported(path)
        && !editor_debris(path)
}

/// Whether the path is inside what Gradle writes beside
/// a module's sources, or beside the settings of all of them.
/// It tags none of it as cargo does.
fn gradle_output(path: &Utf8Path) -> bool {
    const SCRIPTS: [&str; 4] = [
        "build.gradle.kts",
        "build.gradle",
        "settings.gradle.kts",
        "settings.gradle",
    ];
    path.ancestors().any(|dir| match dir.file_name() {
        Some(".gradle" | ".kotlin") => true,
        Some("build") => SCRIPTS
            .iter()
            .any(|script| dir.with_file_name(script).is_file()),
        _ => false,
    })
}

/// Whether the path is what tests write
/// to their output, which may be among the sources.
fn reported(path: &Utf8Path) -> bool {
    let outputs = path.ancestors().skip(1);
    outputs
        .into_iter()
        .any(|output| crate::verdicts::is_written(output, path))
}

/// Whether the path is inside a directory of references, or is one.
fn references(path: &Utf8Path) -> bool {
    path.components()
        .any(|part| part.as_str() == gallery_build::SNAPSHOTS)
}

/// Whether the path is inside a version control system's own storage.
fn repository(path: &Utf8Path) -> bool {
    path.components()
        .any(|part| matches!(part.as_str(), ".git" | ".hg" | ".jj" | ".svn"))
}

/// Whether the file is what an editor writes beside the one being saved,
/// or what JetBrains' keep of a project.
fn editor_debris(path: &Utf8Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    path.components().any(|part| part.as_str() == ".idea")
        // Vim's, to see whether it may write to the directory.
        || name == "4913"
        || name.ends_with('~')
        || name.starts_with('#')
        || name.starts_with(".#")
        || name.contains("___jb_")
        || matches!(
            path.extension(),
            Some("swp" | "swx" | "swo" | "bck" | "tmp")
        )
}

/// Run one build, reporting what it comes to into `hot`.
fn build(rebuild: &RebuildCommand, hot: &Rebuilds, watcher: &HotWatcher) {
    hot.set(HotPhase::Building {
        since: Instant::now(),
    });

    let Some(command) = rebuild() else {
        hot.cycle().rest();
        return;
    };
    let (stdout, stderr) = match watcher.start(reporting(command)) {
        Ok(output) => output,
        Err(_) if !watcher.going() => return,
        Err(e) => {
            let failure = BuildFailure::told(format!("cargo did not start: {e}"));
            failure.print();
            hot.set(HotPhase::Failed(Arc::new(failure)));
            return;
        }
    };
    let (report, tail) = listen(stdout, stderr);
    // Its own report says how it went.
    watcher.finish();

    // A build stopped on the way out is not
    // a failure to report, and the window is going anyway.
    if watcher.going() {
        hot.set(report.came_to(tail));
    }
}

/// Run the cargo build of `command`
/// to its end: the files it made.
///
/// # Errors
/// With all it said, when it fails;
/// the terminal has it by then.
pub(crate) fn build_once(command: Command) -> Result<Vec<Utf8PathBuf>, BuildFailure> {
    let mut cargo = reporting(command)
        .spawn()
        .map_err(|e| BuildFailure::told(format!("cargo did not start: {e}")))?;
    let (report, tail) = listen(cargo.stdout.take(), cargo.stderr.take());
    let _ = cargo.wait();
    match report.outcome {
        Some(BuildOutcome::Built) => Ok(report.made),
        _ => Err(report.failure(tail)),
    }
}

/// Have the build of `command` say what it does to [`listen`].
fn reporting(mut command: Command) -> Command {
    // Records on stdout, each diagnostic pre-rendered with its escapes:
    // the terminal keeps the output it always had, the window takes
    // the same text through `style::plain`.
    //
    // Colour is asked for outright, cargo dropping it
    // for a pipe and `anstream` stripping it back.
    command.args([
        "--message-format=json-diagnostic-rendered-ansi",
        "--color=always",
    ]);
    // Never the window's own stdin, on which
    // a thread of it is blocked reading.
    command.stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// What a build says until it ends, and the last of cargo's own output.
fn listen(stdout: Option<ChildStdout>, stderr: Option<ChildStderr>) -> (BuildReport, String) {
    // Cargo writes to both, and a pipe
    // nobody is reading fills up and blocks it.
    let tail = stderr.map(|stderr| thread::spawn(move || forward_output(stderr, TAIL_LINES)));
    let report = stdout.map(BuildReport::read).unwrap_or_default();
    let tail = tail.and_then(|pump| pump.join().ok()).unwrap_or_default();
    (report, tail)
}

/// The files of every artifact in what cargo `said` in JSON, fresh or not.
pub(crate) fn files_made(said: &[u8]) -> Vec<Utf8PathBuf> {
    BuildReport::read(said).made
}

/// The lines of a build's output.
/// Not all of it need be UTF-8:
/// a compiler quotes what it is given.
fn lines(stream: impl Read) -> impl Iterator<Item = String> {
    let lines = BufReader::new(stream).split(b'\n').map_while(Result::ok);
    lines.map(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(&line);
        String::from_utf8_lossy(line).into_owned()
    })
}

/// What a build said, gathered as it says it.
#[derive(Default, Debug, PartialEq)]
struct BuildReport {
    /// Every message rustc rendered, escapes stripped.
    messages: Vec<BuildMessage>,
    /// How many of them are errors with a site of their own.
    errors: usize,
    /// Whether anything was actually compiled.
    /// Cargo marks what it did not rebuild as fresh,
    /// and a build of nothing but those leaves the dylib untouched.
    compiled: bool,
    /// The files of every artifact, fresh or not.
    made: Vec<Utf8PathBuf>,
    outcome: Option<BuildOutcome>,
}

/// How cargo said the build ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BuildOutcome {
    Built,
    Failed,
}

/// One line of cargo's stream.
/// Nothing else it emits is read.
#[derive(serde::Deserialize)]
#[serde(tag = "reason")]
enum CargoRecord {
    #[serde(rename = "compiler-message")]
    CompilerMessage { message: CargoMessage },
    #[serde(rename = "compiler-artifact")]
    CompilerArtifact {
        fresh: bool,
        #[serde(default)]
        filenames: Vec<Utf8PathBuf>,
    },
    #[serde(rename = "build-finished")]
    BuildFinished { success: bool },
    #[serde(other)]
    Other,
}

/// One rustc message as cargo's record
/// carries it, as much of it as is read.
#[derive(serde::Deserialize)]
struct CargoMessage {
    level: String,
    /// Absent for a message rustc did not render,
    /// which is nothing to show.
    rendered: Option<String>,
    /// A summary — "aborting due to 2 previous errors"
    /// — carries neither, and is no error to count.
    code: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    spans: Vec<serde::de::IgnoredAny>,
}

impl BuildReport {
    /// Read cargo's records to the end,
    /// putting each rendered message
    /// on the terminal as it lands.
    fn read(stream: impl Read) -> Self {
        let mut report = Self::default();
        for line in lines(stream) {
            if let Some(rendered) = report.take(&line) {
                anstream::eprint!("{rendered}");
            }
        }
        report
    }

    /// Take one record, and hand back what the terminal should show for it.
    fn take(&mut self, line: &str) -> Option<String> {
        // Cargo's stream is one record per line;
        // a line that is not one is not ours to show.
        let record = serde_json::from_str::<CargoRecord>(line).ok()?;
        match record {
            CargoRecord::CompilerArtifact { fresh, filenames } => {
                self.compiled |= !fresh;
                self.made.extend(filenames);
                None
            }
            CargoRecord::BuildFinished { success } => {
                self.outcome = Some(match success {
                    true => BuildOutcome::Built,
                    false => BuildOutcome::Failed,
                });
                None
            }
            CargoRecord::CompilerMessage { message } => {
                let rendered = message.rendered?;
                let level = match message.level.as_str() {
                    "error" => MessageLevel::Error,
                    "warning" => MessageLevel::Warning,
                    _ => MessageLevel::Note,
                };
                // A summary restates a count rather
                // than being another place to look.
                if level == MessageLevel::Error
                    && (message.code.is_some() || !message.spans.is_empty())
                {
                    self.errors += 1;
                }
                self.messages.push(BuildMessage {
                    level,
                    text: crate::style::plain(&rendered),
                });
                Some(rendered)
            }
            CargoRecord::Other => None,
        }
    }

    /// The phase the build leaves behind,
    /// `tail` being as for [`failure`](Self::failure).
    fn came_to(self, tail: String) -> HotPhase {
        if self.outcome == Some(BuildOutcome::Built) {
            // Nothing compiled means no dylib written and no reload coming;
            // saying otherwise accounts for a rebuild that did not happen,
            // which a directory of generated files would produce all day.
            return match self.compiled {
                true => HotPhase::Swapping {
                    since: Instant::now(),
                },
                false => HotPhase::Watching,
            };
        }
        HotPhase::Failed(Arc::new(self.failure(tail)))
    }

    /// `tail` is cargo's own last words, and all there is of an error
    /// no rustc rendered: an unparseable manifest, a build script that failed.
    fn failure(mut self, tail: String) -> BuildFailure {
        let mut rendered = self.messages.iter();
        let level = match rendered.any(|message| message.level == MessageLevel::Error) {
            true => MessageLevel::Note,
            false => MessageLevel::Error,
        };
        if self.messages.is_empty() || !tail.is_empty() {
            self.messages.push(BuildMessage { level, text: tail });
        }
        BuildFailure {
            kind: FailureKind::Build,
            messages: self.messages,
            errors: self.errors,
        }
    }
}

/// Pass a build tool's own output through as it arrives,
/// and return the last lines of it, as many as to `keep`.
pub(crate) fn forward_output(stream: impl Read, keep: usize) -> String {
    let mut tail = VecDeque::new();
    for line in lines(stream) {
        anstream::eprintln!("{line}");
        if tail.len() == keep {
            tail.pop_front();
        }
        tail.push_back(crate::style::plain(&line));
    }
    Vec::from(tail).join("\n")
}

/// What the failure bar is filled with: dark enough
/// not to glow, loud enough not to read as chrome.
const BAR_BG: egui::Color32 = egui::Color32::from_rgb(0x4A, 0x1D, 0x1D);

/// How a phase reads on the chip.
struct HotChip {
    text: String,
    colour: egui::Color32,
    hover: String,
}

/// How far the chip sits off the corner it is hung in.
const INSET: f32 = crate::theme::space::ITEM;

/// The room around the chip's own words.
const PAD: egui::Vec2 = egui::vec2(6.0, 3.0);

/// The box the mark is drawn in,
/// and the gap between it and the text.
const MARK: f32 = 9.0;
const GAP: f32 = 5.0;

/// The chip: where the cycle has got to, in a word.
///
/// Painted into the bottom-left of `over` rather than laid out.
/// It sits in chrome, so it covers no scene; it is painted because
/// its width changes as it counts, which would shift any control
/// beside it; and its mark is drawn because a typed one comes
/// from whichever fallback face has the glyph,
/// at that face's weight and baseline.
pub(crate) fn render_hot_chip(ui: &egui::Ui, over: egui::Rect, hot: &HotStatus) {
    let (phase, chip) = hot.chip();
    let painter = ui.painter();
    let words = painter.layout_no_wrap(
        chip.text.clone(),
        egui::TextStyle::Body.resolve(ui.style()),
        chip.colour,
    );

    let inner = egui::vec2(MARK + GAP + words.size().x, words.size().y.max(MARK));
    let box_size = inner + PAD * 2.0;
    let chip_box = egui::Rect::from_min_size(
        egui::pos2(over.left() + INSET, over.bottom() - INSET - box_size.y),
        box_size,
    );
    // The tree can run under it, so the words need something of their own to sit on.
    painter.rect_filled(chip_box, 0.0, crate::theme::surface::PANEL);

    let mark = egui::pos2(chip_box.left() + PAD.x + MARK / 2.0, chip_box.center().y);
    paint_mark(painter, mark, &phase, chip.colour);
    painter.galley(
        egui::pos2(
            mark.x + MARK / 2.0 + GAP,
            chip_box.center().y - words.size().y / 2.0,
        ),
        words,
        chip.colour,
    );

    // Named here because it is painted, not added: without
    // this a reader — and a test — has only pixels.
    //
    // The id comes off the `Ui` so several can be drawn
    // at once, as a shell scene does.
    let hovered = ui.interact(
        chip_box,
        ui.scope_id().with("hot-chip"),
        egui::Sense::hover(),
    );
    hovered.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &chip.text));
    hovered.on_hover_text(chip.hover);
}

/// The mark beside the words: a dot at rest,
/// a breathing one at work, a tick or a cross at the end.
fn paint_mark(painter: &egui::Painter, at: egui::Pos2, phase: &HotPhase, colour: egui::Color32) {
    let radius = MARK / 2.0;
    let stroke = |colour| egui::Stroke::new(1.6, colour);
    let line = |from: egui::Vec2, to: egui::Vec2, colour| {
        painter.line_segment([at + from * radius, at + to * radius], stroke(colour));
    };
    match phase {
        HotPhase::Watching => {
            painter.circle_filled(at, radius * 0.5, colour);
        }
        HotPhase::Changed | HotPhase::Building { .. } | HotPhase::Swapping { .. } => {
            // Breathing, because a build that is under way should not look like one at rest.
            let breath = 0.45 + 0.55 * (painter.ctx().input(|i| i.time) as f32 * 4.0).sin().abs();
            painter.circle_filled(at, radius * 0.8, colour.gamma_multiply(breath));
        }
        HotPhase::Reloaded { .. } => {
            line(egui::vec2(-0.85, 0.05), egui::vec2(-0.2, 0.6), colour);
            line(egui::vec2(-0.2, 0.6), egui::vec2(0.85, -0.65), colour);
        }
        HotPhase::Failed(_) | HotPhase::Stopped { .. } => {
            line(egui::vec2(-0.7, -0.7), egui::vec2(0.7, 0.7), colour);
            line(egui::vec2(-0.7, 0.7), egui::vec2(0.7, -0.7), colour);
        }
    }
}

/// Which half of [`HotStatus`] a phase is of.
#[derive(Clone, Copy)]
enum Half {
    Scenes,
    Kotlin,
}

fn hot_chip(phase: &HotPhase, of: Half) -> HotChip {
    let (not_built, not_loaded, builds, what) = match of {
        Half::Scenes => (
            "Build failed",
            "Load failed",
            "Cargo is rebuilding",
            "scenes",
        ),
        Half::Kotlin => (
            "Kotlin failed",
            "Kotlin failed",
            "Gradle is rebuilding",
            "composables",
        ),
    };
    let (text, colour, hover) = match phase {
        HotPhase::Watching => (
            "Watching".to_owned(),
            crate::theme::text::FAINT,
            "Editing a scene or what it draws rebuilds it".to_owned(),
        ),
        HotPhase::Changed => (
            "Changed".to_owned(),
            status::BUSY,
            "An edit landed; building once it stops".to_owned(),
        ),
        HotPhase::Building { since } => (
            format!("Building {:.1}s", since.elapsed().as_secs_f32()),
            status::BUSY,
            format!("{builds} the {what}"),
        ),
        HotPhase::Swapping { .. } => (
            "Swapping".to_owned(),
            status::BUSY,
            format!("Built; loading it over the {what} on screen"),
        ),
        HotPhase::Reloaded { took, .. } => (
            match took.is_zero() {
                true => "Reloaded".to_owned(),
                false => format!("Reloaded · {:.1}s", took.as_secs_f32()),
            },
            status::OK,
            format!("The {what} on screen are as last edited"),
        ),
        HotPhase::Failed(failure) => {
            let (text, hover) = match failure.kind {
                FailureKind::Restart => (
                    "Restart needed",
                    "What changed takes more than a reload".to_owned(),
                ),
                FailureKind::Config => (
                    "Config refused",
                    "The window is still on the last one that was accepted".to_owned(),
                ),
                FailureKind::Load => (
                    not_loaded,
                    format!("The {what} that were built can't be loaded"),
                ),
                FailureKind::Build => (
                    not_built,
                    format!("The {what} on screen are the last ones that built"),
                ),
            };
            (text.to_owned(), status::BAD, hover)
        }
        HotPhase::Stopped { why } => (
            "Not watching".to_owned(),
            status::BAD,
            format!("Editing the {what} doesn't rebuild them: {why}"),
        ),
    };
    HotChip {
        text,
        colour,
        hover,
    }
}

/// The bar over the canvas while a build is failing,
/// and the report a click on it opens.
///
/// `open` is the shell's, so the report survives a frame; a build that comes out shuts it.
///
/// Whether a restart was asked for: it is offered
/// where it would help, if the window `can_restart`.
pub(crate) fn render_build_bar(
    ui: &mut egui::Ui,
    hot: &HotStatus,
    open: &mut bool,
    can_restart: bool,
) -> bool {
    let failures = hot.failures();
    if failures.is_empty() {
        *open = false;
        return false;
    }
    let restarts = can_restart && failures.iter().any(|failure| failure.needs_restart());

    // Sensed by the `Ui` itself, which is under
    // the button, rather than over it.
    let sense = egui::UiBuilder::new().sense(egui::Sense::click());
    let bar = ui.scope_builder(sense, |ui| {
        ui.style_mut().interaction.selectable_labels = false;
        let frame = egui::Frame::NONE
            .fill(BAR_BG)
            .inner_margin(egui::Margin::symmetric(8, 3));
        frame
            .show(ui, |ui| render_bar(ui, &failures, restarts))
            .inner
    });
    let (bar, restart) = (bar.response, bar.inner);
    if bar.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if bar.clicked() {
        *open = !*open;
    }

    if *open {
        let report =
            egui::Modal::new(egui::Id::unique("gallery-build-report")).show(ui.ctx(), |ui| {
                // The modal's bound, not the report's,
                // so a scene can pose one at any size.
                ui.set_max_size(ui.ctx().content_rect().size() * 0.8);
                render_build_report(ui, &failures);
            });
        if report.should_close() {
            *open = false;
        }
    }
    restart
}

/// What is in the bar, and whether its restart was asked for.
fn render_bar(ui: &mut egui::Ui, failures: &[Arc<BuildFailure>], restarts: bool) -> bool {
    let row = ui.horizontal(|ui| {
        let headline = egui::RichText::new(headline(failures));
        ui.label(headline.color(status::BAD).strong());
        let from_the_right = egui::Layout::right_to_left(egui::Align::Center);
        let right = ui.with_layout(from_the_right, |ui| {
            let restart = restarts
                && ui
                    .small_button("Restart gallery")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Opens on this scene and its knobs")
                    .clicked();
            let what = match worst(failures) {
                FailureKind::Build => "Click for what the build said",
                _ => "Click for why",
            };
            ui.label(egui::RichText::new(what).color(crate::theme::text::FAINT));
            restart
        });
        right.inner
    });
    row.inner
}

/// What of the `failures` the others are told under.
fn worst(failures: &[Arc<BuildFailure>]) -> FailureKind {
    let kinds = failures.iter().map(|failure| failure.kind);
    kinds.max().unwrap_or_default()
}

/// What the bar says: the count where the messages
/// carry one, and the fact where they do not.
fn headline(failures: &[Arc<BuildFailure>]) -> String {
    let errors = failures.iter().map(|failure| failure.errors).sum();
    match (worst(failures), errors) {
        (FailureKind::Restart, _) => "Restart needed".to_owned(),
        (FailureKind::Config, _) => "Config refused".to_owned(),
        (FailureKind::Load, _) => "Load failed".to_owned(),
        (FailureKind::Build, 0) => "Build failed".to_owned(),
        (FailureKind::Build, 1) => "Build failed — 1 error".to_owned(),
        (FailureKind::Build, errors) => format!("Build failed — {errors} errors"),
    }
}

/// The whole of what the build said, each message in the colour of what it weighs.
/// Titled by what the bar promised rather than
/// restating it — the bar is right behind, dimmed.
pub(crate) fn render_build_report(ui: &mut egui::Ui, failures: &[Arc<BuildFailure>]) {
    let title = match worst(failures) {
        FailureKind::Restart => "Why a restart is needed",
        FailureKind::Config => "Why the config is refused",
        FailureKind::Load => "Why it can't be loaded",
        FailureKind::Build => "What the build said",
    };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).color(status::BAD).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("Close")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.close();
            }
        });
    });
    ui.separator();
    egui::ScrollArea::both().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = crate::theme::space::ITEM;
        for message in failures.iter().flat_map(|failure| &failure.messages) {
            let colour = match message.level {
                MessageLevel::Error => status::BAD,
                MessageLevel::Warning => status::WARN,
                MessageLevel::Note => ui.visuals().text_color(),
            };
            ui.label(
                egui::RichText::new(message.text.trim_end())
                    .monospace()
                    .color(colour),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use std::fs;

    use notify::event::CreateKind;

    use super::*;

    #[cfg(unix)]
    mod gone;

    /// A scratch tree of `files`, much as `gallery-build`'s own tests build one.
    fn tree(name: &str, files: &[&str]) -> Utf8PathBuf {
        let root = crate::test_support::temp_dir().join(format!("gallery-watch-{name}"));
        let _ = fs::remove_dir_all(&root);
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
            fs::write(&path, "// source").expect("write file");
        }
        root
    }

    #[test]
    fn what_the_build_and_the_repository_write_is_not_an_edit_to_rebuild_for() {
        let root = tree(
            "filter",
            &[
                "src/button.rs",
                "shaders/tint.wgsl",
                "target/CACHEDIR.TAG",
                "target/debug/libapp.so",
                ".git/index",
            ],
        );
        for source in ["src/button.rs", "shaders/tint.wgsl"] {
            assert!(
                rebuilds_for(&root.join(source)),
                "`{source}` is a source, whatever its extension"
            );
        }
        for written in ["target/debug/libapp.so", ".git/index"] {
            assert!(
                !rebuilds_for(&root.join(written)),
                "`{written}` is written by the build or the repository, and rebuilding for it \
                 would rebuild for itself"
            );
        }
    }

    #[test]
    fn a_reference_taken_by_a_test_rebuilds_nothing() {
        let taken = "src/__snapshots__/form/saves/saved.wgpu.new.png";
        assert!(!rebuilds_for(Utf8Path::new(taken)));
        assert!(!rebuilds_for(Utf8Path::new("src/__snapshots__")));
    }

    #[test]
    fn what_tests_write_to_a_source_directory_rebuilds_nothing() {
        let root = tree(
            "tested",
            &[
                "site/.gallery-writes",
                "site/.gallery-writing-x1y2",
                "site/app_gallery/results-wgpu/order.json",
                "site/app_gallery/results-wgpu/smoke/form.fragment",
                "site/app_gallery/plays/saves/video.wgpu.mp4",
                "site/app_gallery/plays/saves/snapshots-glow/one.png",
                "site/app_gallery/src/lib.rs",
                "site/app_gallery/src/video.mp4",
                "site/src/button.rs",
                "site/src/results.rs",
                "site/src/results-view.svg",
                "site/src/video.wgpu.mp4",
                "site/results-wgpu",
                "site/snapshots-wgpu/one.png",
                "site/video.wgpu.mp4",
                "other/app_gallery/results-wgpu/order.json",
                "other/app_gallery/plays/saves/video.wgpu.mp4",
            ],
        );
        let title = "<title>1 failed · catalog tests</title>";
        std::fs::write(root.join("site/index.html"), title).expect("written");
        for written in [
            "site/.gallery-writes",
            "site/.gallery-writing-x1y2",
            "site/index.html",
            "site/app_gallery/results-wgpu",
            "site/app_gallery/results-wgpu/order.json",
            "site/app_gallery/results-wgpu/smoke/form.fragment",
            "site/app_gallery/plays/saves/video.wgpu.mp4",
            "site/app_gallery/plays/saves/snapshots-glow",
            "site/app_gallery/plays/saves/snapshots-glow/one.png",
        ] {
            assert!(
                !rebuilds_for(&root.join(written)),
                "`{written}` is of a test"
            );
        }
        for source in [
            "site",
            "site/app_gallery/src/lib.rs",
            "site/app_gallery/src/video.mp4",
            "site/src/button.rs",
            "site/src/results.rs",
            "site/src/results-view.svg",
            "site/src/video.wgpu.mp4",
            "site/results-wgpu",
            "site/snapshots-wgpu/one.png",
            "site/video.wgpu.mp4",
            "other/app_gallery/results-wgpu/order.json",
            "other/app_gallery/plays/saves/video.wgpu.mp4",
        ] {
            assert!(rebuilds_for(&root.join(source)), "`{source}` is a source");
        }
        let page = root.join("site/index.html");
        for own in ["<h1>My site</h1>", ""] {
            std::fs::write(&page, own).expect("written");
            assert!(rebuilds_for(&page), "a page of its own: {own}");
        }
        std::fs::remove_file(&page).expect("removed");
        assert!(rebuilds_for(&page), "it may have been the site's");
    }

    #[test]
    fn what_an_editor_leaves_beside_a_file_is_not_the_file() {
        for left in [
            "src/button.rs~",
            "src/.#button.rs",
            "src/#button.rs#",
            "src/.button.rs.swp",
            "src/button.rs___jb_tmp___",
            "src/4913",
            "src/button.rsXkf2aQ.bck",
            "ui/.idea/workspace.xml",
        ] {
            assert!(!rebuilds_for(Utf8Path::new(left)), "`{left}` is debris");
        }
        assert!(rebuilds_for(Utf8Path::new("src/button.rs")), "the file is");
    }

    #[test]
    fn a_root_is_watched_by_itself_and_its_children_deeply_minus_the_build_directory() {
        let root = tree(
            "roots",
            &[
                "gallery.toml",
                "src/button.rs",
                "target/CACHEDIR.TAG",
                ".git/HEAD",
            ],
        );
        let watched = watched_for(&root);
        let at = |dir: &Utf8Path| {
            let mut found = watched.iter().filter(|(watched, _)| watched == dir);
            found.next().map(|(_, mode)| *mode)
        };

        assert_eq!(
            at(&root),
            Some(RecursiveMode::NonRecursive),
            "the root itself, so a file sitting in it is watched without its `target/` coming too"
        );
        assert_eq!(
            at(&root.join("src")),
            Some(RecursiveMode::Recursive),
            "and everything under a source directory"
        );
        for skipped in ["target", ".git"] {
            assert_eq!(at(&root.join(skipped)), None, "`{skipped}` is not watched");
        }

        assert_eq!(
            watched_for(&root.join("gallery.toml")).last(),
            Some(&(root, RecursiveMode::NonRecursive)),
            "an explicitly enrolled file watches its parent so replacing the file keeps working"
        );
    }

    #[test]
    fn a_root_in_gradles_home_leaves_the_watches_of_the_one_around_it_be() {
        let outer = tree(
            "nested",
            &["cache/data/dial.svg", "cache/gradle/demo/lib.rs"],
        );
        let home = outer.join("cache/gradle");
        let roots = [
            WatchRoot {
                gradle_home: Some(GradleHome(home.clone())),
                ..WatchRoot::of(&outer)
            },
            WatchRoot::of(&home.join("demo")),
        ];
        let mut notify = Recording::default();
        for root in &roots {
            root.watch(&roots, &mut notify).expect("watched");
        }

        let cache = outer.join("cache");
        let modes = notify.0.iter().filter(|(dir, _)| *dir == cache);
        let modes: Vec<_> = modes.map(|(_, mode)| *mode).collect();
        assert_eq!(
            modes,
            [RecursiveMode::Recursive],
            "a shallow one would replace it"
        );
        assert_eq!(
            notify.0.iter().any(|(dir, _)| *dir == home),
            cfg!(not(target_os = "macos")),
            "FSEvents needs none above a directory"
        );
    }

    /// What is asked to be watched for the edits of `path`.
    fn watched_for(path: &Utf8Path) -> Vec<(Utf8PathBuf, RecursiveMode)> {
        let mut notify = Recording::default();
        let watching = WatchRoot::of(path).watch(&[], &mut notify);
        watching.expect("watched");
        notify.0
    }

    /// A watcher that records what it was asked to watch,
    /// so the loop can be driven without a kernel to raise events.
    #[derive(Default)]
    struct Recording(Vec<(Utf8PathBuf, RecursiveMode)>);

    impl notify::Watcher for Recording {
        fn new<F: notify::EventHandler>(_: F, _: notify::Config) -> notify::Result<Self> {
            Ok(Self::default())
        }

        fn watch(&mut self, path: &std::path::Path, mode: RecursiveMode) -> notify::Result<()> {
            let path = Utf8PathBuf::from_path_buf(path.to_owned()).expect("a UTF-8 path");
            self.0.push((path, mode));
            Ok(())
        }

        fn unwatch(&mut self, _: &std::path::Path) -> notify::Result<()> {
            Ok(())
        }

        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::NullWatcher
        }
    }

    /// A [`Recording`] that passes for macOS's watcher.
    #[derive(Default)]
    struct FsEvents(Recording);

    impl notify::Watcher for FsEvents {
        fn new<F: notify::EventHandler>(_: F, _: notify::Config) -> notify::Result<Self> {
            Ok(Self::default())
        }

        fn watch(&mut self, path: &std::path::Path, mode: RecursiveMode) -> notify::Result<()> {
            self.0.watch(path, mode)
        }

        fn unwatch(&mut self, path: &std::path::Path) -> notify::Result<()> {
            self.0.unwatch(path)
        }

        fn kind() -> notify::WatcherKind {
            notify::WatcherKind::Fsevent
        }
    }

    /// A watcher with nothing building, as one is between rebuilds.
    fn idle() -> HotWatcher {
        HotWatcher::default()
    }

    fn event(kind: EventKind, path: &Utf8Path) -> notify::Result<notify::Event> {
        Ok(notify::Event::new(kind).add_path(path.as_std_path().to_owned()))
    }

    fn edited(path: &Utf8Path) -> notify::Result<notify::Event> {
        event(
            EventKind::Modify(notify::event::ModifyKind::Data(
                notify::event::DataChange::Content,
            )),
            path,
        )
    }

    fn created(path: &Utf8Path) -> notify::Result<notify::Event> {
        event(EventKind::Create(CreateKind::Folder), path)
    }

    #[test]
    fn an_explicit_file_rebuilds_without_enrolling_its_siblings() {
        let root = tree("explicit-file", &["palette.json", "notes.txt"]);
        let palette = root.join("palette.json");
        let roots = [WatchRoot::of(&palette)];
        let mut notify = Recording::default();

        assert!(edit_landed(edited(&palette), &roots, &mut notify));
        assert!(!edit_landed(
            edited(&root.join("notes.txt")),
            &roots,
            &mut notify
        ));

        let replacement = notify::Event::new(EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path(root.join("palette.json.tmp").into_std_path_buf())
        .add_path(palette.into_std_path_buf());
        assert!(
            edit_landed(Ok(replacement), &roots, &mut notify),
            "atomically replacing the enrolled file rebuilds while its parent remains watched"
        );

        let gone = root.join("gallery.toml");
        let roots = [WatchRoot::of(&gone)];
        let back = event(EventKind::Create(CreateKind::File), &gone);
        assert!(edit_landed(back, &roots, &mut notify), "it comes back");
    }

    #[test]
    fn only_filesystem_mutations_are_edits() {
        let root = tree(
            "landed",
            &[
                "src/button.rs",
                "src/switch.rs",
                "target/CACHEDIR.TAG",
                "target/debug/libapp.so",
            ],
        );
        let roots = [WatchRoot::of(&root)];
        let mut notify = Recording::default();
        let source = root.join("src/button.rs");

        for kind in [
            EventKind::Create(CreateKind::File),
            EventKind::Modify(notify::event::ModifyKind::Data(
                notify::event::DataChange::Content,
            )),
            EventKind::Remove(notify::event::RemoveKind::File),
        ] {
            assert!(
                edit_landed(event(kind, &source), &roots, &mut notify),
                "{kind:?} changes a source"
            );
        }

        let renamed = notify::Event::new(EventKind::Modify(notify::event::ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path(source.as_std_path().to_owned())
        .add_path(root.join("src/switch.rs").into_std_path_buf());
        assert!(
            edit_landed(Ok(renamed), &roots, &mut notify),
            "renaming a source changes the source tree"
        );

        for kind in [
            EventKind::Access(notify::event::AccessKind::Open(
                notify::event::AccessMode::Any,
            )),
            EventKind::Access(notify::event::AccessKind::Read),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert!(
                !edit_landed(event(kind, &source), &roots, &mut notify),
                "{kind:?} does not describe a filesystem mutation"
            );
        }

        assert!(
            !edit_landed(
                edited(&root.join("target/debug/libapp.so")),
                &roots,
                &mut notify
            ),
            "the build's own writing is not an edit, or it would rebuild for itself forever"
        );
    }

    #[test]
    fn a_watcher_error_is_reported_rather_than_answered_with_a_build() {
        // An overflowed queue arrives as one of these, and it arrives because a great many files
        // moved at once — the last thing to answer that with is the build that caused it.
        let overflowed = Err(notify::Error::new(notify::ErrorKind::MaxFilesWatch));

        assert!(!edit_landed(overflowed, &[], &mut Recording::default()));
    }

    #[test]
    fn a_directory_appearing_beside_the_sources_starts_being_watched() {
        let root = tree("appeared", &["src/button.rs"]);
        let roots = [WatchRoot::of(&root)];
        let added = root.join("parts");
        fs::create_dir(&added).expect("a directory appearing while the gallery runs");
        let mut notify = Recording::default();

        assert!(edit_landed(created(&added), &roots, &mut notify));

        assert_eq!(
            notify.0,
            [(added, RecursiveMode::Recursive)],
            "the root is watched shallowly, so a directory added under it is watched by itself \
             or edits inside it are never heard"
        );
    }

    #[test]
    fn what_is_back_has_every_root_watched_again_on_fsevents_alone() {
        let top = tree("afresh", &["assets/icons/knob.svg", "fonts/inter.ttf"]);
        let [assets, icons, fonts] =
            ["assets", "assets/icons", "fonts"].map(|directory| top.join(directory));
        let roots = [&assets, &fonts].map(|root| WatchRoot::of(root));

        let mut fsevents = FsEvents::default();
        assert!(edit_landed(created(&icons), &roots, &mut fsevents));
        for directory in [&assets, &icons, &fonts] {
            assert!(
                fsevents.0.0.iter().any(|(watched, _)| watched == directory),
                "{directory} may have gone too, its event lost"
            );
        }

        let mut others = Recording::default();
        assert!(edit_landed(created(&icons), &roots, &mut others));
        assert_eq!(
            others.0,
            [(icons, RecursiveMode::Recursive)],
            "inotify would walk all that is watched, for nothing"
        );
    }

    /// Drive the loop over `events` until whatever `rebuild` does stops the watcher.
    fn drive(
        events: &mpsc::Receiver<notify::Result<notify::Event>>,
        roots: &[WatchRoot],
        watcher: &HotWatcher,
        rebuild: &mut dyn FnMut(),
    ) {
        WatchLoop {
            events,
            notify: &mut Recording::default(),
            roots,
            watcher,
            hot: &HotStatus::new().scenes,
            rebuild: &mut |_| rebuild(),
            // Long enough to gather what is already waiting, short enough to test.
            quiet: Duration::from_millis(20),
        }
        .run();
    }

    #[test]
    fn edits_arriving_together_come_to_one_build() {
        let root = tree("coalesce", &["src/button.rs"]);
        let roots = [WatchRoot::of(&root)];
        let (tx, rx) = mpsc::channel();
        for _ in 0..3 {
            tx.send(edited(&root.join("src/button.rs")))
                .expect("the loop has not started reading yet");
        }

        let watcher = idle();
        let mut builds = 0;
        let stopping = watcher.clone();
        drive(&rx, &roots, &watcher, &mut || {
            builds += 1;
            stopping.stop();
        });

        assert_eq!(builds, 1, "three edits in one quiet period are one rebuild");
        assert!(
            rx.try_recv().is_err(),
            "and all three were taken in that pass — building per event would have left the last \
             two waiting when the first build stopped the loop"
        );
    }

    #[test]
    fn changing_a_watched_local_dependency_triggers_one_rebuild() {
        let dependency = tree("local-dependency", &["src/widget.rs"]);
        let roots = [WatchRoot::of(&dependency)];
        let (tx, rx) = mpsc::channel();
        tx.send(edited(&dependency.join("src/widget.rs")))
            .expect("the loop has not started reading yet");

        let watcher = idle();
        let stopping = watcher.clone();
        let mut builds = 0;
        drive(&rx, &roots, &watcher, &mut || {
            builds += 1;
            stopping.stop();
        });

        assert_eq!(builds, 1, "one dependency edit is one rebuild");
    }

    #[test]
    fn an_edit_landing_during_a_build_is_built_after_it_rather_than_restarting_it() {
        let root = tree("queued", &["src/button.rs"]);
        let roots = [WatchRoot::of(&root)];
        let file = root.join("src/button.rs");
        let (tx, rx) = mpsc::channel();
        tx.send(edited(&file))
            .expect("the loop has not started reading yet");

        let watcher = idle();
        let mut builds = 0;
        let stopping = watcher.clone();
        drive(&rx, &roots, &watcher, &mut || {
            builds += 1;
            match builds {
                1 => tx.send(edited(&file)).expect("the loop is still reading"),
                _ => stopping.stop(),
            }
        });

        assert_eq!(
            builds, 2,
            "the edit that landed mid-build is built once that one is done"
        );
    }

    /// A build that is not cargo: a shell saying what cargo would, and exiting as it would.
    ///
    /// `build` appends arguments of its own, which land as the script's
    /// positional parameters and go unread.
    #[cfg(unix)]
    fn stand_in(script: &str) -> RebuildCommand {
        let script = script.to_owned();
        Box::new(move || {
            let mut command = Command::new("sh");
            command.args(["-c", &script]);
            Some(command)
        })
    }

    /// What a window shows of `hot` in its bar, a text each.
    fn told(hot: &HotStatus) -> Vec<String> {
        let failures = hot.failures();
        let messages = failures.iter().flat_map(|failure| &failure.messages);
        messages.map(|message| message.text.clone()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn the_scenes_failure_stands_until_a_build_comes_out() {
        let failures = Failures {
            scenes: Some(BuildFailure::told("error[E0308]")),
            ..Failures::default()
        };
        let hot = HotStatus::opened(failures);
        let nothing: RebuildCommand = Box::new(|| None);
        build(&nothing, &hot.scenes, &idle());
        assert_eq!(told(&hot), ["error[E0308]"], "nothing was built");

        let refused = Err("inotify watch limit reached".to_owned());
        spawn_scenes(refused, stand_in("exit 0"), &hot.scenes);
        assert!(matches!(hot.scenes.phase(), HotPhase::Stopped { .. }));
        assert_eq!(told(&hot), ["error[E0308]"], "nothing will be, either");

        let built = stand_in(&format!("echo '{}'", finished(true)));
        build(&built, &hot.scenes, &idle());
        assert_eq!(told(&hot), [""; 0]);
    }

    #[test]
    fn a_cargo_that_does_not_start_is_a_failed_build() {
        let hot = HotStatus::new();
        let missing: RebuildCommand = Box::new(|| Some(Command::new("/no/such/cargo")));
        build(&missing, &hot.scenes, &idle());
        let told = told(&hot);
        assert!(
            matches!(&told[..], [why] if why.starts_with("cargo did not start: ")),
            "{told:?}"
        );
    }

    #[test]
    fn a_refused_config_and_a_kotlin_failure_outlast_the_scenes_rebuilds() {
        use egui_kittest::kittest::Queryable as _;

        let chip = |hot: &HotStatus| {
            let hot = hot.clone();
            egui_kittest::Harness::new_ui(move |ui| render_hot_chip(ui, ui.max_rect(), &hot))
        };
        let scenes = BuildFailure {
            errors: 1,
            ..BuildFailure::told("error[E0308]")
        };
        let hot = HotStatus::opened(Failures {
            config: Some(BuildFailure::refused("[kotlin] jdk")),
            scenes: Some(scenes),
            kotlin: Some(BuildFailure::told("e: Dial.kt")),
            ..Failures::default()
        });
        assert_eq!(told(&hot), ["[kotlin] jdk", "error[E0308]", "e: Dial.kt"]);
        assert_eq!(headline(&hot.failures()), "Build failed — 1 error");

        hot.scenes.set(HotPhase::Watching);
        assert_eq!(told(&hot), ["[kotlin] jdk", "e: Dial.kt"]);
        chip(&hot).get_by_label("Kotlin failed");

        hot.kotlin.set(HotPhase::Watching);
        assert_eq!(told(&hot), ["[kotlin] jdk"]);
        chip(&hot).get_by_label("Config refused");
    }

    #[test]
    fn the_chip_shows_what_is_under_way_before_how_the_other_ended() {
        let reloaded = || HotPhase::Reloaded {
            at: Instant::now(),
            took: Duration::from_secs(1),
        };
        let failed = || HotPhase::Failed(Arc::new(BuildFailure::told("why")));
        let building = || HotPhase::Building {
            since: Instant::now(),
        };
        let stopped = || HotPhase::Stopped {
            why: "no file watcher".to_owned(),
        };
        for (scenes, kotlin, shown) in [
            (HotPhase::Watching, building(), "Building"),
            (reloaded(), building(), "Building"),
            (failed(), building(), "Building"),
            (building(), failed(), "Building"),
            (failed(), reloaded(), "Reloaded"),
            (reloaded(), failed(), "Reloaded"),
            (stopped(), reloaded(), "Reloaded"),
            (failed(), stopped(), "Not watching"),
            (failed(), failed(), "Build failed"),
            (HotPhase::Watching, failed(), "Kotlin failed"),
            (HotPhase::Watching, reloaded(), "Reloaded"),
        ] {
            let hot = HotStatus::posed(scenes);
            hot.kotlin.set(kotlin);
            let text = hot.chip().1.text;
            assert!(text.starts_with(shown), "{text}, not {shown}");
        }
        let hot = HotStatus::posed(failed());
        hot.kotlin.set(reloaded());
        let kotlin = "The composables on screen are as last edited";
        assert_eq!(hot.chip().1.hover, kotlin, "and the scenes are not");

        let hot = HotStatus::new();
        hot.kotlin.set(building());
        assert!(hot.is_moving(), "the seconds it counts have to be drawn");
        hot.kotlin.set(stopped());
        let kotlin = "Editing the composables doesn't rebuild them: no file watcher";
        assert_eq!(hot.chip().1.hover, kotlin);
        hot.scenes.set(stopped());
        let scenes = "Editing the scenes doesn't rebuild them: no file watcher";
        assert_eq!(hot.chip().1.hover, format!("{scenes}\n{kotlin}"));
    }

    #[test]
    fn the_chip_names_what_the_bar_is_headed_by() {
        let restart = || Some(BuildFailure::restart("Compose is now 1.14.0"));
        let refused = || Some(BuildFailure::refused("[kotlin] jdk"));
        let not_loaded = || Some(BuildFailure::not_loaded("undefined symbol"));
        let not_built = || Some(BuildFailure::told("error[E0308]"));
        // The config and the last build of each, and what can't be loaded.
        for (scenes, kotlin, bar, chip) in [
            (
                [refused(), None, None],
                [restart(), None, None],
                "Config refused",
                "Config refused",
            ),
            (
                [refused(), None, not_loaded()],
                [None, None, None],
                "Load failed",
                "Load failed",
            ),
            (
                [refused(), None, not_loaded()],
                [None, not_built(), None],
                "Build failed",
                "Kotlin failed",
            ),
            (
                [None, None, None],
                [restart(), None, not_loaded()],
                "Load failed",
                "Kotlin failed",
            ),
            (
                [None, not_built(), None],
                [None, not_built(), restart()],
                "Build failed",
                "Build failed",
            ),
        ] {
            let opened = |[config, build, load]: [_; 3]| Rebuilds::opened(config, build, load);
            let hot = HotStatus {
                scenes: opened(scenes),
                kotlin: opened(kotlin),
            };
            assert_eq!(headline(&hot.failures()), bar);
            assert_eq!(hot.chip().1.text, chip, "as the bar says {bar}");
        }
    }

    #[test]
    fn the_bar_offers_a_restart_where_only_that_helps() {
        use egui_kittest::kittest::Queryable as _;

        let shown = |hot: &HotStatus, can_restart| {
            let hot = hot.clone();
            let bar = move |ui: &mut egui::Ui, (open, asked): &mut (bool, bool)| {
                *asked |= render_build_bar(ui, &hot, open, can_restart);
            };
            egui_kittest::Harness::new_ui_state(bar, (false, false))
        };
        let label = "Restart gallery";
        let hot = HotStatus::new();
        let why = BuildFailure::restart("The module's libraries changed");
        hot.kotlin.config_waits(Some(why));
        assert_eq!(hot.chip().1.text, "Restart needed");
        assert!(shown(&hot, false).query_by_label(label).is_none());

        let mut bar = shown(&hot, true);
        bar.get_by_label("Restart needed").click();
        bar.run();
        assert_eq!(*bar.state(), (true, false), "the bar opens the report");
        bar.get_by_label("Close").click();
        bar.run();
        bar.get_by_label(label).click();
        bar.run();
        assert_eq!(*bar.state(), (false, true), "and its button does not");

        hot.scenes
            .set(HotPhase::Failed(Arc::new(BuildFailure::told("error"))));
        assert_eq!(headline(&hot.failures()), "Build failed");
        assert!(shown(&hot, true).query_by_label(label).is_some());
        hot.kotlin.config_waits(None);
        assert!(shown(&hot, true).query_by_label(label).is_none());
    }

    #[test]
    fn a_build_is_asked_for_with_nothing_edited() {
        let root = tree("asked", &["src/Dial.kt"]);
        let watching = Watching::of(std::slice::from_ref(&root));
        let (tx, rx) = mpsc::channel();
        let hot = HotStatus::new();
        let watcher = spawn(watching, &hot.kotlin, move |_, by_hand| {
            _ = tx.send(by_hand);
        });
        assert!(watcher.is_running());
        let next = || rx.recv_timeout(Duration::from_secs(10)).expect("a build");
        watcher.rebuild();
        assert!(next(), "by hand");
        fs::write(root.join("src/Dial.kt"), "edited").expect("written");
        assert!(!next(), "for the edit");
        watcher.stop_and_join();

        let refused = Err("inotify watch limit reached".to_owned());
        let watcher = spawn(refused, &hot.kotlin, |_, _| {});
        assert!(!watcher.is_running(), "there is nobody to ask");
    }

    #[test]
    fn what_only_gradle_builds_is_no_edit_of_the_scenes() {
        let files = ["ui/src/Dial.kt", "ui/src/dial.svg", "src/Dial.kt"];
        let root = tree("kotlin", &files);
        let edited = |file: &str, listed: &str| {
            let watching = Watching::of(std::slice::from_ref(&root)).expect("watched");
            let watching = watching.but_kotlin_of(&root.join("ui"), &[root.join(listed)]);
            watching.rebuilds_for(&root.join(file))
        };
        assert!(!edited("ui/src/Dial.kt", "shared"));
        assert!(edited("ui/src/dial.svg", "shared"), "a scene can draw it");
        assert!(edited("src/Dial.kt", "shared"), "it is another's");
        assert!(
            edited("ui/src/Dial.kt", "ui/src/Dial.kt"),
            "a scene reads it"
        );
        assert!(!edited("ui/src/Knob.kt", "ui/src/Dial.kt"));
        assert!(!edited("ui/src/Dial.kt", ""), "it isn't listed by itself");
    }

    #[test]
    fn scenes_that_cannot_be_loaded_are_told_of_until_some_are() {
        use egui_kittest::kittest::Queryable as _;

        let hot = HotStatus::new();
        hot.scenes.set(HotPhase::Swapping {
            since: Instant::now(),
        });
        hot.scenes.not_loaded("undefined symbol".to_owned());
        assert_eq!(told(&hot), ["undefined symbol"]);
        let shown = hot.clone();
        let chip = egui_kittest::Harness::new_ui(move |ui| {
            render_hot_chip(ui, ui.max_rect(), &shown);
        });
        chip.get_by_label("Load failed");

        // As a build that had nothing to compile comes out.
        hot.scenes.set(HotPhase::Watching);
        assert_eq!(told(&hot), ["undefined symbol"]);
        hot.scenes.swapped(SystemTime::now());
        assert_eq!(told(&hot), [""; 0]);
    }

    #[test]
    fn a_dylib_loaded_late_leaves_a_newer_build_be() {
        let under_way = [
            HotPhase::Changed,
            HotPhase::Building {
                since: Instant::now(),
            },
            HotPhase::Stopped {
                why: "no file watcher".to_owned(),
            },
        ];
        for phase in under_way {
            let hot = HotStatus::posed(phase.clone());
            hot.scenes.not_loaded("undefined symbol".to_owned());
            assert_eq!(hot.scenes.phase(), phase, "though it didn't load");
            hot.scenes.swapped(SystemTime::now());
            assert_eq!(hot.scenes.phase(), phase, "though it did");
            assert_eq!(told(&hot), [""; 0]);
        }

        let earlier = SystemTime::now();
        let hot = HotStatus::failing(1, "error[E0308]");
        hot.scenes.swapped(earlier);
        assert_eq!(told(&hot), ["error[E0308]"]);
        assert!(matches!(hot.scenes.phase(), HotPhase::Failed(_)));

        // A `cargo build` by hand, of what the failed one couldn't.
        hot.scenes
            .swapped(SystemTime::now() + Duration::from_secs(1));
        assert_eq!(told(&hot), [""; 0]);
        assert!(matches!(hot.scenes.phase(), HotPhase::Reloaded { .. }));
    }

    #[test]
    fn what_changes_before_the_rebuilds_begin_is_built_once_they_do() {
        let root = tree("early", &["src/button.rs"]);
        let watching = Watching::of(std::slice::from_ref(&root)).expect("watched");
        std::fs::write(root.join("src/button.rs"), "edited").expect("written");

        let (tx, rx) = mpsc::channel();
        let rebuild: RebuildCommand = Box::new(move || {
            _ = tx.send(());
            None
        });
        let watcher = spawn_scenes(Ok(watching), rebuild, &HotStatus::new().scenes);
        rx.recv_timeout(Duration::from_secs(10)).expect("a rebuild");
        watcher.stop_and_join();
    }

    #[test]
    fn an_edit_in_a_directory_that_turned_up_since_is_built() {
        let root = tree("turned-up", &["src/button.rs"]);
        let elsewhere = tree("elsewhere", &["dial.rs"]);
        let (watcher, builds) = watched(&root);

        let (made, moved) = (root.join("made"), root.join("moved"));
        fs::create_dir(&made).expect("made");
        builds("the one made");
        fs::write(made.join("dial.rs"), "// source").expect("written");
        builds("what is in it");

        fs::rename(elsewhere, &moved).expect("moved");
        builds("the one moved here");
        fs::write(moved.join("dial.rs"), "// edited").expect("written");
        builds("what is in that");
        watcher.stop_and_join();
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_in_a_directory_linked_to_since_is_built() {
        let root = tree("linked-to", &["src/button.rs"]);
        let elsewhere = tree("linked-from", &["dial.rs"]);
        let (watcher, builds) = watched(&root);

        std::os::unix::fs::symlink(&elsewhere, root.join("linked")).expect("a link");
        builds("the link");
        fs::write(elsewhere.join("dial.rs"), "// edited").expect("written");
        builds("what is in it");
        watcher.stop_and_join();
    }

    /// A real watcher of `path`, and what waits for the builds of all it has
    /// heard of so far. That panics when there is none, naming what it was for.
    fn watched(path: &Utf8Path) -> (HotWatcher, impl Fn(&str)) {
        let (tx, rx) = mpsc::channel();
        let rebuild: RebuildCommand = Box::new(move || {
            _ = tx.send(());
            None
        });
        let watching = Watching::of(&[path.to_owned()]);
        let watcher = spawn_scenes(watching, rebuild, &HotStatus::new().scenes);
        let builds = move |what: &str| {
            let built = rx.recv_timeout(Duration::from_secs(10));
            built.unwrap_or_else(|_| panic!("no build for {what}"));
            while rx.recv_timeout(QUIET * 3 / 2).is_ok() {}
        };
        (watcher, builds)
    }

    #[test]
    fn what_gradle_writes_is_not_an_edit_to_rebuild_for() {
        let sources = [
            "ui/settings.gradle.kts",
            "ui/catalog/build.gradle.kts",
            "src/build/mod.rs",
        ];
        let root = tree("gradle", &sources);
        for written in [
            "ui/catalog/build/classes/Dial.class",
            "ui/build/reports/problems/problems-report.html",
            "ui/.gradle/x",
            ".kotlin/x",
        ] {
            assert!(!rebuilds_for(&root.join(written)), "{written}");
        }
        for source in sources {
            assert!(rebuilds_for(&root.join(source)), "{source}");
        }
    }

    #[test]
    fn what_is_an_edit_with_gradles_home_set_fixture() {
        let Ok(root) = std::env::var("GALLERY_TEST_WATCHED") else {
            return;
        };
        let root = Utf8PathBuf::from(root);
        let watching = Watching::of(std::slice::from_ref(&root)).expect("watched");
        let mut edits = vec!["src/button.rs", "cache/gradle/profile"];
        edits.retain(|file| watching.rebuilds_for(&root.join(file)));
        let mut children = watched_for(&root);
        children.retain(|(_, mode)| *mode == RecursiveMode::Recursive);
        let children = children.iter().map(|(dir, _)| dir);
        let mut children: Vec<_> = children.filter_map(|child| child.file_name()).collect();
        children.sort_unstable();
        let said = format!("{} in {}", edits.join(" "), children.join(" "));
        fs::write(root.join("edits"), said).expect("written");
    }

    #[test]
    fn what_gradle_keeps_for_every_project_is_not_an_edit() {
        let fixture = "watch::tests::what_is_an_edit_with_gradles_home_set_fixture";
        let edits = |root: &Utf8Path, home: &Utf8Path| {
            let ran = Command::new(std::env::current_exe().expect("test executable"))
                .args(["--exact", fixture])
                .env("GALLERY_TEST_WATCHED", root)
                .env("GRADLE_USER_HOME", home)
                .output()
                .expect("the fixture");
            assert!(ran.status.success(), "{ran:?}");
            let edits = root.join("edits");
            let said = fs::read_to_string(&edits).unwrap_or_else(|_| panic!("no `{fixture}`"));
            fs::remove_file(edits).expect("removed");
            said
        };
        let source = "src/button.rs in cache src";
        let both = "src/button.rs cache/gradle/profile in cache src";

        let root = tree("gradles-home", &["src/button.rs", "cache/gradle/profile"]);
        let home = root.join("cache/gradle");
        assert_eq!(edits(&root, &home), source);
        assert_eq!(edits(&root, &root), both, "the crate is in it");
        assert_eq!(edits(&root, "".into()), both, "it is set to nothing");
        let child = edits(&root, &root.join("cache"));
        assert_eq!(child, "src/button.rs in src", "none of it is watched");

        #[cfg(unix)]
        {
            let linked = |to: &Utf8Path, from: &Utf8Path| {
                let _ = fs::remove_file(from);
                std::os::unix::fs::symlink(to, from).expect("a link");
            };
            let link = root.with_file_name("gallery-watch-gradles-home-link");
            linked(&root, &link);
            assert_eq!(edits(&link, &home), source, "the crate by a link");
            fs::remove_dir_all(&home).expect("removed");
            let home = link.join("cache/gradle");
            assert_eq!(edits(&root, &home), source, "before the first build");

            let disk = tree("gradles-disk", &["gradle/profile"]);
            fs::remove_dir_all(root.join("cache")).expect("removed");
            linked(&disk, &root.join("cache"));
            assert_eq!(edits(&root, &home), source, "a link on the way to it");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_build_comes_to_what_cargos_stream_said_it_did() {
        let hot = HotStatus::new();
        let said = record("error", true, "error[E0308]: mismatched types\n");
        build(
            &stand_in(&format!("printf '%s\\n' '{said}' '{}'", finished(false))),
            &hot.scenes,
            &idle(),
        );

        let failure = failure(hot.scenes.phase());
        assert_eq!(headline(&hot.failures()), "Build failed — 1 error");
        assert!(failure.messages[0].text.contains("mismatched types"));

        let hot = HotStatus::new();
        build(
            &stand_in(&format!(
                "printf '%s\\n' '{}' '{}'",
                artifact(false),
                finished(true)
            )),
            &hot.scenes,
            &idle(),
        );
        assert!(
            matches!(hot.scenes.phase(), HotPhase::Swapping { .. }),
            "a build that came out waits for the dylib to be mapped"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_build_that_rendered_nothing_is_shown_as_what_it_said_on_its_way_out() {
        let hot = HotStatus::new();
        build(
            &stand_in("printf '%s\\n' 'error: failed to parse manifest' >&2; exit 101"),
            &hot.scenes,
            &idle(),
        );

        let failure = failure(hot.scenes.phase());
        assert!(
            failure.messages[0]
                .text
                .contains("failed to parse manifest"),
            "cargo's own last words, which are all there is: {:?}",
            failure.messages
        );
    }

    #[cfg(unix)]
    #[test]
    fn stopping_takes_a_build_down_rather_than_waiting_it_out() {
        let hot = HotStatus::new();
        let watcher = idle();
        let (done, ended) = mpsc::channel();
        let (building, reporting) = (watcher.clone(), hot.scenes.clone());
        thread::spawn(move || {
            build(&stand_in("sleep 30"), &reporting, &building);
            let _ = done.send(());
        });
        under_way(&watcher);

        // On a thread of its own: a stop that blocked on the child it is killing
        // would hang this test rather than fail it.
        thread::spawn(move || watcher.stop());

        ended.recv_timeout(Duration::from_secs(10)).expect(
            "a stopped build ends with the process it started, rather than being waited out",
        );
        assert!(
            !matches!(hot.scenes.phase(), HotPhase::Failed(_)),
            "a build stopped on the way out is not a failure to report"
        );
    }

    #[cfg(unix)]
    #[test]
    fn no_build_starts_once_the_watcher_is_stopped() {
        let dir = tempfile::tempdir().expect("a directory");
        let ran = dir.path().join("ran");
        let script = format!("touch '{}'", ran.display());
        let (hot, watcher) = (HotStatus::new(), idle());
        watcher.stop();
        build(&stand_in(&script), &hot.scenes, &watcher);
        assert!(!ran.exists());
        let phase = hot.scenes.phase();
        assert!(!matches!(phase, HotPhase::Stopped { .. }), "{phase:?}");

        build(&stand_in(&script), &hot.scenes, &idle());
        assert!(ran.exists(), "it does until then");
    }

    /// Wait for the build to have a child of its own to stop, and give up rather than spin forever.
    fn under_way(watcher: &HotWatcher) {
        for _ in 0..500 {
            if watcher
                .building
                .lock()
                .expect("the build in flight")
                .is_some()
            {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("the stand-in build never started");
    }

    /// A build that has said everything it is going to say and is still running
    /// is the shape that used to hang a window on close: the reading was over,
    /// the wait on the process held the lock, and stopping wanted that same lock.
    #[cfg(unix)]
    #[test]
    fn stopping_does_not_wait_on_a_build_that_has_gone_quiet() {
        let watcher = idle();
        let (building, reporting) = (watcher.clone(), HotStatus::new().scenes);
        thread::spawn(move || build(&stand_in("exec >&- 2>&-; sleep 5"), &reporting, &building));
        // Waited out rather than polled for: the reading is over as soon as it starts,
        // so the build holds its child for a moment too short to catch, and what this needs
        // is to be past that — inside the wait, the one point at which the two could contend.
        thread::sleep(Duration::from_millis(300));

        let (done, stopped) = mpsc::channel();
        thread::spawn(move || {
            watcher.stop();
            let _ = done.send(());
        });

        stopped.recv_timeout(Duration::from_secs(2)).expect(
            "stopping returns while the build is still running, or closing a window would \
                     wait out whatever cargo had left to do",
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_build_as_gallery_ends_itself_fixture() {
        let Some(pid) = std::env::var_os("GALLERY_TEST_PID") else {
            return;
        };
        let script = format!("echo $$ > '{}'; exec sleep 60", pid.display());
        let scenes = HotStatus::new().scenes;
        let watcher = spawn_scenes(Watching::of(&[]), stand_in(&script), &scenes);
        watcher.rebuild();
        while !fs::read_to_string(&pid).is_ok_and(|pid| pid.ends_with('\n')) {
            thread::sleep(Duration::from_millis(10));
        }
        crate::kotlin::end(7);
    }

    #[cfg(unix)]
    #[test]
    fn a_build_does_not_outlive_a_gallery_that_ends_itself() {
        let dir = tempfile::tempdir().expect("a directory");
        let pid = dir.path().join("pid");
        let fixture = "watch::tests::a_build_as_gallery_ends_itself_fixture";
        let ended = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", fixture])
            .env("GALLERY_TEST_PID", &pid)
            .status()
            .expect("the fixture");
        assert_eq!(ended.code(), Some(7), "no `{fixture}`");

        let pid = fs::read_to_string(pid).expect("the build's");
        let began = Instant::now();
        let runs = || {
            let asked = Command::new("kill").args(["-0", pid.trim()]).output();
            asked.expect("`kill`").status.success()
        };
        while runs() {
            assert!(began.elapsed() < Duration::from_secs(10), "it goes on");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn orderly_shutdown_joins_an_idle_watcher() {
        let scenes = HotStatus::new().scenes;
        let watcher = spawn_scenes(Watching::of(&[]), stand_in("exit 0"), &scenes);

        watcher.stop_and_join();

        assert!(!watcher.going());
        assert!(watcher.thread.lock().expect("the watcher thread").is_none());
    }

    /// One of cargo's records, as it writes them.
    fn record(level: &str, sited: bool, rendered: &str) -> String {
        serde_json::json!({
            "reason": "compiler-message",
            "message": {
                "level": level,
                "code": sited.then(|| serde_json::json!({ "code": "E0308" })),
                "spans": match sited {
                    true => vec![serde_json::json!({ "line_start": 3 })],
                    false => Vec::new(),
                },
                "rendered": rendered,
            }
        })
        .to_string()
    }

    fn finished(success: bool) -> String {
        serde_json::json!({ "reason": "build-finished", "success": success }).to_string()
    }

    /// A unit cargo built, or found it did not have to.
    fn artifact(fresh: bool) -> String {
        serde_json::json!({ "reason": "compiler-artifact", "fresh": fresh }).to_string()
    }

    /// The failure a phase came to, or a panic naming what it was instead.
    fn failure(phase: HotPhase) -> Arc<BuildFailure> {
        match phase {
            HotPhase::Failed(failure) => failure,
            other => panic!("a build that did not come out is a failure, not {other:?}"),
        }
    }

    #[test]
    fn a_failed_build_is_its_messages_and_a_count_of_the_ones_with_a_site() {
        let mut report = BuildReport::default();
        let said = [
            record("error", true, "error[E0308]: mismatched types\n"),
            record("warning", true, "warning: unused variable\n"),
            // rustc closes with a summary, which restates the count rather than being another
            // place to look: no code, no span.
            record("error", false, "error: aborting due to 1 previous error\n"),
        ];
        for line in &said {
            assert!(report.take(line).is_some(), "each is shown as it lands");
        }
        report.take(&finished(false));
        assert_eq!(report.errors, 1, "the summary is not another error");

        let failure = failure(report.came_to(String::new()));
        let mentions = |text: &str| failure.messages.iter().any(|m| m.text.contains(text));

        assert!(mentions("mismatched types"), "the error");
        assert!(mentions("unused variable"), "and what rustc said around it");
        assert_eq!(headline(&[failure]), "Build failed — 1 error");
    }

    #[test]
    fn a_message_reaches_the_terminal_with_its_escapes_and_the_window_without_them() {
        let mut report = BuildReport::default();
        let coloured = record("warning", false, "\u{1b}[33mwarning\u{1b}[0m: unused\n");

        let shown = report.take(&coloured).expect("a rendered message is shown");

        assert!(shown.contains('\u{1b}'), "the terminal keeps the colour");
        let kept = &report.messages.first().expect("the message").text;
        assert!(
            !kept.contains('\u{1b}'),
            "the window takes the words: {kept:?}"
        );
        assert!(kept.contains("warning: unused"));
    }

    #[test]
    fn a_line_that_is_not_a_record_is_not_shown_and_says_nothing() {
        let mut report = BuildReport::default();
        for line in ["", "not json", r#"{"reason":"compiler-artifact"}"#] {
            assert!(report.take(line).is_none(), "`{line}` is not ours to show");
        }
        assert_eq!(report, BuildReport::default(), "and left nothing behind");
    }

    #[test]
    fn a_build_that_failed_before_it_could_compile_shows_what_cargo_itself_said() {
        let mut report = BuildReport::default();
        report.take(&finished(false));

        let failure = failure(report.came_to("error: failed to parse manifest".to_owned()));

        assert!(
            failure.messages[0]
                .text
                .contains("failed to parse manifest")
        );
        assert_eq!(
            headline(&[failure]),
            "Build failed",
            "nothing rendered a diagnostic, so there is no count to state"
        );
    }

    #[test]
    fn a_build_cargo_never_finished_is_a_failure_rather_than_a_swap_that_never_comes() {
        let failure = failure(BuildReport::default().came_to("killed".to_owned()));
        assert_eq!(failure.errors, 0);
    }

    /// Standing in for cargo is a shell, which takes the flags as its script's.
    #[cfg(unix)]
    #[test]
    fn a_build_run_once_comes_to_its_files_or_to_all_it_said() {
        let run = |script: &str| {
            let mut cargo = Command::new("sh");
            cargo.args(["-c", script]);
            build_once(cargo)
        };
        let made = run(&format!(
            "echo '{}'; echo '{}'",
            r#"{"reason":"compiler-artifact","fresh":true,"filenames":["/t/libui.so"]}"#,
            finished(true)
        ));
        assert_eq!(made, Ok(vec![Utf8PathBuf::from("/t/libui.so")]));

        let manifest = run("echo 'error: failed to parse manifest' >&2; exit 101");
        let said = BuildFailure::told("error: failed to parse manifest");
        assert_eq!(manifest, Err(said));
    }

    #[cfg(unix)]
    #[test]
    fn a_build_without_the_windows_stdin_fixture() {
        if std::env::var_os("GALLERY_TEST_STDIN").is_none() {
            return;
        }
        let mut cargo = Command::new("sh");
        cargo.args(["-c", "cat >&2; exit 1"]);
        assert_eq!(build_once(cargo), Err(BuildFailure::told("")));
    }

    #[cfg(unix)]
    #[test]
    fn a_build_does_not_read_the_windows_stdin() {
        use std::io::Write as _;

        let fixture = "watch::tests::a_build_without_the_windows_stdin_fixture";
        let mut window = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", fixture])
            .env("GALLERY_TEST_STDIN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the fixture");
        let mut stdin = window.stdin.take().expect("a pipe");
        stdin.write_all(b"for the window\n").expect("written");
        drop(stdin);
        let ran = window.wait_with_output().expect("the fixture's end");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "{said}");
        assert!(said.contains("1 passed"), "no `{fixture}`: {said}");
    }

    #[test]
    fn cargos_own_error_is_shown_beside_what_rustc_said() {
        let failing = |level| {
            let mut report = BuildReport::default();
            report.take(&record(level, true, "said by rustc\n"));
            report.take(&finished(false));
            let failure = report.failure("error: failed to run custom build command".to_owned());
            let [_, cargo] = failure.messages.as_slice() else {
                panic!("rustc's and cargo's: {failure:?}");
            };
            assert!(cargo.text.contains("custom build command"));
            cargo.level
        };
        assert_eq!(failing("warning"), MessageLevel::Error, "it is the error");
        assert_eq!(failing("error"), MessageLevel::Note, "it repeats one");
    }

    #[test]
    fn output_that_is_not_utf_8_is_forwarded_to_its_end() {
        let said = b"one\r\n\xff two\nthree\n";
        assert_eq!(forward_output(&said[..], 9), "one\n\u{fffd} two\nthree");
        assert_eq!(forward_output(&said[..], 1), "three");
    }

    #[test]
    fn a_build_that_compiled_something_waits_for_the_swap_it_wrote() {
        let mut report = BuildReport::default();
        report.take(&artifact(false));
        report.take(&finished(true));

        assert!(matches!(
            report.came_to(String::new()),
            HotPhase::Swapping { .. }
        ));
    }

    #[test]
    fn a_build_that_compiled_nothing_says_nothing_rather_than_waiting_on_a_swap() {
        let mut report = BuildReport::default();
        report.take(&artifact(true));
        report.take(&finished(true));

        assert_eq!(
            report.came_to(String::new()),
            HotPhase::Watching,
            "cargo found everything fresh, so the dylib is the one already mapped — a rebuild \
             nobody asked for is a rebuild nobody should be shown"
        );
    }

    #[test]
    fn the_hot_shell_polls_updates_without_the_watcher_locking_egui() {
        use egui_kittest::kittest::Queryable as _;

        // The real HotDylib/Gallery path, waiting on a library that has not been built yet.
        let source = crate::HotDylib::new("gallery-test-missing-scenes", true).unwrap();
        let hot = source.hot.clone().unwrap();
        let mut gallery = crate::Gallery::new(
            source,
            crate::Settings::new(crate::Renderer::Wgpu),
            None,
            None,
        );
        gallery.hot = Some(hot.clone());
        let mut harness = egui_kittest::Harness::builder()
            .with_step_dt(0.01)
            .build_eframe(|cc| {
                crate::install_context(cc, |_| {});
                gallery
            });
        harness.run();

        for (phase, label) in [
            (HotPhase::Changed, "Changed"),
            (
                HotPhase::Building {
                    since: Instant::now(),
                },
                "Building",
            ),
            (
                HotPhase::Swapping {
                    since: Instant::now(),
                },
                "Swapping",
            ),
        ] {
            let worker = harness.ctx.input_mut(|_| {
                let hot = hot.clone();
                let (send, receive) = mpsc::channel();
                let worker = thread::spawn(move || {
                    hot.scenes.set(phase);
                    send.send(()).unwrap();
                });
                assert!(
                    receive.recv_timeout(Duration::from_secs(2)).is_ok(),
                    "the watcher must publish while the UI holds egui's lock",
                );
                worker
            });
            worker.join().unwrap();
            harness.run();
            assert!(
                harness.query_by_label_contains(label).is_some(),
                "the shell should display {label}",
            );
            let output = &harness.output().viewport_output[&egui::ViewportId::ROOT];
            assert!(output.repaint_delay <= Duration::from_millis(200));
        }
    }

    #[test]
    fn a_swap_that_never_comes_is_given_up_on() {
        // Something did compile and the dylib was rewritten, but it came to the same bytes:
        // the reloader hashes it, finds what it already has, and no reload follows.
        let hot = HotStatus::new();
        hot.scenes.set(HotPhase::Swapping {
            since: Instant::now() - SWAP_WAIT,
        });

        hot.settle();

        assert_eq!(
            hot.scenes.phase(),
            HotPhase::Watching,
            "rather than waited on forever"
        );
    }

    #[test]
    fn a_reload_is_timed_from_the_edit_or_a_build_by_hand_and_lapses_on_its_own() {
        const STEP: Duration = Duration::from_millis(30);
        let hot = HotStatus::new();
        let reload = |phases: &[fn() -> HotPhase]| {
            for phase in phases {
                hot.scenes.set(phase());
                thread::sleep(STEP);
            }
            hot.scenes.swapped(SystemTime::now());
            let HotPhase::Reloaded { took, .. } = hot.scenes.phase() else {
                panic!("swapping in the dylib is what reloaded means")
            };
            took
        };
        let changed = || HotPhase::Changed;
        let building = || HotPhase::Building {
            since: Instant::now(),
        };
        let swapping = || HotPhase::Swapping {
            since: Instant::now(),
        };
        // Said again while the edits go on.
        let took = reload(&[changed, changed, building, swapping]);
        assert!(took >= STEP * 4, "{took:?} from the edit");
        let began = Instant::now();
        let took = reload(&[building, swapping]);
        assert!(took >= STEP * 2, "{took:?} from the build");
        assert!(took <= began.elapsed(), "and not from the edit before");

        hot.settle();
        assert!(hot.is_moving(), "shown for a while first");

        hot.scenes.set(HotPhase::Reloaded {
            at: Instant::now() - LINGER,
            took,
        });
        hot.settle();
        assert_eq!(
            hot.scenes.phase(),
            HotPhase::Watching,
            "and lapses once it is read"
        );
    }

    #[test]
    fn a_swap_gallery_did_not_build_is_still_a_reload() {
        // A bare `cargo build` in another terminal writes the same dylib.
        let hot = HotStatus::new();
        hot.scenes.swapped(SystemTime::now());
        assert_eq!(hot.chip().1.text, "Reloaded", "it took no time to tell");
    }

    #[test]
    fn every_phase_says_what_it_is_on_the_chip() {
        let phases = [
            HotPhase::Watching,
            HotPhase::Changed,
            HotPhase::Building {
                since: Instant::now(),
            },
            HotPhase::Swapping {
                since: Instant::now(),
            },
            HotPhase::Reloaded {
                at: Instant::now(),
                took: Duration::from_millis(1_800),
            },
            HotPhase::Failed(Arc::new(BuildFailure {
                errors: 2,
                ..BuildFailure::default()
            })),
            HotPhase::Stopped {
                why: "no file watcher".to_owned(),
            },
        ];
        for (phase, of) in phases
            .into_iter()
            .flat_map(|phase| [(phase.clone(), Half::Scenes), (phase, Half::Kotlin)])
        {
            let chip = hot_chip(&phase, of);
            assert!(!chip.hover.is_empty(), "{phase:?} says more on hover");
            assert!(
                chip.text.starts_with(char::is_uppercase),
                "{phase:?} is start cased, as the controls beside it are: {:?}",
                chip.text
            );
            // Geometric Shapes and Dingbats — where `●◌◐✓✕` live, and where the bundled symbol
            // fallback takes over from the face everything else is set in.
            assert!(
                !chip
                    .text
                    .chars()
                    .any(|c| matches!(c, '\u{25A0}'..='\u{25FF}' | '\u{2700}'..='\u{27BF}')),
                "{phase:?} leaves its mark to the painter: {:?}",
                chip.text
            );
        }
        assert_eq!(
            hot_chip(
                &HotPhase::Reloaded {
                    at: Instant::now(),
                    took: Duration::from_millis(1_800),
                },
                Half::Scenes
            )
            .text,
            "Reloaded · 1.8s",
            "a reload says how long it took, not when it was"
        );
    }
}
