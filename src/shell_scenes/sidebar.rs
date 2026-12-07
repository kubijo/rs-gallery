//! The scene tree: folders, leaves, what a selection looks like, and what a filter does to both.

use gallery::prelude::*;

use super::shell_stage;

use crate::{Collapsed, Manifest, SceneGroupMeta, Sidebar, build_tree, render_node, svg::Icons};

scene_meta! { title: "Shell / Sidebar" }

thread_local! {
    static ICONS: Icons = Icons::load();
}

/// The tree the shell builds, over scenes that are not this run's.
/// The filter knob is the sidebar's search box: a match reaches into a folded folder,
/// and a folder whose own name matches shows everything under it.
#[scene(default)]
fn tree(ctx: &mut SceneCtx, ui: &mut Ui) {
    let filter = ctx.text("filter", "").get();
    let fold = ctx.toggle("folders folded", false).get();
    let scenes = posed();
    let groups = vec![
        group("app::dial", "Components / Dial"),
        group("app::badge", "Components / Badge"),
        group("app::map", "Map"),
    ];
    let tree = build_tree(&Manifest {
        scenes: scenes.clone(),
        groups,
    });

    let selected = ui.id().with("shell-scenes-selected");
    let mut chosen = ui.data(|d| d.get_temp::<String>(selected));
    ICONS.with(|icons| {
        let sidebar = Sidebar {
            scenes: &scenes,
            icons,
            filter: &filter,
            collapsed: if fold {
                &Collapsed::Everything
            } else {
                &Collapsed::Nothing
            },
            reveal: None,
        };
        shell_stage(ctx, ui, egui::vec2(260.0, 240.0), |ui| {
            render_node(ui, &tree, &sidebar, &mut chosen, false, true);
        });
    });
    if let Some(chosen) = chosen {
        ui.data_mut(|d| d.insert_temp(selected, chosen));
    }
}

/// What the sidebar shows when its filter matches no scene.
#[scene("nothing matches")]
fn nothing_matches(ctx: &mut SceneCtx, ui: &mut Ui) {
    let filter = ctx.text("filter", "asdfasd").get();
    shell_stage(ctx, ui, egui::vec2(260.0, 120.0), |ui| {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, crate::theme::surface::PANEL);
        egui::Frame::NONE
            .inner_margin(crate::theme::space::PANEL)
            .show(ui, |ui| crate::no_scene_matches(ui, &filter));
    });
}

/// The search field on a panel: idle with its shortcut showing, holding a query, and focused.
/// Each keeps what it holds, so typing and its clear button work, till `query` changes it.
#[scene]
fn search(ctx: &mut SceneCtx, ui: &mut Ui) {
    let query = ctx.text("query", "dial").get();
    ICONS.with(|icons| {
        shell_stage(ctx, ui, egui::vec2(260.0, 128.0), |ui| {
            ui.painter()
                .rect_filled(ui.max_rect(), 0.0, crate::theme::surface::PANEL);
            ui.spacing_mut().item_spacing.y = crate::theme::space::ITEM;
            ui.add_space(crate::theme::space::ITEM);
            for (at, (seed, focused)) in
                [("", false), (query.as_str(), false), (query.as_str(), true)]
                    .into_iter()
                    .enumerate()
            {
                let id = ui.id().with(("shell-scenes-search", at));
                if focused {
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
                let kept = id.with("text");
                let mut text = ui
                    .data(|data| data.get_temp::<(String, String)>(kept))
                    .filter(|(from, _)| from == seed)
                    .map_or_else(|| seed.to_owned(), |(_, text)| text);
                crate::chrome::search_field(
                    ui,
                    &mut text,
                    id,
                    "Filter scenes",
                    "Clear the filter",
                    icons,
                    crate::FOCUS_FILTER,
                );
                ui.data_mut(|data| data.insert_temp(kept, (seed.to_owned(), text)));
            }
        });
    });
}

/// Scenes to hang the tree off. Nothing draws them — the sidebar only ever reads their names.
fn posed() -> Vec<SceneEntry> {
    fn nothing(_: &mut SceneCtx, _: &mut Ui) {}
    let scene = |name, module_path, default| SceneEntry {
        render: nothing,
        name,
        module_path,
        default,
        order: u32::MAX,
        source: "",
    };
    vec![
        scene("enabled", "app::dial", true),
        scene("disabled", "app::dial", false),
        scene("mid drag", "app::dial", false),
        scene("badge", "app::badge", true),
        scene("aerial", "app::map", true),
    ]
}

fn group(module_path: &'static str, title: &'static str) -> SceneGroupMeta {
    SceneGroupMeta { module_path, title }
}
