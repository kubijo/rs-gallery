//! Gallery's own chrome, as scenes (`just demo::shell-scenes`).
//!
//! Most of its states only appear when a run reaches them — a build has to fail before anyone sees
//! a failure — so these pose every one instead. Inside the crate because the chrome is
//! `pub(crate)`, so what is on screen is the component and not a copy that drifts; behind a
//! feature because a consumer's sidebar is theirs.

mod canvas;
mod chrome;
mod crash;
mod hot;
mod icons;
#[cfg(feature = "kotlin")]
mod kotlin;
mod panels;
mod sidebar;

/// [`SceneCtx::stage`](crate::SceneCtx::stage) with the shell's look on what it holds,
/// as the shell has it around the canvas: a scene draws in its catalog's own.
fn shell_stage(
    ctx: &mut crate::SceneCtx<'_>,
    ui: &mut egui::Ui,
    size: impl Into<crate::StageSpec>,
    add: impl FnOnce(&mut egui::Ui),
) {
    ctx.stage(ui, size, |ui| {
        let _look = crate::theme::chrome(ui);
        add(ui);
    });
}

/// [`shell_stage`], with a panel under what it holds.
fn panel_stage(
    ctx: &mut crate::SceneCtx<'_>,
    ui: &mut egui::Ui,
    size: egui::Vec2,
    add: impl FnOnce(&mut egui::Ui),
) {
    shell_stage(ctx, ui, size, |ui| {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, crate::theme::surface::PANEL);
        add(ui);
    });
}

#[cfg(test)]
mod renders {
    use crate::{
        Linked, Renderer, SceneSource as _,
        render::{Capture, DEFAULT_SCALE, LogMode, Overrides, Shot, render_with_globals},
        tree::scene_key,
    };

    /// Each scene linked into the tests whose key matches `SHELL_SCENE`, the shell's own when unset
    /// and the template's under `scaffold_scenes`, rendered headlessly into `.tmp/evidence/shell/`,
    /// one PNG named for its key, at `SHELL_SCENE_SCALE` pixels to a point.
    #[test]
    #[ignore = "renders to look at, not a check: `just dev::shell-scene PATTERN`"]
    fn render_the_shell_scenes() {
        let pattern = std::env::var("SHELL_SCENE")
            .ok()
            .filter(|pattern| !pattern.is_empty())
            .unwrap_or_else(|| "::shell_scenes::".to_owned());
        let scale: f32 = std::env::var("SHELL_SCENE_SCALE")
            .ok()
            .filter(|scale| !scale.is_empty())
            .map_or(DEFAULT_SCALE, |scale| {
                scale.parse().expect("SHELL_SCENE_SCALE is a number")
            });
        let matches = regex::RegexBuilder::new(&pattern)
            .case_insensitive(true)
            .build()
            .expect("SHELL_SCENE is a regex");
        let out = camino::Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tmp/evidence/shell");
        std::fs::create_dir_all(&out).expect("the evidence directory");
        let manifest = Linked.manifest();
        let shots: Vec<Shot> = manifest
            .scenes
            .iter()
            .map(scene_key)
            .filter(|key| matches.is_match(key))
            .map(|key| Shot {
                out: Some(out.join(format!("{}.png", key.replace("::", "-").replace(' ', "-")))),
                scene: key,
                size: egui::vec2(640.0, 480.0),
                scale,
                knobs: Overrides::default(),
                globals: Overrides::default(),
                frames: None,
                trim: true,
                prose_scale: 1.0,
                settle: true,
                list: false,
                template: false,
                play: None,
                record: None,
            })
            .collect();
        assert!(!shots.is_empty(), "no shell scene matches `{pattern}`");
        for shot in &shots {
            println!("{}", shot.out.as_ref().expect("a path"));
        }
        render_with_globals(
            &manifest,
            Some(crate::GlobalEntry::of::<crate::__GalleryGlobals>()),
            &[],
            Renderer::Glow,
            &|_: &egui::Context| {},
            &Capture {
                shots,
                sheet: None,
                report: None,
            },
            LogMode::Off,
        )
        .unwrap_or_else(|failure| panic!("{}", failure.plain()));
    }
}
