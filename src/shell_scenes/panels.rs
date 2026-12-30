//! What the side panels draw: knob widgets, the actions log, the frame-cost meter, the source view.

use gallery::prelude::*;

use super::shell_stage;

use crate::{
    PlayEntry,
    actions::{Log, render_actions},
    interactions::{Interactions, Placement, render_interactions},
    knobs::{ChoiceStyle, KnobState, render_knobs},
    perf::{PERF_WINDOW_SIZE, PerfStats, render_performance},
    play::{
        PlayError, PlayRun,
        log::{Entry, Outcome, What},
    },
    render_source_view,
    svg::Icons,
};

scene_meta! { title: "Shell / Panels" }

/// Every knob kind at once, live: the Controls panel only shows what a scene declared,
/// so this is the only place the set can be compared.
/// Values are kept against the `Ui`, not the shell's store.
#[scene(default)]
fn knobs(ctx: &mut SceneCtx, ui: &mut Ui) {
    let posed = ui.scope_id().with("shell-scenes-knobs");
    let mut knobs = ui.data_mut(|d| d.get_temp_mut_or_insert_with(posed, every_kind).clone());

    shell_stage(ctx, ui, egui::vec2(330.0, 640.0), |ui| {
        render_knobs(ui, &mut knobs);
    });

    ui.data_mut(|d| d.insert_temp(posed, knobs));
}

/// What a scene with nothing to control gets: a sentence rather than an empty grid.
#[scene("no knobs", order = 1)]
fn no_knobs(ctx: &mut SceneCtx, ui: &mut Ui) {
    shell_stage(ctx, ui, egui::vec2(330.0, 40.0), |ui| {
        ui.weak("This scene has no controls.");
    });
}

/// The log a scene writes with `action`, and what it says before one has.
#[scene("actions", order = 2)]
fn actions(ctx: &mut SceneCtx, ui: &mut Ui) {
    shell_stage(ctx, ui, egui::vec2(360.0, 40.0), |ui| {
        render_actions(ui, &Log::default());
    });
    let reported = Log::posed(
        "shell_scenes::panels::actions",
        &[
            "picked Firmware 4.2.1",
            "Install · wide",
            "saved to disk",
            "dismissed",
        ],
    );
    shell_stage(ctx, ui, egui::vec2(360.0, 96.0), |ui| {
        render_actions(ui, &reported);
    });
}

/// The frame-cost meter over readings that never happened: at rest, steady, spiking. It usually
/// draws in a viewport of its own — `Gallery::ui`'s `show_perf` branch says why.
#[scene("performance", order = 3)]
fn performance(ctx: &mut SceneCtx, ui: &mut Ui) {
    for (name, costs) in [
        ("at rest", &[0.0_f32; 12][..]),
        (
            "steady",
            &[3.1, 3.4, 3.2, 3.3, 3.5, 3.2, 3.4, 3.3, 3.2, 3.4, 3.3, 3.5][..],
        ),
        (
            "spiking",
            &[
                3.2, 3.4, 12.8, 3.3, 3.5, 21.4, 3.2, 3.4, 9.6, 3.3, 3.2, 16.1,
            ][..],
        ),
    ] {
        let mut stats = PerfStats::new();
        for cost in costs {
            stats.record(*cost / 1_000.0);
        }
        ui.label(name);
        shell_stage(ctx, ui, egui::Vec2::from(PERF_WINDOW_SIZE), |ui| {
            render_performance(ui, &stats);
        });
    }
}

/// The Source tab: a scene's own text, as `#[scene]` captured it.
#[scene("source view", order = 4)]
fn source_view(ctx: &mut SceneCtx, ui: &mut Ui) {
    const SOURCE: &str = indoc::indoc! {r#"
        fn plain(ctx: &mut SceneCtx, ui: &mut Ui) {
            stage!(ctx, ui, |ui| {
                ui.heading("Hello, world");
            });
        }
    "#};
    shell_stage(ctx, ui, egui::vec2(460.0, 120.0), |ui| {
        render_source_view(ui, SOURCE);
    });
}

/// The Interactions panel over a play that never ran:
/// going, paused at a step's end, failed,
/// and going with another play picked to look at.
#[scene("interactions", order = 5)]
fn interactions(ctx: &mut SceneCtx, ui: &mut Ui) {
    const KEY: &str = "shell_scenes::panels::interactions";
    let plays = || {
        [
            "tours_the_board",
            "adds_a_card",
            "moves_a_card_to_done_and_back_with_its_checklist_kept",
        ]
        .map(|name| PlayEntry {
            scene: gallery::SceneKey {
                module_path: "shell_scenes::panels",
                name: "interactions",
            },
            name,
            module_path: "shell_scenes::panels",
            file: file!(),
            video: None,
            run: |_| Ok(()),
        })
        .to_vec()
    };
    let posed = [
        (Vec::from(&TOUR[..4]), None, false, None),
        (Vec::from(&TOUR[..5]), None, true, None),
        (
            TOUR.to_vec(),
            Some(PlayRun {
                frames: 212,
                log: TOUR.to_vec(),
                failures: [
                    r#"expected "Done cards" has a child labelled "Record a demo", got nothing matched"#,
                    r#"expected actions include one that is equal to "plan finished", got ["card moved"]"#,
                ]
                .map(PlayError::new)
                .to_vec(),
            }),
            false,
            None,
        ),
        (Vec::from(&TOUR[..4]), None, false, Some("adds_a_card")),
    ];
    let icons = Icons::load();
    for (at, (log, run, paused, picked)) in posed.into_iter().enumerate() {
        let mut panel = Interactions::posed(plays(), KEY, "tours_the_board", log, run, paused);
        if let Some(picked) = picked {
            panel.select(KEY, picked);
        }
        // The failures come below the whole log.
        let height = if panel.finished().is_some() {
            300.0
        } else {
            240.0
        };
        shell_stage(ctx, ui, egui::vec2(760.0, height), |ui| {
            // Each panel's log scrolls on its own, as only one would in the window.
            ui.push_id(at, |ui| {
                render_interactions(
                    ui,
                    &mut panel,
                    KEY,
                    "Plays / Tasks",
                    Placement::Docked,
                    &icons,
                )
            });
        });
    }
}

/// A board's tour as its log would read:
/// two steps passed, the third failing on its checks.
static TOUR: std::sync::LazyLock<Vec<Entry>> = std::sync::LazyLock::new(|| {
    let entry = |depth, frames: std::ops::Range<u32>, outcome, what| Entry {
        depth,
        frames,
        at: None,
        outcome: Some(outcome),
        trace: None,
        what,
    };
    let step = |label: &str| What::Step {
        label: label.to_owned(),
        path: label.to_owned(),
    };
    let gesture = |label: &str| What::Gesture {
        label: label.to_owned(),
    };
    vec![
        entry(0, 0..23, Outcome::Passed, step("find a card")),
        entry(1, 0..4, Outcome::Passed, gesture(r#"click "Search""#)),
        entry(1, 4..17, Outcome::Passed, gesture(r#"type "demo""#)),
        entry(0, 23..87, Outcome::Passed, step("start the demo")),
        entry(
            1,
            23..72,
            Outcome::Passed,
            gesture(r#"drag "Record a demo""#),
        ),
        entry(0, 87..212, Outcome::Failed, step("finish the plan")),
    ]
});

/// One of each, at values that show what the widget does with them.
fn every_kind() -> Vec<KnobState> {
    let icons = Icons::load();
    vec![
        KnobState::Button {
            label: "Run action".to_owned(),
            clicked: false,
        },
        KnobState::Text {
            label: "name".to_owned(),
            value: "world".to_owned(),
        },
        KnobState::Slider {
            label: "size".to_owned(),
            value: 24.0,
            min: 12.0,
            max: 64.0,
            step: 1.0,
        },
        KnobState::Slider {
            label: "smooth".to_owned(),
            value: 0.4,
            min: 0.0,
            max: 1.0,
            step: 0.0,
        },
        KnobState::Toggle {
            label: "uppercase".to_owned(),
            value: false,
        },
        KnobState::Color {
            label: "accent".to_owned(),
            value: crate::theme::accent::SCENE,
        },
        KnobState::Group {
            label: "Choices".to_owned(),
        },
        KnobState::Select {
            label: "weight".to_owned(),
            value: 1,
            options: ["light", "regular", "bold"].map(str::to_owned).to_vec(),
            style: ChoiceStyle::Buttons,
        },
        KnobState::Select {
            label: "stage".to_owned(),
            // Long enough to wrap onto a second row,
            // which is the case that reserves its height.
            value: 3,
            options: [
                "idle",
                "connecting",
                "authenticating",
                "downloading",
                "verifying",
            ]
            .map(str::to_owned)
            .to_vec(),
            style: ChoiceStyle::Buttons,
        },
        KnobState::Select {
            label: "align".to_owned(),
            value: 0,
            options: ["start", "centre", "end"].map(str::to_owned).to_vec(),
            style: ChoiceStyle::Radio,
        },
        KnobState::Select {
            label: "step".to_owned(),
            value: 3,
            options: [
                "idle",
                "connecting",
                "authenticating",
                "downloading",
                "verifying",
                "installing",
            ]
            .map(str::to_owned)
            .to_vec(),
            style: ChoiceStyle::Dropdown,
        },
        KnobState::IconButtons {
            label: "playback".to_owned(),
            value: 1,
            options: ["play", "pause", "stop"].map(str::to_owned).to_vec(),
            icons: vec![icons.play, icons.pause, icons.stop],
        },
        KnobState::Group {
            label: "Pads".to_owned(),
        },
        KnobState::Pad2D {
            label: "offset".to_owned(),
            x: 0.25,
            y: -0.5,
            min_x: -1.0,
            max_x: 1.0,
            min_y: -1.0,
            max_y: 1.0,
            invert_y: false,
        },
        KnobState::Pad2D {
            label: "pitch / yaw".to_owned(),
            x: -0.25,
            y: -0.5,
            min_x: -1.0,
            max_x: 1.0,
            min_y: -1.0,
            max_y: 1.0,
            invert_y: true,
        },
    ]
}
