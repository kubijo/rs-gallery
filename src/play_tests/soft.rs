//! Soft checks: what a play goes on past,
//! and how it fails for all of it at its end.

use gallery_build::Video;

use super::{matchers::passed_shot, screenshots::films::checked, *};
use crate::matchers::gt;

/// A play that failed.
struct Failed {
    /// As a terminal shows it.
    panel: String,
    /// As the run's report has it.
    shot: serde_json::Value,
}

fn failed(scene: SceneFn, name: &'static str, run: PlayFn) -> Failed {
    let (manifest, plays) = catalog(scene, &[(name, run)]);
    let dir = scratch(name);
    let report = dir.join("capture.json");
    let panel = capture(
        &manifest,
        &plays,
        shot("plays::scene", &dir.join("shot.png"), name, Trace::Failing),
        Some(report.clone()),
    )
    .expect_err("the play fails")
    .plain();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report).expect("the report")).expect("JSON");
    Failed {
        panel,
        shot: json["failed_shots"][0].clone(),
    }
}

impl Failed {
    /// Each failure in the report, in its order.
    fn each(&self) -> Vec<&serde_json::Value> {
        let others = self.shot["also_failed"].as_array();
        [&self.shot]
            .into_iter()
            .chain(others.into_iter().flatten())
            .collect()
    }

    fn reasons(&self) -> Vec<&str> {
        self.each().into_iter().map(reason).collect()
    }

    fn headlines(&self) -> Vec<&str> {
        let lines = self.panel.lines().map(str::trim);
        lines.filter(|line| line.starts_with('×')).collect()
    }

    /// How each step and gesture of its log went.
    fn went(&self) -> Vec<(&str, &str)> {
        went(&self.shot["log"])
    }
}

fn went(log: &serde_json::Value) -> Vec<(&str, &str)> {
    log.as_array()
        .expect("a log")
        .iter()
        .filter_map(|entry| Some((entry["label"].as_str()?, entry["outcome"].as_str()?)))
        .collect()
}

const ABSENT: &str = r#"expected "Absent" exists, got nothing matched"#;

#[test]
fn a_play_that_ends_well_after_a_soft_failure_fails() {
    fn goes_on(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        p.click("Present")
    }
    let failed = failed(two_buttons, "goes_on", goes_on);
    assert_eq!(failed.reasons(), [ABSENT]);
    assert_eq!(failed.went(), [(r#"click "Present""#, "passed")]);
    assert_eq!(
        failed.headlines(),
        ["× play `goes_on` on `scene` failed"],
        "one failure reads as a hard one does:\n{}",
        failed.panel
    );
}

#[test]
fn every_soft_failure_is_named_with_its_step_and_its_line() {
    fn looks_around(p: &mut Play<'_>) -> PlayResult {
        p.set_wait_frames(1);
        p.step("look", |p| {
            p.soft().expect("Present").not().to_exist()?;
            p.step("closer", |p| {
                p.soft()
                    .expect_value(|p| p.query_all("Present").len(), gt(1))
            })
        })?;
        p.soft().expect_action("pressed")?;
        p.soft()
            .expect("Also present")
            .because("it starts off")
            .to_be_disabled()
    }
    let failed = failed(two_buttons, "looks_around", looks_around);
    let lines: Vec<&str> = include_str!("soft.rs").lines().collect();
    let told: Vec<_> = failed
        .each()
        .into_iter()
        .map(|one| {
            let at = one["at"].as_str().expect("a line");
            let line = at.rsplit(':').nth(1).expect("file:line:column");
            let line: usize = line.parse().expect("a number");
            let matcher = one["check"]["matcher"].as_str().expect("a check");
            assert!(lines[line - 1].contains(matcher), "{at} is `{matcher}`");
            (one["failed_step"].as_str(), matcher)
        })
        .collect();
    assert_eq!(
        told,
        [
            (Some("look"), "to_exist"),
            (Some("look › closer"), "expect_value"),
            (None, "expect_action"),
            (None, "to_be_disabled"),
        ]
    );
    assert_eq!(
        failed.headlines(),
        [
            "× play `looks_around` on `scene` failed in 4 places",
            "× 1 of 4, at step `look`",
            "× 2 of 4, at step `look › closer`",
            "× 3 of 4",
            "× 4 of 4",
        ],
        "{}",
        failed.panel
    );
    assert_eq!(failed.panel.matches("expected here").count(), 4);
    assert!(failed.panel.contains("it starts off"), "{}", failed.panel);
    assert_eq!(
        failed
            .panel
            .matches("screenshots of each step are in")
            .count(),
        1,
        "once for the play:\n{}",
        failed.panel
    );
}

#[test]
fn what_ends_a_play_is_reported_after_its_soft_failures() {
    fn then_fails(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        p.expect("Present").within(1).to_be_disabled()?;
        p.click("Also present")
    }
    fn then_panics(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        panic!("boom")
    }
    fn then_misses(p: &mut Play<'_>) -> PlayResult {
        p.set_wait_frames(1);
        p.soft().expect("Absent").to_exist()?;
        p.click("Gone")?;
        p.click("Also present")
    }
    for (name, run, ending) in [
        ("then_fails", then_fails as PlayFn, "is disabled"),
        ("then_panics", then_panics, "boom"),
        ("then_misses", then_misses, r#""Gone""#),
    ] {
        let failed = failed(two_buttons, name, run);
        let [soft, last] = failed.reasons()[..] else {
            panic!("{:?}", failed.reasons());
        };
        assert_eq!(soft, ABSENT);
        assert!(last.contains(ending), "{last}");
        assert!(
            !failed
                .went()
                .iter()
                .any(|(label, _)| label.contains("Also present")),
            "it ended there: {:?}",
            failed.went()
        );
    }
}

#[test]
fn a_log_says_so_when_it_does_not_show_what_ended_the_play() {
    fn only_misses(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()
    }
    fn then_panics(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        panic!("boom")
    }
    fn then_gives_up(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        Err("that will do".into())
    }
    fn then_sets_no_knob(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        p.set_knob("tpyo", 1);
        Ok(())
    }
    fn then_checks(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        p.expect("Gone").within(1).to_exist()
    }
    fn then_waits(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        p.set_wait_frames(1);
        p.wait_for(|_| false)
    }
    fn then_clicks(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        p.set_wait_frames(1);
        p.click("Gone")
    }
    fn then_steps(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        p.step("give up", |_| panic!("boom"))
    }
    fn rewords(p: &mut Play<'_>) -> PlayResult {
        let looked = p.step("look", |p| p.expect("Gone").within(1).to_exist());
        looked.map_err(|error| PlayError::new(format!("looked in vain: {error}")))
    }
    fn unwraps(p: &mut Play<'_>) -> PlayResult {
        p.expect("Gone").within(1).to_exist().expect("it is there");
        Ok(())
    }
    fn then_rewords(p: &mut Play<'_>) -> PlayResult {
        only_misses(p)?;
        rewords(p)
    }
    let cases: [(&str, PlayFn, bool); 11] = [
        ("rewords", rewords, true),
        ("unwraps", unwraps, true),
        ("then_rewords", then_rewords, true),
        ("only_misses", only_misses, true),
        ("then_panics", then_panics, false),
        ("then_gives_up", then_gives_up, false),
        ("then_sets_no_knob", then_sets_no_knob, false),
        ("then_checks", then_checks, true),
        ("then_waits", then_waits, true),
        ("then_clicks", then_clicks, true),
        ("then_steps", then_steps, true),
    ];
    for (name, run, shown) in cases {
        let warn = |warning: &Diagnostic| panic!("{}", warning.plain());
        let told = checked(two_buttons, run, &scratch(name), Video::Off, warn)
            .expect_err("the play fails");
        let last = told.lines().last().expect("a log");
        assert_eq!(
            !last.contains("× failed outside any step"),
            shown,
            "{name}:\n{told}"
        );
    }
}

#[test]
fn every_check_in_a_softly_is_soft_a_helpers_too_and_hard_again_after_it() {
    fn looks(p: &mut Play<'_>) -> PlayResult {
        p.expect("Absent").to_exist()?;
        p.expect_action("pressed")?;
        p.expect_value(|p| p.query_all("Present").len(), gt(1))
    }
    fn looks_softly(p: &mut Play<'_>) -> PlayResult {
        p.set_wait_frames(1);
        p.softly(|p| p.step("look", looks))?;
        p.expect("Gone").to_exist()?;
        p.click("Present")
    }
    let failed = failed(two_buttons, "looks_softly", looks_softly);
    let told: Vec<_> = failed
        .each()
        .into_iter()
        .map(|one| {
            (
                one["failed_step"].as_str(),
                one["check"]["matcher"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (Some("look"), Some("to_exist")),
            (Some("look"), Some("expect_action")),
            (Some("look"), Some("expect_value")),
            (None, Some("to_exist")),
        ]
    );
    assert_eq!(failed.went(), [("look", "failed")], "it ended there");
}

#[test]
fn a_gesture_that_fails_in_a_softly_ends_the_play() {
    fn misses(p: &mut Play<'_>) -> PlayResult {
        p.set_wait_frames(1);
        p.softly(|p| {
            p.expect("Absent").to_exist()?;
            p.click("Gone")
        })?;
        p.click("Present")
    }
    let failed = failed(two_buttons, "misses", misses);
    let [soft, last] = failed.reasons()[..] else {
        panic!("{:?}", failed.reasons());
    };
    assert_eq!(soft, ABSENT);
    assert!(last.contains(r#""Gone""#), "{last}");
    assert_eq!(failed.went(), [(r#"click "Gone""#, "failed")]);
}

#[test]
fn a_wait_in_a_softly_that_runs_out_ends_the_play() {
    fn waits(p: &mut Play<'_>) -> PlayResult {
        p.set_wait_frames(1);
        p.softly(|p| p.wait_for(|_| false))?;
        p.click("Present")
    }
    let failed = failed(two_buttons, "waits_softly", waits);
    assert_eq!(failed.reasons(), ["still waiting after 1 frames"]);
    assert_eq!(failed.went(), []);
}

#[test]
fn checks_are_as_hard_after_a_softly_as_before_it_however_it_ended() {
    fn after_a_panic(p: &mut Play<'_>) -> PlayResult {
        let ended = p.softly(|_| panic!("boom"));
        ended.expect_err("it panicked");
        p.expect("Absent").within(1).to_exist()?;
        p.click("Present")
    }
    fn after_an_inner_one(p: &mut Play<'_>) -> PlayResult {
        p.softly(|p| {
            p.softly(|_| Ok(()))?;
            p.expect("Absent").within(1).to_exist()?;
            p.click("Present")
        })
    }
    let hard = failed(two_buttons, "after_a_panic", after_a_panic);
    assert_eq!(hard.reasons(), [ABSENT]);
    assert_eq!(hard.went(), []);

    let soft = failed(two_buttons, "after_an_inner_one", after_an_inner_one);
    assert_eq!(soft.reasons(), [ABSENT]);
    assert_eq!(soft.went(), [(r#"click "Present""#, "passed")]);
}

/// Panics while its knob is on.
fn breaks(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    assert!(!ctx.toggle("broken", false).get(), "the scene broke");
    ui.label("Whole");
}

#[test]
fn what_goes_wrong_once_the_play_is_over_is_reported_after_its_soft_failures() {
    fn sets_no_knob(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        p.set_knob("tpyo", 1);
        Ok(())
    }
    fn breaks_last(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        p.set_knob("broken", true);
        Ok(())
    }
    for (name, run, ending) in [
        ("sets_no_knob", sets_no_knob as PlayFn, "tpyo"),
        ("breaks_last", breaks_last, "the scene broke"),
    ] {
        let failed = failed(breaks, name, run);
        let [soft, last] = failed.reasons()[..] else {
            panic!("{:?}", failed.reasons());
        };
        assert_eq!(soft, ABSENT);
        assert!(last.contains(ending), "{last}");
    }
}

#[test]
fn a_frame_that_cannot_be_drawn_ends_the_play_a_soft_check_waits_in() {
    fn waits(p: &mut Play<'_>) -> PlayResult {
        p.set_knob("broken", "maybe");
        p.soft().expect("Absent").to_exist()?;
        p.step("never", |_| Ok(()))
    }
    let failed = failed(breaks, "waits", waits);
    let [only] = failed.reasons()[..] else {
        panic!("{:?}", failed.reasons());
    };
    assert!(only.contains("maybe"), "{only}");
    assert_eq!(failed.went(), []);
}

#[test]
fn a_step_with_a_soft_failure_in_it_fails_and_the_next_still_runs() {
    fn steps(p: &mut Play<'_>) -> PlayResult {
        p.step("look", |p| {
            p.step("in vain", |p| {
                p.soft().expect("Absent").within(1).to_exist()
            })?;
            p.step("again", |p| p.expect("Present").to_exist())
        })?;
        p.step("press", |p| p.click("Present"))
    }
    assert_eq!(
        failed(two_buttons, "steps", steps).went(),
        [
            ("look", "failed"),
            ("in vain", "failed"),
            ("again", "passed"),
            ("press", "passed"),
            (r#"click "Present""#, "passed"),
        ]
    );
}

#[test]
fn a_play_that_handles_a_hard_failure_itself_still_passes() {
    fn shrugs(p: &mut Play<'_>) -> PlayResult {
        p.step("shrug", |p| {
            let missing = p.expect("Absent").within(1).to_exist();
            missing.expect_err("there is none");
            Ok(())
        })
    }
    let shot = passed_shot(two_buttons, "shrugs", shrugs);
    assert_eq!(went(&shot["play"]["log"]), [("shrug", "passed")]);
}

#[test]
fn soft_checks_that_pass_leave_what_hard_ones_do() {
    fn hard(p: &mut Play<'_>) -> PlayResult {
        p.step("look", |p| {
            p.expect("Present").to_exist()?;
            p.expect_value(|p| p.query_all("Present").len(), gt(0))
        })
    }
    fn soft(p: &mut Play<'_>) -> PlayResult {
        p.step("look", |p| {
            p.soft().expect("Present").to_exist()?;
            p.soft()
                .expect_value(|p| p.query_all("Present").len(), gt(0))
        })
    }
    let left = |name, run| {
        let mut shot = passed_shot(two_buttons, name, run);
        let log = shot["play"]["log"].as_array_mut().expect("a log");
        for entry in log {
            entry.as_object_mut().expect("an entry").remove("at");
        }
        (shot["play"]["frames"].clone(), shot["play"]["log"].take())
    };
    assert_eq!(left("all_soft", soft), left("all_hard", hard));
}
