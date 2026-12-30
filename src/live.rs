//! A play on the window's own canvas.
//!
//! The play runs on a thread of its own.
//! Each frame it asks for, [`LivePlugin`] puts its events into the window's next frame and hands back that frame's accessibility tree,
//! which [`LiveDriver`] searches host-side, as the headless driver searches kittest's.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, MutexGuard},
};

use camino::Utf8PathBuf;
use egui::accesskit;

use crate::{
    play::{
        self, BadKnob, By, Cover, Found, PlayDriver, PlayEntry, PlayRun, Quieten, Unlanded,
        log::{Attachment, AttachmentKind, Entry, Kept},
        snapshot::{Ask, Look, Verdict},
    },
    render::KnobOverride,
};

mod course;

use course::Course;
pub(crate) use course::{Control, Standing};

/// What the window and a running play share.
#[derive(Clone, Default)]
pub(crate) struct Bridge(Arc<(Mutex<Shared>, Condvar)>);

#[derive(Default)]
struct Shared {
    life: Life,
    handshake: Handshake,
    next: u64,
    /// Counted up by each start, so the window tells a run
    /// from the one before it even when one ends and
    /// the next starts between two of its frames.
    runs: u64,
    course: Course,
    /// Actions the window's scene reported while the play ran.
    actions: Vec<String>,
    /// Knobs the play set, for the window
    /// to hold from its next frame.
    knobs: Vec<KnobOverride>,
    /// The keys the window's knobs haven't taken yet.
    unlanded: Vec<Unlanded>,
    /// A knob value the window's last frame refused: its key, and why.
    refused: Option<(String, String)>,
    /// Where the window's last frame drew the scene.
    canvas: Option<egui::Rect>,
    /// The widgets the scene made on the window's
    /// last frame, wherever they show.
    scene: HashSet<accesskit::NodeId>,
    /// Releases of what a play held when it ended,
    /// for the window's next frame: left pressed,
    /// they would drag on under the user's pointer.
    release: Vec<egui::Event>,
    log: Vec<Entry>,
    /// How many times over each of a play's frames takes its
    /// 60th of a second, for a reader to follow it; none and one
    /// are both full speed. Kept from one run to the next.
    slow: u32,
    /// Each frame the play drew this run, by its number, with that of the last frame
    /// drawn in its span if it was paced: for a test to measure the pace by.
    #[cfg(test)]
    drew: Vec<(u64, Option<u64>)>,
    /// The window's clock at each frame it drew for this run, by number: kept apart
    /// from the frame it hands the play, for a test to measure the pace by what was drawn.
    #[cfg(test)]
    drawn_at: HashMap<u64, f64>,
}

/// Where the bridge's play is in its life.
#[derive(Default)]
enum Life {
    #[default]
    Idle,
    /// `window` to ask for frames from the play's thread, as egui means it to be used;
    /// none when no window draws them.
    /// Kept no longer than the play runs: the context holds the plugin
    /// and the plugin this bridge, so keeping it would never let the context go.
    Running { window: Option<egui::Context> },
    /// What the play came to, until it is taken.
    Over(PlayRun),
}

impl Life {
    fn running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }

    fn window(&self) -> Option<&egui::Context> {
        match self {
            Self::Running { window } => window.as_ref(),
            Self::Idle | Self::Over(_) => None,
        }
    }
}

/// A frame between the play's thread, which asks for it,
/// and the window, which draws it.
#[derive(Default)]
enum Handshake {
    #[default]
    Idle,
    /// Events for the window's next frame, numbered.
    Asked(u64, Vec<egui::Event>),
    /// The frame drawing the events asked for, until its last pass ends.
    Drawing(u64),
    Drawn(Box<Drawn>),
}

impl Handshake {
    /// Take back the events asked for `frame` before the window takes them;
    /// whether there were any to take back.
    fn withdraw(&mut self, frame: u64) -> bool {
        match std::mem::take(self) {
            Self::Asked(asked, _) if asked == frame => true,
            other => {
                *self = other;
                false
            }
        }
    }

    /// The events asked for, now drawing.
    fn draw(&mut self) -> Option<Vec<egui::Event>> {
        match std::mem::take(self) {
            Self::Asked(frame, events) => {
                *self = Self::Drawing(frame);
                Some(events)
            }
            other => {
                *self = other;
                None
            }
        }
    }

    /// What `frame` came to, once drawn.
    fn take_drawn(&mut self, frame: u64) -> Option<Drawn> {
        match std::mem::take(self) {
            Self::Drawn(drawn) if drawn.frame == frame => Some(*drawn),
            other => {
                *self = other;
                None
            }
        }
    }
}

/// What a frame a play asked for came to.
struct Drawn {
    frame: u64,
    /// A knob value the frame refused: its key, and why.
    refused: Option<(String, String)>,
    tree: Option<accesskit::TreeUpdate>,
    sight: Sight,
    canvas: Option<egui::Rect>,
    scene: HashSet<accesskit::NodeId>,
    pixels_per_point: f32,
    /// The window's clock at this frame, in seconds.
    time: f64,
    /// How long the window's frames take, in seconds.
    frame_time: f64,
}

impl Bridge {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run `entry` on a thread of its own, its frames drawn
    /// by the window `ctx` belongs to, which draws with `renderer`.
    /// With `until`, at full speed to the end of the step at that place in its log, to pause there.
    pub(crate) fn start(
        &self,
        ctx: &egui::Context,
        entry: PlayEntry,
        renderer: &'static str,
        until: Option<usize>,
    ) {
        ctx.enable_accesskit();
        {
            let mut shared = self.lock();
            *shared = Shared {
                life: Life::Running {
                    window: Some(ctx.clone()),
                },
                next: shared.next,
                runs: shared.runs + 1,
                release: std::mem::take(&mut shared.release),
                slow: shared.slow,
                course: Course::start(until),
                ..Shared::default()
            };
        }
        let bridge = self.clone();
        let spawned = std::thread::Builder::new()
            .name("gallery-play".to_owned())
            .spawn(move || {
                let mut driver = LiveDriver {
                    bridge: bridge.clone(),
                    tree: None,
                    sight: Sight::default(),
                    canvas: None,
                    scene: HashSet::new(),
                    pixels_per_point: 1.0,
                    bad_knob: None,
                    sets: 0,
                    renderer,
                    reference: None,
                    held: Vec::new(),
                    pointer: None,
                    modifiers: egui::Modifiers::NONE,
                    gestures: 0,
                    resting: false,
                    frames: 0,
                    failed: None,
                };
                // The play's body catches its own panics;
                // a frame this thread draws for it must not
                // end the thread either, leaving the window
                // to a play that never ends.
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    match driver.draw(Vec::new()) {
                        Ok(()) => play::run(&entry, &mut driver),
                        Err(stopped) => PlayRun {
                            log: Vec::new(),
                            frames: 0,
                            failures: vec![play::PlayError::new(stopped)],
                        },
                    }
                }))
                .unwrap_or_else(|panic| PlayRun {
                    log: bridge.lock().log.clone(),
                    frames: driver.frames,
                    failures: vec![play::panicked(panic)],
                });
                let release = driver.releases(bridge.click_dist());
                let mut shared = bridge.lock();
                shared.course.ended();
                shared.release.extend(release);
                let was = std::mem::replace(&mut shared.life, Life::Over(run));
                if let Some(window) = was.window() {
                    window.request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        if let Err(error) = spawned {
            self.lock().life = Life::Over(PlayRun {
                log: Vec::new(),
                frames: 0,
                failures: vec![play::PlayError::new(format!(
                    "start the play's thread: {error}"
                ))],
            });
        }
    }

    /// A play standing at `log`, running or paused,
    /// or over as `run` says, for a shell scene to show.
    #[cfg(feature = "shell-scenes")]
    pub(crate) fn posed(log: Vec<Entry>, run: Option<PlayRun>, paused: bool) -> Self {
        let bridge = Self::default();
        let mut course = Course::default();
        if paused {
            course.ask(Control::Pause);
            course.park();
        }
        *bridge.lock() = Shared {
            course,
            life: run.map_or(Life::Running { window: None }, Life::Over),
            log,
            ..Shared::default()
        };
        bridge
    }

    /// Go on as `control` says; a stop stands until the next start.
    pub(crate) fn control(&self, control: Control) {
        let mut shared = self.lock();
        shared.course.ask(control);
        self.0.1.notify_all();
        shared.repaint();
    }

    /// Go on at the reader's pace to the end of the step
    /// at `entry` in the log, and pause there.
    pub(crate) fn run_until(&self, entry: usize) {
        let mut shared = self.lock();
        shared.course.run_until(entry);
        self.0.1.notify_all();
        shared.repaint();
    }

    pub(crate) fn running(&self) -> bool {
        self.lock().life.running()
    }

    /// How many times over each of the play's frames takes its 60th of a second now:
    /// the reader's pace, but 1 for a replay on its way to a step.
    fn pace(&self) -> u32 {
        let shared = self.lock();
        shared.course.pace(shared.slow)
    }

    /// How much of the window's clock each of the play's frames takes now, in seconds:
    /// [`PLAY_FRAME_SECONDS`](crate::play::PLAY_FRAME_SECONDS) times the pace. `None` on
    /// a replay's way to a step, which goes as fast as the window draws.
    fn span(&self) -> Option<f64> {
        let shared = self.lock();
        let seconds = f64::from(crate::play::PLAY_FRAME_SECONDS);
        (!shared.course.fast()).then(|| f64::from(shared.course.pace(shared.slow)) * seconds)
    }

    /// How many times over each of a play's frames
    /// takes its 60th of a second, 1 at full speed.
    pub(crate) fn slowed(&self) -> u32 {
        self.lock().slow.max(1)
    }

    /// Have each of a play's frames take its 60th
    /// of a second `by` times over, from its next one on.
    pub(crate) fn slow(&self, by: u32) {
        self.lock().slow = by;
    }

    /// Whether the play has the window's pointer and keys:
    /// running, neither parked nor stopping.
    pub(crate) fn has_window(&self) -> bool {
        self.lock().has_window()
    }

    /// Whether the play waits on a pause;
    /// a pause asked for mid-gesture waits for its end.
    pub(crate) fn paused(&self) -> bool {
        self.lock().course.parked()
    }

    /// How the running play shows, `None` with none running.
    pub(crate) fn standing(&self) -> Option<Standing> {
        let shared = self.lock();
        shared.life.running().then(|| shared.course.standing())
    }

    /// The running or last play's log as it stands.
    pub(crate) fn log(&self) -> Vec<Entry> {
        self.lock().log.clone()
    }

    /// Each frame the running or last run drew, with its span if it was paced; `None` for one
    /// drawn as fast as the window goes, as a replay's on its way to a step, or cut short.
    #[cfg(test)]
    pub(crate) fn spans(&self) -> Vec<Option<Span>> {
        let shared = self.lock();
        let at = |frame| shared.drawn_at[&frame];
        let span = |(own, last): &(u64, Option<u64>)| {
            last.map(|last| Span {
                to_last: at(last) - at(*own),
                idle: last - own,
            })
        };
        shared.drew.iter().map(span).collect()
    }

    /// The play's frame `own` is drawn, its span up to frame `last` if it was paced: kept for a test.
    #[cfg(test)]
    fn drew(&self, own: u64, last: Option<u64>) {
        self.lock().drew.push((own, last));
    }

    #[cfg(not(test))]
    fn drew(&self, _: u64, _: Option<u64>) {}

    pub(crate) fn clear_log(&self) {
        self.lock().log.clear();
    }

    /// The last play's outcome, once it is over.
    pub(crate) fn take_run(&self) -> Option<PlayRun> {
        let mut shared = self.lock();
        match std::mem::take(&mut shared.life) {
            Life::Over(run) => Some(run),
            going => {
                shared.life = going;
                None
            }
        }
    }

    /// The knobs a running play set since the last frame.
    pub(crate) fn take_knobs(&self) -> Vec<KnobOverride> {
        std::mem::take(&mut self.lock().knobs)
    }

    /// What the window's knobs made of the play's values this frame:
    /// the keys yet to land, and a value refused, by its key, if one was.
    pub(crate) fn held(&self, unlanded: Vec<Unlanded>, refused: Option<(String, String)>) {
        let mut shared = self.lock();
        shared.unlanded = unlanded;
        shared.refused = refused;
    }

    /// How far the window's pointer may move between a press and its release
    /// and still click.
    fn click_dist(&self) -> f32 {
        self.lock().life.window().map_or(DEFAULT_CLICK_DIST, |ctx| {
            ctx.options(|options| options.input_options.max_click_dist)
        })
    }

    /// Where the window draws the scene this frame,
    /// the only part a play's gestures may reach.
    pub(crate) fn report_canvas(&self, canvas: egui::Rect) {
        self.lock().canvas = Some(canvas);
    }

    /// The widgets the scene made this frame, wherever they show:
    /// a play reaches them, and nothing else of the window.
    pub(crate) fn report_scene(&self, scene: HashSet<accesskit::NodeId>) {
        self.lock().scene = scene;
    }

    /// Actions the window's scene reported this frame, for a running play.
    pub(crate) fn report(&self, actions: &[String]) {
        let mut shared = self.lock();
        if shared.life.running() {
            shared.actions.extend_from_slice(actions);
        }
    }

    /// Wait while a pause is asked, parked.
    fn park<'s>(&'s self, mut shared: MutexGuard<'s, Shared>) -> MutexGuard<'s, Shared> {
        // Parked again on each wake: a resume
        // and a new pause can both come before it.
        while shared.course.control() == Control::Pause {
            if shared.course.park() {
                shared.repaint();
            }
            shared = self
                .0
                .1
                .wait(shared)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        shared
    }

    /// Draw a frame with `events` and wait for what it came to.
    /// A pause holds it first only where it `may_pause`: between gestures, not inside one.
    fn frame(&self, events: Vec<egui::Event>, may_pause: bool) -> Result<Drawn, Stopped> {
        let woken = &self.0.1;
        let mut shared = self.lock();
        if may_pause {
            shared = self.park(shared);
        }
        if shared.course.control() == Control::Stop {
            return Err(Stopped { delivered: false });
        }
        let frame = shared.next;
        shared.next += 1;
        shared.handshake = Handshake::Asked(frame, events);
        shared.repaint();
        loop {
            if shared.course.control() == Control::Stop {
                return Err(Stopped {
                    delivered: !shared.handshake.withdraw(frame),
                });
            }
            if let Some(drawn) = shared.handshake.take_drawn(frame) {
                return Ok(drawn);
            }
            shared = woken
                .wait(shared)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

impl Shared {
    /// Whether the play has the window:
    /// running, neither parked nor stopping.
    fn has_window(&self) -> bool {
        self.life.running() && !self.course.parked() && self.course.control() != Control::Stop
    }

    /// Have the window draw again, to show what changed or to draw a frame asked for.
    fn repaint(&self) {
        if let Some(window) = self.life.window() {
            window.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    fn answer(&mut self, asked: Asked) {
        match asked {
            Asked::Nothing => {}
            Asked::Stop => self.course.ask(Control::Stop),
            Asked::Pause => self.course.ask(Control::Pause),
            Asked::Resume => self.course.ask(Control::Run),
        }
    }
}

/// What the user's keys ask of a running play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    Nothing,
    Stop,
    Pause,
    Resume,
}

impl Asked {
    /// What `self` and then `later` ask together: a stop stands.
    fn then(self, later: Self) -> Self {
        match (self, later) {
            (Self::Stop, _) | (_, Self::Nothing) => self,
            _ => later,
        }
    }
}

/// Escape stops a play, Space pauses it, or resumes it once a pause is `pause_asked`;
/// what `users` hold down in `window` says a press from its repeats.
fn asked_by(
    event: &egui::Event,
    pause_asked: bool,
    window: egui::ViewportId,
    users: &mut Users,
) -> Option<Asked> {
    let egui::Event::Key {
        key: key @ (egui::Key::Escape | egui::Key::Space),
        physical_key,
        pressed,
        ..
    } = event
    else {
        return None;
    };
    let first = users.pressing(
        window,
        Keyed {
            key: *key,
            physical_key: *physical_key,
        },
        *pressed,
    );
    Some(match (first, *key, pause_asked) {
        (false, ..) => Asked::Nothing,
        (true, egui::Key::Escape, _) => Asked::Stop,
        (true, _, true) => Asked::Resume,
        (true, _, false) => Asked::Pause,
    })
}

fn press(down: &mut Vec<egui::Key>, key: egui::Key, pressed: bool) {
    down.retain(|was| *was != key);
    if pressed {
        down.push(key);
    }
}

/// A key event's key, as egui-winit names it from what it types,
/// and its physical key, if winit has one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Keyed {
    key: egui::Key,
    physical_key: Option<egui::Key>,
}

impl Keyed {
    /// The key `event` presses or lets go of, and whether it presses.
    fn of(event: &egui::Event) -> Option<(Self, bool)> {
        match event {
            egui::Event::Key {
                key,
                physical_key,
                pressed,
                ..
            } => Some((
                Self {
                    key: *key,
                    physical_key: *physical_key,
                },
                *pressed,
            )),
            _ => None,
        }
    }

    /// The key by its physical key, the same for its press and its release:
    /// by name, Shift+1 is pressed as "!", but let go of after Shift as "1".
    /// egui-winit gives a key and its numpad twin, such as 1 or Enter, the same one.
    fn at(self) -> egui::Key {
        self.physical_key.unwrap_or(self.key)
    }
}

/// Whether `event` is the text of a key press `after` one kept from the window
/// that [types](types_text).
fn typed(event: &egui::Event, after: bool) -> bool {
    after && matches!(event, egui::Event::Text(_))
}

/// Whether egui-winit types text for `event`, sent as the event right after it:
/// a press of a character key, with no command held.
fn types_text(event: &egui::Event) -> bool {
    use egui::Key as K;
    let egui::Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return false;
    };
    // Letters and digits are the keys named by one character.
    let character = key.name().chars().count() == 1
        || matches!(
            key,
            K::Space
                | K::Colon
                | K::Comma
                | K::Minus
                | K::Period
                | K::Plus
                | K::Equals
                | K::Semicolon
                | K::Backslash
                | K::Slash
                | K::Pipe
                | K::Questionmark
                | K::Exclamationmark
                | K::OpenBracket
                | K::CloseBracket
                | K::OpenCurlyBracket
                | K::CloseCurlyBracket
                | K::Backtick
                | K::Quote
                | K::IntlBackslash
        );
    character && !(modifiers.command || modifiers.ctrl || modifiers.mac_cmd)
}

/// A clipboard chord, which egui-winit sends as an event of its own
/// in place of its key's press: only the key's release says it is let go of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Chord {
    Cut,
    Copy,
    Paste,
}

impl Chord {
    fn of(event: &egui::Event) -> Option<Self> {
        match event {
            egui::Event::Cut => Some(Self::Cut),
            egui::Event::Copy => Some(Self::Copy),
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => Some(Self::Paste),
            _ => None,
        }
    }

    /// The keys that make it, as egui-winit's `is_cut_command` and its kin have them:
    /// Delete and Insert only on Windows.
    fn keys(self) -> &'static [egui::Key] {
        const WINDOWS: bool = cfg!(target_os = "windows");
        match self {
            Self::Cut if WINDOWS => &[egui::Key::Cut, egui::Key::X, egui::Key::Delete],
            Self::Cut => &[egui::Key::Cut, egui::Key::X],
            Self::Copy if WINDOWS => &[egui::Key::Copy, egui::Key::C, egui::Key::Insert],
            Self::Copy => &[egui::Key::Copy, egui::Key::C],
            Self::Paste if WINDOWS => &[egui::Key::Paste, egui::Key::V, egui::Key::Insert],
            Self::Paste => &[egui::Key::Paste, egui::Key::V],
        }
    }
}

/// A frame of a stopped play: whether its events reached the window before the stop.
struct Stopped {
    delivered: bool,
}

/// Why a stopped play's frame wasn't drawn.
const STOPPED: &str = "the play was stopped";

/// egui's default `max_click_dist`, should the bridge hold no window.
const DEFAULT_CLICK_DIST: f32 = 6.0;

/// The pointer at `pos` goes out and back, before a button held is let go of
/// without a click: egui counts none once a press has moved past `click_dist`,
/// and twice that from `pos` is past it from a press anywhere within it.
/// Back again, a dragged widget ends where it was.
fn away_and_back(pos: egui::Pos2, click_dist: f32) -> [egui::Event; 2] {
    [
        egui::Event::PointerMoved(pos + egui::vec2(2.0 * click_dist + 1.0, 0.0)),
        egui::Event::PointerMoved(pos),
    ]
}

/// Whether a play is running in the window,
/// or was in the frame before.
#[cfg(any(feature = "kotlin", test))]
pub(crate) fn playing(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(playing_id()))
        .unwrap_or(false)
}

pub(crate) fn note_playing(ctx: &egui::Context, playing: bool) {
    ctx.data_mut(|data| data.insert_temp(playing_id(), playing));
}

fn playing_id() -> egui::Id {
    egui::Id::unique("gallery-playing")
}

/// The window's side of a [`Bridge`]: a play's events
/// into a frame, and that frame's tree out.
pub(crate) struct LivePlugin {
    bridge: Bridge,
    /// The viewports whose passes are open:
    /// another window's pass can run inside the canvas's.
    passes: Vec<egui::ViewportId>,
    /// What of the user's input the window holds down.
    users: Users,
    /// The run going on last frame.
    took: Option<Takeover>,
    /// The last frame a run went on in.
    ran_in: Option<u64>,
    /// Whether a run went on in this frame or the one before.
    playing: bool,
    /// Whether a selection that settles in this pass is a play's.
    plays_selection: bool,
}

/// What the window keeps of a run while it goes on.
struct Takeover {
    /// The run, by its count.
    run: u64,
    /// Whether the play had the pointer last frame:
    /// running, neither parked nor stopping.
    had_pointer: bool,
    /// The widget with focus when the play parked,
    /// to give it back on resume.
    focus: Option<egui::Id>,
    /// Whether the user's keys and modifiers are still to be let go of.
    keys_owed: bool,
    /// Where the window last heard the play's pointer go,
    /// to put it back when the play takes over again:
    /// parked, the user's pointer moves it.
    plays_pointer: Option<egui::Pos2>,
    /// Whether the play holds a button of its
    /// pointer down, as the window last heard.
    plays_pressing: bool,
    /// What to do with the focus once the window's own pass begins:
    /// before then, egui's memory may still point at another window's.
    focusing: Focusing,
    /// egui's `zoom_with_keyboard` as it was before the run:
    /// a zoom asked in any window rescales the canvas under the play.
    zoom: bool,
}

/// What [`LivePlugin`] does with the focus as the window's pass begins.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Focusing {
    #[default]
    Nothing,
    /// The play parked: note what has focus.
    Note,
    /// The play takes over again: a click on Resume took the scene's focus away.
    GiveBack,
}

/// What of the user's input the window holds down, as egui last heard of it.
#[derive(Default)]
struct Users {
    /// Buttons whose press reached the window,
    /// so their release does too, wherever it lands.
    buttons: Vec<egui::PointerButton>,
    /// Keys whose press reached the window, by name, as egui holds them down:
    /// one pressed as "1" and repeated after Shift as "!" is held under both.
    keys: Vec<Keyed>,
    /// The modifiers the user holds, heard of or not.
    modifiers: egui::Modifiers,
    /// Whether the window has focus, as last heard of while a play ran:
    /// losing it would drop the keys and modifiers the play holds.
    focused: Option<bool>,
    /// The keys down in each window, heard of or not, by [physical key](Keyed::at),
    /// to tell a press from its repeats: egui only tells them apart later,
    /// once the frame begins.
    down: Vec<(egui::ViewportId, egui::Key)>,
    /// Keys, by physical key, whose press a play took, or that were let go of
    /// for the window while still held: the window would take
    /// a repeat for a fresh press, even once the play is over.
    taken: Vec<egui::Key>,
    /// Clipboard chords a play took, kept from the window as `taken` keys are,
    /// until one of their keys is let go of.
    chords: Vec<Chord>,
    /// Where the user's pointer was last, heard of or not.
    pointer: Option<egui::Pos2>,
    /// Whether the user's pointer has left the window since.
    gone: bool,
}

impl Users {
    /// Keep track of what `events`, all reaching the window, press and release.
    fn heard(&mut self, events: &[egui::Event]) {
        for event in events {
            match event {
                egui::Event::PointerButton {
                    button, pressed, ..
                } => {
                    self.buttons.retain(|was| was != button);
                    if *pressed {
                        self.buttons.push(*button);
                    }
                }
                egui::Event::ModifiersChanged(modifiers) => self.modifiers = *modifiers,
                egui::Event::WindowFocused(false) => self.keys.clear(),
                _ => {}
            }
            if let Some((key, pressed)) = Keyed::of(event) {
                self.keys.retain(|was| was.key != key.key);
                if pressed {
                    self.keys.push(key);
                }
            }
            self.moved(event);
        }
    }

    /// Keep track of a key the play takes from the window, pressed or not;
    /// whether it is a press rather than a repeat.
    fn pressing(&mut self, window: egui::ViewportId, key: Keyed, pressed: bool) -> bool {
        let first = self.went(window, key, pressed);
        // A repeat of a press the window heard leaves its release to the window.
        if first {
            press(&mut self.taken, key.at(), true);
        } else if !pressed {
            self.released(key);
        }
        first
    }

    /// Keep track of `key` going down in `window`, or up in all of them;
    /// whether it went down afresh.
    fn went(&mut self, window: egui::ViewportId, key: Keyed, pressed: bool) -> bool {
        let first = pressed && !self.down.contains(&(window, key.at()));
        if first {
            self.down.push((window, key.at()));
        } else if !pressed {
            self.down.retain(|(_, was)| *was != key.at());
        }
        first
    }

    /// `key` is let go of: neither it nor a chord it makes is taken any more.
    fn released(&mut self, key: Keyed) {
        self.taken.retain(|was| *was != key.at());
        self.chords.retain(|chord| !chord.keys().contains(&key.key));
    }

    /// Whether the window is kept from hearing `key`,
    /// [taken](Self::taken) by itself or by a chord it makes.
    fn held_back(&self, key: Keyed) -> bool {
        self.taken.contains(&key.at())
            || self
                .chords
                .iter()
                .any(|chord| chord.keys().contains(&key.key))
    }

    /// Keep track of where `event` leaves the user's pointer.
    fn moved(&mut self, event: &egui::Event) {
        match event {
            egui::Event::PointerMoved(at) | egui::Event::PointerButton { pos: at, .. } => {
                self.pointer = Some(*at);
                self.gone = false;
            }
            egui::Event::PointerGone => self.gone = true,
            _ => {}
        }
    }

    /// The user's pointer as the window should have it again, the play over.
    fn pointer_back(&self) -> egui::Event {
        match self.pointer {
            Some(at) if !self.gone => egui::Event::PointerMoved(at),
            _ => egui::Event::PointerGone,
        }
    }

    /// Drop from `events` what is left of the presses a play [took](Self::taken),
    /// the text their repeats type with them, as `window` hears them.
    fn drop_taken(&mut self, events: &mut Vec<egui::Event>, window: egui::ViewportId) {
        let mut typing = false;
        for event in std::mem::take(events) {
            if event == egui::Event::WindowFocused(false) {
                self.lost_focus(window);
            }
            self.heard_key(window, &event);
            let (keep, types) = match Keyed::of(&event) {
                Some((key, pressed)) => {
                    let held = self.held_back(key);
                    if !pressed {
                        self.released(key);
                    }
                    (!held, held && types_text(&event))
                }
                None => {
                    let chord = Chord::of(&event).is_some_and(|chord| self.chords.contains(&chord));
                    (!chord && !typed(&event, typing), false)
                }
            };
            typing = types;
            if keep {
                events.push(event);
            }
        }
    }

    /// Keep track of the key `event` presses or lets go of in `window`:
    /// one held into a run repeats, and one let go of is pressed anew.
    fn heard_key(&mut self, window: egui::ViewportId, event: &egui::Event) {
        if let Some((key, pressed)) = Keyed::of(event) {
            // Taken but not down, it was let go of as its window [lost focus](Self::lost_focus).
            if self.went(window, key, pressed) {
                self.taken.retain(|was| *was != key.at());
            }
        }
    }

    /// Forget the keys held in `window`, as egui does once it loses focus:
    /// on Wayland and macOS, a key let go of elsewhere sends no release.
    /// A taken key stays taken until pressed anew, as Windows sends
    /// its release once the focus is already lost.
    fn lost_focus(&mut self, window: egui::ViewportId) {
        self.down.retain(|(was, _)| *was != window);
        // Only the main window's run takes chords.
        if window == egui::ViewportId::ROOT {
            self.chords.clear();
        }
    }

    /// Let go, for the window, of what the user holds, as a play takes over:
    /// a held button would drag along with the play's pointer.
    ///
    /// `keys` too at a run's first take-over, as the keyboard
    /// is the play's from then on.
    ///
    /// A button is let go of with no click, as a still pointer
    /// would make one, and where the pointer was last seen
    /// if it has left the window since.
    fn let_go(
        &mut self,
        pointer: Option<egui::Pos2>,
        keys: bool,
        click_dist: f32,
    ) -> Vec<egui::Event> {
        let pos = pointer.or(self.pointer).unwrap_or_default();
        let mut released: Vec<egui::Event> = Vec::new();
        if !self.buttons.is_empty() {
            released.extend(away_and_back(pos, click_dist));
        }
        released.extend(
            self.buttons
                .drain(..)
                .map(|button| egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }),
        );
        if keys {
            released.extend(self.let_go_of_keys());
            if !self.modifiers.is_none() {
                released.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            }
        }
        released
    }

    /// Let go of the keys the window holds; one the user still holds is taken
    /// from then on, or its next repeat would reach the window as a fresh press.
    fn let_go_of_keys(&mut self) -> Vec<egui::Event> {
        let released: Vec<egui::Event> = self
            .keys
            .iter()
            .map(|key| egui::Event::Key {
                key: key.key,
                physical_key: key.physical_key,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect();
        for key in self.keys.drain(..) {
            if self.down.contains(&(egui::ViewportId::ROOT, key.at())) {
                press(&mut self.taken, key.at(), true);
            }
        }
        released
    }
}

impl LivePlugin {
    pub(crate) fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            passes: Vec::new(),
            users: Users::default(),
            took: None,
            ran_in: None,
            playing: false,
            plays_selection: false,
        }
    }
}

impl egui::Plugin for LivePlugin {
    fn debug_name(&self) -> &'static str {
        "gallery-live"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.passes.push(input.viewport_id);
        let mut shared = self.bridge.lock();
        let pause_asked = shared.course.control() == Control::Pause;
        if input.viewport_id != egui::ViewportId::ROOT {
            // Another window's pointer is its own,
            // but Escape and Space answer for the play there too.
            let window = input.viewport_id;
            if shared.life.running() {
                let mut asked = Asked::Nothing;
                let users = &mut self.users;
                let mut typing = false;
                input.events.retain(|event| {
                    if *event == egui::Event::WindowFocused(false) {
                        users.lost_focus(window);
                    }
                    // Escape or Space let go of reaches this window, unless the play took its press.
                    let heard = Keyed::of(event)
                        .is_some_and(|(key, pressed)| !pressed && !users.held_back(key));
                    let (keep, types) = match asked_by(event, pause_asked, window, users) {
                        Some(by) => {
                            asked = asked.then(by);
                            (heard, types_text(event))
                        }
                        None => {
                            users.heard_key(window, event);
                            // A key taken in the main window can be let go of in this one.
                            let keep = match Keyed::of(event) {
                                Some((key, false)) => {
                                    let heard = !users.held_back(key);
                                    users.released(key);
                                    heard
                                }
                                _ => !typed(event, typing),
                            };
                            (keep, false)
                        }
                    };
                    typing = types;
                    keep
                });
                shared.answer(asked);
                self.bridge.0.1.notify_all();
            } else {
                self.users.drop_taken(&mut input.events, window);
            }
            return;
        }
        let mut pointer = ctx.input_for(egui::ViewportId::ROOT, |input| input.pointer.latest_pos());
        if shared.life.running() {
            let lock = Lock {
                canvas: shared.canvas,
                parked: shared.course.parked(),
                pause_asked,
                pointer,
            };
            let asked;
            (asked, pointer) = keep_users(input, &lock, &mut self.users);
            shared.answer(asked);
            self.bridge.0.1.notify_all();
        }
        let run = shared.life.running().then_some(shared.runs);
        let ran = self.took.as_ref().map(|took| took.run);
        let started = run.is_some() && run != ran;
        let over = if run == ran { None } else { self.took.take() };
        // By frames, as a run can end between two passes of one.
        let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
        if run.is_some() {
            // Noted now, as the play may be over by the end of this pass.
            self.ran_in = Some(frame);
        }
        self.playing = self.ran_in.is_some_and(|ran_in| frame <= ran_in + 1);
        note_playing(ctx, self.playing);
        // What was selected before it stops or ends can settle just after:
        // the user's own if it was parked, else the play's.
        self.plays_selection = if run.is_some() && shared.course.control() != Control::Stop {
            !shared.course.parked()
        } else {
            self.plays_selection && self.playing
        };
        // Never taken over, the window still holds the keys it heard pressed before the run;
        // let go of before this frame's own are heard, or a key pressed now would go too.
        let owed = if over.as_ref().is_some_and(|over| over.keys_owed) {
            self.users.let_go_of_keys()
        } else {
            Vec::new()
        };
        if !shared.life.running() {
            self.users
                .drop_taken(&mut input.events, egui::ViewportId::ROOT);
            self.users.heard(&input.events);
        }
        // What the play let go of goes before the user's own input of this frame,
        // and what was held back of the user's while it ran goes after the play's.
        let mut first = std::mem::take(&mut shared.release);
        if let Some(over) = over {
            first.extend(owed);
            // What the user did with the modifiers and the pointer meanwhile went unheard.
            first.push(egui::Event::ModifiersChanged(self.users.modifiers));
            first.push(self.users.pointer_back());
            first.extend(self.users.focused.take().map(egui::Event::WindowFocused));
            ctx.options_mut(|options| options.zoom_with_keyboard = over.zoom);
        }
        if let Some(run) = run.filter(|_| started) {
            self.took = Some(Takeover {
                run,
                had_pointer: false,
                focus: None,
                // Owed until the play first takes over,
                // which a run parked from its start puts off.
                keys_owed: true,
                plays_pointer: None,
                plays_pressing: false,
                focusing: Focusing::Nothing,
                zoom: ctx.options(|options| options.zoom_with_keyboard),
            });
            ctx.options_mut(|options| options.zoom_with_keyboard = false);
        }
        input.events.splice(0..0, first);
        let Some(took) = &mut self.took else {
            return;
        };
        // A stopping play takes nothing over: the user's drag goes on.
        let has_pointer = shared.has_window();
        if has_pointer && !took.had_pointer {
            let click_dist = ctx.options(|options| options.input_options.max_click_dist);
            let released =
                self.users
                    .let_go(pointer, std::mem::take(&mut took.keys_owed), click_dist);
            input.events.extend(released);
            if !started {
                took.focusing = Focusing::GiveBack;
                // What the play does next may hang on its pointer, such as a hover's tooltip.
                input
                    .events
                    .extend(took.plays_pointer.map(egui::Event::PointerMoved));
            }
        }
        if shared.course.parked() && took.had_pointer {
            took.focusing = Focusing::Note;
        }
        took.had_pointer = has_pointer;
        if shared.course.control() != Control::Stop
            && let Some(events) = shared.handshake.draw()
        {
            for event in &events {
                if let egui::Event::PointerMoved(at) | egui::Event::PointerButton { pos: at, .. } =
                    event
                {
                    took.plays_pointer = Some(*at);
                }
                if let egui::Event::PointerButton { pressed, .. } = event {
                    took.plays_pressing = *pressed;
                }
            }
            input.events.extend(events);
        }
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let Some(took) = &mut self.took else {
            return;
        };
        // The play's pointer, as its recording draws it: the reader's own is not the one
        // the play moves, so without this nothing shows where a play points or presses.
        // A cursor that cannot be read is the recording's to report.
        if let Some(at) = took.plays_pointer
            && let Ok(cursor) = crate::render::cursor()
        {
            let over =
                egui::LayerId::new(egui::Order::Debug, egui::Id::unique("gallery-play-pointer"));
            cursor.paint(&ctx.layer_painter(over), at, took.plays_pressing);
        }
        match std::mem::take(&mut took.focusing) {
            Focusing::Nothing => {}
            Focusing::Note => took.focus = ctx.memory(|memory| memory.focused()),
            Focusing::GiveBack => {
                if let Some(focused) = took.focus.take() {
                    ctx.memory_mut(|memory| memory.request_focus(focused));
                }
            }
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if self.passes.pop() != Some(egui::ViewportId::ROOT) {
            return;
        }
        // What a play selects isn't for the user's middle click to paste.
        // egui takes it for reported, though, and won't report it again
        // if the user then selects the same in the same text field.
        if self.plays_selection {
            output
                .platform_output
                .commands
                .retain(|command| !matches!(command, egui::OutputCommand::TextSelectionSettled(_)));
        }
        // A link a play clicks must not bring up the user's browser.
        // The component may follow it frames later, even with the play paused,
        // when the user can't click one: links show on the canvas alone.
        if self.playing {
            output
                .platform_output
                .commands
                .retain(|command| !matches!(command, egui::OutputCommand::OpenUrl(_)));
        }
        let mut shared = self.bridge.lock();
        let Handshake::Drawing(frame) = shared.handshake else {
            return;
        };
        // A pass about to be discarded isn't the frame anyone sees;
        // egui draws the next one within the same run.
        // At the pass limit egui still records the request, but paints the pass.
        let passes = output.platform_output.num_completed_passes;
        if output.platform_output.requested_discard()
            && passes < ctx.options(|options| options.max_passes.get())
        {
            return;
        }
        #[cfg(test)]
        shared.drawn_at.insert(frame, ctx.input(|input| input.time));
        let refused = shared.refused.take();
        shared.handshake = Handshake::Drawn(Box::new(Drawn {
            frame,
            refused,
            tree: output.platform_output.accesskit_update.clone(),
            sight: sight(ctx),
            canvas: shared.canvas,
            scene: shared.scene.clone(),
            pixels_per_point: ctx.pixels_per_point(),
            time: ctx.input(|input| input.time),
            frame_time: f64::from(ctx.input(|input| input.stable_dt)),
        }));
        drop(shared);
        self.bridge.0.1.notify_all();
    }
}

/// A paced frame's span, as the window drew it: for a test to measure the pace by.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    /// The window's clock from the frame to the last drawn in its span:
    /// a window's frame short of all it took.
    pub(crate) to_last: f64,
    /// The idle frames drawn in it, the play asking for no other meanwhile.
    pub(crate) idle: u64,
}

/// Whether a play's frame has taken its `span` of the window's clock, having `covered` that much
/// to the start of the window's next frame, its frames `frame_time` long: to the frame that
/// starts nearest the span, so a display a little off 60 Hz still draws one frame for each.
fn spanned(covered: f64, span: f64, frame_time: f64) -> bool {
    covered >= span - frame_time / 2.0
}

/// How much of the window's clock a play's frame has taken so far.
struct Pacing {
    /// The window's clock at the play's frame.
    began: f64,
    /// How long the window's frames take, as its last one told.
    frame_time: f64,
    /// The window's clock from the play's frame to the start
    /// of the window's next, which starts the play's next one
    /// if no idle frame comes first.
    covered: f64,
    /// The last frame drawn in the span, for a test.
    last: u64,
}

impl Pacing {
    fn new(drawn: &Drawn) -> Self {
        Self {
            began: drawn.time,
            frame_time: drawn.frame_time,
            covered: drawn.frame_time,
            last: drawn.frame,
        }
    }

    fn spanned(&self, span: f64) -> bool {
        spanned(self.covered, span, self.frame_time)
    }

    /// An idle frame drawn in the span, read off the window's clock rather than counted:
    /// the window draws frames of its own between the play's.
    fn idle(&mut self, drawn: &Drawn) {
        self.frame_time = drawn.frame_time;
        self.last = drawn.frame;
        self.covered = drawn.time - self.began + self.frame_time;
    }
}

/// What a running play leaves the user.
struct Lock {
    canvas: Option<egui::Rect>,
    parked: bool,
    pause_asked: bool,
    /// Where egui's pointer was before this frame.
    pointer: Option<egui::Pos2>,
}

/// Strip the user's input, before the play's own is added,
/// to what can't reach the scene, keeping `users` to what does;
/// what Escape or Space asked of the play, and where egui's pointer
/// is once what got through has moved it.
///
/// The canvas is the play's alone, and so is the keyboard:
/// Escape stops the play, Space pauses it or resumes it.
///
/// egui has one pointer, which the user and the play share,
/// so while the play goes on none of the user's pointer gets through:
/// any of it would move or end the play's gestures, and the play's
/// would spoil the user's clicks.
///
/// Parked between gestures, the pointer works anywhere
/// but the canvas, and so does the wheel.
fn keep_users(
    input: &mut egui::RawInput,
    lock: &Lock,
    users: &mut Users,
) -> (Asked, Option<egui::Pos2>) {
    let outside = |at: egui::Pos2| lock.canvas.is_none_or(|canvas| !canvas.contains(at));
    let mut pointer = lock.pointer;
    let mut asked = Asked::Nothing;
    // A file says nothing of where it is dropped, and only a scene takes one.
    input.dropped_files.clear();
    input.hovered_files.clear();
    input.events.retain(|event| {
        if let Some(by) = asked_by(event, lock.pause_asked, egui::ViewportId::ROOT, users) {
            asked = asked.then(by);
            return false;
        }
        if let Some(chord) = Chord::of(event) {
            if !users.chords.contains(&chord) {
                users.chords.push(chord);
            }
            return false;
        }
        if let Some((key, pressed)) = Keyed::of(event) {
            users.pressing(egui::ViewportId::ROOT, key, pressed);
            return false;
        }
        users.moved(event);
        match event {
            egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                ..
            } => {
                let keep = lock.parked && outside(*pos);
                if keep {
                    users.buttons.push(*button);
                    pointer = Some(*pos);
                }
                keep
            }
            egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                ..
            } => {
                let keep = users.buttons.contains(button);
                if keep {
                    users.buttons.retain(|was| was != button);
                    pointer = Some(*pos);
                }
                keep
            }
            egui::Event::PointerMoved(at) => {
                let keep = lock.parked && outside(*at);
                if keep {
                    pointer = Some(*at);
                }
                keep
            }
            egui::Event::MouseWheel { .. } => lock.parked && pointer.is_some_and(outside),
            egui::Event::MiddleClickPaste { pos, .. } => lock.parked && outside(*pos),
            egui::Event::PointerGone => {
                if lock.parked {
                    pointer = None;
                }
                lock.parked
            }
            egui::Event::ModifiersChanged(modifiers) => {
                users.modifiers = *modifiers;
                false
            }
            egui::Event::WindowFocused(focused) => {
                users.focused = Some(*focused);
                // `keys` stays: egui only forgets its own once this reaches it,
                // which a focus regained meanwhile takes the place of.
                if !*focused {
                    users.lost_focus(egui::ViewportId::ROOT);
                }
                false
            }
            _ => false,
        }
    });
    (asked, pointer)
}

/// What a frame shows of its widgets to a pointer, by their nodes.
#[derive(Default)]
struct Sight {
    /// The part of each widget a pointer can reach,
    /// as [`crate::render::shown`] works it out for one.
    reach: HashMap<accesskit::NodeId, egui::Rect>,
    routes: play::Routes,
}

fn sight(ctx: &egui::Context) -> Sight {
    let widgets: Vec<(accesskit::NodeId, egui::LayerId, egui::Rect)> = ctx.viewport(|viewport| {
        viewport
            .prev_pass
            .widgets
            .layers()
            .flat_map(|(_, rects)| rects)
            .map(|widget| {
                (
                    widget.id.accesskit_id(),
                    widget.layer_id,
                    widget.interact_rect,
                )
            })
            .collect()
    });
    Sight {
        reach: widgets
            .into_iter()
            .map(|(node, layer, rect)| (node, crate::render::shown(ctx, layer, rect)))
            .collect(),
        routes: play::Routes::of(ctx),
    }
}

/// A play's way into the window, from the play's own thread.
pub(crate) struct LiveDriver {
    bridge: Bridge,
    tree: Option<kittest::State>,
    sight: Sight,
    /// Where the scene is drawn: a play sees
    /// and reaches nothing of the window around it.
    canvas: Option<egui::Rect>,
    /// The widgets the scene made, wherever they show,
    /// which a play also finds outside the canvas.
    scene: HashSet<accesskit::NodeId>,
    pixels_per_point: f32,
    bad_knob: Option<BadKnob>,
    /// The `set_knob` calls so far.
    sets: usize,
    /// The window's renderer, by the name its references go by.
    renderer: &'static str,
    /// The committed reference of the check
    /// last compared, if there is one.
    reference: Option<Utf8PathBuf>,
    /// What the play has pressed and not let go of yet.
    held: Vec<Held>,
    /// Where the play's pointer last was.
    pointer: Option<egui::Pos2>,
    /// The modifiers the play holds.
    modifiers: egui::Modifiers,
    /// How many gestures are going on, nested;
    /// a pause waits for none to be.
    gestures: u32,
    /// Whether the play rests after a gesture, by its own pace.
    resting: bool,
    /// The frames the play has drawn, as it counts them,
    /// for a run it couldn't count to the end.
    frames: u32,
    /// Why a frame drawn by a hook that can't return an error went wrong,
    /// for the play's next look or frame, or else its end, to say.
    failed: Option<String>,
}

/// A button or key a play holds down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Held {
    Button(egui::PointerButton),
    Key(egui::Key),
}

fn hold(held: &mut Vec<Held>, what: Held, pressed: bool) {
    if pressed {
        held.push(what);
    } else {
        held.retain(|was| *was != what);
    }
}

impl LiveDriver {
    /// No gesture going and nothing held: where a pause or a rest may land
    /// without what the user does meanwhile breaking the gesture.
    fn between_gestures(&self) -> bool {
        self.gestures == 0 && self.held.is_empty()
    }

    fn draw(&mut self, events: Vec<egui::Event>) -> Result<(), String> {
        if let Some(why) = self.failed.take() {
            return Err(why);
        }
        self.bad_knob = None;
        let may_pause = self.between_gestures();
        let mut after = (self.held.clone(), self.pointer, self.modifiers);
        for event in &events {
            let (held, pointer, modifiers) = &mut after;
            match event {
                egui::Event::PointerButton {
                    button,
                    pressed,
                    pos,
                    ..
                } => {
                    *pointer = Some(*pos);
                    hold(held, Held::Button(*button), *pressed);
                }
                egui::Event::PointerMoved(at) => *pointer = Some(*at),
                egui::Event::Key { key, pressed, .. } => hold(held, Held::Key(*key), *pressed),
                egui::Event::ModifiersChanged(now) => *modifiers = *now,
                _ => {}
            }
        }
        // What the play holds is what the window heard of:
        // a stop can withhold a frame's events.
        let drawn = match self.bridge.frame(events, may_pause) {
            Ok(drawn) => drawn,
            Err(Stopped { delivered }) => {
                if delivered {
                    (self.held, self.pointer, self.modifiers) = after;
                }
                return Err(STOPPED.to_owned());
            }
        };
        (self.held, self.pointer, self.modifiers) = after;
        let own = drawn.frame;
        let mut pacing = Pacing::new(&drawn);
        let paced = self.take(drawn).and_then(|()| self.pace(&mut pacing));
        // However the span ended: the frame was drawn.
        self.bridge
            .drew(own, matches!(paced, Ok(true)).then_some(pacing.last));
        paced.map(drop)
    }

    /// Draw idle frames until the play's frame has taken its span of the window's clock:
    /// one frame at 60 Hz, two at 120 Hz, more slowed, except in the rest after a gesture.
    /// The span is read anew each frame, as a reader may change the pace,
    /// and ends at the frame starting nearest it.
    /// Each is taken in turn, as a frame's tree is told by what changed since the last.
    /// Whether it was paced: a replay on its way to a step is not.
    fn pace(&mut self, pacing: &mut Pacing) -> Result<bool, String> {
        while let Some(slowed) = self.bridge.span() {
            let span = if self.resting {
                f64::from(crate::play::PLAY_FRAME_SECONDS)
            } else {
                slowed
            };
            if pacing.spanned(span) {
                return Ok(true);
            }
            let idle = self.bridge.frame(Vec::new(), false);
            let idle = idle.map_err(|_| STOPPED.to_owned())?;
            pacing.idle(&idle);
            self.take(idle)?;
        }
        Ok(false)
    }

    /// Take what a frame came to as where the play now stands.
    fn take(&mut self, drawn: Drawn) -> Result<(), String> {
        if let Some((key, why)) = drawn.refused {
            self.bad_knob = Some(BadKnob {
                key,
                sets: self.sets,
            });
            return Err(why);
        }
        if let Some(update) = drawn.tree {
            match &mut self.tree {
                Some(tree) => tree.update(update),
                None => self.tree = Some(kittest::State::new(update)),
            }
        }
        self.sight = drawn.sight;
        self.canvas = drawn.canvas;
        self.scene = drawn.scene;
        self.pixels_per_point = drawn.pixels_per_point;
        Ok(())
    }

    /// Wait out a pause here, between gestures with nothing held, then draw
    /// a frame for what comes next to aim at: the scene may have moved meanwhile.
    /// The window also keeps focus to the scene again only from the frame after.
    fn park_here(&mut self) {
        if !self.between_gestures() {
            return;
        }
        let shared = self.bridge.lock();
        let waits = shared.course.control() == Control::Pause;
        drop(self.bridge.park(shared));
        if waits && let Err(why) = self.draw(Vec::new()) {
            self.failed = Some(why);
        }
    }

    /// Slowed, rest a while between gestures with nothing held:
    /// a click is over in two frames however long each takes,
    /// and what it is about to land on is what a reader looks for.
    fn dwell(&mut self) {
        /// Frames of the play's the rest is as long as, each as slow as the pace has them.
        const RESTS: u32 = 6;
        if !self.between_gestures() {
            return;
        }
        for _ in 0..RESTS {
            if self.bridge.pace() == 1 {
                return;
            }
            if let Err(why) = self.draw(Vec::new()) {
                self.failed = Some(why);
                return;
            }
        }
    }

    /// Let go of all the play still holds,
    /// as events for the window, with no click.
    fn releases(&mut self, click_dist: f32) -> Vec<egui::Event> {
        let released = self.letting_go(click_dist);
        self.held.clear();
        self.modifiers = egui::Modifiers::NONE;
        released
    }

    /// The events letting go of all the play holds, with no click.
    fn letting_go(&self, click_dist: f32) -> Vec<egui::Event> {
        let mut released: Vec<egui::Event> = Vec::new();
        let pointer = self.pointer.unwrap_or_default();
        if self.held.iter().any(|held| matches!(held, Held::Button(_))) {
            released.extend(away_and_back(pointer, click_dist));
        }
        for &held in &self.held {
            let event = match held {
                Held::Button(button) => egui::Event::PointerButton {
                    pos: pointer,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                Held::Key(key) => egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            };
            if !released.contains(&event) {
                released.push(event);
            }
        }
        if !self.modifiers.is_none() {
            released.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        }
        released
    }

    fn root(&self) -> Result<kittest::AccessKitNode<'_>, String> {
        self.tree
            .as_ref()
            .map(kittest::State::root)
            .ok_or_else(|| "the window drew no accessibility tree".to_owned())
    }
}

impl PlayDriver for LiveDriver {
    fn quietened_by(&mut self, _quieten: Quieten) {}

    fn query(&self, by: &By) -> Result<Vec<Found>, String> {
        if let Some(why) = &self.failed {
            return Err(why.clone());
        }
        let root = self.root()?;
        let canvas = self.canvas.unwrap_or(egui::Rect::EVERYTHING);
        let found = crate::render::read_tree(|| {
            play::query_tree(root, self.pixels_per_point, by, &|node| {
                self.sight
                    .reach
                    .get(&node)
                    .map(|shown| shown.intersect(canvas))
            })
        })?;
        Ok(found
            .into_iter()
            .filter(|found| found.rect.intersects(canvas) || self.scene.contains(&found.node()))
            .collect())
    }

    fn labels(&self) -> Vec<String> {
        self.root()
            .ok()
            .and_then(|root| {
                crate::render::read_tree(|| {
                    play::tree_labels_within(root, self.pixels_per_point, self.canvas)
                })
                .ok()
            })
            .unwrap_or_default()
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Result<(), String> {
        self.draw(events)?;
        self.frames += 1;
        Ok(())
    }

    fn take_actions(&mut self) -> Vec<String> {
        std::mem::take(&mut self.bridge.lock().actions)
    }

    fn set_knob(&mut self, key: &str, value: String) {
        self.sets += 1;
        self.bridge.lock().knobs.push(KnobOverride {
            key: key.to_owned(),
            value,
        });
    }

    /// What the window's last frame left unlanded,
    /// and the keys set since, which no frame has had a chance to take.
    fn unlanded(&self) -> Vec<Unlanded> {
        let shared = self.bridge.lock();
        let mut unlanded = shared.unlanded.clone();
        for set in &shared.knobs {
            if !unlanded.iter().any(|left| left.key == set.key) {
                unlanded.push(Unlanded {
                    key: set.key.clone(),
                    why: None,
                });
            }
        }
        unlanded
    }

    fn bad_knob(&self) -> Option<BadKnob> {
        self.bad_knob.clone()
    }

    fn cover(&self, node: accesskit::NodeId, sends: play::Sends) -> Option<Cover> {
        self.sight.routes.cover(node, sends, self.root().ok())
    }

    fn take_failure(&mut self) -> Option<String> {
        self.failed.take()
    }

    fn trace(&mut self, _index: usize, _label: &str) -> Result<Option<Utf8PathBuf>, String> {
        Ok(None)
    }

    /// Nothing here: the rest after a step, and the pause a Step asks for,
    /// wait in [`Self::logged`] for the step to be logged as over.
    /// Here, a pause would park in the rest with the step still logged as going.
    fn end_step(&mut self) {}

    fn gesture(&mut self, going: bool) {
        if going {
            // A gesture may be all a play does, with
            // no frame of its own between two to pause at.
            self.park_here();
            self.dwell();
            self.gestures += 1;
        } else {
            self.gestures = self.gestures.saturating_sub(1);
            // Every gesture lets go of what it presses, unless a frame failed midway;
            // a play may go on past the failure, which would leave what it pressed held.
            // That failure already said why, and a stop is heard on the next frame anyway.
            if self.gestures == 0 && !self.held.is_empty() {
                let released = self.letting_go(self.bridge.click_dist());
                let _ = self.draw(released);
            }
            // A gesture outside a step logs its end
            // while still going on, too soon to pause.
            self.park_here();
        }
    }

    fn rest(&mut self, going: bool) {
        self.resting = going;
    }

    fn logged(&mut self, index: usize, entry: &Entry) {
        let mut shared = self.bridge.lock();
        match shared.log.get_mut(index) {
            Some(was) => *was = entry.clone(),
            None => shared.log.push(entry.clone()),
        }
        shared.repaint();
        let over = entry.step_path().is_some() && entry.outcome.is_some();
        // Under the lock the step is logged over in: a Step asked once it shows over is for the next.
        let rest = shared.course.mark();
        drop(shared);
        if !over {
            return;
        }
        // A step of checks alone would otherwise pass in no time at any pace.
        // Logged as over first, so a pause that lands in the rest finds the step done.
        self.dwell();
        self.bridge.lock().course.step_over(&rest, index);
        // Right at a step's end: a step of checks that already hold draws no frame to pause at.
        self.park_here();
    }

    /// A live frame follows vsync, so only a headless run's verdict counts;
    /// the check keeps its committed reference, to show what it expects.
    fn compare(&mut self, ask: &Ask<'_>) -> Result<Look, String> {
        self.reference = crate::render::reference_path(ask, self.renderer, None)
            .ok()
            .filter(|path| path.is_file());
        Ok(Look {
            verdict: Verdict::NotCompared,
            done: true,
        })
    }

    fn keep(&mut self) -> Result<Kept, String> {
        Ok(Kept {
            attachments: self
                .reference
                .take()
                .map(|path| Attachment {
                    kind: AttachmentKind::Reference,
                    path,
                })
                .into_iter()
                .collect(),
            ..Kept::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's frames a play's frame takes on a display drawing `hz` a second, slowed `slow` times.
    fn window_frames(hz: f64, slow: f64) -> u32 {
        let frame_time = 1.0 / hz;
        let span = slow * f64::from(crate::play::PLAY_FRAME_SECONDS);
        let mut frames = 1;
        while !spanned(f64::from(frames) * frame_time, span, frame_time) {
            frames += 1;
        }
        frames
    }

    #[test]
    fn a_plays_frame_takes_a_60th_of_a_second_of_any_display() {
        for (hz, slow, frames) in [
            (60.0, 1.0, 1),
            (59.94, 1.0, 1),
            (120.0, 1.0, 2),
            (144.0, 1.0, 2),
            (240.0, 1.0, 4),
            (30.0, 1.0, 1),
            (60.0, 8.0, 8),
            (120.0, 8.0, 16),
            (144.0, 2.0, 5),
        ] {
            assert_eq!(window_frames(hz, slow), frames, "{hz} Hz at 1/{slow}");
        }
    }

    /// The window's frame `frame`, drawn at `time` on a 60 Hz display.
    fn drawn_at(frame: u64, time: f64) -> Drawn {
        Drawn {
            frame,
            refused: None,
            tree: None,
            sight: Sight::default(),
            canvas: None,
            scene: HashSet::new(),
            pixels_per_point: 1.0,
            time,
            frame_time: 1.0 / 60.0,
        }
    }

    #[test]
    fn a_plays_frame_is_paced_by_the_windows_clock_not_by_the_frames_it_sees() {
        let span = 8.0 * f64::from(crate::play::PLAY_FRAME_SECONDS);
        // Idle frames on every window frame, then every other: the window draws its own between.
        for (apart, idle_frames) in [(1, 7), (2, 4)] {
            let mut pacing = Pacing::new(&drawn_at(0, 0.0));
            let mut idle: u32 = 0;
            while !pacing.spanned(span) {
                idle += 1;
                let at = f64::from(apart * idle) / 60.0;
                pacing.idle(&drawn_at(u64::from(idle), at));
            }
            assert_eq!(
                idle, idle_frames,
                "1/8 speed, an idle frame every {apart} of the window's"
            );
        }
    }

    const CANVAS: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(300.0, 300.0));
    const INSIDE: egui::Pos2 = egui::pos2(200.0, 200.0);
    const OUTSIDE: egui::Pos2 = egui::pos2(20.0, 20.0);

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn wheel() -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -20.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key(key: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key_at(key: egui::Key, at: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(at),
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// What of `events` gets through `lock`,
    /// and what the user's keys asked.
    fn kept(events: Vec<egui::Event>, lock: &Lock, users: &mut Users) -> (Vec<egui::Event>, Asked) {
        let mut input = egui::RawInput {
            events,
            ..egui::RawInput::default()
        };
        let (asked, _) = keep_users(&mut input, lock, users);
        (input.events, asked)
    }

    fn lock(parked: bool, pointer: egui::Pos2) -> Lock {
        Lock {
            canvas: Some(CANVAS),
            parked,
            pause_asked: parked,
            pointer: Some(pointer),
        }
    }

    #[test]
    fn while_a_play_goes_on_none_of_the_users_pointer_gets_through() {
        let (through, _) = kept(
            vec![
                egui::Event::PointerMoved(OUTSIDE),
                button(OUTSIDE, true),
                button(OUTSIDE, false),
                wheel(),
            ],
            &lock(false, OUTSIDE),
            &mut Users::default(),
        );
        assert!(through.is_empty(), "{through:?}");
    }

    #[test]
    fn escape_stops_and_space_pauses_and_resumes_even_pressed_and_let_go_in_one_frame() {
        let mut users = Users::default();
        let both = |which| vec![key(which, true), key(which, false)];
        let (through, asked) = kept(both(egui::Key::Escape), &lock(false, INSIDE), &mut users);
        assert_eq!((through.len(), asked), (0, Asked::Stop));
        let (_, asked) = kept(both(egui::Key::Space), &lock(false, INSIDE), &mut users);
        assert_eq!(asked, Asked::Pause);
        let (_, asked) = kept(both(egui::Key::Space), &lock(true, INSIDE), &mut users);
        assert_eq!(asked, Asked::Resume);
    }

    #[test]
    fn parked_a_release_follows_its_press_wherever_either_lands() {
        let parked = lock(true, INSIDE);
        let mut users = Users::default();
        let (through, _) = kept(
            vec![button(OUTSIDE, true), button(INSIDE, false)],
            &parked,
            &mut users,
        );
        assert_eq!(through.len(), 2, "pressed outside, let go inside");
        let (through, _) = kept(
            vec![button(INSIDE, true), button(OUTSIDE, false)],
            &parked,
            &mut users,
        );
        assert!(
            through.is_empty(),
            "pressed inside, so its release is no one's"
        );
    }

    #[test]
    fn parked_the_wheel_scrolls_only_where_the_pointer_is_outside_the_canvas() {
        let parked = lock(true, INSIDE);
        let (through, _) = kept(vec![wheel()], &parked, &mut Users::default());
        assert!(through.is_empty(), "the play's pointer rests on the canvas");
        let (through, _) = kept(
            vec![egui::Event::PointerMoved(OUTSIDE), wheel()],
            &parked,
            &mut Users::default(),
        );
        assert_eq!(through.len(), 2, "the user moved off it first");
    }

    #[test]
    fn a_middle_click_pastes_only_while_parked_and_outside_the_canvas() {
        let paste = |pos| egui::Event::MiddleClickPaste {
            pos,
            text: "selected".to_owned(),
        };
        for (parked, at, pastes) in [
            (true, OUTSIDE, true),
            (true, INSIDE, false),
            (false, OUTSIDE, false),
        ] {
            let (through, _) = kept(
                vec![paste(at)],
                &lock(parked, INSIDE),
                &mut Users::default(),
            );
            assert_eq!(!through.is_empty(), pastes, "parked: {parked}, at {at}");
        }
    }

    #[test]
    fn a_pasted_image_is_a_chord_as_pasted_text_is() {
        let image = egui::ColorImage::filled([1, 1], egui::Color32::WHITE);
        for pasted in [
            egui::Event::Paste("text".to_owned()),
            egui::Event::PasteImage(std::sync::Arc::new(image)),
        ] {
            let mut users = Users::default();
            kept(vec![pasted], &lock(false, INSIDE), &mut users);
            assert_eq!(users.chords, [Chord::Paste]);
        }
    }

    #[test]
    fn a_play_taking_over_lets_go_of_what_the_user_holds() {
        let mut users = Users::default();
        users.heard(&[
            button(INSIDE, true),
            key(egui::Key::A, true),
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
        ]);
        let released = users.let_go(Some(INSIDE), true, DEFAULT_CLICK_DIST);
        assert_eq!(
            released,
            [
                egui::Event::PointerMoved(AWAY),
                egui::Event::PointerMoved(INSIDE),
                button(INSIDE, false),
                key(egui::Key::A, false),
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            ]
        );
        assert_eq!(
            users.modifiers,
            egui::Modifiers::SHIFT,
            "kept, to hand back once the play is over"
        );
        let (through, _) = kept(
            vec![button(INSIDE, false)],
            &lock(false, INSIDE),
            &mut users,
        );
        assert!(through.is_empty(), "the user's own release, now no one's");
    }

    fn driver(held: Vec<Held>, modifiers: egui::Modifiers) -> LiveDriver {
        LiveDriver {
            bridge: Bridge::default(),
            tree: None,
            sight: Sight::default(),
            canvas: None,
            scene: HashSet::new(),
            pixels_per_point: 1.0,
            bad_knob: None,
            sets: 0,
            renderer: "wgpu",
            reference: None,
            held,
            pointer: Some(INSIDE),
            modifiers,
            gestures: 0,
            resting: false,
            frames: 0,
            failed: None,
        }
    }

    /// Where a button pressed within egui's default
    /// click distance of `INSIDE` is moved past it.
    const AWAY: egui::Pos2 = egui::pos2(INSIDE.x + 2.0 * DEFAULT_CLICK_DIST + 1.0, INSIDE.y);

    #[test]
    fn what_a_play_holds_when_it_ends_is_let_go_of_with_no_click_and_no_drag() {
        let mut driver = driver(
            vec![Held::Button(egui::PointerButton::Primary)],
            egui::Modifiers::COMMAND,
        );
        assert_eq!(
            driver.releases(DEFAULT_CLICK_DIST),
            [
                egui::Event::PointerMoved(AWAY),
                egui::Event::PointerMoved(INSIDE),
                button(INSIDE, false),
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            ]
        );
        assert!(
            driver.releases(DEFAULT_CLICK_DIST).is_empty(),
            "and only once"
        );
    }

    #[test]
    fn a_release_a_stop_withheld_leaves_its_button_held() {
        let mut driver = driver(
            vec![Held::Button(egui::PointerButton::Primary)],
            egui::Modifiers::NONE,
        );
        driver.bridge.control(Control::Stop);
        assert!(driver.draw(vec![button(INSIDE, false)]).is_err());
        assert_eq!(
            driver.releases(DEFAULT_CLICK_DIST),
            [
                egui::Event::PointerMoved(AWAY),
                egui::Event::PointerMoved(INSIDE),
                button(INSIDE, false),
            ],
            "the window never heard the release"
        );
    }

    #[test]
    fn space_held_down_asks_once_however_often_it_repeats() {
        let mut users = Users::default();
        let (_, asked) = kept(
            vec![key(egui::Key::Space, true), key(egui::Key::Space, true)],
            &lock(false, INSIDE),
            &mut users,
        );
        assert_eq!(asked, Asked::Pause);
        let (_, asked) = kept(
            vec![key(egui::Key::Space, true)],
            &lock(true, INSIDE),
            &mut users,
        );
        assert_eq!(asked, Asked::Nothing, "still the same press");
        let (_, asked) = kept(
            vec![key(egui::Key::Space, false), key(egui::Key::Space, true)],
            &lock(true, INSIDE),
            &mut users,
        );
        assert_eq!(asked, Asked::Resume);
    }

    #[test]
    fn escape_held_down_stops_once_however_often_it_repeats() {
        let mut users = Users::default();
        let press = || vec![key(egui::Key::Escape, true)];
        let (_, asked) = kept(press(), &lock(false, INSIDE), &mut users);
        assert_eq!(asked, Asked::Stop);
        let (_, asked) = kept(press(), &lock(false, INSIDE), &mut users);
        assert_eq!(asked, Asked::Nothing, "a repeat stops no later run");
    }

    #[test]
    fn space_let_go_of_in_any_window_with_no_play_running_is_known_to_be_up() {
        use egui::Plugin as _;
        let ctx = egui::Context::default();
        let mut plugin = LivePlugin::new(Bridge::default());
        let mut feed = |viewport_id, event| {
            let mut input = egui::RawInput {
                viewport_id,
                events: vec![event],
                ..egui::RawInput::default()
            };
            plugin.input_hook(&ctx, &mut input);
            plugin.passes.clear();
            plugin
                .users
                .down
                .iter()
                .any(|(_, key)| *key == egui::Key::Space)
        };
        assert!(feed(egui::ViewportId::ROOT, key(egui::Key::Space, true)));
        assert!(
            !feed(
                egui::ViewportId::from_hash_of("another window"),
                key(egui::Key::Space, false)
            ),
            "the next run's first Space asks"
        );
    }

    #[test]
    fn keys_held_as_a_run_starts_parked_are_let_go_of_once_the_play_takes_over() {
        let (mut feed, bridge) = plugged();
        feed(vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            key(egui::Key::A, true),
        ]);
        run_from(&bridge, true);
        assert!(feed(Vec::new()).is_empty(), "parked from its first frame");
        bridge.control(Control::Run);
        assert_eq!(
            feed(Vec::new()),
            [
                key(egui::Key::A, false),
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            ]
        );
    }

    #[test]
    fn a_failure_kept_from_a_hook_answers_the_plays_next_look() {
        let mut driver = driver(Vec::new(), egui::Modifiers::NONE);
        driver.failed = Some(STOPPED.to_owned());
        assert_eq!(driver.query(&By::new()).err().as_deref(), Some(STOPPED));
    }

    #[test]
    fn the_windows_focus_waits_for_the_play_to_end() {
        let mut users = Users::default();
        let (through, _) = kept(
            vec![egui::Event::WindowFocused(false)],
            &lock(false, INSIDE),
            &mut users,
        );
        assert!(
            through.is_empty(),
            "losing it would drop the keys the play holds"
        );
        assert_eq!(users.focused, Some(false));
    }

    /// A plugin fed root frames of `events`, and the bridge it reads.
    fn plugged() -> (impl FnMut(Vec<egui::Event>) -> Vec<egui::Event>, Bridge) {
        plugged_in(egui::ViewportId::ROOT)
    }

    /// A plugin fed frames of `events` in the window
    /// `viewport_id`, and the bridge it reads.
    fn plugged_in(
        viewport_id: egui::ViewportId,
    ) -> (impl FnMut(Vec<egui::Event>) -> Vec<egui::Event>, Bridge) {
        let (mut feed, bridge) = plugged_windows();
        (move |events| feed(viewport_id, events), bridge)
    }

    /// A plugin fed frames of events in any window, and the bridge it reads.
    fn plugged_windows() -> (
        impl FnMut(egui::ViewportId, Vec<egui::Event>) -> Vec<egui::Event>,
        Bridge,
    ) {
        use egui::Plugin as _;
        let ctx = egui::Context::default();
        let bridge = Bridge::default();
        let mut plugin = LivePlugin::new(bridge.clone());
        let feed = move |viewport_id, events| {
            let mut input = egui::RawInput {
                viewport_id,
                events,
                ..egui::RawInput::default()
            };
            plugin.input_hook(&ctx, &mut input);
            plugin.passes.clear();
            input.events
        };
        (feed, bridge)
    }

    fn run_from(bridge: &Bridge, parked: bool) {
        let mut shared = bridge.lock();
        shared.life = Life::Running { window: None };
        shared.runs += 1;
        shared.canvas = Some(CANVAS);
        if parked {
            shared.course.ask(Control::Pause);
            shared.course.park();
        }
    }

    #[test]
    fn keyboard_zoom_is_off_while_a_play_runs_and_as_the_user_had_it_after() {
        use egui::Plugin as _;
        for had in [true, false] {
            let ctx = egui::Context::default();
            ctx.options_mut(|options| options.zoom_with_keyboard = had);
            let bridge = Bridge::default();
            let mut plugin = LivePlugin::new(bridge.clone());
            let mut zooms = || {
                plugin.input_hook(&ctx, &mut egui::RawInput::default());
                plugin.passes.clear();
                ctx.options(|options| options.zoom_with_keyboard)
            };
            run_from(&bridge, false);
            assert!(!zooms(), "running");
            bridge.lock().runs += 1;
            assert!(!zooms(), "restarted");
            bridge.lock().life = Life::Idle;
            assert_eq!(zooms(), had, "over");
        }
    }

    #[test]
    fn a_plays_links_and_selections_are_dropped_until_the_frame_after_it_is_over() {
        for (passes, ends_within) in [(1, false), (1, true), (2, false), (2, true)] {
            let ctx = egui::Context::default();
            let bridge = Bridge::default();
            ctx.add_plugin(LivePlugin::new(bridge.clone()));
            let end = || bridge.lock().life = Life::Idle;
            // What is left of a link and a selection
            // that the last of the frame's passes asks for.
            let left = |ends: bool| {
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let ctx = ui.ctx();
                    if ends && ctx.current_pass_index() == 0 {
                        end();
                    }
                    if ctx.current_pass_index() + 1 < passes {
                        ctx.request_discard("the test wants another pass");
                        return;
                    }
                    ctx.open_url(egui::OpenUrl::same_tab("https://example.com"));
                    ctx.send_cmd(egui::OutputCommand::TextSelectionSettled("Ada".to_owned()));
                });
                let left = output.platform_output.commands.len();
                output.drop_without_applying_deltas();
                assert_eq!(playing(&ctx), left == 0, "a scene is told the same");
                left
            };
            let case = format!("passes: {passes}, ends within a frame: {ends_within}");
            assert_eq!(left(false), 2, "before; {case}");
            run_from(&bridge, false);
            assert_eq!(left(false), 0, "running; {case}");
            bridge.lock().course.ask(Control::Stop);
            assert_eq!(left(ends_within), 0, "stopping; {case}");
            end();
            assert_eq!(left(false), 0, "the frame after; {case}");
            assert_eq!(left(false), 2, "the one after that; {case}");
        }
    }

    #[derive(Debug)]
    struct Dropped;

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            std::path::Path::new("dropped")
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn a_file_dropped_on_the_window_while_a_play_runs_reaches_nothing() {
        use egui::Plugin as _;
        let ctx = egui::Context::default();
        let bridge = Bridge::default();
        let mut plugin = LivePlugin::new(bridge.clone());
        run_from(&bridge, true);
        let mut input = egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(Dropped)],
            hovered_files: vec![egui::HoveredFile::default()],
            ..egui::RawInput::default()
        };
        plugin.input_hook(&ctx, &mut input);
        assert!(input.dropped_files.is_empty() && input.hovered_files.is_empty());
    }

    #[test]
    fn a_run_never_taken_over_hands_back_what_the_user_let_go_of_and_where_they_went() {
        let (mut feed, bridge) = plugged();
        feed(vec![
            egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
            key(egui::Key::A, true),
        ]);
        run_from(&bridge, true);
        let unheard = feed(vec![
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            key(egui::Key::A, false),
            egui::Event::PointerMoved(INSIDE),
        ]);
        assert!(unheard.is_empty(), "{unheard:?}");
        bridge.lock().life = Life::Idle;
        assert_eq!(
            feed(Vec::new()),
            [
                key(egui::Key::A, false),
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::PointerMoved(INSIDE),
            ]
        );
    }

    #[test]
    fn escape_and_space_held_past_a_plays_end_reach_the_window_only_pressed_anew() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![
            key(egui::Key::Escape, true),
            key(egui::Key::Space, true),
        ]);
        bridge.lock().life = Life::Idle;
        let keys = |events: Vec<egui::Event>| -> Vec<egui::Event> {
            events
                .into_iter()
                .filter(|event| matches!(event, egui::Event::Key { .. }))
                .collect()
        };
        let repeats = vec![key(egui::Key::Escape, true), key(egui::Key::Space, true)];
        assert!(keys(feed(repeats.clone())).is_empty(), "repeats");
        let releases = vec![key(egui::Key::Escape, false), key(egui::Key::Space, false)];
        assert!(keys(feed(releases)).is_empty(), "nor their releases");
        assert_eq!(keys(feed(repeats.clone())), repeats, "pressed anew");
    }

    fn space() -> Vec<egui::Event> {
        vec![
            key(egui::Key::Space, true),
            egui::Event::Text(" ".to_owned()),
        ]
    }

    #[test]
    fn a_space_held_past_a_plays_end_types_nothing() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(space());
        bridge.lock().life = Life::Idle;
        let typed: Vec<egui::Event> = feed(space())
            .into_iter()
            .filter(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_)))
            .collect();
        assert!(typed.is_empty(), "{typed:?}");
    }

    #[test]
    fn a_space_held_into_a_run_that_ends_before_it_repeats_types_nothing_after() {
        let (mut feed, bridge) = plugged();
        feed(space());
        run_from(&bridge, false);
        assert!(
            feed(Vec::new()).contains(&key(egui::Key::Space, false)),
            "let go of as the play takes over"
        );
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert!(feed(space()).is_empty(), "a repeat, not a fresh press");
    }

    #[test]
    fn another_window_hears_out_its_own_space_and_types_none_of_the_plays() {
        let (mut feed, bridge) = plugged_in(egui::ViewportId::from_hash_of("another window"));
        feed(space());
        run_from(&bridge, false);
        assert_eq!(
            feed(vec![key(egui::Key::Space, false)]),
            [key(egui::Key::Space, false)],
            "its press reached the window"
        );
        assert!(feed(space()).is_empty(), "the play's");
    }

    #[test]
    fn a_button_held_as_space_resumes_is_let_go_of_where_this_frame_moved_it() {
        use egui::Plugin as _;
        let ctx = egui::Context::default();
        ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(OUTSIDE)],
                ..egui::RawInput::default()
            },
            |_| {},
        )
        .textures_delta
        .clear();
        let bridge = Bridge::default();
        let mut plugin = LivePlugin::new(bridge.clone());
        run_from(&bridge, true);
        let moved = OUTSIDE + egui::vec2(0.0, 40.0);
        let mut input = egui::RawInput {
            events: vec![
                button(OUTSIDE, true),
                egui::Event::PointerMoved(moved),
                key(egui::Key::Space, true),
            ],
            ..egui::RawInput::default()
        };
        plugin.input_hook(&ctx, &mut input);
        assert_eq!(
            input
                .events
                .iter()
                .find(|event| matches!(event, egui::Event::PointerButton { pressed: false, .. })),
            Some(&button(moved, false))
        );
    }

    fn typing(which: egui::Key, text: &str) -> Vec<egui::Event> {
        vec![key(which, true), egui::Event::Text(text.to_owned())]
    }

    fn keys_and_text(events: Vec<egui::Event>) -> Vec<egui::Event> {
        events
            .into_iter()
            .filter(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_)))
            .collect()
    }

    #[test]
    fn a_key_taken_in_the_main_window_and_let_go_of_in_another_is_let_go_of() {
        let (mut feed, bridge) = plugged_windows();
        let other = egui::ViewportId::from_hash_of("another window");
        run_from(&bridge, false);
        feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"));
        assert!(
            feed(other, vec![key(egui::Key::A, false)]).is_empty(),
            "its press never reached that window"
        );
        bridge.lock().life = Life::Idle;
        assert_eq!(
            keys_and_text(feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"))),
            typing(egui::Key::A, "a")
        );
    }

    #[test]
    fn a_clipboard_chord_held_past_a_plays_end_repeats_nothing_until_let_go_of() {
        let (mut feed, bridge) = plugged();
        let paste = || vec![egui::Event::Paste("x".to_owned())];
        run_from(&bridge, false);
        feed(paste());
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert!(feed(paste()).is_empty(), "a repeat");
        feed(vec![key(egui::Key::V, false)]);
        assert_eq!(feed(paste()), paste(), "pressed anew");
    }

    #[test]
    fn a_key_let_go_of_by_another_name_than_its_press_is_let_go_of() {
        let (mut feed, bridge) = plugged();
        let bang = || key_at(egui::Key::Exclamationmark, egui::Key::Num1, true);
        feed(vec![
            bang(),
            key_at(egui::Key::Num1, egui::Key::Num1, false),
        ]);
        run_from(&bridge, false);
        feed(Vec::new());
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert_eq!(keys_and_text(feed(vec![bang()])), [bang()]);
    }

    #[test]
    fn a_play_taking_over_lets_go_of_every_name_the_window_holds_a_key_down_by() {
        let releases = |events: Vec<egui::Event>| -> Vec<egui::Event> {
            let (mut feed, bridge) = plugged();
            feed(events);
            run_from(&bridge, false);
            keys_and_text(feed(Vec::new()))
        };
        let one = |pressed| key_at(egui::Key::Num1, egui::Key::Num1, pressed);
        let bang = |pressed| key_at(egui::Key::Exclamationmark, egui::Key::Num1, pressed);
        assert_eq!(
            releases(vec![one(true), bang(true)]),
            [one(false), bang(false)],
            "repeated after Shift"
        );
        assert_eq!(
            releases(vec![bang(true), one(false)]),
            [bang(false)],
            "let go of after Shift"
        );
    }

    #[test]
    fn escape_then_space_in_one_frame_stops_the_play_in_any_window() {
        for viewport in [
            egui::ViewportId::ROOT,
            egui::ViewportId::from_hash_of("another window"),
        ] {
            let (mut feed, bridge) = plugged_windows();
            run_from(&bridge, false);
            feed(
                viewport,
                vec![key(egui::Key::Escape, true), key(egui::Key::Space, true)],
            );
            assert_eq!(
                bridge.lock().course.control(),
                Control::Stop,
                "{viewport:?}"
            );
        }
    }

    fn away_and_back_unreleased() -> Vec<egui::Event> {
        vec![
            egui::Event::WindowFocused(false),
            egui::Event::WindowFocused(true),
        ]
    }

    #[test]
    fn a_key_let_go_of_while_the_window_was_unfocused_is_pressed_anew_after() {
        let (mut feed, bridge) = plugged();
        feed(vec![key(egui::Key::Space, true)]);
        feed(away_and_back_unreleased());
        run_from(&bridge, false);
        feed(vec![key(egui::Key::Space, true)]);
        assert_eq!(
            bridge.lock().course.control(),
            Control::Pause,
            "pressed anew in a run"
        );
        feed(vec![key(egui::Key::Space, false)]);
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        feed(typing(egui::Key::A, "a"));
        feed(away_and_back_unreleased());
        run_from(&bridge, false);
        feed(Vec::new());
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert_eq!(
            keys_and_text(feed(typing(egui::Key::A, "a"))),
            typing(egui::Key::A, "a"),
            "pressed anew after a run"
        );
    }

    #[test]
    fn a_key_taken_and_let_go_of_while_the_window_was_unfocused_is_pressed_anew_after() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(typing(egui::Key::A, "a"));
        feed(away_and_back_unreleased());
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert_eq!(
            keys_and_text(feed(typing(egui::Key::A, "a"))),
            typing(egui::Key::A, "a")
        );
    }

    #[test]
    fn another_window_losing_focus_leaves_the_main_windows_keys_held() {
        let (mut feed, bridge) = plugged_windows();
        let other = egui::ViewportId::from_hash_of("another window");
        run_from(&bridge, false);
        feed(egui::ViewportId::ROOT, vec![key(egui::Key::Space, true)]);
        feed(other, vec![egui::Event::WindowFocused(false)]);
        feed(egui::ViewportId::ROOT, vec![key(egui::Key::Space, true)]);
        assert_eq!(bridge.lock().course.control(), Control::Pause, "a repeat");
        feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"));
        bridge.lock().life = Life::Idle;
        feed(egui::ViewportId::ROOT, Vec::new());
        feed(other, vec![egui::Event::WindowFocused(false)]);
        assert!(
            keys_and_text(feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"))).is_empty(),
            "a repeat after the run"
        );
    }

    #[test]
    fn a_key_let_go_of_while_another_window_was_unfocused_is_pressed_anew_there() {
        let other = egui::ViewportId::from_hash_of("another window");
        let (mut feed, bridge) = plugged_windows();
        feed(other, vec![key(egui::Key::Space, true)]);
        feed(other, away_and_back_unreleased());
        run_from(&bridge, false);
        feed(other, vec![key(egui::Key::Space, true)]);
        assert_eq!(
            bridge.lock().course.control(),
            Control::Pause,
            "outside a run"
        );
        let (mut feed, bridge) = plugged_windows();
        run_from(&bridge, false);
        feed(other, vec![key(egui::Key::Space, true)]);
        feed(other, away_and_back_unreleased());
        bridge.lock().course.ask(Control::Run);
        feed(other, vec![key(egui::Key::Space, true)]);
        assert_eq!(bridge.lock().course.control(), Control::Pause, "in a run");
    }

    #[test]
    fn a_key_taken_in_another_window_and_let_go_of_unheard_is_pressed_anew_in_the_main_one() {
        let other = egui::ViewportId::from_hash_of("another window");
        let (mut feed, bridge) = plugged_windows();
        run_from(&bridge, false);
        feed(other, vec![key(egui::Key::Space, true)]);
        feed(other, vec![egui::Event::WindowFocused(false)]);
        bridge.lock().life = Life::Idle;
        feed(egui::ViewportId::ROOT, Vec::new());
        assert_eq!(
            keys_and_text(feed(egui::ViewportId::ROOT, typing(egui::Key::Space, " "))),
            typing(egui::Key::Space, " ")
        );
    }

    #[test]
    fn a_key_down_in_another_window_is_a_fresh_press_in_the_main_one() {
        let (mut feed, bridge) = plugged_windows();
        feed(
            egui::ViewportId::from_hash_of("a window closed with the key down"),
            vec![key(egui::Key::A, true)],
        );
        run_from(&bridge, false);
        feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"));
        bridge.lock().life = Life::Idle;
        feed(egui::ViewportId::ROOT, Vec::new());
        assert!(
            keys_and_text(feed(egui::ViewportId::ROOT, typing(egui::Key::A, "a"))).is_empty(),
            "taken, and so its repeat after the run"
        );
    }

    #[test]
    fn a_key_let_go_of_while_the_window_was_unfocused_in_a_run_is_pressed_anew_in_it() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![key(egui::Key::Space, true)]);
        feed(away_and_back_unreleased());
        bridge.lock().course.ask(Control::Run);
        feed(vec![key(egui::Key::Space, true)]);
        assert_eq!(bridge.lock().course.control(), Control::Pause);
    }

    #[test]
    fn a_taken_keys_release_after_the_focus_is_lost_is_kept_from_the_window() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(typing(egui::Key::A, "a"));
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert!(
            keys_and_text(feed(vec![
                egui::Event::WindowFocused(false),
                key(egui::Key::A, false)
            ]))
            .is_empty(),
            "as Windows lets go of it"
        );
    }

    #[test]
    fn a_key_the_window_forgot_with_its_focus_is_not_let_go_of_as_a_play_takes_over() {
        let (mut feed, bridge) = plugged();
        feed(vec![
            key(egui::Key::A, true),
            egui::Event::WindowFocused(false),
        ]);
        run_from(&bridge, false);
        assert!(keys_and_text(feed(Vec::new())).is_empty());
    }

    #[test]
    fn a_clipboard_chords_key_let_go_of_while_the_window_was_unfocused_is_pressed_anew_after() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![egui::Event::Copy]);
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        feed(away_and_back_unreleased());
        assert_eq!(
            keys_and_text(feed(typing(egui::Key::C, "c"))),
            typing(egui::Key::C, "c")
        );
    }

    #[test]
    fn insert_lets_go_of_a_clipboard_chord_only_on_windows() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![egui::Event::Copy]);
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        feed(vec![key(egui::Key::Insert, false)]);
        assert_eq!(
            feed(vec![egui::Event::Copy]).is_empty(),
            !cfg!(target_os = "windows"),
            "Insert makes Copy with Ctrl only on Windows"
        );
    }

    #[test]
    fn a_clipboard_chords_key_let_go_of_in_another_window_is_kept_from_it() {
        let (mut feed, bridge) = plugged_windows();
        run_from(&bridge, false);
        feed(egui::ViewportId::ROOT, vec![egui::Event::Copy]);
        assert!(
            feed(
                egui::ViewportId::from_hash_of("another window"),
                vec![key(egui::Key::C, false)]
            )
            .is_empty()
        );
    }

    #[test]
    fn a_clipboard_chords_key_repeating_once_its_command_is_let_go_of_types_nothing() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![egui::Event::Copy]);
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        assert!(
            keys_and_text(feed(typing(egui::Key::C, "c"))).is_empty(),
            "a repeat"
        );
        feed(vec![key(egui::Key::C, false)]);
        assert_eq!(
            keys_and_text(feed(typing(egui::Key::C, "c"))),
            typing(egui::Key::C, "c"),
            "pressed anew"
        );
    }

    #[test]
    fn text_after_a_dropped_key_that_types_none_is_another_keys() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        feed(vec![key(egui::Key::ArrowRight, true)]);
        bridge.lock().life = Life::Idle;
        feed(Vec::new());
        let text = egui::Event::Text("ž".to_owned());
        assert_eq!(
            keys_and_text(feed(vec![key(egui::Key::ArrowRight, true), text.clone()])),
            [text]
        );
    }

    #[test]
    fn keys_held_across_a_runs_end_reach_the_window_only_pressed_anew() {
        let (mut feed, bridge) = plugged();
        feed(typing(egui::Key::A, "a"));
        run_from(&bridge, false);
        feed(typing(egui::Key::B, "b"));
        bridge.lock().life = Life::Idle;
        let repeats = [typing(egui::Key::A, "a"), typing(egui::Key::B, "b")].concat();
        assert!(keys_and_text(feed(repeats)).is_empty(), "repeats");
        let releases = vec![key(egui::Key::A, false), key(egui::Key::B, false)];
        assert!(
            keys_and_text(feed(releases)).is_empty(),
            "nor their releases"
        );
        assert_eq!(
            keys_and_text(feed(typing(egui::Key::A, "a"))),
            typing(egui::Key::A, "a"),
            "pressed anew"
        );
    }

    #[test]
    fn a_key_pressed_as_a_run_never_taken_over_ends_is_not_let_go_of_before_its_press() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, true);
        feed(Vec::new());
        bridge.lock().life = Life::Idle;
        assert_eq!(keys_and_text(feed(space())), space());
        assert_eq!(
            keys_and_text(feed(vec![key(egui::Key::Space, false)])),
            [key(egui::Key::Space, false)],
            "nor left down"
        );
    }

    #[test]
    fn escape_held_from_before_a_run_stops_it_only_pressed_anew() {
        let (mut feed, bridge) = plugged();
        feed(vec![key(egui::Key::Escape, true)]);
        run_from(&bridge, false);
        feed(vec![key(egui::Key::Escape, true)]);
        assert_eq!(bridge.lock().course.control(), Control::Run, "a repeat");
        feed(vec![
            key(egui::Key::Escape, false),
            key(egui::Key::Escape, true),
        ]);
        assert_eq!(bridge.lock().course.control(), Control::Stop);
    }

    #[test]
    fn a_button_held_off_the_window_is_let_go_of_where_the_pointer_was_last_seen() {
        let mut users = Users::default();
        users.heard(&[button(OUTSIDE, true), egui::Event::PointerGone]);
        assert_eq!(
            users.let_go(None, false, DEFAULT_CLICK_DIST),
            [
                egui::Event::PointerMoved(
                    OUTSIDE + egui::vec2(2.0 * DEFAULT_CLICK_DIST + 1.0, 0.0)
                ),
                egui::Event::PointerMoved(OUTSIDE),
                button(OUTSIDE, false),
            ]
        );
        assert_eq!(users.pointer_back(), egui::Event::PointerGone);
    }

    #[test]
    fn a_play_taking_over_again_puts_its_pointer_back_where_the_user_moved_it_from() {
        let (mut feed, bridge) = plugged();
        run_from(&bridge, false);
        bridge.lock().handshake = Handshake::Asked(0, vec![egui::Event::PointerMoved(INSIDE)]);
        feed(Vec::new());
        {
            let mut shared = bridge.lock();
            shared.handshake = Handshake::Idle;
            shared.course.ask(Control::Pause);
            shared.course.park();
        }
        let through = feed(vec![egui::Event::PointerMoved(OUTSIDE)]);
        assert_eq!(through, [egui::Event::PointerMoved(OUTSIDE)], "parked");
        bridge.control(Control::Run);
        assert_eq!(
            feed(Vec::new()).last(),
            Some(&egui::Event::PointerMoved(INSIDE))
        );
    }
}
