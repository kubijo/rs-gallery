//! The mark that a catalog has Kotlin, and what it opens.

use gallery::prelude::*;

use super::panel_stage;
use crate::{
    kotlin::mark::{About, Jvm, Running, render_button, render_mark, render_opened},
    watch::{BuildFailure, Failures, HotStatus, render_hot_chip},
};

scene_meta! { title: "Shell / Kotlin" }

thread_local! {
    static ICONS: crate::Icons = crate::Icons::load();
}

fn about() -> About {
    About {
        jdk: "/opt/jdk-25".into(),
        compose: Some("1.13.0".to_owned()),
        draws_on: Some("NVIDIA GeForce RTX 4090/PCIe/SSE2".to_owned()),
        jvm: Jvm::Running(Some(Running {
            version: "25.0.1".to_owned(),
            used: 38 << 20,
            most: 7936 << 20,
        })),
    }
}

/// In the scenes panel's corner, across from the hot-reload chip.
#[scene(default)]
fn mark(ctx: &mut SceneCtx, ui: &mut Ui) {
    panel_stage(ctx, ui, egui::vec2(200.0, 64.0), |ui| {
        ICONS.with(|icons| render_mark(ui, ui.max_rect(), icons, true, about));
    });
}

/// Next to what stays on the hot-reload chip,
/// in a scenes panel of its default width.
#[scene("by the chip", order = 2)]
fn by_the_chip(ctx: &mut SceneCtx, ui: &mut Ui) {
    let told = || Some(BuildFailure::told("why"));
    let none = Failures::default;
    let refused = Failures {
        config: told(),
        ..none()
    };
    let not_loaded = Failures {
        load: told(),
        ..none()
    };
    let not_built = Failures {
        kotlin: told(),
        ..none()
    };
    for failures in [refused, not_loaded, not_built] {
        panel_stage(ctx, ui, egui::vec2(200.0, 40.0), |ui| {
            render_hot_chip(ui, ui.max_rect(), &HotStatus::opened(failures));
            ICONS.with(|icons| render_mark(ui, ui.max_rect(), icons, true, about));
        });
    }
}

/// Before Kotlin has started, where it can't, before
/// the first composable is drawn, and after.
#[scene("what it opens", order = 1)]
fn what_it_opens(ctx: &mut SceneCtx, ui: &mut Ui) {
    let undrawn = |jvm| About {
        draws_on: None,
        jvm,
        ..about()
    };
    let running = about().jvm;
    for about in [
        undrawn(Jvm::NotYet),
        undrawn(Jvm::Failed),
        undrawn(running),
        about(),
    ] {
        panel_stage(ctx, ui, egui::vec2(380.0, 176.0), |ui| {
            let corner = egui::Rect::from_min_size(ui.max_rect().min, egui::vec2(88.0, 176.0));
            let button = render_button(ui, corner);
            let popup = egui::Popup::from_response(&button).open(true);
            ICONS.with(|icons| render_opened(popup, icons, true, || about));
        });
    }
}
