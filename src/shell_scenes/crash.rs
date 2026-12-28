//! What a crash leaves behind, posed:
//! it takes a crash to see it otherwise.

use gallery::prelude::*;
use indoc::indoc;

use super::shell_stage;
use crate::{
    crash::{Crash, Up, view::render_crash},
    render::KnobOverride,
};

scene_meta! { title: "Shell / Crash" }

fn over(key: &str, value: &str) -> KnobOverride {
    KnobOverride {
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

/// A scene that took the window with it,
/// as it is shown in the next one.
#[scene(default)]
fn in_skia(ctx: &mut SceneCtx, ui: &mut Ui) {
    let crash = Crash {
        up: Up {
            scene: "app::dial::Dial".to_owned(),
            knobs: vec![over("size", "7"), over("needle", "#ff8800ff")],
            globals: vec![over("theme", "Dark")],
            play: Some("a_turn_moves_the_needle".to_owned()),
        },
        how: "ended with SIGSEGV".to_owned(),
        why: Some("C  [libskiko-linux-x64.so+0xce9790]  sse2::rect_memset32+0x20".to_owned()),
        stack: Some(
            indoc! {"
                org.jetbrains.skia.CanvasKt._nDrawPaint
                org.jetbrains.skia.Canvas.clear
                app.DialKt.Dial"}
            .to_owned(),
        ),
        log: Some("/home/reader/.local/share/gallery-readers/crashes/app/app.dial.Dial.txt".into()),
    };
    shell_stage(ctx, ui, egui::vec2(560.0, 440.0), |ui| {
        render_crash(ui, &crash);
    });
}

/// With no JVM there is a panic's own words,
/// or a signal and nothing else.
#[scene(order = 1)]
fn in_rust(ctx: &mut SceneCtx, ui: &mut Ui) {
    let panicked = "panicked at src/chart.rs:41:9:\nindex out of bounds: the len is 3";
    for (how, why) in [
        ("panicked", Some(panicked)),
        ("ended with signal 11 (SIGSEGV) (core dumped)", None),
    ] {
        let crash = Crash {
            up: Up {
                scene: "app::chart::Chart".to_owned(),
                ..Up::default()
            },
            how: how.to_owned(),
            why: why.map(str::to_owned),
            stack: None,
            log: None,
        };
        shell_stage(ctx, ui, egui::vec2(560.0, 160.0), |ui| {
            ui.push_id(how, |ui| render_crash(ui, &crash));
        });
    }
}
