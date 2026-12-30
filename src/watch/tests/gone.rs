//! What is watched can go away and come back,
//! by itself or with a directory it is in.
//!
//! Every order of doing so is tried on real files.

use std::os::unix::fs::{MetadataExt as _, symlink};

use indoc::formatdoc;
use notify::Watcher as _;

use super::*;

/// A directory and a file, as `hot_watch_paths` lists them.
const WATCHED: [&str; 2] = ["up/shared/assets", "up/shared/theme.json"];

const SOURCES: [&str; 3] = [
    "up/shared/assets/dial.svg",
    "up/shared/assets/icons/knob.svg",
    "up/shared/theme.json",
];

const BESIDE: &str = "up/shared/notes.txt";

const PLACES: [&str; 4] = [
    "up",
    "up/shared",
    "up/shared/assets",
    "up/shared/theme.json",
];

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Make whatever is missing.
    Fill,
    Remove(&'static str),
    MoveAway(&'static str),
    /// Move another there.
    Replace(&'static str),
    /// Link to another there.
    Link(&'static str),
}

fn steps() -> Vec<Step> {
    let mut steps = vec![Step::Fill];
    for place in PLACES {
        steps.extend([
            Step::Remove(place),
            Step::MoveAway(place),
            Step::Replace(place),
            Step::Link(place),
        ]);
    }
    steps
}

/// How long to listen on once the mark was told of.
/// inotify tells of everything in order,
/// but nothing says so of FSEvents.
const LATE: Duration = Duration::from_millis(if cfg!(target_os = "macos") { 100 } else { 0 });

/// The files, and a real watcher of [`WATCHED`].
struct Trial {
    top: Utf8PathBuf,
    watching: Watching,
    /// So that each name is new.
    names: usize,
    moved_away: Vec<Utf8PathBuf>,
    /// What was done and what was told of it, for when it goes wrong.
    log: Vec<String>,
}

impl Trial {
    fn new(top: &Utf8Path) -> Self {
        fill(top);
        fs::create_dir_all(top.join("marks")).expect("made");
        thread::sleep(LATE);
        let watched = WATCHED.map(|path| top.join(path));
        let mut trial = Self {
            top: top.to_owned(),
            watching: Watching::of(&watched).expect("watched"),
            names: 0,
            moved_away: Vec::new(),
            log: Vec::new(),
        };
        trial.settle();
        trial
    }

    fn does(&mut self, step: Step) {
        match step {
            Step::Fill => fill(&self.top),
            Step::Remove(place) => {
                let place = self.top.join(place);
                if place.is_dir() && !place.is_symlink() {
                    fs::remove_dir_all(place).expect("removed");
                } else if place.is_symlink() || place.exists() {
                    fs::remove_file(place).expect("removed");
                }
            }
            Step::MoveAway(place) => {
                let place = self.top.join(place);
                if place.is_symlink() || place.exists() {
                    let away = self.new_name("away");
                    fs::rename(place, &away).expect("moved away");
                    self.moved_away.push(away);
                }
            }
            Step::Replace(place) => {
                let (other, place) = self.another(place);
                fs::rename(other, place).expect("moved there");
            }
            Step::Link(place) => {
                let (other, place) = self.another(place);
                symlink(other, place).expect("linked");
            }
        }
    }

    /// Another of what is at `place`, which is free now.
    fn another(&mut self, place: &'static str) -> (Utf8PathBuf, Utf8PathBuf) {
        self.does(Step::MoveAway(place));
        let other = self.new_name("other");
        fill(&other);
        let there = self.top.join(place);
        fs::create_dir_all(there.parent().expect("a parent")).expect("made");
        (other.join(place), there)
    }

    fn new_name(&mut self, of: &str) -> Utf8PathBuf {
        self.names += 1;
        self.top.join(format!("{of}-{}", self.names))
    }

    /// Whether an edit was heard of since the last time.
    fn hears(&mut self) -> bool {
        self.names += 1;
        let mark = self.top.join(format!("marks/{}", self.names));
        self.settle();
        fs::write(&mark, "").expect("written");
        let mut edited = false;
        let mut is_marked = false;
        loop {
            let wait = if is_marked {
                LATE
            } else {
                Duration::from_secs(10)
            };
            let Ok(event) = self.watching.events.recv_timeout(wait) else {
                assert!(is_marked, "nothing told of the mark: {:#?}", self.log);
                break;
            };
            let is_mark = |event: &notify::Event| event.paths.iter().any(|path| *path == mark);
            if event.as_ref().is_ok_and(is_mark) {
                is_marked = true;
                continue;
            }
            let told = match &event {
                Ok(event) => format!("{:?} {:?}", event.kind, event.paths),
                Err(e) => e.to_string(),
            };
            let is_edit = edit_landed(event, &self.watching.roots, &mut self.watching.notify);
            let told = told.replace(self.top.as_str(), "");
            self.log.push(format!(
                "  {told}{}",
                if is_edit { ", an edit" } else { "" }
            ));
            edited |= is_edit;
        }
        self.settle();
        edited
    }

    /// Answered only once the watcher is through with what it was at.
    fn settle(&mut self) {
        let marks = self.top.join("marks");
        let watched = self
            .watching
            .notify
            .watch(marks.as_std_path(), RecursiveMode::NonRecursive);
        watched.expect("watched");
    }

    fn sources(&self) -> Vec<Option<(u64, u64)>> {
        let sources = SOURCES.iter().map(|source| self.top.join(source));
        let files = sources.map(|source| fs::metadata(source).ok());
        files
            .map(|file| file.map(|file| (file.dev(), file.ino())))
            .collect()
    }

    /// Whether writing to the file is heard of, if it is there.
    fn hears_of(&mut self, file: &Utf8Path) -> Option<bool> {
        file.is_file().then(|| {
            let name = file.strip_prefix(&self.top).expect("in it");
            self.log.push(format!("edit {name}"));
            fs::write(file, "edited").expect("written");
            self.hears()
        })
    }
}

fn fill(top: &Utf8Path) {
    for file in SOURCES.iter().chain([&BESIDE]).map(|file| top.join(file)) {
        if !file.exists() {
            fs::create_dir_all(file.parent().expect("a parent")).expect("made");
            fs::write(file, "").expect("written");
        }
    }
}

/// What goes wrong when `steps` are done, heard of
/// one by one, or only once all are done; and the log of it.
fn wrong(steps: &[Step], one_by_one: bool) -> (Vec<String>, Vec<String>) {
    let top = tempfile::tempdir().expect("a directory");
    let top = canonical(Utf8Path::from_path(top.path()).expect("UTF-8"));
    let mut trial = Trial::new(&top);
    let mut wrong = Vec::new();

    let groups = steps.chunks(if one_by_one { 1 } else { steps.len().max(1) });
    for group in groups {
        let before = trial.sources();
        trial.log.push(format!("{group:?}"));
        for step in group {
            trial.does(*step);
        }
        if !trial.hears() && trial.sources() != before {
            wrong.push(format!("{group:?} goes unheard"));
        }
    }
    for source in SOURCES {
        if trial.hears_of(&top.join(source)) == Some(false) {
            wrong.push(format!("an edit of {source} goes unheard"));
        }
    }
    if trial.hears_of(&top.join(BESIDE)) == Some(true) {
        wrong.push(format!("{BESIDE} is taken for a source"));
    }
    for away in trial.moved_away.clone() {
        let files = walkdir::WalkDir::new(&away).into_iter().flatten();
        for file in files.filter_map(|file| Utf8PathBuf::from_path_buf(file.into_path()).ok()) {
            // notify's watch on macOS is of what a link leads to,
            // and outlives the link. All it costs is a spare build.
            if cfg!(target_os = "macos") && canonical(&file) != file {
                continue;
            }
            if trial.hears_of(&file) == Some(true) {
                wrong.push(format!(
                    "{} is still a source",
                    file.strip_prefix(&top).expect("in it")
                ));
            }
        }
    }
    (wrong, trial.log)
}

/// Every order of up to `most` steps.
fn orders(most: usize) -> Vec<Vec<Step>> {
    let steps = steps();
    let mut orders = vec![Vec::new()];
    let mut longest = orders.clone();
    for _ in 0..most {
        longest = longest
            .iter()
            .flat_map(|order| {
                steps
                    .iter()
                    .map(|step| [order.as_slice(), &[*step]].concat())
            })
            .collect();
        orders.extend(longest.iter().cloned());
    }
    orders
}

fn try_orders(most: usize) {
    const THREADS: usize = 8;
    let orders = orders(most);
    let found = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for nth in 0..THREADS {
            let (orders, found) = (&orders, &found);
            scope.spawn(move || {
                for order in orders.iter().skip(nth).step_by(THREADS) {
                    for one_by_one in [true, false] {
                        let (wrong, log) = wrong(order, one_by_one);
                        if !wrong.is_empty() {
                            let how = if one_by_one { "one by one" } else { "at once" };
                            let said = format!("{order:?} {how}: {}", wrong.join(", "));
                            let mut found = found.lock().expect("the list");
                            found.push((order.len(), said, log));
                        }
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().expect("the list");
    found.sort();
    let shortest = found.iter().take(100).map(|(_, said, _)| said.as_str());
    let logs = found.iter().take(5);
    let logs = logs.flat_map(|(_, said, log)| [said].into_iter().chain(log));
    assert!(
        found.is_empty(),
        "{}",
        formatdoc! {"
            {} of {} orders go wrong, the shortest:
            {}

            What was told:
            {}
            ",
            found.len(),
            orders.len() * 2,
            shortest.collect::<Vec<_>>().join("\n"),
            logs.map(String::as_str).collect::<Vec<_>>().join("\n"),
        }
    );
}

#[test]
fn what_went_away_is_watched_once_it_is_back() {
    try_orders(2);
}
