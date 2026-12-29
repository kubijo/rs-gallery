//! The Interactions panel: the selected scene's plays,
//! run on the live canvas to watch and debug.
//!
//! The headless run's verdict is the one that counts.

use std::collections::{HashMap, HashSet};

use camino::{Utf8Path, Utf8PathBuf};

use crate::{
    KnobState, PlayEntry,
    chrome::{
        Bar, IconCell, RowFill, RowState, TextCell, hairline_across, paint_row_text, row_text,
    },
    context::Pin,
    live::{Bridge, Control, Standing},
    play::{
        PlayRun, Unlanded,
        log::{AttachmentKind, Entry, Outcome, What},
    },
    render::{Ledger, Overrides},
    svg::Icons,
    theme::{
        accent, line, size,
        size::{GLYPH, ICON},
        space, status, surface, text,
    },
};

#[derive(Default)]
pub(crate) struct Interactions {
    bridge: Bridge,
    plugged: bool,
    plays: Vec<PlayEntry>,
    /// The keys of the scenes [`Self::plays`] are for.
    with_plays: HashSet<String>,
    /// The play last run, which a hot reload runs again: its scene's key and its name.
    last: Option<(String, &'static str)>,
    /// The play picked in the list to look at, run or not:
    /// its scene's key and its name.
    selected: Option<(String, &'static str)>,
    /// Run [`Self::last`] once the play running now has stopped.
    rerun: Option<Rerun>,
    /// The longest log a run of [`Self::last`] has left:
    /// what lies ahead of a run not that far yet.
    outline: Vec<Entry>,
    finished: Option<PlayRun>,
    /// Counted up by each run or reset on a scene, by its key, so the widgets
    /// that scene draws in its own `Ui` start each one with fresh memory;
    /// state kept under a global id carries over.
    generations: HashMap<String, u64>,
    /// The scene code the plays were read from.
    pub(crate) revision: Option<crate::SceneRevision>,
    /// The knobs the running play set,
    /// held against the scene's own writes.
    ledger: Option<Ledger>,
    /// Each reference image shown, by its path.
    references: HashMap<Utf8PathBuf, Shown>,
    /// A scene to give fresh knobs and memory on the next frame.
    reset: Option<String>,
}

/// A run of [`Interactions::last`] waiting for the play running now to stop.
#[derive(Clone, Copy)]
struct Rerun {
    /// The step it goes to and pauses at the end of, by its place in the log.
    seek: Option<usize>,
}

impl Interactions {
    /// The catalog's plays, as the source now has them;
    /// a play run before runs again, from the new code.
    /// A play the new code no longer has is forgotten, its run with it.
    pub(crate) fn reload(&mut self, plays: Vec<PlayEntry>, replay: bool) {
        self.set_plays(plays);
        let known = |play: &Option<(String, &'static str)>, plays: &[PlayEntry]| {
            play.as_ref().is_none_or(|(key, name)| {
                plays
                    .iter()
                    .any(|play| play.name == *name && play.scene.to_string() == *key)
            })
        };
        if !known(&self.selected, &self.plays) {
            self.selected = None;
        }
        if !known(&self.last, &self.plays) {
            self.stop();
            self.forget();
            return;
        }
        // New code may log other steps.
        self.outline.clear();
        if replay && self.last.is_some() {
            self.restart(self.rerun.and_then(|rerun| rerun.seek));
        }
    }

    fn set_plays(&mut self, plays: Vec<PlayEntry>) {
        self.with_plays = plays.iter().map(|play| play.scene.to_string()).collect();
        self.plays = plays;
    }

    /// How many runs and resets the scene `key` has had, to salt its widgets' ids with.
    pub(crate) fn generation(&self, key: &str) -> u64 {
        self.generations.get(key).copied().unwrap_or_default()
    }

    fn of_scene<'p>(&'p self, key: &'p str) -> impl Iterator<Item = &'p PlayEntry> {
        self.plays
            .iter()
            .filter(move |play| play.scene.to_string() == key)
    }

    /// `plays` of the scene `key`, `name` among them standing at `log`,
    /// for a shell scene to show: running or paused, or over as `run` says.
    #[cfg(feature = "shell-scenes")]
    pub(crate) fn posed(
        plays: Vec<PlayEntry>,
        key: &str,
        name: &'static str,
        log: Vec<Entry>,
        run: Option<PlayRun>,
        paused: bool,
    ) -> Self {
        let mut posed = Self::default();
        posed.bridge = Bridge::posed(log, run, paused);
        posed.finished = posed.bridge.take_run();
        posed.plugged = true;
        posed.set_plays(plays);
        posed.last = Some((key.to_owned(), name));
        posed
    }

    /// Run `name` of the scene `key`, stopping any play running first.
    pub(crate) fn run(&mut self, key: &str, name: &'static str) {
        let play = Some((key.to_owned(), name));
        if self.last != play {
            self.outline.clear();
        }
        self.last = play;
        self.selected = None;
        self.restart(None);
    }

    /// Have the play last run stand paused at the end of the step
    /// at `entry` in its log: onward from where it is for a step
    /// still ahead of it, at the reader's pace, and for any other
    /// from the start again, at full speed.
    pub(crate) fn run_to(&mut self, entry: usize) {
        let ahead = self
            .log()
            .get(entry)
            .is_none_or(|step| step.outcome.is_none());
        if self.running() && ahead {
            self.bridge.run_until(entry);
            return;
        }
        if self.last.is_some() {
            self.restart(Some(entry));
        }
    }

    /// The run is over and gone, and nothing is left to run again.
    fn forget(&mut self) {
        self.last = None;
        self.rerun = None;
        self.outline.clear();
        self.finished = None;
        self.bridge.clear_log();
    }

    /// The log as the panel lists it, and how many of its entries
    /// the run has got to: past those, what the longest run before
    /// it logged, still ahead of this one.
    ///
    /// Nothing is ahead of a run that failed.
    fn listed(&self) -> (Vec<Entry>, usize) {
        let mut log = self.log();
        let reached = log.len();
        let failed = self
            .finished
            .as_ref()
            .is_some_and(|run| run.failure.is_some());
        if !failed {
            log.extend(self.outline.iter().skip(reached).cloned());
        }
        (log, reached)
    }

    /// Show `name` of the scene `key` in the panel, without running it.
    pub(crate) fn select(&mut self, key: &str, name: &'static str) {
        self.selected = Some((key.to_owned(), name));
    }

    /// Stop the play running now and run [`Self::last`] once it has,
    /// to the end of the step at `seek` in its log when given.
    fn restart(&mut self, seek: Option<usize>) {
        self.bridge.control(Control::Stop);
        self.rerun = Some(Rerun { seek });
    }

    /// The play running now, as far as it has got.
    pub(crate) fn playing(&self) -> Option<Playing> {
        let standing = self.bridge.standing()?;
        let (_, name) = self.last.as_ref()?;
        let log = self.log();
        let steps = log.iter().filter(|entry| entry.step_path().is_some());
        Some(Playing {
            name,
            step: steps
                .clone()
                .rfind(|entry| entry.outcome.is_none())
                .and_then(|entry| entry.step_path())
                .map(str::to_owned),
            done: steps.filter(|entry| entry.outcome.is_some()).count(),
            frames: log.iter().map(|entry| entry.frames.end).max().unwrap_or(0),
            standing,
        })
    }

    pub(crate) fn has_plays(&self, key: &str) -> bool {
        self.with_plays.contains(key)
    }

    /// The play last run on the scene `key`.
    fn current(&self, key: &str) -> Option<&'static str> {
        self.last
            .as_ref()
            .filter(|(scene, _)| scene == key)
            .map(|(_, name)| *name)
    }

    /// The play the panel shows for the scene `key`: the one picked, else the one last run.
    fn shown(&self, key: &str) -> Option<&'static str> {
        self.selected
            .as_ref()
            .filter(|(scene, _)| scene == key)
            .map(|(_, name)| *name)
            .or_else(|| self.current(key))
    }

    pub(crate) fn stop(&self) {
        self.bridge.control(Control::Stop);
    }

    /// Clear the run on the scene `key`, and give the scene fresh knobs and memory on the next frame.
    pub(crate) fn reset(&mut self, key: &str) {
        self.stop();
        self.forget();
        self.reset = Some(key.to_owned());
    }

    pub(crate) fn pause(&self) {
        self.bridge.control(Control::Pause);
    }

    pub(crate) fn resume(&self) {
        self.bridge.control(Control::Run);
    }

    pub(crate) fn step(&self) {
        self.bridge.control(Control::Step);
    }

    pub(crate) fn running(&self) -> bool {
        self.bridge.running()
    }

    /// How many times over each of a play's frames
    /// takes its 60th of a second, 1 at full speed.
    ///
    /// The reader's for as long as the window is open:
    /// a test or a capture knows nothing of it.
    pub(crate) fn slowed(&self) -> u32 {
        self.bridge.slowed()
    }

    pub(crate) fn slow(&self, by: u32) {
        self.bridge.slow(by);
    }

    /// How the last run went, once it is over.
    pub(crate) fn finished(&self) -> Option<&PlayRun> {
        self.finished.as_ref()
    }

    /// The running or last play's log as it stands.
    pub(crate) fn log(&self) -> Vec<Entry> {
        self.bridge.log()
    }

    /// Each frame the running or last run drew, with its span if it was paced.
    #[cfg(test)]
    pub(crate) fn spans(&self) -> Vec<Option<crate::live::Span>> {
        self.bridge.spans()
    }

    /// Tells of the play even once its window is gone.
    #[cfg(test)]
    pub(crate) fn bridge(&self) -> Bridge {
        self.bridge.clone()
    }

    /// Whether the play has the window's pointer and keys.
    pub(crate) fn has_window(&self) -> bool {
        self.bridge.has_window()
    }

    /// Whether the play waits on a pause, between gestures.
    pub(crate) fn paused(&self) -> bool {
        self.bridge.paused()
    }

    /// Once a frame, before the canvas draws, with the scene it shows
    /// and the renderer drawing it: a play of another scene stops,
    /// and a pending run starts once the last has.
    ///
    /// The key of a scene a run starts on,
    /// whose knobs go back to their defaults.
    pub(crate) fn poll(
        &mut self,
        ctx: &egui::Context,
        shown: Option<&str>,
        renderer: &'static str,
    ) -> Option<String> {
        if !self.plugged {
            ctx.add_plugin(crate::live::LivePlugin::new(self.bridge.clone()));
            self.plugged = true;
        }
        // A run whose play was forgotten while it ran is over and gone.
        if let Some(run) = self.bridge.take_run()
            && self.last.is_some()
        {
            if run.log.len() >= self.outline.len() {
                self.outline.clone_from(&run.log);
            }
            self.finished = Some(run);
        }
        if let Some(reset) = self.reset.take() {
            // A run stopped by the reset may still finish this frame; it is over all the same.
            self.finished = None;
            *self.generations.entry(reset.clone()).or_default() += 1;
            return Some(reset);
        }
        let last = self.last.clone()?;
        if shown != Some(last.0.as_str()) {
            self.bridge.control(Control::Stop);
            self.rerun = None;
            return None;
        }
        if self.bridge.running() {
            return None;
        }
        let rerun = self.rerun.take()?;
        let entry = *self.of_scene(&last.0).find(|play| play.name == last.1)?;
        self.finished = None;
        *self.generations.entry(last.0.clone()).or_default() += 1;
        self.ledger = Some(Ledger::new(Overrides::default()));
        self.bridge.start(ctx, entry, renderer, rerun.seek);
        Some(last.0)
    }

    /// Actions the canvas's scene reported this frame.
    pub(crate) fn report(&self, actions: &[String]) {
        self.bridge.report(actions);
    }

    /// Where the canvas draws the scene this frame.
    pub(crate) fn report_canvas(&self, canvas: egui::Rect) {
        self.bridge.report_canvas(canvas);
    }

    pub(crate) fn report_scene(&self, scene: std::collections::HashSet<egui::accesskit::NodeId>) {
        self.bridge.report_scene(scene);
    }

    /// Set the knobs the running play holds on the scene `key`'s `knobs`,
    /// before the canvas draws: the slots to hold.
    /// Another scene's knobs are left alone, as on the frame a play is left for one.
    pub(crate) fn hold(&mut self, key: &str, knobs: &mut [KnobState]) -> Vec<Pin> {
        let ours = self.bridge.running() && self.current(key).is_some();
        let Some(ledger) = self.ledger.as_mut().filter(|_| ours) else {
            return Vec::new();
        };
        for over in self.bridge.take_knobs() {
            ledger.set(over);
        }
        let (pins, refused) = match ledger.apply_knobs(knobs) {
            Ok(pins) => (pins, None),
            Err(refused) => (Vec::new(), Some((refused.key, refused.error.summary()))),
        };
        let unlanded = ledger
            .unlanded()
            .map(|over| Unlanded {
                key: over.key.clone(),
                why: ledger.reason(&over.key).map(str::to_owned),
            })
            .collect();
        self.bridge.held(unlanded, refused);
        pins
    }
}

/// A play left running would wait on a frame no window draws.
impl Drop for Interactions {
    fn drop(&mut self) {
        self.bridge.control(Control::Stop);
    }
}

/// A running play, as the scene's header tells of it.
pub(crate) struct Playing {
    pub(crate) name: &'static str,
    /// The step it is in, if one is open.
    pub(crate) step: Option<String>,
    /// Steps over so far.
    pub(crate) done: usize,
    pub(crate) frames: u32,
    pub(crate) standing: Standing,
}

/// What a play holds while it runs.
pub(crate) const LOCKED: &str =
    "The window takes none of your input while a play runs: Space pauses it, Esc stops it.";

/// The keys a running play answers to, as a hint in place of the buttons the pointer can't reach.
const KEYS: &str = "Space pauses · Esc stops";

/// The scene's header bar while a play runs on its canvas: whose, how far, and how to stop it.
/// It takes the header's place at the header's height, so the canvas never moves,
/// and the scene's own toggles, Source among them, stay out of the play's way.
pub(crate) fn render_playing(
    ui: &mut egui::Ui,
    plays: &mut Interactions,
    playing: &Playing,
    icons: &Icons,
) {
    crate::chrome::Bar::new()
        .fill(accent::PLAYING)
        .show_leading(ui, |ui| playing_bar(ui, plays, playing, icons));
}

fn playing_bar(ui: &mut egui::Ui, plays: &mut Interactions, playing: &Playing, icons: &Icons) {
    let ink = |words: String| egui::RichText::new(words).color(text::ON_FILL);
    let (icon, verb) = match playing.standing {
        Standing::Paused => (&icons.pause, "Paused"),
        Standing::Pausing => (&icons.pause, "Pausing"),
        Standing::Playing => (&icons.play, "Playing"),
    };
    icon.show(ui, ICON, text::ON_FILL);
    ui.label(ink(format!("{verb} {}", crate::play_title(playing.name))));
    crate::chrome::separator(ui, line::SEPARATOR_ON_FILL);
    if playing.standing == Standing::Paused {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let cell = |text, icon| TextCell::new(text).icon(icon).on_fill().inset(space::ITEM);
            if cell("Resume", &icons.play).show(ui).clicked() {
                plays.resume();
            }
            if cell("Step", &icons.step)
                .show(ui)
                .on_hover_text("Run to the next step's end")
                .clicked()
            {
                plays.step();
            }
            if cell("Stop", &icons.stop).show(ui).clicked() {
                plays.stop();
            }
        });
    } else {
        ui.label(ink(KEYS.to_owned()).strong());
    }
    crate::chrome::separator(ui, line::SEPARATOR_ON_FILL);
    let steps = if playing.done == 1 { "step" } else { "steps" };
    let done = format!("{} {steps} done · {} frames", playing.done, playing.frames);
    let progress = match &playing.step {
        Some(step) => format!("in {step} · {done}"),
        None => done,
    };
    ui.add(egui::Label::new(ink(progress)).truncate());
}

/// Where the Interactions section is drawn, and so what its header offers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Placement {
    /// Under the canvas, with a way out into a window of its own.
    Docked,
    /// In a window of its own, with a way back.
    Apart,
}

/// What a click in the section's header asks of the shell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Move {
    PopOut,
    BringBack,
}

/// The paces a reader picks from for a play on the canvas, slowest first:
/// how many times over each of the play's frames takes its 60th of a second, and what that is called.
/// Slowed at all, two clicks in a row are no double click: they come over egui's 0.3 s apart.
const PACES: [(u32, &str); 4] = [(8, "1/8"), (4, "1/4"), (2, "1/2"), (1, "1×")];

/// A play's speed in the section's header: [`PACES`]' steps, faster to the right.
fn pace(ui: &mut egui::Ui, plays: &Interactions, icons: &Icons) {
    let slowed = plays.slowed();
    let at = PACES
        .iter()
        .position(|(by, _)| *by == slowed)
        .unwrap_or(PACES.len() - 1);
    let (by, name) = PACES[at];
    let hint = match by {
        1 => "Play speed: full, as a play's test runs it".to_owned(),
        by => format!(
            "Play speed: {name}. A play's gestures and waits take {by} times as long, \
             with a rest before each gesture. \
             Click the speed, or double-click the slider, for full speed."
        ),
    };
    let shown = crate::stepped::Stepped {
        icon: &icons.pace,
        sets: "Play speed",
        steps: &PACES.map(|(_, name)| name),
        at,
        reads: name,
        hint: &hint,
        held: &hint,
        back: (by != 1).then_some("Full play speed"),
    }
    .show(ui);
    match shown.asked {
        Some(crate::stepped::Asked::Step(to)) => plays.slow(PACES[to].0),
        Some(crate::stepped::Asked::Back) => plays.slow(1),
        None => {}
    }
}

/// The way out of `placement`, as an icon on a cell the header's whole height:
/// into a window of the section's own, or back under the canvas. Whether it was clicked.
pub(crate) fn placing(ui: &mut egui::Ui, placement: Placement, icons: &Icons) -> bool {
    let (icon, label, hint) = match placement {
        Placement::Docked => (
            &icons.pop_out,
            "Pop out",
            "Pop out: show this in a window of its own",
        ),
        Placement::Apart => (
            &icons.bring_back,
            "Bring back",
            "Bring back: show this under the canvas again",
        ),
    };
    IconCell::new(icon, label)
        .glyph(GLYPH)
        .show(ui)
        .on_hover_text(hint)
        .on_disabled_hover_text("Not while a play runs: the canvas would move under it")
        .clicked()
}

/// The Interactions section for the scene `key`, titled `title`: its plays on the left,
/// the run and its log on the right.
pub(crate) fn render_interactions(
    ui: &mut egui::Ui,
    plays: &mut Interactions,
    key: &str,
    title: &str,
    placement: Placement,
    icons: &Icons,
) -> Option<Move> {
    let mut moved = None;
    crate::chrome::Bar::titled(&format!("Interactions · {title}"))
        .note("runs the scene's plays on the canvas")
        .flush_end()
        .show(ui, |ui| {
            let placed = ui.add_enabled_ui(!plays.running(), |ui| placing(ui, placement, icons));
            if placed.inner {
                moved = Some(match placement {
                    Placement::Docked => Move::PopOut,
                    Placement::Apart => Move::BringBack,
                });
            }
            crate::chrome::separator(ui, line::SEPARATOR);
            pace(ui, plays, icons);
        });
    // A gutter parts the list from the run beside it, as between any two panels.
    let widest = (ui.available_width() / 2.0).max(PLAYS_LIST_LEAST_W);
    egui::Panel::left(ui.scope_id().with("gallery-plays"))
        .resizable(true)
        .default_size(PLAYS_LIST_W)
        .size_range(PLAYS_LIST_LEAST_W..=widest)
        .frame(egui::Frame::NONE.fill(surface::PANEL))
        .show(ui, |ui| {
            // A bar of its own beside the rows: a floating one lies over each row's run cell
            // and takes the clicks at the cell's edge.
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| render_plays(ui, plays, key, icons));
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| render_run(ui, plays, key, placement, icons));
    moved
}

/// How wide the list of a scene's plays starts, beside its run.
/// Dragged, it takes at most half the section.
const PLAYS_LIST_W: f32 = 210.0;
/// The least the list can be dragged to.
const PLAYS_LIST_LEAST_W: f32 = 140.0;

/// The scene's plays: a row picks one to look at, its green button runs it.
fn render_plays(ui: &mut egui::Ui, plays: &mut Interactions, key: &str, icons: &Icons) {
    const INSET: f32 = space::INSET;
    /// How thick the rule under each row is:
    /// a line within the list, not a gutter between panels.
    const RULE: f32 = 1.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    let shown = plays.shown(key);
    let names: Vec<&'static str> = plays.of_scene(key).map(|play| play.name).collect();
    for (at, name) in names.into_iter().enumerate() {
        let selected = Some(name) == shown;
        let title = crate::play_title(name);
        // The run cell's width at the row's end, and the name wrapped
        // in what is left of the row, which grows to hold every line of it.
        let side = size::ROOMY_ROW;
        let words = egui::WidgetText::from(title.as_str()).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            ui.available_width() - side - 2.0 * INSET,
            egui::TextStyle::Button,
        );
        let height = (words.size().y + 2.0 * space::ITEM).max(size::ROOMY_ROW);
        // A point more than the row, for the rule under it:
        // the row's fill and its button end over the rule, not on it.
        let (taken, picked) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height + RULE),
            egui::Sense::click(),
        );
        // On whole pixels, and its end cell painted from these
        // same edges: rounded apart, at a display scale such
        // as 1.25 the two ended a pixel apart, top or bottom.
        let row = {
            use egui::emath::GuiRounding as _;
            taken
                .with_max_y(taken.bottom() - RULE)
                .round_to_pixels(ui.pixels_per_point())
        };
        let picked = picked.on_hover_cursor(egui::CursorIcon::PointingHand);
        picked
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &title));
        let visuals = ui.style().interact_selectable(&picked, selected);
        // Over its run button too, which takes the hover from the row under it.
        let over = ui.rect_contains_pointer(row);
        let striped = if at % 2 == 1 {
            RowState::Stripe
        } else {
            RowState::Rest
        };
        RowFill::reserve(ui).paint(ui, row, RowState::of(selected, over, striped));
        hairline_across(ui, taken.x_range(), row.bottom(), line::DIVIDER);
        // The row's own end: as tall as the row, and square at its corners.
        let run_at = {
            use egui::emath::GuiRounding as _;
            let left = (row.right() - side).round_to_pixels(ui.pixels_per_point());
            egui::Rect::from_min_max(egui::pos2(left, row.top()), row.max)
        };
        paint_row_text(
            ui,
            &words,
            row.left() + INSET,
            row.center().y,
            egui::TextStyle::Button,
            visuals.text_color(),
        );
        let wanted = over || picked.has_focus();
        if picked.clicked() {
            plays.select(key, name);
        }
        // In a child of its own, after the row: the button is then
        // the one a click on it reaches, and the next row still starts
        // where this one ends. `Ui::put` would start it
        // where the button ends, short of that.
        let mut end = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("gallery-play-end", name))
                .max_rect(run_at),
        );
        if plays.running() && plays.current(key) == Some(name) {
            let (_, response) = end.allocate_exact_size(run_at.size(), egui::Sense::hover());
            end.painter().rect_filled(run_at, 0.0, accent::PLAYING);
            let going = !plays.paused();
            bouncing_dots(&end, run_at.center(), text::ON_FILL, going);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Running {title}"))
            });
            response.on_hover_text("Running on the canvas now");
            continue;
        }
        let run = run_button(&end, icons, run_at, &format!("Run {title}"), wanted);
        if run
            .on_hover_text(format!("Run {title} on the canvas, from a fresh scene"))
            .clicked()
        {
            plays.run(key, name);
        }
    }
}

/// Three dots about `centre` that hop in turn while `going`, and sit level while not.
fn bouncing_dots(ui: &egui::Ui, centre: egui::Pos2, ink: egui::Color32, going: bool) {
    const RADIUS: f32 = 1.75;
    const APART: f32 = 5.0;
    /// How high a dot hops, and how long a round of the three takes.
    const HOP: f32 = 2.5;
    const ROUND: f64 = 0.9;
    /// How far behind the dot before it each starts, as a share of a round.
    const LAG: f64 = 0.15;
    // Often enough to read as motion, at half the rate of a 60 Hz display:
    // the frame after this wait comes at the display's next refresh.
    const FRAME: std::time::Duration = std::time::Duration::from_millis(17);
    let now = ui.input(|input| input.time);
    for at in 0..3_u8 {
        let across = APART * (f32::from(at) - 1.0);
        let up = if going {
            let phase = (now / ROUND - LAG * f64::from(at)).rem_euclid(1.0);
            // A hop in the first half of the round, at rest in the second.
            #[expect(clippy::cast_possible_truncation, reason = "a share of a hop")]
            let lift = (phase * 2.0 * std::f64::consts::PI).sin().max(0.0) as f32;
            HOP * lift
        } else {
            0.0
        };
        let dot = centre + egui::vec2(across, -up);
        ui.painter().circle_filled(dot, RADIUS, ink);
    }
    if going {
        ui.ctx().request_repaint_after(FRAME);
    }
}

/// A green button filling `cell`, with the play icon on it,
/// shown only where `wanted`: its row under the pointer or focused.
fn run_button(
    ui: &egui::Ui,
    icons: &Icons,
    cell: egui::Rect,
    label: &str,
    wanted: bool,
) -> egui::Response {
    IconCell::new(&icons.play, label)
        .fill(Some(accent::RUN), crate::theme::lit(accent::RUN))
        .ink(text::ON_FILL, text::ON_FILL)
        .shown(wanted)
        .show_at(ui, cell)
}

/// The run of the scene's play: where it is,
/// what can be done with it, and its log.
fn render_run(
    ui: &mut egui::Ui,
    plays: &mut Interactions,
    key: &str,
    placement: Placement,
    icons: &Icons,
) {
    let body = egui::Frame::NONE.inner_margin(space::PANEL);
    let Some(name) = plays.shown(key) else {
        body.show(ui, |ui| {
            ui.weak("Pick a play to look at it, or press its green button to run it.");
            ui.weak("It runs on the canvas above, from a fresh scene.");
        });
        return;
    };
    // Set closer than a bar's own cells, as on the playing banner:
    // four of them would leave the run's standing little room.
    let cell = |text, icon| TextCell::new(text).icon(icon).inset(space::ITEM);
    if plays.current(key) != Some(name) {
        Bar::titled("Not run yet").flush_end().show(ui, |ui| {
            if cell("Run", &icons.play)
                .accent(accent::RUN)
                .show(ui)
                .on_hover_text("Run it on the canvas, from a fresh scene")
                .clicked()
            {
                plays.run(key, name);
            }
        });
        body.show(ui, |ui| {
            ui.weak("Its steps, gestures and checks fill in here as it goes.");
        });
        return;
    }
    let standing = plays.bridge.standing();
    let running = standing.is_some();
    let paused = standing == Some(Standing::Paused);
    let title = status(standing, plays.finished());
    // The window's pointer is the play's while it goes on; another window's is its own.
    let reachable = paused || placement == Placement::Apart;
    // From the bar's end: the last of each row first.
    Bar::titled(&title).flush_end().show(ui, |ui| {
        if running && reachable {
            if cell("Stop", &icons.stop)
                .show(ui)
                .on_hover_text("End the run here")
                .clicked()
            {
                plays.stop();
            }
            if cell("Restart", &icons.restart)
                .show(ui)
                .on_hover_text("Run it again from the start")
                .clicked()
            {
                plays.run(key, name);
            }
            if !paused {
                if cell("Pause", &icons.pause).show(ui).clicked() {
                    plays.pause();
                }
            } else {
                if cell("Step", &icons.step)
                    .show(ui)
                    .on_hover_text("Run to the next step's end")
                    .clicked()
                {
                    plays.step();
                }
                if cell("Resume", &icons.play).show(ui).clicked() {
                    plays.resume();
                }
            }
        } else if !running {
            if cell("Reset", &icons.reset)
                .show(ui)
                .on_hover_text("Clear this run and give the scene fresh knobs and memory")
                .clicked()
            {
                plays.reset(key);
            }
            if cell("Run again", &icons.restart).show(ui).clicked() {
                plays.run(key, name);
            }
        }
    });
    let locked = running && !paused;
    if locked {
        body.show(ui, |ui| ui.weak(LOCKED));
    }
    // To the pane's edges but its left: its scroll bar runs top to bottom down the right,
    // and its fade, not a margin, ends it at the bottom.
    let log = egui::Margin {
        left: space::PANEL.left,
        ..egui::Margin::ZERO
    };
    let lead = if locked { 0.0 } else { space::ITEM };
    egui::Frame::NONE
        .inner_margin(log)
        .show(ui, |ui| run_log(ui, plays, running, reachable, lead, icons));
}

/// The run's log, as a timeline of its steps: what each did, as far as the run has got,
/// and what lies ahead of it as an earlier run logged it. `lead` is the room over its first row,
/// inside what scrolls.
fn run_log(
    ui: &mut egui::Ui,
    plays: &mut Interactions,
    running: bool,
    reachable: bool,
    lead: f32,
    icons: &Icons,
) {
    let (log, reached) = plays.listed();
    // A step's row takes the run to that step's end, where the reader's pointer reaches it.
    let seekable = !running || reachable;
    let mut seek = None;
    // A bar of its own, there whenever the log runs past the pane, with the fade it had.
    let fade = ui.spacing().scroll.fade;
    ui.spacing_mut().scroll = egui::style::ScrollStyle {
        fade,
        ..egui::style::ScrollStyle::solid()
    };
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Clear of the bar by the pane's inset, as the log's left is of the pane's edge.
            ui.set_max_width((ui.available_width() - space::INSET).max(0.0));
            ui.add_space(lead);
            // Rows touch, so the rail down their left runs unbroken.
            ui.spacing_mut().item_spacing.y = 0.0;
            // Where a run still going stands: in the step
            // it has open, else at the end of its last.
            let outer = |entry: &Entry| entry.depth == 0 && entry.step_path().is_some();
            let got_to = &log[..reached];
            let open = got_to
                .iter()
                .rposition(|entry| outer(entry) && entry.outcome.is_none());
            let here = open.or_else(|| got_to.iter().rposition(outer));
            let here = here.filter(|_| running);
            let first = log.iter().position(outer);
            // Under the rows' nodes, drawn once all of them are placed.
            let rail = ui.painter().add(egui::Shape::Noop);
            let mut nodes = Vec::new();
            for (at, entry) in log.iter().enumerate() {
                let place = match at {
                    at if at >= reached => Place::Ahead,
                    at if Some(at) == here => Place::Here,
                    _ => Place::Behind,
                };
                let apart = outer(entry) && Some(at) != first;
                let row = log_row(ui, entry, place, seekable, apart, icons);
                if row.clicked {
                    seek = Some(at);
                }
                nodes.extend(row.node);
                if place == Place::Ahead {
                    continue;
                }
                if let Some(path) = reference(entry) {
                    ui.horizontal(|ui| {
                        ui.add_space(entry_left(entry.depth) + ICON + space::INLINE);
                        show_reference(ui, &mut plays.references, path);
                    });
                }
            }
            ui.painter().set(rail, rail_between(&nodes));
            if let Some(failure) = plays.finished().and_then(|run| run.failure.as_ref()) {
                ui.add_space(space::ITEM);
                ui.colored_label(ui.visuals().error_fg_color, failure.reason());
                if let Some(step) = failure.step() {
                    ui.weak(format!("in step {step}"));
                }
                if let Some(at) = failure.at() {
                    ui.weak(format!("at {}:{}", at.file, at.line));
                }
                if !failure.on_screen().is_empty() {
                    ui.weak(format!("on screen: {}", failure.on_screen().join(", ")));
                }
            }
        });
    if let Some(entry) = seek {
        plays.run_to(entry);
    }
}

/// The committed reference a check skipped
/// live keeps, to show what it expects.
fn reference(entry: &Entry) -> Option<&Utf8Path> {
    let What::Check(check) = &entry.what else {
        return None;
    };
    check
        .kept
        .as_ref()?
        .attachments
        .iter()
        .find(|attachment| attachment.kind == AttachmentKind::Reference)
        .map(|attachment| attachment.path.as_path())
}

/// The coarsest modified-time tick a common filesystem keeps: FAT's two seconds.
const MTIME_TICK: std::time::Duration = std::time::Duration::from_secs(2);

/// A reference image as last read, and when its file was written then.
struct Shown {
    modified: Option<std::time::SystemTime>,
    /// When to read it once more: it was read within a tick of being written,
    /// and a rewrite in that same tick leaves its modified time as it was.
    unsettled_until: Option<std::time::SystemTime>,
    /// `None` for a file that can't be read.
    texture: Option<egui::TextureHandle>,
}

impl Shown {
    /// Whether a file now `modified` is to be read again at `now`.
    fn stale(
        was: Option<&Self>,
        modified: Option<std::time::SystemTime>,
        now: std::time::SystemTime,
    ) -> bool {
        was.is_none_or(|was| {
            was.modified != modified || was.unsettled_until.is_some_and(|until| now >= until)
        })
    }
}

/// A reference image, or a tree's file by its path;
/// read again once the file changes, as a re-recorded reference does.
fn show_reference(ui: &mut egui::Ui, shown: &mut HashMap<Utf8PathBuf, Shown>, path: &Utf8Path) {
    if path.extension() != Some("png") {
        ui.weak(format!("reference: {path}"));
        return;
    }
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok();
    let now = std::time::SystemTime::now();
    if Shown::stale(shown.get(path), modified, now) {
        let texture = image::open(path).ok().map(|image| {
            let image = image.to_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            ui.ctx()
                .load_texture(path.as_str(), image, egui::TextureOptions::LINEAR)
        });
        let unsettled_until = modified
            .map(|modified| modified + MTIME_TICK)
            .filter(|until| now < *until);
        shown.insert(
            path.to_owned(),
            Shown {
                modified,
                unsettled_until,
                texture,
            },
        );
    }
    let shown = &shown[path];
    if let Some(until) = shown.unsettled_until {
        ui.ctx()
            .request_repaint_after(until.duration_since(now).unwrap_or_default());
    }
    match &shown.texture {
        Some(texture) => {
            ui.add(egui::Image::new(texture).max_height(160.0))
                .on_hover_text(format!("reference: {path}"));
        }
        None => {
            ui.weak(format!("reference: {path} (unreadable)"));
        }
    }
}

/// Where the run is: going, paused, or what it came to.
fn status(standing: Option<Standing>, finished: Option<&PlayRun>) -> String {
    match (standing, finished) {
        (Some(Standing::Paused), _) => "Paused".to_owned(),
        (Some(Standing::Pausing), _) => "Pausing at its gesture's end…".to_owned(),
        (Some(Standing::Playing), _) => "Running…".to_owned(),
        (None, Some(run)) if run.failure.is_some() => {
            format!("Failed after {} frames", run.frames)
        }
        (None, Some(run)) => format!("Passed in {} frames", run.frames),
        (None, None) => "Starting…".to_owned(),
    }
}

/// Where a log's entry lies to where the run has got.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Behind,
    /// The step the run stands in, or at the end of.
    Here,
    /// Not reached by this run: listed as an earlier one logged it.
    Ahead,
}

/// The rail's place from a row's left, and where an entry outside any step starts.
const RAIL: f32 = 10.0;
const LEAD: f32 = 26.0;
/// What each step an entry lies in past the first sets it further in by.
const INDENT: f32 = 16.0;

/// Where an entry `depth` steps in starts, from its row's left: what lies right in an outer step
/// starts under the step's name, so the rail stands as near the one as the other.
#[expect(clippy::cast_precision_loss, reason = "a step's depth")]
fn entry_left(depth: usize) -> f32 {
    LEAD + INDENT * depth.saturating_sub(1) as f32
}
/// The rail as far as the run has got, and past that: a track, travelled and not.
const RAIL_DONE: egui::Color32 = text::FAINT;
const RAIL_AHEAD: egui::Color32 = line::CONTROL_EDGE;
/// One width lit or not: an odd one would sit half a pixel off the even one,
/// and off the nodes' centres with it.
const RAIL_WIDTH: f32 = 2.0;
/// The ring of a step not reached, and of the one the run stands at.
const RING_WIDTH: f32 = 1.5;

/// One entry of the run's log, as a row on its timeline:
/// a rail down the left, brighter as far as the run has got,
/// with a node on it for each outer step saying how the step went,
/// ringed where the run stands and hollow for one ahead of it.
/// A step's row is a button where `seekable`, and says on hover
/// what a click does. Whether it was clicked.
fn log_row(
    ui: &mut egui::Ui,
    entry: &Entry,
    place: Place,
    seekable: bool,
    apart: bool,
    icons: &Icons,
) -> LogRow {
    /// A node's disc, and the ring of one not reached.
    const NODE: f32 = 7.0;
    const RING: f32 = 4.5;
    let step = entry.step_path().is_some();
    let ahead = place == Place::Ahead;
    // What a step holds stands close under it, and the next step stands apart from that:
    // the gap is over the step, in its row, so the rail runs on through it.
    let tall = ui.spacing().interact_size.y;
    let (band, gap) = match entry.depth {
        0 => (tall + space::INLINE, if apart { space::ITEM } else { 0.0 }),
        _ => (tall, 0.0),
    };
    let size = egui::vec2(ui.available_width(), band + gap);
    let sense = if step && seekable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (row, response) = ui.allocate_exact_size(size, sense);
    // The row's text is painted, so this is all a screen reader has of it.
    let said = line(entry).text().to_owned();
    response.widget_info(|| {
        if step {
            egui::WidgetInfo::labeled(egui::Role::Button, seekable, &said)
        } else {
            egui::WidgetInfo::labeled(egui::Role::Label, true, &said)
        }
    });
    let hovered = step && seekable && response.hovered();
    let weak = ui.visuals().weak_text_color();
    let content = row.with_min_y(row.top() + gap);
    let middle = content.center().y;
    let marked = if place == Place::Here {
        RowState::Here
    } else {
        RowState::Rest
    };
    RowFill::reserve(ui).paint(ui, content, marked);
    if hovered {
        ui.painter()
            .rect_filled(content, 0.0, crate::theme::state::HOVER_OVERLAY);
    }
    let painter = ui.painter();
    let rail = row.left() + RAIL;

    let (icon, colour) = match entry.outcome {
        Some(Outcome::Passed) => (&icons.passed, status::OK),
        Some(Outcome::Tolerated) => (&icons.passed, status::WARN),
        Some(Outcome::Failed) => (&icons.failed, status::BAD),
        Some(Outcome::Skipped) => (&icons.skipped, weak),
        None => (&icons.running, accent::PLAYING),
    };
    let mark = |centre: egui::Pos2, side: f32, ink: egui::Color32| {
        let drawn = egui::Rect::from_center_size(centre, egui::Vec2::splat(side));
        icon.paint(painter, drawn, ink);
    };
    let left = row.left() + entry_left(entry.depth);
    let mut on_rail = None;
    let text_left = if step && entry.depth == 0 {
        // A disc on the rail, in how the step went, its icon cut out of it;
        // hollow for a step not reached.
        let node = egui::pos2(rail, middle);
        on_rail = Some(Node {
            at: node,
            reached: (!ahead).then_some(colour),
        });
        if ahead {
            let ink = if hovered { text::NORMAL } else { RAIL_DONE };
            painter.circle(
                node,
                RING,
                surface::PANEL,
                egui::Stroke::new(RING_WIDTH, ink),
            );
        } else {
            painter.circle_filled(node, NODE, colour);
            mark(node, ICON - 2.0, surface::PANEL);
        }
        if place == Place::Here {
            let here = egui::Stroke::new(RING_WIDTH, accent::PLAYING);
            painter.circle_stroke(node, NODE + 2.5, here);
        }
        left
    } else {
        if !ahead {
            mark(egui::pos2(left + ICON / 2.0, middle), ICON, colour);
        }
        left + ICON + space::INLINE
    };

    // Ahead, a step's name still reads as one; what it holds recedes.
    let text = match (ahead, step) {
        (false, _) => line(entry),
        (true, true) => line(entry).color(ui.visuals().text_color()),
        (true, false) => line(entry).color(weak),
    };
    let ends = text_left
        + row_text(
            ui,
            text,
            egui::Rangef::new(text_left, row.right() - space::ITEM),
            middle,
            egui::TextStyle::Body,
            ui.visuals().text_color(),
        )
        .size()
        .x;
    // After the name: what a click does while hovered, else how long it took.
    let small = egui::TextStyle::Small.resolve(ui.style());
    let after = egui::pos2(ends + space::ITEM, middle);
    if hovered {
        let does = if ahead {
            "play to here"
        } else {
            "replay to here"
        };
        let ink = ui.visuals().strong_text_color();
        painter.text(after, egui::Align2::LEFT_CENTER, does, small, ink);
    } else if !ahead {
        let frames = format!("{} frames", entry.frames.len());
        painter.text(after, egui::Align2::LEFT_CENTER, frames, small, weak);
    }

    let clicked = step
        && seekable
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if ahead {
                "Play on to this step's end and pause there"
            } else {
                "Run again from the start to this step's end and pause there"
            })
            .clicked();
    LogRow {
        clicked,
        node: on_rail,
    }
}

/// What a row of the log tells the timeline around it.
struct LogRow {
    clicked: bool,
    /// Its node on the rail, if it is an outer step's.
    node: Option<Node>,
}

/// An outer step's node on the rail.
#[derive(Clone, Copy)]
struct Node {
    at: egui::Pos2,
    /// How the step went, in its colour, once the run has reached it.
    reached: Option<egui::Color32>,
}

/// The rail down the nodes, from the first to the last: a stretch the run has come down
/// fades from the colour of the step above to that of the step below it,
/// and one still ahead of the run is the bare track.
fn rail_between(nodes: &[Node]) -> egui::Shape {
    /// Stops along a stretch, each mixed in OKLab: between two the GPU mixes channel by channel,
    /// which over a whole stretch from green to red passes through brown.
    const STOPS: u16 = 8;
    let mut mesh = egui::Mesh::default();
    let half = RAIL_WIDTH / 2.0;
    for pair in nodes.windows(2) {
        let [above, below] = [pair[0], pair[1]];
        let (top, bottom) = match (above.reached, below.reached) {
            (Some(top), Some(bottom)) => (top, bottom),
            _ => (RAIL_AHEAD, RAIL_AHEAD),
        };
        let x = egui::Rangef::new(above.at.x - half, above.at.x + half);
        for stop in 0..=STOPS {
            let at = f32::from(stop) / f32::from(STOPS);
            let y = egui::lerp(above.at.y..=below.at.y, at);
            let colour = crate::theme::mix(top, bottom, at);
            mesh.colored_vertex(egui::pos2(x.min, y), colour);
            mesh.colored_vertex(egui::pos2(x.max, y), colour);
            if stop > 0 {
                let last = mesh.vertices.len() as u32 - 4;
                mesh.add_triangle(last, last + 1, last + 2);
                mesh.add_triangle(last + 1, last + 3, last + 2);
            }
        }
    }
    egui::Shape::mesh(mesh)
}

fn line(entry: &Entry) -> egui::RichText {
    match &entry.what {
        What::Step { label, .. } => egui::RichText::new(label).strong(),
        What::Gesture { label } => egui::RichText::new(label),
        What::Check(check) => {
            let mut text = format!("{} {}", check.subject, check.expected);
            match entry.outcome {
                Some(Outcome::Failed) => {
                    let actual = check.actual.as_deref().unwrap_or("nothing matched");
                    text.push_str(&format!("  got {actual}"));
                }
                Some(Outcome::Skipped) => text.push_str("  judged headless"),
                _ => {}
            }
            egui::RichText::new(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours down a rail's mesh, top to bottom, one per stop.
    fn stops(rail: &egui::Shape) -> Vec<egui::Color32> {
        let egui::Shape::Mesh(mesh) = rail else {
            panic!("the rail is a mesh");
        };
        mesh.vertices
            .iter()
            .step_by(2)
            .map(|vertex| vertex.color)
            .collect()
    }

    #[test]
    fn a_stretch_of_rail_the_run_came_down_fades_through_its_steps_colours() {
        let node = |y: f32, reached| Node {
            at: egui::pos2(10.0, y),
            reached,
        };
        let rail = rail_between(&[node(0.0, Some(status::OK)), node(80.0, Some(status::BAD))]);
        let down = stops(&rail);
        assert_eq!(
            down.first(),
            Some(&crate::theme::mix(status::OK, status::BAD, 0.0))
        );
        assert_eq!(
            down.last(),
            Some(&crate::theme::mix(status::OK, status::BAD, 1.0))
        );
        let middle = down[down.len() / 2];
        assert_eq!(
            middle,
            crate::theme::mix(status::OK, status::BAD, 0.5),
            "each stop mixed in OKLCh, not left to the GPU's channels"
        );
    }

    #[test]
    fn a_stretch_of_rail_still_ahead_of_the_run_is_the_bare_track() {
        let rail = rail_between(&[
            Node {
                at: egui::pos2(10.0, 0.0),
                reached: Some(status::OK),
            },
            Node {
                at: egui::pos2(10.0, 80.0),
                reached: None,
            },
        ]);
        assert!(stops(&rail).iter().all(|&stop| stop == RAIL_AHEAD));
    }

    #[test]
    fn a_reference_rewritten_since_it_was_shown_is_read_again() {
        let scratch = tempfile::tempdir().expect("a directory");
        let path = Utf8PathBuf::from_path_buf(scratch.path().join("canvas.png")).expect("UTF-8");
        let ctx = egui::Context::default();
        let mut shown = HashMap::new();
        let show = |shown: &mut HashMap<Utf8PathBuf, Shown>, side: u32, written| {
            image::RgbaImage::new(side, side)
                .save(&path)
                .expect("a reference");
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(written))
                .expect("dated");
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                show_reference(ui, shown, &path);
            });
            output.textures_delta.clear();
            let repaint = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            (
                shown[&path]
                    .texture
                    .as_ref()
                    .expect("readable")
                    .resolution(),
                repaint,
            )
        };
        let then = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        assert_eq!(show(&mut shown, 4, then).0, [4, 4]);
        assert_eq!(
            show(&mut shown, 8, then + std::time::Duration::from_secs(1)).0,
            [8, 8]
        );
        assert!(
            shown[&path].unsettled_until.is_none(),
            "written long before it was read"
        );
        let (_, repaint) = show(&mut shown, 4, std::time::SystemTime::now());
        assert!(
            shown[&path].unsettled_until.is_some(),
            "written just before it was read"
        );
        assert!(
            repaint <= MTIME_TICK,
            "read again once the tick is past, idle or not: {repaint:?}"
        );
    }

    #[test]
    fn a_reference_read_within_a_tick_of_its_writing_is_read_once_more_after() {
        let second = std::time::Duration::from_secs(1);
        let written = std::time::SystemTime::UNIX_EPOCH + 1_000 * second;
        let read = Shown {
            modified: Some(written),
            unsettled_until: Some(written + MTIME_TICK),
            texture: None,
        };
        assert!(
            !Shown::stale(Some(&read), Some(written), written + second),
            "within the tick"
        );
        assert!(
            Shown::stale(Some(&read), Some(written), written + MTIME_TICK),
            "once it is past"
        );
        let settled = Shown {
            unsettled_until: None,
            ..read
        };
        assert!(!Shown::stale(
            Some(&settled),
            Some(written),
            written + 60 * second
        ));
    }
}
