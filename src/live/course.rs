//! How a running play goes on: what a reader asked of it, and whether it waits on that.

/// What a reader asks of a running play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Control {
    Run,
    Pause,
    /// Run until the next step ends, then pause.
    Step,
    Stop,
}

/// How a running play shows to a reader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Standing {
    Playing,
    /// A pause is asked for, and the play finishes its gesture first.
    Pausing,
    Paused,
}

/// Where a play stands with what was asked: parked only ever on a pause.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Going {
    #[default]
    Run,
    Step,
    /// `parked` once the play waits on it, between gestures;
    /// a pause asked for mid-gesture parks it once the gesture is over.
    Pause {
        parked: bool,
    },
    Stop,
}

#[derive(Clone, Copy)]
struct Until {
    /// The step's place in the log.
    entry: usize,
    /// At full speed whatever the reader's pace:
    /// a replay of what they watched already.
    fast: bool,
}

/// What was asked when a step ended, for its rest to tell what came after.
pub(super) struct Mark(u64);

#[derive(Default)]
pub(super) struct Course {
    going: Going,
    /// The step the run is headed for, to pause at the end of.
    until: Option<Until>,
    asks: u64,
}

impl Course {
    /// A run from its start, replayed at full speed to the end of step `until`
    /// in the log when given.
    pub(super) fn start(until: Option<usize>) -> Self {
        Self {
            until: until.map(|entry| Until { entry, fast: true }),
            ..Self::default()
        }
    }

    /// Go on as `control` says; a stop stands until the next start.
    /// Whatever is asked, the run is headed for no step any more.
    pub(super) fn ask(&mut self, control: Control) {
        self.asks += 1;
        self.until = None;
        self.going = match (self.going, control) {
            (Going::Stop, _) | (_, Control::Stop) => Going::Stop,
            (Going::Pause { parked }, Control::Pause) => Going::Pause { parked },
            (_, Control::Pause) => Going::Pause { parked: false },
            (_, Control::Run) => Going::Run,
            (_, Control::Step) => Going::Step,
        };
    }

    /// Go on at the reader's pace to the end of the step
    /// at `entry` in the log, and pause there.
    pub(super) fn run_until(&mut self, entry: usize) {
        self.ask(Control::Run);
        self.until = Some(Until { entry, fast: false });
    }

    pub(super) fn control(&self) -> Control {
        match self.going {
            Going::Run => Control::Run,
            Going::Step => Control::Step,
            Going::Pause { .. } => Control::Pause,
            Going::Stop => Control::Stop,
        }
    }

    pub(super) fn standing(&self) -> Standing {
        match self.going {
            Going::Pause { parked: true } => Standing::Paused,
            Going::Pause { parked: false } => Standing::Pausing,
            Going::Run | Going::Step | Going::Stop => Standing::Playing,
        }
    }

    /// Whether the play waits on a pause.
    pub(super) fn parked(&self) -> bool {
        self.going == Going::Pause { parked: true }
    }

    /// Whether a pause is asked for and the play is finishing its gesture first.
    pub(super) fn pausing(&self) -> bool {
        self.going == Going::Pause { parked: false }
    }

    /// Wait on the pause asked for; whether the play only parks now.
    pub(super) fn park(&mut self) -> bool {
        let parks = self.pausing();
        if parks {
            self.going = Going::Pause { parked: true };
        }
        parks
    }

    /// The play is over: nothing waits on a pause any more.
    pub(super) fn ended(&mut self) {
        if let Going::Pause { parked } = &mut self.going {
            *parked = false;
        }
    }

    /// Whether this is a replay on its way to a step, at full speed whatever the pace.
    pub(super) fn fast(&self) -> bool {
        matches!(self.until, Some(Until { fast: true, .. }))
    }

    /// How many times over each of the play's frames takes its 60th of a second now:
    /// the reader's pace `slow`, but 1 for a replay on its way to a step.
    pub(super) fn pace(&self, slow: u32) -> u32 {
        if self.fast() { 1 } else { slow.max(1) }
    }

    pub(super) fn mark(&self) -> Mark {
        Mark(self.asks)
    }

    /// Log entry `entry`, a step, is over and rested after since `at`:
    /// pause for a Step asked before then, or for the step the run was headed for.
    /// A Step asked during the rest is for the next step.
    pub(super) fn step_over(&mut self, at: &Mark, entry: usize) {
        if self.going == Going::Step && self.asks == at.0 {
            self.going = Going::Pause { parked: false };
        }
        if self.until.is_some_and(|until| until.entry == entry) {
            self.ask(Control::Pause);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_stands_until_the_next_start() {
        let mut course = Course::default();
        course.ask(Control::Stop);
        course.ask(Control::Run);
        assert_eq!(course.control(), Control::Stop);
    }

    #[test]
    fn a_pause_asked_again_keeps_the_play_parked() {
        let mut course = Course::default();
        course.ask(Control::Pause);
        assert!(
            course.pausing() && !course.parked(),
            "asked, not yet waited on"
        );
        assert!(course.park(), "parks now");
        assert!(!course.park(), "parked already");
        course.ask(Control::Pause);
        assert!(course.parked(), "still parked");
        course.ask(Control::Step);
        assert!(!course.parked() && !course.pausing(), "a step goes on");
    }

    #[test]
    fn a_step_pauses_at_the_end_of_the_step_it_was_asked_before() {
        let mut course = Course::default();
        course.ask(Control::Step);
        let at = course.mark();
        course.step_over(&at, 0);
        assert!(course.pausing());
    }

    #[test]
    fn a_step_asked_during_a_steps_rest_is_for_the_next_step() {
        let mut course = Course::default();
        course.ask(Control::Pause);
        let at = course.mark();
        course.park();
        course.ask(Control::Step);
        course.step_over(&at, 0);
        assert_eq!(course.control(), Control::Step, "goes on");
        let at = course.mark();
        course.step_over(&at, 1);
        assert!(course.pausing(), "and pauses after the next");
    }

    #[test]
    fn a_replay_pauses_at_its_step_and_any_ask_turns_it_from_it() {
        let mut course = Course::start(Some(1));
        assert_eq!(course.pace(8), 1, "at full speed on its way");
        let at = course.mark();
        course.step_over(&at, 0);
        assert_eq!(course.control(), Control::Run, "not yet");
        course.step_over(&at, 1);
        assert!(course.pausing(), "there");
        assert_eq!(course.pace(8), 8, "and at the reader's pace again");

        let mut course = Course::default();
        course.run_until(1);
        assert_eq!(course.pace(8), 8, "a reader's replay goes at their pace");
        course.ask(Control::Run);
        let at = course.mark();
        course.step_over(&at, 1);
        assert_eq!(course.control(), Control::Run, "turned from it");
    }

    #[test]
    fn a_play_over_waits_on_no_pause() {
        let mut course = Course::default();
        course.ask(Control::Pause);
        course.park();
        course.ended();
        assert!(!course.parked());
        assert_eq!(course.control(), Control::Pause, "what was asked stands");
    }
}
