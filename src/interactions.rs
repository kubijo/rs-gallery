//! The Interactions panel: the selected scene's plays,
//! run on the live canvas to watch and debug.
//!
//! The headless run's verdict is the one that counts.

use std::collections::{HashMap, HashSet};

use camino::{Utf8Path, Utf8PathBuf};

use crate::{
    KnobState, PlayEntry,
    context::Pin,
    live::{Bridge, Control},
    play::{
        PlayRun, Unlanded,
        log::{AttachmentKind, Entry, Outcome, What},
    },
    render::{Ledger, Overrides},
    svg::{Icon, Icons},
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
    pending: bool,
    finished: Option<PlayRun>,
    /// Counted up by each run or reset on a scene, by its key,
    /// so the widgets that scene draws in its own `Ui` start each one with fresh memory;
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
            self.last = None;
            self.pending = false;
            self.finished = None;
            self.bridge.clear_log();
            return;
        }
        if replay && self.last.is_some() {
            self.restart();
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
        self.last = Some((key.to_owned(), name));
        self.selected = None;
        self.restart();
    }

    /// Show `name` of the scene `key` in the panel, without running it.
    pub(crate) fn select(&mut self, key: &str, name: &'static str) {
        self.selected = Some((key.to_owned(), name));
    }

    fn restart(&mut self) {
        self.bridge.control(Control::Stop);
        self.pending = true;
    }

    /// The play running now, as far as it has got.
    pub(crate) fn playing(&self) -> Option<Playing> {
        if !self.running() {
            return None;
        }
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
            paused: self.paused(),
            pausing: self.bridge.pausing(),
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
        self.last = None;
        self.pending = false;
        self.finished = None;
        self.bridge.clear_log();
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

    /// How the last run went, once it is over.
    pub(crate) fn finished(&self) -> Option<&PlayRun> {
        self.finished.as_ref()
    }

    /// The running or last play's log as it stands.
    pub(crate) fn log(&self) -> Vec<Entry> {
        self.bridge.log()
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
            self.pending = false;
            return None;
        }
        if !self.pending || self.bridge.running() {
            return None;
        }
        self.pending = false;
        let entry = *self.of_scene(&last.0).find(|play| play.name == last.1)?;
        self.finished = None;
        *self.generations.entry(last.0.clone()).or_default() += 1;
        self.ledger = Some(Ledger::new(Overrides::default()));
        self.bridge.start(ctx, entry, renderer);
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
    pub(crate) paused: bool,
    /// A pause is asked for, and the play finishes its gesture first.
    pub(crate) pausing: bool,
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
    let mut bar = crate::header_bar_filled(ui, PLAYING);
    let ui = &mut bar;
    ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
    let ink = |text: String| egui::RichText::new(text).color(egui::Color32::WHITE);
    let (icon, verb) = match (playing.paused, playing.pausing) {
        (true, _) => (&icons.pause, "Paused"),
        (false, true) => (&icons.pause, "Pausing"),
        (false, false) => (&icons.play, "Playing"),
    };
    icon.show(ui, ICON, egui::Color32::WHITE);
    ui.label(ink(format!("{verb} {}", playing.name)));
    if playing.paused {
        control(ui, plays, true, icons);
        if icon_button(ui, &icons.stop, "Stop", |button| button).clicked() {
            plays.stop();
        }
    } else {
        ui.label(ink(KEYS.to_owned()).strong());
    }
    let steps = if playing.done == 1 { "step" } else { "steps" };
    let done = format!("{} {steps} done · {} frames", playing.done, playing.frames);
    let progress = match &playing.step {
        Some(step) => format!("in {step} · {done}"),
        None => done,
    };
    ui.add(egui::Label::new(ink(progress)).truncate());
}

/// Icons' side in points, as the shell's sidebar draws them.
const ICON: f32 = 12.0;

/// A button reading `text` beside `icon`, `style` setting it up.
fn icon_button<'a>(
    ui: &mut egui::Ui,
    icon: &Icon,
    text: &'a str,
    style: impl FnOnce(egui::Button<'a>) -> egui::Button<'a>,
) -> egui::Response {
    let id = ui.make_persistent_id(("icon", text));
    let button =
        style(egui::Button::new((egui::Atom::custom(id, egui::Vec2::splat(ICON)), text)).gap(5.0));
    let shown = button.atom_ui(ui);
    if let Some(rect) = shown.rect(id) {
        let colour = ui.visuals().widgets.style(&shown.response).fg_stroke.color;
        icon.paint(ui.painter(), rect, colour);
    }
    shown.response
}

/// Pause, or Resume and Step once paused.
fn control(ui: &mut egui::Ui, plays: &Interactions, paused: bool, icons: &Icons) {
    if !paused {
        if icon_button(ui, &icons.pause, "Pause", |button| button).clicked() {
            plays.pause();
        }
        return;
    }
    if icon_button(ui, &icons.play, "Resume", |button| button).clicked() {
        plays.resume();
    }
    if icon_button(ui, &icons.step, "Step", |button| button)
        .on_hover_text("Run to the next step's end")
        .clicked()
    {
        plays.step();
    }
}

/// What marks a canvas a play is running on: deep enough for white text,
/// as the dark theme's font atlas draws dark text on a light fill thin.
pub(crate) const PLAYING: egui::Color32 = egui::Color32::from_rgb(0xB8, 0x5A, 0x00);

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
    {
        let mut header = crate::header_bar(ui);
        header.label(crate::header_title(&format!("Interactions · {title}")));
        header.weak("runs the scene's plays on the canvas");
        header.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
            let (label, hint, wanted) = match placement {
                Placement::Docked => ("Pop out", "Show this in a window of its own", Move::PopOut),
                Placement::Apart => (
                    "Bring back",
                    "Show this under the canvas again",
                    Move::BringBack,
                ),
            };
            if ui
                .add_enabled(!plays.running(), egui::Button::new(label))
                .on_hover_text(hint)
                .on_disabled_hover_text("Not while a play runs: the canvas would move under it")
                .clicked()
            {
                moved = Some(wanted);
            }
        });
    }
    egui::Panel::left(ui.id().with("gallery-plays"))
        .resizable(false)
        .exact_size(210.0)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)))
        .show(ui, |ui| render_plays(ui, plays, key, icons));
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 6)))
        .show(ui, |ui| render_run(ui, plays, key, placement, icons));
    moved
}

/// The scene's plays: a row picks one to look at, its green button runs it.
fn render_plays(ui: &mut egui::Ui, plays: &mut Interactions, key: &str, icons: &Icons) {
    ui.label(egui::RichText::new("Plays").strong());
    ui.add_space(4.0);
    let shown = plays.shown(key);
    let names: Vec<&'static str> = plays.of_scene(key).map(|play| play.name).collect();
    for name in names {
        let selected = Some(name) == shown;
        let height = ui.spacing().interact_size.y + 4.0;
        let (row, picked) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::click(),
        );
        picked.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
        });
        let visuals = ui.style().interact_selectable(&picked, selected);
        if selected || picked.hovered() {
            ui.painter()
                .rect_filled(row, visuals.corner_radius, visuals.bg_fill);
        }
        let side = height - 4.0;
        let run_at = egui::Rect::from_center_size(
            egui::pos2(row.right() - 2.0 - side / 2.0, row.center().y),
            egui::Vec2::splat(side),
        );
        let label = egui::Rect::from_min_max(
            row.min + egui::vec2(6.0, 0.0),
            egui::pos2(run_at.left() - 4.0, row.bottom()),
        );
        let galley = egui::WidgetText::from(name).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            label.width(),
            egui::TextStyle::Button,
        );
        let cut = galley.elided;
        ui.painter().galley(
            egui::pos2(label.left(), label.center().y - galley.size().y / 2.0),
            galley,
            visuals.text_color(),
        );
        let picked = if cut {
            picked.on_hover_text(name)
        } else {
            picked
        };
        if picked.clicked() {
            plays.select(key, name);
        }
        if plays.running() && plays.current(key) == Some(name) {
            ui.put(run_at, |ui: &mut egui::Ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
                ui.painter().rect_filled(rect, 3.0, PLAYING);
                icons.running.paint(
                    ui.painter(),
                    egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(ICON)),
                    egui::Color32::WHITE,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Label,
                        true,
                        format!("Running {name}"),
                    )
                });
                response.on_hover_text("Running on the canvas now")
            });
            continue;
        }
        // Put after the row, so the button is the one a click on it reaches.
        let run = ui.put(run_at, |ui: &mut egui::Ui| run_button(ui, icons, side));
        run.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Run {name}"))
        });
        if run
            .on_hover_text(format!("Run {name} on the canvas, from a fresh scene"))
            .clicked()
        {
            plays.run(key, name);
        }
    }
}

fn run_colour() -> egui::Color32 {
    egui::Color32::from_rgb(46, 140, 64)
}

/// A square green button, `side` points across, with the play icon on it.
fn run_button(ui: &mut egui::Ui, icons: &Icons, side: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    let fill = if response.hovered() {
        run_colour().gamma_multiply(1.25)
    } else {
        run_colour()
    };
    ui.painter().rect_filled(rect, 3.0, fill);
    icons.play.paint(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(ICON - 2.0)),
        egui::Color32::WHITE,
    );
    response
}

/// The run of the scene's play: where it is, what can be done with it, and its log.
fn render_run(
    ui: &mut egui::Ui,
    plays: &mut Interactions,
    key: &str,
    placement: Placement,
    icons: &Icons,
) {
    let Some(name) = plays.shown(key) else {
        ui.weak("Pick a play to look at it, or press its green button to run it.");
        ui.weak("It runs on the canvas above, from a fresh scene.");
        return;
    };
    if plays.current(key) != Some(name) {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(name).strong());
            ui.weak("Not run yet");
        });
        if icon_button(ui, &icons.play, "Run", |button| button.fill(run_colour()))
            .on_hover_text("Run it on the canvas, from a fresh scene")
            .clicked()
        {
            plays.run(key, name);
        }
        ui.weak("Its steps, gestures and checks fill in here as it goes.");
        return;
    }
    let running = plays.running();
    let paused = plays.paused();
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(name).strong());
        ui.label(status(
            running,
            paused,
            plays.bridge.pausing(),
            plays.finished(),
        ));
    });
    // The window's pointer is the play's while it goes on; another window's is its own.
    let reachable = paused || placement == Placement::Apart;
    ui.horizontal_wrapped(|ui| {
        if running && !reachable {
            ui.weak(LOCKED);
        } else if running {
            control(ui, plays, paused, icons);
            if icon_button(ui, &icons.restart, "Restart", |button| button)
                .on_hover_text("Run it again from the start")
                .clicked()
            {
                plays.run(key, name);
            }
            if icon_button(ui, &icons.stop, "Stop", |button| button)
                .on_hover_text("End the run here")
                .clicked()
            {
                plays.stop();
            }
        } else {
            if icon_button(ui, &icons.restart, "Run again", |button| button).clicked() {
                plays.run(key, name);
            }
            if ui
                .button("Reset")
                .on_hover_text("Clear this run and give the scene fresh knobs and memory")
                .clicked()
            {
                plays.reset(key);
            }
        }
    });
    if running && !paused && reachable {
        ui.weak(LOCKED);
    }
    ui.separator();
    let log = plays.log();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for entry in &log {
                let indent = 16.0 * entry.depth as f32;
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    mark(ui, entry, icons);
                    ui.label(line(entry));
                    ui.weak(format!("{} frames", entry.frames.len()));
                });
                if let Some(path) = reference(entry) {
                    ui.horizontal(|ui| {
                        ui.add_space(indent + 16.0);
                        show_reference(ui, &mut plays.references, path);
                    });
                }
            }
            if let Some(failure) = plays.finished().and_then(|run| run.failure.as_ref()) {
                ui.add_space(6.0);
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
fn status(running: bool, paused: bool, pausing: bool, finished: Option<&PlayRun>) -> String {
    match (running, paused, finished) {
        (true, true, _) => "Paused".to_owned(),
        (true, false, _) if pausing => "Pausing at its gesture's end…".to_owned(),
        (true, false, _) => "Running…".to_owned(),
        (false, _, Some(run)) if run.failure.is_some() => {
            format!("Failed after {} frames", run.frames)
        }
        (false, _, Some(run)) => format!("Passed in {} frames", run.frames),
        (false, _, None) => "Starting…".to_owned(),
    }
}

/// An entry's outcome as an icon.
fn mark(ui: &mut egui::Ui, entry: &Entry, icons: &Icons) {
    let weak = ui.visuals().weak_text_color();
    let (icon, colour) = match entry.outcome {
        Some(Outcome::Passed) => (&icons.passed, egui::Color32::LIGHT_GREEN),
        Some(Outcome::Tolerated) => (&icons.passed, egui::Color32::YELLOW),
        Some(Outcome::Failed) => (&icons.failed, egui::Color32::LIGHT_RED),
        Some(Outcome::Skipped) => (&icons.skipped, weak),
        None => (&icons.running, weak),
    };
    icon.show(ui, ICON, colour);
}

fn line(entry: &Entry) -> egui::RichText {
    match &entry.what {
        What::Step { label, .. } => egui::RichText::new(label).strong(),
        What::Gesture { label } => egui::RichText::new(label).weak(),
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
                shown[&path].texture.as_ref().expect("readable").size(),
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
