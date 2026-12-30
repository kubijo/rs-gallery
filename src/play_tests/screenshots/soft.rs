//! Soft snapshot checks: what each of several leaves behind.

use super::*;

/// Two pictures of one scene, neither check waiting on the other.
pub(super) fn takes_two(p: &mut Play<'_>) -> PlayResult {
    p.soft().expect(Canvas).to_match_screenshot("greeting")?;
    p.soft().expect(Canvas).to_match_screenshot("farewell")
}

#[test]
fn two_failing_pictures_are_both_left_and_both_named() {
    let dir = scratch("soft-two");
    take(red, takes_two, &dir);
    let judged = judge(blue, takes_two, &dir, Snapshots::default());
    assert!(!judged.passed);
    let left: Vec<_> = ["farewell", "greeting"]
        .iter()
        .flat_map(|name| ["diff.png", "new.png", "png"].map(|kind| format!("{name}.glow.{kind}")))
        .collect();
    assert_eq!(files(&dir), left);

    let panel = &judged.panel;
    for name in ["greeting", "farewell"] {
        let check = format!(r#"expected canvas matches screenshot "{name}""#);
        assert!(panel.contains(&check), "{panel}");
        let seen = format!("{name}.glow.new.png");
        assert!(panel.contains(&seen), "{panel}");
    }
    assert_eq!(panel.matches("UPDATE_SNAPSHOTS").count(), 1, "{panel}");
}

#[test]
fn taking_a_picture_is_not_offered_for_the_failure_it_is_told_under() {
    fn then_misses(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect(Canvas).to_match_screenshot("greeting")?;
        p.expect("Absent").within(1).to_exist()
    }
    let judged = judge(
        red,
        then_misses,
        &scratch("soft-then-misses"),
        Snapshots::default(),
    );
    let last = judged.panel.lines().last().expect("a panel");
    assert_eq!(
        last.trim().trim_start_matches("help: "),
        "with `UPDATE_SNAPSHOTS=1`, each failed snapshot check that settled \
         takes what it saw as its reference",
        "{}",
        judged.panel
    );
}

#[test]
fn taking_is_offered_for_the_checks_that_settled_alone() {
    fn one_at_once(p: &mut Play<'_>) -> PlayResult {
        p.soft()
            .expect(Canvas)
            .within(0)
            .to_match_screenshot("greeting")?;
        p.soft().expect(Canvas).to_match_screenshot("farewell")
    }
    let dir = scratch("soft-unsettled");
    let judged = judge(red, one_at_once, &dir, Snapshots::default());
    let panel = &judged.panel;
    assert!(panel.contains("not settled within 0 frames"), "{panel}");
    assert!(
        panel.contains("each failed snapshot check that settled"),
        "{panel}"
    );

    judge(red, one_at_once, &dir, updating(Update::Failing));
    assert_eq!(files(&dir), ["farewell.glow.png", NEW]);
}

#[test]
fn a_picture_taken_after_a_soft_failure_is_told_as_a_failed_plays() {
    fn misses_then_takes(p: &mut Play<'_>) -> PlayResult {
        p.soft().expect("Absent").within(1).to_exist()?;
        p.soft().expect(Canvas).to_match_screenshot("greeting")
    }
    let dir = scratch("soft-taken");
    let judged = judge(red, misses_then_takes, &dir, updating(Update::Failing));
    assert!(!judged.passed);
    assert_eq!(files(&dir), [REFERENCE]);
    assert!(
        judged.panel.contains("taken as a reference by this play"),
        "{}",
        judged.panel
    );
}

#[test]
fn a_picture_too_large_to_render_fails_its_own_soft_check_alone() {
    /// `Grow` makes it taller than any renderer draws.
    fn grows(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
        let id = ui.make_persistent_id("grown");
        if ui.button("Grow").clicked() {
            ui.data_mut(|data| data.insert_temp(id, true));
        }
        if ui.data(|data| data.get_temp(id)).unwrap_or(false) {
            ui.allocate_space(egui::vec2(10.0, 1_000_000.0));
        }
    }
    fn looks_on(p: &mut Play<'_>) -> PlayResult {
        p.click("Grow")?;
        p.soft().expect(Canvas).to_match_screenshot("greeting")?;
        p.soft().expect("Absent").within(1).to_exist()
    }
    let judged = judge(
        grows,
        looks_on,
        &scratch("soft-too-large"),
        Snapshots::default(),
    );
    assert!(
        judged.actual().contains("exceeds this renderer's"),
        "{}",
        judged.actual()
    );
    assert!(
        judged.panel.contains("failed in 2 places"),
        "{}",
        judged.panel
    );
}

#[test]
fn a_check_misused_softly_is_reported_and_the_one_after_it_runs() {
    fn misuses(p: &mut Play<'_>) -> PlayResult {
        p.soft()
            .expect(Canvas)
            .to_match_screenshot(Screenshot::named("greeting").threshold(1.5))?;
        p.soft().expect(Canvas).to_match_screenshot("✓")?;
        p.expect(Canvas).to_match_screenshot("farewell")
    }
    let dir = scratch("soft-misused");
    let judged = judge(red, misuses, &dir, updating(Update::Failing));
    assert!(!judged.passed);
    assert_eq!(files(&dir), ["farewell.glow.png"]);
    for why in [
        "failed in 2 places",
        "threshold 1.5 is out of range",
        "no letter or digit",
    ] {
        assert!(judged.panel.contains(why), "{}", judged.panel);
    }
}
