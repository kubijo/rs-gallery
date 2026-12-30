//! Plays run on the window's own canvas,
//! through the Interactions panel.

use kittest::Queryable as _;

use super::*;
use crate::play::{Play, PlayResult, SceneKey};

/// Counts its button's clicks, and says whether its `night` knob is on.
fn counts(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    let night = ctx.toggle("night", false).get();
    if ctx.toggle("discard", false).get() {
        ui.ctx()
            .request_discard("a scene asking for another pass on every one");
    }
    if ctx.toggle("shift", false).get() {
        ui.add_space(40.0);
    }
    let id = ui.make_persistent_id("clicks");
    let mut clicks = ui.data_mut(|data| *data.get_temp_mut_or_default::<u32>(id));
    let count = ui.button("Count");
    if count.clicked() {
        clicks += 1;
    }
    if ctx.toggle("cover", false).get() {
        egui::Window::new("Over")
            .fixed_pos(count.rect.min)
            .fixed_size(count.rect.size())
            .collapsible(false)
            .show(ui.ctx(), |ui| ui.label("over"));
    }
    ui.data_mut(|data| data.insert_temp(id, clicks));
    ui.label(format!("{clicks} clicked"));
    ui.label(if night { "night on" } else { "night off" });
    let level = ui.make_persistent_id("level");
    let mut value = ui.data_mut(|data| *data.get_temp_mut_or_default::<f32>(level));
    ui.add(egui::Slider::new(&mut value, 0.0..=100.0).text("level"));
    ui.data_mut(|data| data.insert_temp(level, value));
    let name = ui.make_persistent_id("name");
    let mut typed = ui.data_mut(|data| data.get_temp_mut_or_default::<String>(name).clone());
    ui.text_edit_singleline(&mut typed).accessible_name("name");
    ui.data_mut(|data| data.insert_temp(name, typed));
    if ctx.toggle("locked", false).get() {
        ui.add_enabled(false, egui::Button::new("Locked"));
    }
    if ctx.toggle("hover", false).get() {
        ui.label(if ui.rect_contains_pointer(count.rect) {
            "pointer over Count"
        } else {
            "pointer elsewhere"
        });
    }
    if ctx.toggle("window", false).get() {
        egui::Window::new("Side")
            .fixed_pos(ui.max_rect().right_top() + egui::vec2(-120.0, 0.0))
            .show(ui.ctx(), |ui| {
                _ = ui.button("Win");
            });
    }
    if ctx.toggle("far", false).get() {
        let far = ui.make_persistent_id("far");
        let mut text = ui.data_mut(|data| data.get_temp_mut_or_default::<String>(far).clone());
        ui.label(format!("far: {text}"));
        egui::ScrollArea::vertical()
            .max_height(30.0)
            .show(ui, |ui| {
                ui.add_space(2000.0);
                let label = ui.label("far field");
                ui.text_edit_singleline(&mut text).labelled_by(label.id);
            });
        ui.data_mut(|data| data.insert_temp(far, text));
    }
    if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) {
        crate::action("bold");
    }
}

fn looks_for_the_shells_own_button(p: &mut Play<'_>) -> PlayResult {
    p.expect("Pop out").to_be_absent()
}

fn presses_the_shells_own_shortcut(p: &mut Play<'_>) -> PlayResult {
    p.press("Cmd+B")?;
    p.expect_action("bold")
}

fn drags_the_level_slowly(p: &mut Play<'_>) -> PlayResult {
    p.set_pace(crate::play::Pace {
        drag_frames: 100_000,
        ..crate::play::Pace::default()
    });
    p.drag(crate::play::By::slider(), [40.0, 0.0])
}

fn sets_a_misspelt_knob_last(p: &mut Play<'_>) -> PlayResult {
    p.click("Count")?;
    p.set_knob("nigth", true);
    Ok(())
}

fn counts_while_every_pass_asks_for_another(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("discard", true);
    p.click("Count")?;
    p.expect("1 clicked").to_exist()
}

fn types_blind(p: &mut Play<'_>) -> PlayResult {
    p.type_text("zz")
}

fn turns_night_on(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("night", true);
    p.expect("night on").to_exist()
}

fn counts_once(p: &mut Play<'_>) -> PlayResult {
    p.step("count", |p| {
        p.click("Count")?;
        p.expect("1 clicked").to_exist()
    })
}

fn counts_to_nine(p: &mut Play<'_>) -> PlayResult {
    p.click("Count")?;
    p.expect("9 clicked").within(3).to_exist()
}

fn looks_in_vain(p: &mut Play<'_>) -> PlayResult {
    p.step("look", |p| {
        p.soft().expect("9 clicked").within(1).to_exist()
    })?;
    p.step("count", |p| {
        p.click("Count")?;
        p.soft().expect("8 clicked").within(1).to_exist()
    })?;
    p.step("count on", |p| p.click("Count"))
}

fn looks_in_vain_then_idles(p: &mut Play<'_>) -> PlayResult {
    p.soft().expect("9 clicked").within(1).to_exist()?;
    loop {
        p.idle(1)?;
    }
}

/// The counter the showcase's plays work, as a card a knob of every kind restyles:
/// what the Controls panel holds is then worth a look.
fn badge(ctx: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    use crate::knobs::{Pad2D, Pad2DSpec};

    ctx.group("Card");
    let caption = ctx.text("caption", "Clicks today").get();
    let accent = ctx
        .color("accent", egui::Color32::from_rgb(0x37, 0x8e, 0xf0))
        .get();
    let shape = ctx.buttons("shape", &["Square", "Round", "Pill"], 1).get();
    let shadow = ctx.toggle("shadow", true).get();
    ctx.group("Type");
    let size = ctx.slider("size", 36.0, 16.0, 64.0, 1.0).get();
    let strong = ctx.radio("weight", &["Regular", "Strong"], 1).get() == 1;
    let align = ctx.select("align", &["Start", "Centre", "End"], 1).get();
    ctx.group("Place");
    let Pad2D { x, y } = ctx.pad2d("offset", Pad2DSpec::default()).get();
    let reset = ctx.button("Reset count", || {});

    let id = ui.make_persistent_id("clicks");
    let mut clicks = ui.data_mut(|data| *data.get_temp_mut_or_default::<u32>(id));
    if reset {
        clicks = 0;
    }
    let radius = [0, 10, 28][shape];
    let layout =
        egui::Layout::top_down([egui::Align::Min, egui::Align::Center, egui::Align::Max][align]);
    ui.add_space(24.0 + 24.0 * y);
    ui.horizontal(|ui| {
        ui.add_space(24.0 + 48.0 * x);
        let card = egui::Frame::new()
            .fill(crate::mix(accent, ui.visuals().extreme_bg_color, 0.85))
            .stroke(egui::Stroke::new(1.0, accent))
            .corner_radius(radius)
            .inner_margin(20)
            .shadow(if shadow {
                ui.visuals().popup_shadow
            } else {
                egui::Shadow::NONE
            });
        card.show(ui, |ui| {
            ui.set_width(220.0);
            ui.with_layout(layout, |ui| {
                ui.weak(&caption);
                let number = egui::RichText::new(clicks.to_string())
                    .size(size)
                    .color(accent);
                ui.label(if strong { number.strong() } else { number });
                let count =
                    egui::Button::new(egui::RichText::new("Count").color(egui::Color32::WHITE))
                        .fill(accent)
                        .corner_radius(radius / 2);
                if ui.add(count).clicked() {
                    clicks += 1;
                }
                ui.label(format!("{clicks} clicked"));
            });
        });
    });
    ui.data_mut(|data| data.insert_temp(id, clicks));
}

/// A source with one scene, `m::counter` drawn by its third field,
/// and its plays, at a revision a test can move on.
struct Counter(
    Vec<PlayEntry>,
    SceneRevision,
    fn(&mut SceneCtx<'_>, &mut egui::Ui),
);

impl SceneSource for Counter {
    fn scene_revision(&self) -> SceneRevision {
        self.1
    }

    fn manifest(&mut self) -> Manifest {
        Manifest {
            scenes: vec![SceneEntry {
                render: self.2,
                name: "counter",
                module_path: "m",
                default: true,
                order: 0,
                source: "",
            }],
            groups: vec![test_support::group("m", "Group")],
        }
    }

    fn plays(&mut self) -> Vec<PlayEntry> {
        self.0.clone()
    }
}

const KEY: &str = "m::counter";

fn entry(name: &'static str, run: fn(&mut Play<'_>) -> PlayResult) -> PlayEntry {
    PlayEntry {
        scene: SceneKey {
            module_path: "m",
            name: "counter",
        },
        name,
        module_path: "m",
        file: file!(),
        video: None,
        run,
    }
}

type Shell = egui_kittest::Harness<'static, Gallery<Counter>>;

/// The window over the counter with its plays, the scene selected.
fn shell(plays: Vec<PlayEntry>) -> Shell {
    // A window's 60 Hz rather than kittest's quarter-second steps,
    // which let a play's press and release drift past egui's click window
    // once a scene draws two passes a frame.
    shell_at(plays, counts, SHELL_HZ)
}

/// The rate [`shell`]'s window draws at.
const SHELL_HZ: f32 = 60.0;

/// The window over `scene` with its plays, the scene selected, on a display drawing `hz` frames a second.
fn shell_at(plays: Vec<PlayEntry>, scene: fn(&mut SceneCtx<'_>, &mut egui::Ui), hz: f32) -> Shell {
    let gallery = Gallery::new(
        Counter(plays, SceneRevision::INITIAL, scene),
        Settings::new(Renderer::Wgpu),
        None,
        None,
    );
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_step_dt(1.0 / hz)
        .build_eframe(|_| gallery);
    harness.run_steps(2);
    harness
}

/// The window as [`shell`] has it, for renders a person looks at: in the fonts the window has,
/// and with the catalog's own cursor where the pointer is, pressed while a button is down,
/// not the triangle `egui_kittest` paints there instead.
fn showcase(plays: Vec<PlayEntry>) -> Shell {
    showcase_at(plays, counts, 1.0)
}

/// [`showcase`] over `scene`, drawn at `pixels_per_point`: that many pixels to a point.
fn showcase_at(
    plays: Vec<PlayEntry>,
    scene: fn(&mut SceneCtx<'_>, &mut egui::Ui),
    pixels_per_point: f32,
) -> Shell {
    let gallery = Gallery::new(
        Counter(plays, SceneRevision::INITIAL, scene),
        Settings::new(Renderer::Wgpu),
        None,
        None,
    );
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_pixels_per_point(pixels_per_point)
        .with_step_dt(1.0 / 60.0)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::new())
        .with_render_cursor(false)
        .build_eframe(|cc| {
            crate::install_context(cc, |_| {});
            gallery
        });
    harness.ctx.add_plugin(ShowcasePointer);
    harness.run_steps(2);
    harness
}

/// Paints the catalog's cursor over everything, where the pointer is.
struct ShowcasePointer;

impl egui::Plugin for ShowcasePointer {
    fn debug_name(&self) -> &'static str {
        "gallery-showcase-pointer"
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let Some(at) = ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let pressed = ctx.input(|input| input.pointer.primary_down());
        let Ok(cursor) = crate::render::cursor() else {
            return;
        };
        let over = egui::LayerId::new(
            egui::Order::Debug,
            egui::Id::unique("gallery-showcase-pointer"),
        );
        cursor.paint(&ctx.layer_painter(over), at, pressed);
    }
}

#[test]
fn a_showcase_render_shows_the_catalogs_cursor_and_not_egui_kittests_triangle() {
    let mut harness = showcase(vec![entry("counts_once", counts_once)]);
    // Over the Controls panel's empty ground, clear of anything else dark.
    let at = egui::pos2(900.0, 600.0);
    harness.hover_at(at);
    harness.run_steps(2);
    let image = harness.render().expect("a render");
    // Inside the cursor's dark body, and inside the white triangle `egui_kittest` would paint.
    let inside = image.get_pixel(at.x as u32 + 5, at.y as u32 + 5).0;
    assert!(
        inside[..3].iter().all(|channel| *channel < 13),
        "the catalog's dark cursor, not a white triangle nor the bare panel: {inside:?}"
    );
}

/// Draw frames until the play started is over.
fn until_over(harness: &mut Shell) {
    until(harness, |harness| {
        let plays = &harness.state().state.plays;
        !plays.running() && plays.finished().is_some()
    });
}

#[test]
fn a_play_clicks_the_live_canvas_and_the_panel_lists_its_steps() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    harness.state_mut().state.plays.run(KEY, "counts_once");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "it passed: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
    harness.run_steps(2);
    assert!(
        harness.query_by_label("1 clicked").is_some(),
        "the click landed on the canvas"
    );
    assert!(
        harness.query_by_label_contains("Passed in").is_some(),
        "the panel says how it went"
    );
    assert!(
        harness.query_by_label("count").is_some(),
        "and lists its step"
    );
}

fn counts_in_three_steps(p: &mut Play<'_>) -> PlayResult {
    for n in 1..=3 {
        p.step(format!("count to {n}"), |p| {
            p.click("Count")?;
            p.expect(format!("{n} clicked").as_str()).to_exist()
        })?;
    }
    Ok(())
}

/// The steps of the run going now or last that have ended.
fn steps_done(harness: &Shell) -> usize {
    let log = harness.state().state.plays.log();
    log.iter()
        .filter(|entry| {
            matches!(entry.what, play::log::What::Step { .. }) && entry.outcome.is_some()
        })
        .count()
}

/// Draw a frame, as the click asking for a run would,
/// then one each time one is asked for, until `done` holds.
///
/// Stepping unasked runs egui's clock on while the play's thread waits
/// for the CPU, parting a press from its release by more than a click allows.
/// So a frame asked for later, such as the panel's animation asks for, is drawn
/// only once it is due by the wall's clock: egui counts it as asked for at once.
fn until(harness: &mut Shell, done: impl Fn(&Shell) -> bool) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(30);
    // When the soonest frame asked for since the last one is due. egui tells each ask sooner
    // than any it has this pass, its own second frame after one asked at once included, the
    // play's thread's too; a later one is due no sooner than one it told already.
    let due = std::sync::Arc::new(std::sync::Mutex::new(None::<Instant>));
    let asked = due.clone();
    harness.ctx.set_request_repaint_callback(move |info| {
        if info.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        let Some(at) = Instant::now().checked_add(info.delay) else {
            return;
        };
        let mut due = asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *due = Some(due.map_or(at, |due| due.min(at)));
    });
    harness.step();
    while !done(harness) {
        assert!(Instant::now() < deadline, "never came to pass");
        let is_due = {
            let mut due = due
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Taken before the frame, so what it and the play ask meanwhile is kept.
            due.take_if(|due| *due <= Instant::now()).is_some()
        };
        if is_due {
            harness.step();
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Run `counts_in_three_steps`, and have it pause after the first.
fn pause_after_a_step(harness: &mut Shell) {
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "counts_in_three_steps");
    until(harness, |harness| harness.state().state.plays.running());
    harness.state().state.plays.step();
    until(harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
}

fn counts_and_rests_long(p: &mut Play<'_>) -> PlayResult {
    p.set_pace(crate::play::Pace {
        rest_frames: 100_000,
        ..crate::play::Pace::default()
    });
    p.click("Count")
}

#[test]
fn a_play_pauses_while_it_rests_after_a_gesture() {
    let mut harness = shell(vec![entry("counts_and_rests_long", counts_and_rests_long)]);
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "counts_and_rests_long");
    until(&mut harness, |harness| {
        harness.query_by_label("1 clicked").is_some()
    });
    // Past the click's own last frames, which a pause waits for.
    let drawn = harness.state().state.plays.spans().len();
    until(&mut harness, |harness| {
        let plays = &harness.state().state.plays;
        assert!(plays.finished().is_none(), "it rests");
        plays.spans().len() > drawn + 10
    });
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

fn counts_twice_and_rests(p: &mut Play<'_>) -> PlayResult {
    p.set_pace(crate::play::Pace {
        rest_frames: 10,
        ..crate::play::Pace::default()
    });
    p.click("Count")?;
    p.click("Count")
}

#[test]
fn a_slowed_play_rests_as_long_after_a_gesture_as_at_full_speed() {
    let run_at = |slow: u32| {
        let mut harness = shell(vec![entry(
            "counts_twice_and_rests",
            counts_twice_and_rests,
        )]);
        harness.state().state.plays.slow(slow);
        harness
            .state_mut()
            .state
            .plays
            .run(KEY, "counts_twice_and_rests");
        until_over(&mut harness);
        let plays = &harness.state().state.plays;
        let finished = plays.finished().expect("over");
        assert!(finished.failures.is_empty());
        let window_frame = f64::from(1.0 / SHELL_HZ);
        let at_full_speed = |span: &Option<crate::live::Span>| {
            span.is_some_and(|span| span.to_last < window_frame / 2.0)
        };
        let quick = plays
            .spans()
            .iter()
            .filter(|span| at_full_speed(span))
            .count();
        (finished.frames, quick)
    };
    let (own, _) = run_at(1);
    let (slowed_own, quick) = run_at(8);
    assert_eq!(slowed_own, own, "the play draws the frames it always did");
    assert_eq!(
        quick,
        2 * 10,
        "its two rests, and nothing else, at full speed"
    );
}

#[test]
fn paused_a_play_draws_nothing_and_a_step_runs_exactly_one_more() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    // Asked before the play draws its first frame,
    // which waits on the next step of the harness.
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert_eq!(steps_done(&harness), 1, "one step, then a pause");
    let log = harness.state().state.plays.log();
    harness.run_steps(50);
    assert_eq!(
        harness.state().state.plays.log(),
        log,
        "nothing moves while paused"
    );
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert_eq!(steps_done(&harness), 2, "and one more");
    harness.state().state.plays.resume();
    until_over(&mut harness);
    assert_eq!(steps_done(&harness), 3);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

/// Presses A on a frame the scene refuses `night`'s value on, after the press is sent,
/// and goes on past the failure.
fn presses_through_a_refused_knob(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("night", "yes");
    let _ = p.press("A");
    p.set_knob("night", false);
    Ok(())
}

#[test]
fn a_gesture_failed_between_its_press_and_release_lets_go_and_the_play_still_pauses() {
    let mut harness = shell(vec![entry(
        "presses_through_a_refused_knob",
        presses_through_a_refused_knob,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "presses_through_a_refused_knob");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| {
        let plays = &harness.state().state.plays;
        plays.paused() || plays.finished().is_some()
    });
    assert!(
        harness.state().state.plays.paused(),
        "paused after the failed press"
    );
    assert!(
        !harness.ctx.input(|input| input.key_down(egui::Key::A)),
        "A let go of"
    );
    harness.state().state.plays.resume();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let blamed = finished
        .failures
        .first()
        .and_then(play::PlayError::at)
        .filter(|at| at.file.ends_with("live_tests.rs"))
        .and_then(|at| {
            include_str!("live_tests.rs")
                .lines()
                .nth(at.line as usize - 1)
        });
    assert_eq!(
        blamed.map(str::trim),
        Some(r#"p.set_knob("night", "yes");"#),
        "refused again on resuming, before the play set it right"
    );
}

fn tabs_past_the_last_widget(p: &mut Play<'_>) -> PlayResult {
    p.focus(crate::play::By::text_input())?;
    p.press("Tab")?;
    p.expect("Count").to_be_focused()
}

fn shift_tabs_before_the_first_widget(p: &mut Play<'_>) -> PlayResult {
    p.focus("Count")?;
    p.press("Shift+Tab")?;
    p.expect(crate::play::By::text_input()).to_be_focused()
}

fn tabs_after_escape(p: &mut Play<'_>) -> PlayResult {
    p.focus("Count")?;
    p.press("Escape")?;
    p.idle(2)?;
    p.press("Tab")?;
    p.expect("Count").to_be_focused()
}

fn arrows_up_from_the_top(p: &mut Play<'_>) -> PlayResult {
    p.focus("Count")?;
    p.press("ArrowUp")?;
    p.expect("Count").to_be_focused()
}

fn shift_tabs_into_the_scenes_window(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("window", true);
    p.idle(2)?;
    p.focus("Count")?;
    p.press("Shift+Tab")?;
    p.expect("Win").to_be_focused()
}

fn tabs_out_of_the_scenes_window(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("window", true);
    p.idle(2)?;
    p.focus("Win")?;
    p.press("Tab")?;
    p.expect("Count").to_be_focused()
}

fn tabs_past_a_disabled_last_button(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("locked", true);
    p.idle(2)?;
    p.focus(crate::play::By::text_input())?;
    p.press("Tab")?;
    p.expect("Count").to_be_focused()
}

#[test]
fn tab_wraps_round_the_scenes_widgets_live_as_headless() {
    for (name, run) in [
        (
            "tabs_past_the_last_widget",
            tabs_past_the_last_widget as fn(&mut Play<'_>) -> PlayResult,
        ),
        (
            "shift_tabs_before_the_first_widget",
            shift_tabs_before_the_first_widget,
        ),
        ("tabs_after_escape", tabs_after_escape),
        ("arrows_up_from_the_top", arrows_up_from_the_top),
        (
            "shift_tabs_into_the_scenes_window",
            shift_tabs_into_the_scenes_window,
        ),
        (
            "tabs_out_of_the_scenes_window",
            tabs_out_of_the_scenes_window,
        ),
        (
            "tabs_past_a_disabled_last_button",
            tabs_past_a_disabled_last_button,
        ),
    ] {
        let mut harness = shell(vec![entry(name, run)]);
        harness.state_mut().state.plays.run(KEY, name);
        until_over(&mut harness);
        let finished = harness.state().state.plays.finished().expect("over");
        assert!(
            finished.failures.is_empty(),
            "{name}: {:?}",
            finished.failures.first().map(play::PlayError::reason)
        );
    }
}

fn tabs_back_in_its_second_step(p: &mut Play<'_>) -> PlayResult {
    p.step("focus", |p| p.focus("Count"))?;
    p.step("tab back", |p| {
        p.press("Shift+Tab")?;
        p.expect(crate::play::By::text_input()).to_be_focused()
    })
}

#[test]
fn a_tab_right_after_a_resume_still_wraps_round_the_scenes_widgets() {
    let mut harness = shell(vec![entry(
        "tabs_back_in_its_second_step",
        tabs_back_in_its_second_step,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "tabs_back_in_its_second_step");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    harness.state().state.plays.resume();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

fn focuses_the_button(p: &mut Play<'_>) -> PlayResult {
    p.focus("Count")
}

#[test]
fn the_focus_a_play_leaves_in_the_scene_outlives_its_run() {
    let mut harness = shell(vec![entry("focuses_the_button", focuses_the_button)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "focuses_the_button");
    until_over(&mut harness);
    harness.run_steps(3);
    assert!(harness.get_by_label("Count").is_focused());
}

fn hovers_the_button_in_its_first_step(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("hover", true);
    p.step("hover", |p| p.hover("Count"))?;
    p.step("rest", |p| p.idle(1))
}

#[test]
fn paused_the_scene_still_finds_the_plays_pointer_over_its_widgets() {
    let mut harness = shell(vec![entry(
        "hovers_the_button_in_its_first_step",
        hovers_the_button_in_its_first_step,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "hovers_the_button_in_its_first_step");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(3);
    assert!(harness.query_by_label("pointer over Count").is_some());
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
}

/// The sidebar's filter, left of the scene's own field.
fn filter<'h>(harness: &'h Shell) -> egui_kittest::Node<'h> {
    harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .min_by(|one, other| one.rect().left().total_cmp(&other.rect().left()))
        .expect("the sidebar's filter")
}

#[test]
fn paused_the_window_around_the_canvas_answers_the_users_pointer_and_takes_focus() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    pause_after_a_step(&mut harness);
    harness.get_by_label("Pop out").hover();
    harness.run_steps(60);
    assert!(
        harness
            .query_by_label_contains("Not while a play runs")
            .is_some(),
        "the disabled button says why under the pointer"
    );
    filter(&harness).click();
    harness.run_steps(3);
    assert!(filter(&harness).is_focused(), "a click focuses the filter");
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
}

#[test]
fn with_no_play_running_the_wheel_scrolls_inside_the_scene() {
    let mut harness = shell(Vec::new());
    harness.get_by_label("far").click();
    harness.run_steps(3);
    let top = |harness: &Shell| harness.get_by_label("far field").rect().top();
    let before = top(&harness);
    let area = harness
        .get_by_label_contains("far: ")
        .rect()
        .center_bottom()
        + egui::vec2(0.0, 15.0);
    harness.hover_at(area);
    harness.run_steps(2);
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -100.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(10);
    assert!(
        top(&harness) < before - 50.0,
        "the field moved up from {before} to {}",
        top(&harness)
    );
}

fn types_into_a_field_scrolled_away(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("far", true);
    p.idle(2)?;
    p.focus(crate::play::By::text_input().label("far field"))?;
    p.type_text("zz")?;
    p.expect("far: zz").to_exist()
}

#[test]
fn a_plays_typing_reaches_a_scene_field_scrolled_out_of_the_canvas() {
    let mut harness = shell(vec![entry(
        "types_into_a_field_scrolled_away",
        types_into_a_field_scrolled_away,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "types_into_a_field_scrolled_away");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

fn fills_the_name_over(p: &mut Play<'_>) -> PlayResult {
    p.fill("name", "Ada")?;
    p.fill("name", "Grace")
}

/// What `pick` takes of the window's requests to the desktop,
/// in frames drawn until `done`.
/// Queue no more than one event for it: each gets a frame of its own,
/// and only the last one's output can be read.
fn asked_of_the_desktop(
    harness: &mut Shell,
    pick: fn(&egui::OutputCommand) -> Option<&String>,
    done: impl Fn(&Shell) -> bool,
) -> Vec<String> {
    let asked = std::cell::RefCell::new(Vec::new());
    until(harness, |harness| {
        let commands = &harness.output().platform_output.commands;
        asked
            .borrow_mut()
            .extend(commands.iter().filter_map(pick).cloned());
        done(harness)
    });
    asked.into_inner()
}

/// What is left for a middle click to paste.
fn left_to_paste(harness: &mut Shell, done: impl Fn(&Shell) -> bool) -> Vec<String> {
    fn settled(command: &egui::OutputCommand) -> Option<&String> {
        match command {
            egui::OutputCommand::TextSelectionSettled(text) => Some(text),
            _ => None,
        }
    }
    asked_of_the_desktop(harness, settled, done)
}

const GUIDE: &str = "https://example.com/guide";

fn a_link(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    ui.hyperlink_to("the guide", GUIDE);
}

fn a_link_whose_click_is_drawn_twice(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    if ui.hyperlink_to("the guide", GUIDE).clicked() {
        ui.ctx().request_discard("the link was clicked");
    }
}

/// Frames from a click to when [`a_link_followed_late`] opens its link.
const LATE: u64 = 10;

/// Follows the link some frames after its click,
/// as a component that hands on its clicks as messages may.
fn a_link_followed_late(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    let clicked = egui::Id::unique("clicked in frame");
    let frame = ui.ctx().cumulative_frame_nr();
    if ui.link("the guide").clicked() {
        ui.data_mut(|data| data.insert_temp(clicked, frame));
    }
    let Some(clicked) = ui.data(|data| data.get_temp::<u64>(clicked)) else {
        return;
    };
    if frame == clicked + LATE {
        ui.ctx().open_url(egui::OpenUrl::same_tab(GUIDE));
    }
    ui.ctx().request_repaint();
}

fn clicks_the_link(p: &mut Play<'_>) -> PlayResult {
    p.click("the guide")
}

fn link(command: &egui::OutputCommand) -> Option<&String> {
    match command {
        egui::OutputCommand::OpenUrl(open) => Some(&open.url),
        _ => None,
    }
}

/// The links opened in frames drawn until `done`.
fn opened(harness: &mut Shell, done: impl Fn(&Shell) -> bool) -> Vec<String> {
    asked_of_the_desktop(harness, link, done)
}

/// Whether the window has drawn `more` frames than now.
fn drawn(harness: &Shell, more: u64) -> impl Fn(&Shell) -> bool + use<> {
    let last = harness.ctx.cumulative_frame_nr() + more;
    move |harness| harness.ctx.cumulative_frame_nr() >= last
}

#[test]
fn a_link_opens_for_the_users_click_and_not_for_a_plays() {
    for scene in [a_link, a_link_whose_click_is_drawn_twice] {
        let plays = vec![entry("clicks_the_link", clicks_the_link)];
        let mut harness = shell_at(plays, scene, SHELL_HZ);
        let plays = &mut harness.state_mut().state.plays;
        plays.run(KEY, "clicks_the_link");
        let plays_own = opened(&mut harness, |harness| {
            let plays = &harness.state().state.plays;
            !plays.running() && plays.finished().is_some()
        });
        let finished = harness.state().state.plays.finished().expect("over");
        assert!(
            finished.failures.is_empty(),
            "{:?}",
            finished.failures.first().map(play::PlayError::reason)
        );
        assert_eq!(plays_own, Vec::<String>::new());

        harness.get_by_label("the guide").click();
        harness.step();
        let commands = &harness.output().platform_output.commands;
        let users_own: Vec<_> = commands.iter().filter_map(link).collect();
        assert_eq!(users_own, [GUIDE]);
    }
}

#[test]
fn a_link_followed_late_does_not_open_for_a_play_paused_since() {
    let plays = vec![entry("clicks_the_link", clicks_the_link)];
    let mut harness = shell_at(plays, a_link_followed_late, SHELL_HZ);
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "clicks_the_link");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    let mut plays_own = opened(&mut harness, |harness| harness.state().state.plays.paused());
    let late = drawn(&harness, LATE + 1);
    plays_own.extend(opened(&mut harness, late));
    assert!(harness.state().state.plays.paused());
    assert_eq!(plays_own, Vec::<String>::new());

    harness.state().state.plays.stop();
    until_over(&mut harness);
    harness.run_steps(2);
    harness.get_by_label("the guide").click();
    let late = drawn(&harness, LATE + 5);
    assert_eq!(opened(&mut harness, late), [GUIDE]);
}

#[test]
fn what_a_play_selects_is_not_left_for_the_users_middle_click() {
    let mut harness = shell(vec![entry("fills_the_name_over", fills_the_name_over)]);
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "fills_the_name_over");
    let left = left_to_paste(&mut harness, |harness| {
        let plays = &harness.state().state.plays;
        !plays.running() && plays.finished().is_some()
    });
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
    assert_eq!(left, Vec::<String>::new());
}

fn drags_over_the_name(p: &mut Play<'_>) -> PlayResult {
    p.fill("name", "Ada")?;
    p.set_pace(crate::play::Pace {
        drag_frames: 200,
        ..crate::play::Pace::default()
    });
    p.drag("name", [-1000.0, 0.0])
}

#[test]
fn what_a_play_stopped_mid_drag_had_selected_is_not_left_either() {
    let mut harness = shell(vec![entry("drags_over_the_name", drags_over_the_name)]);
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "drags_over_the_name");
    until(&mut harness, |harness| {
        let name = harness.get_by_role_and_label(egui::accesskit::Role::TextInput, "name");
        let before_its_text = |at: egui::Pos2| at.x < name.rect().left();
        harness.ctx.input(|input| {
            input.pointer.any_down() && input.pointer.latest_pos().is_some_and(before_its_text)
        })
    });
    harness.state().state.plays.stop();
    let left = left_to_paste(&mut harness, |harness| {
        !harness.state().state.plays.running()
            && !harness.ctx.input(|input| input.pointer.any_down())
    });
    assert_eq!(left, Vec::<String>::new());
}

fn selects_a_label_by_key(p: &mut Play<'_>) -> PlayResult {
    p.click("night off")?;
    p.press("Cmd+A")
}

#[test]
fn a_label_a_play_selects_as_it_is_stopped_is_not_left_either() {
    let mut harness = shell(vec![entry(
        "selects_a_label_by_key",
        selects_a_label_by_key,
    )]);
    let plays = &mut harness.state_mut().state.plays;
    plays.run(KEY, "selects_a_label_by_key");
    until(&mut harness, |harness| {
        harness.ctx.input(|input| input.key_pressed(egui::Key::A))
    });
    // egui sends a label's selection one pass after its key,
    // which is the pass that hears of the stop.
    harness.key_down(egui::Key::Escape);
    let left = left_to_paste(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
    assert_eq!(left, Vec::<String>::new());
}

/// A shell whose filter reads "count".
fn filtered() -> Shell {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    filter(&harness).focus();
    filter(&harness).type_text("count");
    harness.run_steps(2);
    harness
}

/// Drag over the filter's text as the user does, for the event that lets go of it.
fn drag_over_the_filter(harness: &mut Shell) -> egui::Event {
    filter(harness).click();
    // Past a double click.
    harness.run_steps(40);
    let text = filter(harness).rect();
    harness.drag_at(text.center());
    harness.hover_at(text.left_center());
    harness.step();
    egui::Event::PointerButton {
        pos: text.left_center(),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn what_the_user_selects_is_left_for_their_middle_click_also_with_a_play_paused_or_over() {
    fn selected_by_the_user(harness: &mut Shell) -> Vec<String> {
        let let_go = drag_over_the_filter(harness);
        harness.event(let_go);
        left_to_paste(harness, |_| true)
    }
    let mut harness = filtered();
    assert_eq!(selected_by_the_user(&mut harness), ["count"]);
    pause_after_a_step(&mut harness);
    assert_eq!(selected_by_the_user(&mut harness), ["count"], "paused");
    harness.state().state.plays.resume();
    until_over(&mut harness);
    assert_eq!(selected_by_the_user(&mut harness), ["count"], "over");
}

#[test]
fn what_the_user_is_selecting_as_they_stop_a_paused_play_is_left_too() {
    for already_over in [false, true] {
        let mut harness = filtered();
        pause_after_a_step(&mut harness);
        let let_go = drag_over_the_filter(&mut harness);
        // Not `key_down`, which gets a frame of its own:
        // the first time round, letting go has to share this one.
        harness.input_mut().events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        if already_over {
            harness.step();
            // Not `until`, which would draw the frame after the run.
            let asked = std::time::Instant::now();
            while harness.state().state.plays.running() {
                assert!(asked.elapsed().as_secs() < 30, "the play never ended");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        harness.event(let_go);
        let left = left_to_paste(&mut harness, |_| true);
        assert_eq!(left, ["count"], "already over: {already_over}");
    }
}

fn counts_under_a_window(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("cover", true);
    p.click("Count")
}

#[test]
fn a_click_on_the_live_canvas_at_a_widget_under_a_window_fails_naming_it() {
    let mut harness = shell(vec![entry("counts_under_a_window", counts_under_a_window)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_under_a_window");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let reason = finished.failures.first().map(play::PlayError::reason);
    assert_eq!(
        reason,
        Some("`Count` is under a window, `Over`, where the pointer aims; move or close it first")
    );
    assert!(
        harness.query_by_label("0 clicked").is_some(),
        "no click landed"
    );
}

/// Is refused a knob value, sets it right, then draws frames until stopped.
fn corrects_a_refused_knob_then_idles(p: &mut Play<'_>) -> PlayResult {
    p.set_knob("night", "yes");
    let _ = p.press("A");
    p.set_knob("night", false);
    loop {
        p.idle(1)?;
    }
}

#[test]
fn a_stop_after_a_knob_was_set_right_is_blamed_on_no_set_knob() {
    let mut harness = shell(vec![entry(
        "corrects_a_refused_knob_then_idles",
        corrects_a_refused_knob_then_idles,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "corrects_a_refused_knob_then_idles");
    until(&mut harness, |harness| {
        let log = harness.state().state.plays.log();
        log.first().is_some_and(|press| press.outcome.is_some())
    });
    harness.run_steps(10);
    harness.state().state.plays.stop();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("stopped");
    assert_eq!(failure.reason(), "the play was stopped");
    let blamed = failure
        .at()
        .filter(|at| at.file.ends_with("live_tests.rs"))
        .and_then(|at| {
            include_str!("live_tests.rs")
                .lines()
                .nth(at.line as usize - 1)
        });
    assert_eq!(
        blamed.map(str::trim),
        Some("p.idle(1)?;"),
        "the frame it was stopped on, not a set_knob set right since"
    );
}

#[test]
fn the_canvas_stays_put_as_a_play_starts_pauses_and_ends() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    let idle = harness.get_by_label("Count").rect();
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    assert_eq!(
        harness.get_by_label("Count").rect(),
        idle,
        "a play starting moves nothing"
    );
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    assert_eq!(
        harness.get_by_label("Count").rect(),
        idle,
        "a click aimed before the pause lands where it was aimed"
    );
    harness.state().state.plays.resume();
    until_over(&mut harness);
    harness.run_steps(2);
    assert_eq!(
        harness.get_by_label("Count").rect(),
        idle,
        "nor does one ending"
    );
}

#[test]
fn the_running_play_is_marked_in_the_list_in_place_of_its_run_button() {
    let mut harness = shell(vec![
        entry("counts_in_three_steps", counts_in_three_steps),
        entry("counts_once", counts_once),
    ]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.get_by_label("Counts once").click();
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Running Counts in three steps")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("Run Counts in three steps")
            .is_none()
    );
    assert!(
        harness.query_by_label("Run Counts once").is_some(),
        "the one picked still runs on its button"
    );
    harness.state().state.plays.resume();
    until_over(&mut harness);
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label("Running Counts in three steps")
            .is_none()
    );
    assert!(
        harness
            .query_by_label("Run Counts in three steps")
            .is_some()
    );
}

#[test]
fn a_play_shows_the_canvas_even_from_the_source_view() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    harness.state_mut().state.show_source = true;
    harness.state_mut().state.plays.run(KEY, "counts_once");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn a_play_run_again_starts_the_scene_afresh() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    for _ in 0..2 {
        harness.state_mut().state.plays.run(KEY, "counts_once");
        harness.step();
        until_over(&mut harness);
        let finished = harness.state().state.plays.finished().expect("over");
        assert!(
            finished.failures.is_empty(),
            "the count starts at 0 each run: {:?}",
            finished.failures.first().map(play::PlayError::reason)
        );
    }
}

#[test]
fn a_knob_a_play_sets_holds_on_the_live_canvas_while_it_runs() {
    let mut harness = shell(vec![entry("turns_night_on", turns_night_on)]);
    harness.state_mut().state.plays.run(KEY, "turns_night_on");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "the scene saw the knob: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn new_scene_code_runs_the_last_play_again() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let elsewhere = "m::elsewhere";
    harness.state_mut().state.plays.reset(elsewhere);
    harness.step();
    let elsewheres = harness.state().state.plays.generation(elsewhere);
    assert_ne!(elsewheres, 0, "a reset counts");
    harness.state_mut().state.plays.run(KEY, "counts_once");
    harness.step();
    until_over(&mut harness);
    let generation = harness.state().state.plays.generation(KEY);
    let source = &mut harness.state_mut().source;
    source.1 = source.1.next();
    harness.step();
    until(&mut harness, |harness| {
        harness.state().state.plays.generation(KEY) > generation
    });
    assert_eq!(
        harness.state().state.plays.generation(elsewhere),
        elsewheres,
        "another scene's widgets keep their memory"
    );
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "it ran again, from the new code"
    );
}

fn checks_the_canvas(p: &mut Play<'_>) -> PlayResult {
    p.expect(crate::play::Canvas).to_match_screenshot("canvas")
}

#[test]
fn a_screenshot_check_is_judged_headless_and_shows_its_reference() {
    let scratch = tempfile::tempdir().expect("a directory");
    let dir = camino::Utf8Path::from_path(scratch.path()).expect("UTF-8");
    let file = dir.join("plays.rs");
    std::fs::write(&file, "").expect("the play's file");
    let reference = dir.join("__snapshots__/checks_the_canvas/canvas.wgpu.png");
    std::fs::create_dir_all(reference.parent().expect("a directory")).expect("made");
    image::RgbaImage::new(4, 4)
        .save(&reference)
        .expect("a reference");
    let mut play = entry("checks_the_canvas", checks_the_canvas);
    play.file = file.to_string().leak();

    let mut harness = shell(vec![play]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "checks_the_canvas");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "a live run judges nothing: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
    let log = harness.state().state.plays.log();
    let check = log.last().expect("the check");
    assert_eq!(check.outcome, Some(play::log::Outcome::Skipped));
    let play::log::What::Check(asked) = &check.what else {
        panic!("a check: {check:?}");
    };
    let kept = asked.kept.as_ref().expect("what it keeps");
    assert_eq!(
        kept.attachments
            .first()
            .map(|attachment| attachment.path.clone()),
        Some(reference),
        "its committed reference"
    );
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("judged headless").is_some());
}

#[test]
fn the_reader_sets_proses_type_in_the_title_bar_and_goes_back_to_the_catalogs() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    // The slider's steps, a key each, larger to the right.
    let step = |harness: &mut Shell, from: &str, key: egui::Key| {
        harness.get_by_label(from).focus();
        harness.run_steps(2);
        harness.key_press(key);
        harness.run_steps(2);
    };
    assert!(
        harness.query_by_label("The catalog's prose size").is_none(),
        "no way back from the catalog's own"
    );
    step(&mut harness, "Prose size 100%", egui::Key::ArrowRight);
    harness.get_by_label("Prose size 110%");
    assert_eq!(harness.state().prose_choice, Some(1.1));
    assert_eq!(
        crate::prose::scale_set(&harness.ctx),
        Some(1.1),
        "and prose is told of it"
    );

    harness.get_by_label("The catalog's prose size").click();
    harness.run_steps(2);
    harness.get_by_label("Prose size 100%");
    assert_eq!(
        harness.state().prose_choice,
        None,
        "a click on the size is the catalog's own again, not a choice of 100%"
    );

    step(&mut harness, "Prose size 100%", egui::Key::ArrowLeft);
    harness.get_by_label("Prose size 90%");
    assert_eq!(crate::prose::scale_set(&harness.ctx), Some(0.9));

    step(&mut harness, "Prose size 90%", egui::Key::ArrowRight);
    assert_eq!(
        harness.state().prose_choice,
        None,
        "a step back onto the catalog's own is no choice of the reader's"
    );
}

#[test]
fn the_windows_least_size_is_set_again_when_the_zoom_moves() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let asked = |harness: &Shell| {
        let root = &harness.output().viewport_output[&egui::ViewportId::ROOT];
        let least = egui::ViewportCommand::MinInnerSize(window::MIN_SIZE);
        root.commands.contains(&least)
    };
    harness.step();
    assert!(
        !asked(&harness),
        "nothing to set again at the zoom it opened at"
    );
    harness.ctx.set_zoom_factor(1.5);
    harness.step();
    harness.step();
    assert!(
        harness.state().least_at_zoom > 1.4,
        "the least size was set for the new zoom"
    );
    harness.step();
    assert!(!asked(&harness), "and once, not on every frame after");
}

#[test]
fn a_slowed_play_draws_its_own_frames_over_more_of_the_windows_clock_and_clicks_as_it_did() {
    // The play's own frames, how much of the window's clock each frame it drew took, its rests
    // between gestures' included, and how long the window's frames are. Measured frame by frame
    // rather than over the run, whose clock the panel's own animation runs on between them.
    let run_at = |slow: u32| {
        let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
        harness.state().state.plays.slow(slow);
        harness
            .state_mut()
            .state
            .plays
            .run(KEY, "counts_in_three_steps");
        until_over(&mut harness);
        let finished = harness.state().state.plays.finished().expect("over");
        assert!(
            finished.failures.is_empty(),
            "every click still a click at a pace of {slow}: {:?}",
            finished.failures.first().map(play::PlayError::reason)
        );
        (finished.frames, harness.state().state.plays.spans())
    };
    // Unslowed, it rests nowhere: the frames it draws are its own and the one it starts on.
    let (own, unslowed) = run_at(1);
    // At full speed each frame takes one of the window's, with no idle one after it.
    assert!(
        unslowed
            .iter()
            .all(|span| span.is_some_and(|span| span.idle == 0)),
        "each frame at full speed paced and over in one of the window's: {unslowed:?}"
    );
    let play_frame = f64::from(crate::play::PLAY_FRAME_SECONDS);
    // As the harness steps the clock, by the same f32.
    let window_frame = f64::from(1.0 / SHELL_HZ);
    for slow in [2, 4, 8] {
        let (slowed_own, spans) = run_at(slow);
        assert_eq!(slowed_own, own, "the play draws the frames it always did");
        // Its rests on top of what it draws unslowed, six frames before each of its three clicks
        // and after each of its three steps; each frame paced.
        const RESTED: usize = 6 * (3 + 3);
        let paced: Vec<crate::live::Span> = spans.iter().copied().flatten().collect();
        assert!(
            paced.len() == spans.len() && spans.len() == unslowed.len() + RESTED,
            "the play rests {RESTED} frames, and paces each frame it draws: {} of {} paced, \
             against {} drawn unslowed",
            paced.len(),
            spans.len(),
            unslowed.len()
        );
        // Each frame its span, to the window's frame that starts nearest its end: the fewest of
        // the window's frames that come within half of one of it, the last of them drawn a frame
        // before the end. A frame the panel asks for in a span covers it as well as an idle one:
        // it can carry the clock past that, never short of it, and leaves fewer idle frames to
        // draw, never more. So under any load, no span is shorter and none has more idle frames.
        let span = f64::from(slow) * play_frame;
        let frames = (span / window_frame - 0.5).ceil();
        let least = frames * window_frame;
        let shortest = paced
            .iter()
            .map(|span| span.to_last)
            .fold(f64::INFINITY, f64::min);
        assert!(
            shortest + window_frame >= least,
            "each of the {} frames the play drew {slow} of a 60th of a second: \
             the shortest took {:.4} s against at least {least:.4} s",
            paced.len(),
            shortest + window_frame
        );
        let most_idle = paced.iter().map(|span| span.idle).max().unwrap_or_default();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few frames"
        )]
        let idle_at_most = frames as u64 - 1;
        assert!(
            most_idle <= idle_at_most,
            "no frame the play drew {slow} of a 60th of a second paced past it: \
             {most_idle} idle frames in a span against at most {idle_at_most}"
        );
    }
}

fn saves(p: &mut Play<'_>) -> PlayResult {
    p.click("Save")?;
    p.expect("Saved").to_exist()
}

/// The idle frames a play's frame takes on a faster display, end to end. Frames the panel asks
/// for land between the play's whenever its thread is late, and pad them; how many of the
/// window's a play's frame takes is held exactly by
/// `live::tests::a_plays_frame_takes_a_60th_of_a_second_of_any_display`.
#[test]
fn a_wait_is_a_second_of_the_scenes_clock_on_a_display_of_any_rate() {
    for hz in [60.0, 120.0] {
        let mut harness = shell_at(
            vec![entry("saves", saves)],
            crate::test_support::saves_after::<900>,
            hz,
        );
        harness.state_mut().state.plays.run(KEY, "saves");
        until_over(&mut harness);
        let finished = harness.state().state.plays.finished().expect("over");
        assert!(
            finished.failures.is_empty(),
            "a save 0.9 s off lands within the wait at {hz} Hz: {:?}",
            finished.failures.first().map(play::PlayError::reason)
        );
    }
}

#[test]
fn a_plays_pointer_is_drawn_on_the_window_while_it_has_one_and_not_after() {
    // The pictures the last frame painted over the button the play clicks:
    // the button has none of its own, so each is the play's cursor.
    let pointers = |harness: &Shell| {
        let by = harness.get_by_label("Count").rect();
        let painted = harness.output().shapes.iter();
        painted
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Mesh(picture)
                    if picture.texture_id != egui::TextureId::default()
                        && by.intersects(picture.calc_bounds()))
            })
            .count()
    };
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    assert_eq!(pointers(&harness), 0, "no play, no pointer of one");
    harness.state().state.plays.slow(4);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.step();
    assert_eq!(
        pointers(&harness),
        1,
        "the play's, on the button it clicked"
    );
    until_over(&mut harness);
    harness.run_steps(3);
    assert_eq!(pointers(&harness), 0, "and none once the play is over");
}

#[test]
fn the_reader_picks_a_plays_pace_in_the_interactions_header() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    assert_eq!(harness.state().state.plays.slowed(), 1);
    // The slider's steps, a key each, slower to the left.
    harness.get_by_label("Play speed 1×").focus();
    harness.run_steps(2);
    for (key, slowed, says) in [
        (egui::Key::ArrowLeft, 2, "Play speed 1/2"),
        (egui::Key::ArrowLeft, 4, "Play speed 1/4"),
        (egui::Key::ArrowRight, 2, "Play speed 1/2"),
    ] {
        harness.key_press(key);
        harness.run_steps(2);
        assert_eq!(harness.state().state.plays.slowed(), slowed);
        harness.get_by_label(says);
    }

    // Back to full speed: by the speed it reads, or a double click on the slider.
    harness.get_by_label("Full play speed").click();
    harness.run_steps(2);
    assert_eq!(harness.state().state.plays.slowed(), 1);
    assert!(
        harness.query_by_label("Full play speed").is_none(),
        "no way back from full speed"
    );
    harness.state().state.plays.slow(8);
    // A second on, or egui counts the click above with these two as a triple.
    harness.run_steps(60);
    let slider = harness.get_by_label("Play speed 1/8").rect().center();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: slider,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
    }
    harness.run_steps(2);
    assert_eq!(harness.state().state.plays.slowed(), 1);
}

#[test]
fn a_click_on_a_step_stands_the_play_paused_at_that_steps_end() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    let stands_at = |harness: &mut Shell, step: &str, done: usize| {
        harness.get_by_label(step).click();
        until(harness, |harness| {
            harness.state().state.plays.paused() && steps_done(harness) == done
        });
        harness.run_steps(2);
        harness.get_by_label(format!("{done} clicked").as_str());
    };
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until_over(&mut harness);
    harness.run_steps(2);

    // Slowed, to tell a replay by: it paces none of its frames, each drawn as fast as the window
    // goes, and rests nowhere, drawing only its own and the one it starts on. Told by the play's
    // frames rather than the window's, which the panel's own animation pads by however long the
    // play takes.
    harness.state().state.plays.slow(8);
    stands_at(&mut harness, "count to 2", 2);
    let spans = harness.state().state.plays.spans();
    let paced = spans.iter().flatten().count();
    let log = harness.state().state.plays.log();
    let second = log.iter().find(
        |entry| matches!(&entry.what, play::log::What::Step { label, .. } if label == "count to 2"),
    );
    let own = second.expect("the step it stands at").frames.end as usize;
    assert!(
        paced == 0 && spans.len() == own + 1,
        "from the start again as fast as the window draws, unpaced and unrested: \
         {paced} of its {} frames paced, for {own} of its own",
        spans.len()
    );
    harness.state().state.plays.slow(1);

    stands_at(&mut harness, "count to 3", 3);
    assert!(
        harness.state().state.plays.running(),
        "onward from where it stood, and paused at the last step's end before it is over"
    );
    stands_at(&mut harness, "count to 1", 1);
    harness.get_by_label("count to 3");
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn a_plays_run_button_shows_only_on_the_row_under_the_pointer_or_with_the_focus() {
    let mut harness = shell(vec![
        entry("counts_once", counts_once),
        entry("counts_to_nine", counts_to_nine),
    ]);
    let green = egui::Color32::from_rgb(46, 140, 64);
    // The run buttons the last frame drew, by their own green.
    let drawn = |harness: &Shell| {
        let painted = harness.output().shapes.iter();
        painted
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(rect)
                    if rect.fill == green || rect.fill == crate::theme::lit(green))
            })
            .count()
    };
    assert_eq!(drawn(&harness), 0, "none with the pointer elsewhere");
    let (first, second) = (
        harness.get_by_label("Counts once").rect(),
        harness.get_by_label("Counts to nine").rect(),
    );
    assert_eq!(
        second.top(),
        first.bottom(),
        "a row starts where the last ends, not where its button does"
    );
    // Its last cell is as tall as the header.
    let header = harness.get_by_label("Pop out").rect();
    assert_eq!(
        first.top(),
        header.bottom() + crate::theme::line::DIVIDER_WIDTH,
        "and the first right under the header's gutter, no strip of the panel's ground between"
    );
    assert_eq!(
        header.width(),
        header.height(),
        "that cell square, as a row's run button is"
    );

    harness.get_by_label("Counts to nine").hover();
    harness.run_steps(2);
    assert_eq!(drawn(&harness), 1, "its own, the row hovered");
    harness.get_by_label("Run Counts to nine").hover();
    harness.run_steps(2);
    assert_eq!(drawn(&harness), 1, "and still there with the pointer on it");

    harness.hover_at(egui::pos2(500.0, 200.0));
    harness.get_by_label("Counts once").focus();
    harness.run_steps(2);
    assert_eq!(drawn(&harness), 1, "the focused row's");
    harness.get_by_label("Run Counts once").focus();
    harness.run_steps(2);
    assert_eq!(drawn(&harness), 1, "and there to be tabbed to");
}

#[test]
fn a_plays_row_and_its_end_cell_share_their_edges_at_any_display_scale() {
    let mut harness = shell(vec![
        entry("counts_once", counts_once),
        entry("counts_in_three_steps", counts_in_three_steps),
    ]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    for scale in [1.0, 1.25, 1.5, 1.75] {
        harness.ctx.set_zoom_factor(scale);
        harness.run_steps(4);
        let row = harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Counts in three steps")
            .rect();
        let marker = harness.get_by_label("Running Counts in three steps").rect();
        let image = harness.render().expect("a render");
        let px = |v: f32| (v * scale) as u32;
        // A column of the row's own fill, and one of the running marker's, either side of where they meet,
        // read around the row's top and bottom edges: its middle holds its text and the marker's icon.
        let (fill, cell) = (px(marker.left()) - 2, px(marker.left()) + 2);
        let picked = crate::theme::state::SELECTED.to_array();
        let running = crate::theme::accent::PLAYING.to_array();
        let (top, bottom) = (px(row.top()), px(row.bottom()));
        for y in (top - 3..top + 3).chain(bottom - 3..bottom + 3) {
            let row_has = image.get_pixel(fill, y).0 == picked;
            let cell_has = image.get_pixel(cell, y).0 == running;
            assert_eq!(
                row_has, cell_has,
                "at {scale}×, pixel row {y}: the row's fill and its end cell \
                 start and end on the same pixel rows"
            );
        }
    }
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn the_running_marker_bounces_its_dots_while_the_play_goes_and_rests_them_paused() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    // How high each of the marker's dots stands this frame, left to right.
    let dots = |harness: &Shell| {
        let marker = harness.get_by_label("Running Counts in three steps").rect();
        let mut dots: Vec<(f32, f32)> = harness
            .output()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(dot) if marker.contains(dot.center) => {
                    Some((dot.center.x, dot.center.y))
                }
                _ => None,
            })
            .collect();
        dots.sort_by(|one, other| one.0.total_cmp(&other.0));
        dots.into_iter().map(|(_, y)| y).collect::<Vec<_>>()
    };
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.has_window()
    });

    let mut seen = Vec::new();
    for _ in 0..30 {
        harness.step();
        seen.push(dots(&harness));
    }
    assert!(
        seen.iter().all(|frame| frame.len() == 3),
        "three dots: {seen:?}"
    );
    for at in 0..3 {
        let heights: std::collections::BTreeSet<_> =
            seen.iter().map(|frame| frame[at].to_bits()).collect();
        assert!(
            heights.len() > 2,
            "dot {at} hops as the play goes: {seen:?}"
        );
    }
    assert!(
        seen.iter().any(|frame| frame[0] != frame[2]),
        "and not all together: {seen:?}"
    );

    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(3);
    let rested = dots(&harness);
    assert!(
        rested.iter().all(|y| *y == rested[0]),
        "paused, they sit level: {rested:?}"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

/// The shell with most of its chrome showing, for a look at it rather than a check:
/// at rest with the Actions panel open, then a play paused on the canvas
/// after replaying to its second step, its plays listed under it.
/// `SHOWCASE_SCALE` sets the pixels to a point, 1 when unset: the same window, sharper.
#[test]
#[ignore = "a render to look at, not a check: `just dev::showcase`"]
fn showcase_the_shell_mid_play() {
    let scale: f32 = std::env::var("SHOWCASE_SCALE")
        .map(|scale| scale.parse().expect("SHOWCASE_SCALE is a number"))
        .unwrap_or(1.0);
    let mut harness = showcase_at(
        vec![
            entry("counts_once", counts_once),
            entry("counts_in_three_steps", counts_in_three_steps),
            entry("counts_to_nine", counts_to_nine),
        ],
        badge,
        scale,
    );
    let evidence = camino::Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".tmp/evidence");
    std::fs::create_dir_all(&evidence).expect("the evidence directory");
    harness.state_mut().state.show_actions = true;
    harness.run_steps(3);
    let idle = evidence.join(format!("showcase-idle@{scale}x.png"));
    harness
        .render()
        .expect("a render")
        .save(&idle)
        .expect("saved");
    println!("{idle}");
    harness.state_mut().state.show_actions = false;
    harness.run_steps(2);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until_over(&mut harness);
    harness.run_steps(2);
    harness.get_by_label("count to 2").click();
    until(&mut harness, |harness| {
        harness.state().state.plays.paused() && steps_done(harness) == 2
    });
    harness.run_steps(3);
    let path = evidence.join(format!("showcase@{scale}x.png"));
    harness
        .render()
        .expect("a render")
        .save(&path)
        .expect("saved");
    println!("{path}");
    harness.get_by_label("count to 1").hover();
    harness.run_steps(3);
    let hover = evidence.join(format!("showcase-hover@{scale}x.png"));
    harness
        .render()
        .expect("a render")
        .save(&hover)
        .expect("saved");
    println!("{hover}");
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn pop_out_held_back_while_a_play_runs_neither_lights_nor_shows_the_pointer() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    let cell = harness.get_by_label("Pop out").rect();
    harness.hover_at(cell.center());
    harness.run_steps(2);
    assert_ne!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
        "nothing to click while it is held back"
    );
    let lit = harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.fill == crate::theme::state::HOVER && rect.rect == cell)
    });
    assert!(!lit, "nor a hover fill on it");
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn a_run_cell_takes_a_click_at_its_edge_in_a_list_too_long_to_show() {
    const NAMES: [&str; 12] = [
        "play_01", "play_02", "play_03", "play_04", "play_05", "play_06", "play_07", "play_08",
        "play_09", "play_10", "play_11", "play_12",
    ];
    let mut harness = shell(
        NAMES
            .into_iter()
            .map(|name| entry(name, counts_in_three_steps))
            .collect(),
    );
    harness.state().state.plays.slow(8);
    let cell = harness.get_by_label("Run Play 01").rect();
    let edge = cell.right_center() - egui::vec2(1.0, 0.0);
    harness.hover_at(edge);
    harness.run_steps(2);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: edge,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(2);
    assert!(
        harness.state().state.plays.running(),
        "the click ran the play, not the list's scroll bar"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

/// Replay a finished run to its first step, then Step: parked, the scene, the step's log entry
/// and the count of steps done all already say the second step ran, at `pace`.
fn a_step_parks_with_its_step_logged_over_at(pace: u32) {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state().state.plays.slow(pace);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until_over(&mut harness);
    harness.run_steps(2);
    harness.get_by_label("count to 1").click();
    until(&mut harness, |harness| {
        harness.state().state.plays.paused() && steps_done(harness) == 1
    });
    assert!(
        harness.query_by_label("1 clicked").is_some(),
        "replayed to the step clicked"
    );

    harness.state().state.plays.step();
    until(&mut harness, |harness| {
        harness.state().state.plays.paused() && harness.query_by_label("2 clicked").is_some()
    });
    let plays = &harness.state().state.plays;
    let log = plays.log();
    let second = log
        .iter()
        .find(|entry| entry.step_path() == Some("count to 2"))
        .expect("the second step logged");
    assert_eq!(
        second.outcome,
        Some(play::log::Outcome::Passed),
        "at {pace}×: parked after the step, not in its middle"
    );
    assert!(
        !second.frames.is_empty(),
        "at {pace}×: the step's frames counted"
    );
    let playing = plays.playing().expect("still running, parked");
    assert_eq!(
        playing.done, 2,
        "at {pace}×: the count of steps done moved on"
    );
    assert_eq!(playing.step, None, "at {pace}×: no step still going");
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn a_step_at_full_speed_parks_with_its_step_logged_over() {
    a_step_parks_with_its_step_logged_over_at(1);
}

#[test]
fn a_step_slowed_parks_with_its_step_logged_over() {
    a_step_parks_with_its_step_logged_over_at(8);
}

#[test]
fn a_banner_cell_under_the_pointer_brightens_the_accent_rather_than_greying_it() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    // The banner's, over the canvas, above the run's own in its pane.
    let resume = harness
        .query_all_by_label("Resume")
        .map(|node| node.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("Resume in the banner");
    harness.hover_at(resume.center());
    harness.run_steps(2);
    let overlay = harness.output().shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.fill == crate::theme::state::HOVER_OVERLAY && rect.rect == resume)
    });
    assert!(
        overlay,
        "the accent under it lightened, not a grey laid on it"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn the_interactions_sections_own_controls_show_the_pointer() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let row = harness.get_by_label("Counts once").rect();
    for (what, at) in [
        (
            "the speed slider",
            harness.get_by_label("Play speed 1×").rect().center(),
        ),
        ("a play's row", row.left_center() + egui::vec2(10.0, 0.0)),
        (
            "its run button",
            harness.get_by_label("Run Counts once").rect().center(),
        ),
    ] {
        harness.hover_at(at);
        harness.run_steps(2);
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "{what}"
        );
    }
}

/// What [`gone_while_pressed`] saw: the viewport commands sent
/// while the button was down, and how many releases egui took
/// as the pointer came back.
struct Gone {
    sent: Vec<egui::ViewportCommand>,
    releases: usize,
}

/// The pointer presses at `from`, moves to `to`, and is gone
/// with no release, as when a compositor that took over a move
/// or a resize keeps the release.
///
/// It comes back at `back`.
fn gone_while_pressed(
    harness: &mut Shell,
    from: egui::Pos2,
    to: egui::Pos2,
    back: egui::Pos2,
) -> Gone {
    let mut sent = Vec::new();
    let mut keep_sent = |harness: &Shell| {
        for output in harness.output().viewport_output.values() {
            sent.extend(output.commands.iter().cloned());
        }
    };
    harness.hover_at(from);
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    keep_sent(harness);
    harness.event(egui::Event::PointerMoved(to));
    harness.step();
    keep_sent(harness);
    harness.event(egui::Event::PointerGone);
    harness.run_steps(2);
    harness.event(egui::Event::PointerMoved(back));
    harness.step();
    let releases = harness.ctx.input(|input| {
        input
            .raw
            .events
            .iter()
            .filter(|event| matches!(event, egui::Event::PointerButton { pressed: false, .. }))
            .count()
    });
    harness.step();
    Gone { sent, releases }
}

#[test]
fn a_window_moved_by_its_title_answers_the_pointer_again_without_a_click() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let title = harness.get_by_label("Window title bar").rect().center();
    let button = harness.get_by_label("Run Counts once").rect().center();
    let to = title + egui::vec2(40.0, 0.0);
    let gone = gone_while_pressed(&mut harness, title, to, button);
    assert!(
        gone.sent.contains(&egui::ViewportCommand::StartDrag),
        "{:?}",
        gone.sent
    );
    assert_eq!(gone.releases, 1, "the release the compositor kept, made up");
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
}

#[test]
fn a_window_resized_by_its_edge_answers_the_pointer_again_without_a_click() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let window = harness.ctx.viewport_rect();
    let edge = egui::pos2(window.right() - 2.0, window.center().y);
    let button = harness.get_by_label("Run Counts once").rect().center();
    let gone = gone_while_pressed(&mut harness, edge, edge, button);
    let resize = egui::ViewportCommand::BeginResize(egui::ResizeDirection::East);
    assert!(gone.sent.contains(&resize), "{:?}", gone.sent);
    assert_eq!(gone.releases, 1, "the release the compositor kept, made up");
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
}

#[test]
fn a_button_held_out_of_the_window_and_back_is_still_held() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let slider = harness.get_by_label("Play speed 1×").rect().center();
    let gone = gone_while_pressed(&mut harness, slider, slider, slider);
    assert_eq!(gone.releases, 0);
    assert!(
        harness.ctx.input(|input| input.pointer.primary_down()),
        "neither a move nor a resize was handed over, so no release is made up"
    );
}

#[test]
fn a_play_runs_at_the_catalogs_scale_whatever_the_reader_chose() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state_mut().prose_choice = Some(1.3);
    harness.run_steps(2);
    assert_eq!(crate::prose::scale_set(&harness.ctx), Some(1.3));

    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.step();
    assert_eq!(
        crate::prose::scale_set(&harness.ctx),
        Some(1.0),
        "as its test lays it out"
    );
    until_over(&mut harness);
    harness.run_steps(2);
    assert_eq!(
        crate::prose::scale_set(&harness.ctx),
        Some(1.3),
        "and the reader's again once it is over"
    );
}

#[test]
fn only_a_reader_who_chose_has_a_choice_kept_and_only_where_it_is_remembered() {
    #[derive(Default)]
    struct Store(std::collections::HashMap<String, String>);

    impl eframe::Storage for Store {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }

        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }

        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }

        fn flush(&mut self) {}
    }

    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let mut store = Store::default();
    let saved = |gallery: &mut Gallery<_>, store: &mut Store| {
        eframe::App::save(gallery, store);
        store.0.len()
    };
    let gallery = harness.state_mut();
    gallery.remembers = true;
    assert_eq!(
        saved(gallery, &mut store),
        0,
        "nothing chosen, nothing kept"
    );
    gallery.prose_choice = Some(1.2);
    assert_eq!(saved(gallery, &mut store), 1);
    gallery.prose_choice = None;
    assert_eq!(
        saved(gallery, &mut store),
        0,
        "back to the catalog's, kept no more"
    );
    gallery.prose_choice = Some(1.2);
    assert_eq!(saved(gallery, &mut store), 1);
    let kept = store.0.clone();
    gallery.remembers = false;
    for choice in [None, Some(1.4)] {
        gallery.prose_choice = choice;
        saved(gallery, &mut store);
        assert_eq!(
            store.0, kept,
            "a run that is measured leaves what was kept as it found it"
        );
    }
}

#[test]
fn the_section_pops_out_into_a_window_of_its_own_and_comes_back() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let docked = harness.get_by_label("Pop out").rect().top();
    harness.get_by_label("Pop out").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("in a window of its own").is_some());
    assert!(
        harness.query_by_label("Counts once").is_some(),
        "the plays are listed in the window"
    );
    // The window's own; the bar under the canvas lies beneath the window here.
    harness
        .query_all_by_label("Bring back")
        .last()
        .expect("a way back")
        .click();
    harness.run_steps(2);
    assert!(harness.query_by_label("in a window of its own").is_none());
    assert!(harness.query_by_label("Counts once").is_some());
    assert_eq!(
        harness.get_by_label("Pop out").rect().top(),
        docked,
        "back at the height it left at, not its stand-in's one bar"
    );
}

#[test]
fn a_play_named_longer_than_the_list_is_wide_wraps_in_a_taller_row() {
    const LONG: &str = "counts_once_in_a_play_named_at_far_greater_length_than_the_list_is_wide";
    let mut harness = shell(vec![
        entry("counts_once", counts_once),
        entry(LONG, counts_once),
    ]);
    harness.run_steps(2);
    let short = harness.get_by_label("Counts once").rect();
    let long = harness.get_by_label(&crate::play_title(LONG)).rect();
    assert!(
        long.height() > short.height(),
        "every line of its name: {long:?} against {short:?}"
    );
    let ink = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("Counts once in") => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .next()
        .expect("the long name painted");
    assert!(
        long.contains_rect(ink),
        "inside its row: {ink:?} in {long:?}"
    );
}

#[test]
fn the_list_of_plays_widens_by_its_edge() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    let row = harness.get_by_label("Counts once").rect();
    let edge = egui::pos2(row.right() + 1.0, row.center().y);
    let to = edge + egui::vec2(80.0, 0.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness.hover_at(edge);
    harness.step();
    harness.event(button(edge, true));
    harness.step();
    harness.event(egui::Event::PointerMoved(to));
    harness.step();
    harness.event(button(to, false));
    harness.run_steps(2);
    let widened = harness.get_by_label("Counts once").rect();
    assert!(
        widened.width() > row.width() + 40.0,
        "{} after a drag of 80 from {}",
        widened.width(),
        row.width()
    );
}

#[test]
fn a_scene_with_plays_shows_them_under_its_canvas_unasked_and_runs_one_on_its_button() {
    let mut harness = shell(vec![
        entry("counts_once", counts_once),
        entry("counts_to_nine", counts_to_nine),
    ]);
    assert!(
        harness.query_by_label_contains("Interactions · ").is_some(),
        "the section says what it is"
    );
    assert!(harness.query_by_label_contains("Pick a play").is_some());
    harness.get_by_label("Counts to nine").click();
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Not run yet").is_some(),
        "picking a play only shows it"
    );
    assert!(!harness.state().state.plays.running());
    assert!(harness.query_by_label("0 clicked").is_some());
    harness.get_by_label("Run Counts once").click();
    harness.step();
    until_over(&mut harness);
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Passed in").is_some());
    assert!(
        harness.query_by_label("1 clicked").is_some(),
        "on the canvas"
    );
    harness.get_by_label("Reset").click();
    harness.run_steps(2);
    assert!(
        harness.query_by_label("0 clicked").is_some(),
        "a reset scene starts over"
    );
    assert!(
        harness.query_by_label_contains("Pick a play").is_some(),
        "and the run is cleared"
    );
}

#[test]
fn a_scene_without_plays_has_no_interactions_section() {
    let mut harness = shell(Vec::new());
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Interactions · ").is_none());
}

#[test]
fn a_play_sees_only_its_canvas_not_the_window_around_it() {
    let mut harness = shell(vec![
        entry(
            "looks_for_the_shells_own_button",
            looks_for_the_shells_own_button,
        ),
        entry("counts_to_nine", counts_to_nine),
    ]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "looks_for_the_shells_own_button");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "the window's own button is no widget of the scene's: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
    harness.state_mut().state.plays.run(KEY, "counts_to_nine");
    harness.step();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let on_screen = finished.failures.first().expect("it failed").on_screen();
    assert!(on_screen.contains(&"Count".to_owned()), "{on_screen:?}");
    assert!(
        !on_screen
            .iter()
            .any(|label| label == "Scenes" || label == "Pop out"),
        "nothing of the window around the canvas: {on_screen:?}"
    );
}

#[test]
fn while_a_play_runs_the_canvas_takes_none_of_the_users_input_and_says_so() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label_contains("Paused Counts in three steps")
            .is_some(),
        "the header over the canvas says what is playing"
    );
    // Exact labels: the log quotes "n clicked" in its checks too.
    let count = |harness: &Shell| {
        (0..=3).find(|n| harness.query_by_label(&format!("{n} clicked")).is_some())
    };
    let shown = count(&harness).expect("the count");
    harness.get_by_label("Count").click();
    harness.run_steps(3);
    assert_eq!(
        count(&harness),
        Some(shown),
        "the user's click never reached the scene"
    );
    harness.state().state.plays.resume();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "the play counted on undisturbed: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn a_running_play_holds_the_canvas_header_parted_as_a_paused_one_does() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    assert!(!harness.state().state.plays.paused());
    harness.get_by_label_contains("Playing Counts in three steps");
    let rules = |harness: &Shell| {
        let separator = crate::theme::line::SEPARATOR_ON_FILL;
        harness
            .output()
            .shapes
            .iter()
            .filter(|clipped| matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == separator))
            .count()
    };
    assert_eq!(
        rules(&harness),
        2,
        "running: its state, its keys and its progress"
    );
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert_eq!(
        rules(&harness),
        2,
        "paused: its state, its buttons and its progress"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn escape_stops_a_running_play() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.key_press(egui::Key::Escape);
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("stopped short");
    assert!(failure.reason().contains("stopped"), "{}", failure.reason());
}

#[test]
fn a_plays_keys_reach_its_scene_and_not_the_shell() {
    let mut harness = shell(vec![entry(
        "presses_the_shells_own_shortcut",
        presses_the_shells_own_shortcut,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "presses_the_shells_own_shortcut");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "the scene took the key: {:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
    assert!(
        !harness.state().state.show_perf,
        "the shell's own shortcut never fired"
    );
}

#[test]
fn a_failing_play_says_why_and_marks_its_step() {
    let mut harness = shell(vec![entry("counts_to_nine", counts_to_nine)]);
    harness.state_mut().state.plays.run(KEY, "counts_to_nine");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("it failed");
    assert!(
        failure.reason().contains("9 clicked"),
        "{}",
        failure.reason()
    );
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Failed after").is_some());
    let log = harness.state().state.plays.log();
    assert!(
        log.iter()
            .any(|entry| entry.outcome == Some(play::log::Outcome::Failed)),
        "its check is marked failed: {log:?}"
    );
}

#[test]
fn every_soft_failure_is_listed_and_the_play_goes_on_past_it() {
    let mut harness = shell(vec![entry("looks_in_vain", looks_in_vain)]);
    harness.state_mut().state.plays.run(KEY, "looks_in_vain");
    until_over(&mut harness);
    harness.run_steps(2);
    assert!(
        harness.query_by_label("2 clicked").is_some(),
        "it counted on"
    );
    let log = harness.state().state.plays.log();
    let steps: Vec<_> = log
        .iter()
        .filter(|entry| entry.depth == 0)
        .map(|entry| (entry.step_path().expect("a step"), entry.outcome))
        .collect();
    let [passed, failed] = [play::log::Outcome::Passed, play::log::Outcome::Failed].map(Some);
    assert_eq!(
        steps,
        [("look", failed), ("count", failed), ("count on", passed)]
    );
    for said in [
        r#"expected "9 clicked" exists, got nothing matched"#,
        "in step look",
        r#"expected "8 clicked" exists, got nothing matched"#,
        "in step count",
    ] {
        assert!(harness.query_by_label(said).is_some(), "{said}");
    }
}

#[test]
fn a_stop_is_reported_after_the_soft_failures_before_it() {
    let mut harness = shell(vec![entry(
        "looks_in_vain_then_idles",
        looks_in_vain_then_idles,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "looks_in_vain_then_idles");
    until(&mut harness, |harness| {
        !harness.state().state.plays.log().is_empty()
    });
    harness.state().state.plays.stop();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let reasons: Vec<&str> = finished
        .failures
        .iter()
        .map(play::PlayError::reason)
        .collect();
    assert_eq!(
        reasons,
        [
            r#"expected "9 clicked" exists, got nothing matched"#,
            "the play was stopped"
        ]
    );
}

#[test]
fn a_play_stopped_mid_drag_lets_go_of_its_button() {
    let mut harness = shell(vec![entry(
        "drags_the_level_slowly",
        drags_the_level_slowly,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "drags_the_level_slowly");
    until(&mut harness, |harness| {
        harness.ctx.input(|input| input.pointer.any_down())
            || !harness.state().state.plays.running()
    });
    assert!(
        harness.state().state.plays.running(),
        "{:?}",
        harness
            .state()
            .state
            .plays
            .finished()
            .and_then(|run| run.failures.first())
            .map(play::PlayError::reason)
    );
    harness.state().state.plays.stop();
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
    harness.run_steps(2);
    assert!(
        !harness.ctx.input(|input| input.pointer.any_down()),
        "nothing drags on under the user's pointer"
    );
}

#[test]
fn a_knob_set_last_is_held_to_account_live_too() {
    let mut harness = shell(vec![entry(
        "sets_a_misspelt_knob_last",
        sets_a_misspelt_knob_last,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "sets_a_misspelt_knob_last");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("it failed");
    assert!(failure.reason().contains("nigth"), "{}", failure.reason());
}

#[test]
fn a_scene_asking_for_another_pass_on_every_one_still_plays() {
    let mut harness = shell(vec![entry(
        "counts_while_every_pass_asks_for_another",
        counts_while_every_pass_asks_for_another,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_while_every_pass_asks_for_another");
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn a_running_play_keeps_the_panels_around_the_canvas_where_they_are() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    let idle = harness.get_by_label("Count").rect();
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.get_by_label("Scenes").click();
    harness.get_by_label("Pop out").click();
    harness.run_steps(3);
    assert!(
        !harness.state().state.plays_apart,
        "the section stays docked"
    );
    assert_eq!(
        harness.get_by_label("Count").rect(),
        idle,
        "the sidebar stays open"
    );
    harness.state().state.plays.stop();
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_window_is_resized_by_its_edge_under_a_paused_play_and_not_under_one_going() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    // A press on the window's right edge, and whether it started a resize.
    let resizes = |harness: &mut Shell| {
        let edge = harness.ctx.viewport_rect().right_center() - egui::vec2(2.0, 0.0);
        harness.hover_at(edge);
        harness.step();
        harness.event(egui::Event::PointerButton {
            pos: edge,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        let root = &harness.output().viewport_output[&egui::ViewportId::ROOT];
        let began = root
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::BeginResize(_)));
        harness.event(egui::Event::PointerButton {
            pos: edge,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        began
    };
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.has_window()
    });
    assert!(
        !resizes(&mut harness),
        "the canvas holds still under a play"
    );

    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert!(
        resizes(&mut harness),
        "paused, the window is the reader's to size"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn a_plays_typing_never_lands_in_the_window_around_the_canvas() {
    let mut harness = shell(vec![entry("types_blind", types_blind)]);
    // The sidebar's, left of the scene's own.
    harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .min_by(|one, other| one.rect().left().total_cmp(&other.rect().left()))
        .expect("the sidebar's filter")
        .focus();
    harness.run_steps(2);
    assert!(
        harness.ctx.memory(|memory| memory.focused()).is_some(),
        "the filter has focus"
    );
    harness.state_mut().state.plays.run(KEY, "types_blind");
    until_over(&mut harness);
    harness.run_steps(2);
    assert_eq!(
        harness.state().state.filter,
        "",
        "the sidebar's filter is left alone"
    );
}

#[test]
fn new_scene_code_without_the_last_play_forgets_it() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    harness.state_mut().state.plays.run(KEY, "counts_once");
    until_over(&mut harness);
    let source = &mut harness.state_mut().source;
    source.0 = vec![entry("counts_to_nine", counts_to_nine)];
    source.1 = source.1.next();
    harness.run_steps(3);
    assert!(harness.state().state.plays.finished().is_none());
    assert!(!harness.state().state.plays.running());
    assert!(
        harness.query_by_label_contains("Pick a play").is_some(),
        "the panel no longer shows a run of a play that is gone"
    );
}

#[test]
fn escape_between_a_plays_press_and_its_release_leaves_nothing_pressed_and_clicks_nothing() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    harness.state_mut().state.plays.run(KEY, "counts_once");
    until(&mut harness, |harness| {
        harness.ctx.input(|input| input.pointer.any_down())
    });
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
    harness.run_steps(3);
    assert!(!harness.ctx.input(|input| input.pointer.any_down()));
    assert!(
        harness.query_by_label("0 clicked").is_some(),
        "a press cut short is no click"
    );
}

fn types_after_a_step(p: &mut Play<'_>) -> PlayResult {
    p.step("focus", |p| p.focus(crate::play::By::text_input()))?;
    p.step("type", |p| {
        p.type_text("abc")?;
        p.expect(crate::play::By::text_input()).to_have_value("abc")
    })
}

#[test]
fn resuming_with_a_click_gives_the_scene_its_focus_back() {
    let mut harness = shell(vec![entry("types_after_a_step", types_after_a_step)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "types_after_a_step");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    harness
        .query_all_by_label("Resume")
        .next()
        .expect("the header's Resume")
        .click();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn escape_while_parked_leaves_the_users_own_drag_alone() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    pause_after_a_step(&mut harness);
    harness.event(egui::Event::PointerButton {
        pos: egui::pos2(100.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert!(
        harness.ctx.input(|input| input.pointer.any_down()),
        "the user holds the sidebar"
    );
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
    harness.run_steps(2);
    assert!(
        harness.ctx.input(|input| input.pointer.any_down()),
        "and still does"
    );
}

#[test]
fn space_pauses_a_running_play_and_resumes_it() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| steps_done(harness) >= 1);
    assert!(
        harness
            .query_by_label_contains("Space pauses it, Esc stops it")
            .is_some(),
        "the section says which keys the play answers to"
    );
    harness.key_press(egui::Key::Space);
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label_contains("Paused Counts in three steps")
            .is_some()
    );
    harness.key_press(egui::Key::Space);
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn while_a_play_goes_on_the_users_pointer_reaches_nothing_in_the_window() {
    let mut harness = shell(vec![
        entry("drags_the_level_slowly", drags_the_level_slowly),
        entry("counts_once", counts_once),
    ]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "drags_the_level_slowly");
    until(&mut harness, |harness| {
        harness.ctx.input(|input| input.pointer.any_down())
    });
    harness.get_by_label("Counts once").click();
    harness.run_steps(3);
    assert!(
        harness.query_by_label("Not run yet").is_none(),
        "the click picked no play"
    );
    assert!(
        harness.ctx.input(|input| input.pointer.any_down()),
        "nor ended the play's drag"
    );
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
}

fn counts_then_only_checks(p: &mut Play<'_>) -> PlayResult {
    p.step("count", |p| p.click("Count"))?;
    p.step("check", |p| p.expect("1 clicked").to_exist())?;
    p.step("count again", |p| p.click("Count"))
}

#[test]
fn a_step_stops_at_the_next_steps_end_though_the_one_after_draws_no_frame() {
    let mut harness = shell(vec![entry(
        "counts_then_only_checks",
        counts_then_only_checks,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_then_only_checks");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert_eq!(steps_done(&harness), 1);
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    assert_eq!(
        steps_done(&harness),
        2,
        "the step of checks alone, then a pause"
    );
    harness.state().state.plays.stop();
}

#[test]
fn escape_while_parked_after_the_last_step_fails_the_run() {
    let mut harness = shell(vec![entry("counts_once", counts_once)]);
    harness.state_mut().state.plays.run(KEY, "counts_once");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.key_press(egui::Key::Escape);
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("stopped, not passed");
    assert!(failure.reason().contains("stopped"), "{}", failure.reason());
}

fn sets_a_bad_knob_and_draws_no_frame(p: &mut Play<'_>) -> PlayResult {
    p.step("set", |p| {
        p.set_knob("night", "yes");
        Ok(())
    })
}

#[test]
fn a_knob_refused_on_resuming_after_the_last_step_fails_at_its_set_knob() {
    let mut harness = shell(vec![entry(
        "sets_a_bad_knob_and_draws_no_frame",
        sets_a_bad_knob_and_draws_no_frame,
    )]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "sets_a_bad_knob_and_draws_no_frame");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.state().state.plays.resume();
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    let failure = finished.failures.first().expect("refused");
    assert!(
        failure
            .at()
            .is_some_and(|at| at.file.ends_with("live_tests.rs")),
        "{:?} at {:?}",
        failure.reason(),
        failure.at().map(|at| at.line)
    );
}

fn counts_then_checks_outside_steps(p: &mut Play<'_>) -> PlayResult {
    p.click("Count")?;
    p.expect("1 clicked").to_exist()?;
    p.click("Count")
}

#[test]
fn a_step_stops_right_after_a_gesture_outside_any_step() {
    a_step_stops_right_after_a_gesture_outside_any_step_at(1);
}

#[test]
fn a_step_slowed_stops_right_after_a_gesture_outside_any_step() {
    a_step_stops_right_after_a_gesture_outside_any_step_at(8);
}

fn a_step_stops_right_after_a_gesture_outside_any_step_at(pace: u32) {
    let mut harness = shell(vec![entry(
        "counts_then_checks_outside_steps",
        counts_then_checks_outside_steps,
    )]);
    harness.state().state.plays.slow(pace);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_then_checks_outside_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    let ended = harness
        .state()
        .state
        .plays
        .log()
        .iter()
        .filter(|entry| entry.outcome.is_some())
        .count();
    assert_eq!(
        ended, 1,
        "at {pace}×: the click logged as over, not the check after it"
    );
    assert!(
        harness.query_by_label("1 clicked").is_some(),
        "at {pace}×: and the scene shows it"
    );
    harness.state().state.plays.stop();
}

fn counts_in_a_step_of_steps(p: &mut Play<'_>) -> PlayResult {
    p.step("count twice", |p| {
        p.step("count once", |p| {
            p.click("Count")?;
            p.expect("1 clicked").to_exist()
        })?;
        p.step("count again", |p| {
            p.click("Count")?;
            p.expect("2 clicked").to_exist()
        })
    })
}

#[test]
fn a_step_slowed_stops_at_each_inner_steps_end_logged_over() {
    let mut harness = shell(vec![entry(
        "counts_in_a_step_of_steps",
        counts_in_a_step_of_steps,
    )]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_a_step_of_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    // Each Step parks at the next step's end, the inner ones among them, with that step logged.
    for (steps, ended, clicked) in [
        (1, "count twice › count once", "1 clicked"),
        (2, "count twice › count again", "2 clicked"),
        (3, "count twice", "2 clicked"),
    ] {
        harness.state().state.plays.step();
        until(&mut harness, |harness| harness.state().state.plays.paused());
        let log = harness.state().state.plays.log();
        let step = log
            .iter()
            .find(|entry| entry.step_path() == Some(ended))
            .expect("the step logged");
        assert_eq!(
            step.outcome,
            Some(play::log::Outcome::Passed),
            "parked after `{ended}`, not in it"
        );
        assert_eq!(steps_done(&harness), steps, "after `{ended}`");
        assert!(
            harness.query_by_label(clicked).is_some(),
            "after `{ended}`, the scene shows {clicked}"
        );
    }
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

#[test]
fn a_pause_during_a_steps_rest_parks_with_it_over_and_a_step_from_there_runs_the_next() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness.state().state.plays.slow(8);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    // Its check passed, the first step's body is over: the play rests after it.
    until(&mut harness, |harness| {
        harness
            .state()
            .state
            .plays
            .log()
            .iter()
            .any(|entry| matches!(entry.what, play::log::What::Check(_)) && entry.outcome.is_some())
    });
    harness.state().state.plays.pause();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    let log = harness.state().state.plays.log();
    let first = log
        .iter()
        .find(|entry| entry.step_path() == Some("count to 1"))
        .expect("the first step logged");
    assert_eq!(
        first.outcome,
        Some(play::log::Outcome::Passed),
        "parked in the rest after the step, with the step over"
    );
    let playing = harness.state().state.plays.playing().expect("parked");
    assert_eq!(playing.done, 1, "and counted");
    assert_eq!(playing.step, None, "no step still going");

    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    let log = harness.state().state.plays.log();
    let second = log
        .iter()
        .find(|entry| entry.step_path() == Some("count to 2"));
    assert_eq!(
        second.and_then(|entry| entry.outcome),
        Some(play::log::Outcome::Passed),
        "a Step from the rest runs the next step, not out the rest of the one over"
    );
    assert_eq!(steps_done(&harness), 2, "and counts it");
    assert!(
        harness.query_by_label("2 clicked").is_some(),
        "the scene shows it"
    );
    harness.state().state.plays.stop();
    until_over(&mut harness);
}

fn idles(p: &mut Play<'_>) -> PlayResult {
    p.idle(100_000)
}

#[test]
fn a_play_starts_with_nothing_of_the_users_held_and_hands_their_modifiers_back() {
    let mut harness = shell(vec![entry("idles", idles)]);
    let pos = harness.get_by_label("0 clicked").rect().center();
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::SHIFT,
    });
    harness.run_steps(2);
    assert!(harness.ctx.input(|input| input.pointer.any_down()));
    harness.state_mut().state.plays.run(KEY, "idles");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.run_steps(3);
    assert!(
        !harness.ctx.input(|input| input.pointer.any_down()),
        "the user's held button would drag along with the play's pointer"
    );
    assert!(harness.ctx.input(|input| input.modifiers.is_none()));
    harness.key_press(egui::Key::Escape);
    until(&mut harness, |harness| {
        !harness.state().state.plays.running()
    });
    harness.run_steps(2);
    assert_eq!(
        harness.ctx.input(|input| input.modifiers),
        egui::Modifiers::SHIFT,
        "the user still holds Shift"
    );
}

#[test]
fn a_play_resumed_aims_at_the_scene_as_it_is_now() {
    let mut harness = shell(vec![entry("counts_in_three_steps", counts_in_three_steps)]);
    harness
        .state_mut()
        .state
        .plays
        .run(KEY, "counts_in_three_steps");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.state().state.plays.step();
    until(&mut harness, |harness| harness.state().state.plays.paused());
    harness.run_steps(2);
    let before = harness.get_by_label("Count").rect();
    // A knob the play never set is the user's, paused.
    harness.get_by_label("shift").click();
    harness.run_steps(2);
    assert_ne!(
        harness.get_by_label("Count").rect(),
        before,
        "the scene moved"
    );
    harness.key_press(egui::Key::Space);
    until_over(&mut harness);
    let finished = harness.state().state.plays.finished().expect("over");
    assert!(
        finished.failures.is_empty(),
        "{:?}",
        finished.failures.first().map(play::PlayError::reason)
    );
}

#[test]
fn the_windows_focus_lost_while_a_play_runs_reaches_egui_once_it_is_over() {
    // egui drops every held key and modifier on the event, the play's among them.
    let heard = |harness: &Shell| {
        harness
            .ctx
            .input(|input| input.events.contains(&egui::Event::WindowFocused(false)))
    };
    let mut harness = shell(vec![entry("idles", idles)]);
    harness.state_mut().state.plays.run(KEY, "idles");
    until(&mut harness, |harness| {
        harness.state().state.plays.running()
    });
    harness.event(egui::Event::WindowFocused(false));
    for _ in 0..3 {
        harness.step();
        assert!(!heard(&harness), "held back while the play runs");
    }
    harness.key_press(egui::Key::Escape);
    until(&mut harness, heard);
}

/// Twice as wide as [`shell`]'s window.
fn wide(_: &mut SceneCtx<'_>, ui: &mut egui::Ui) {
    ui.allocate_exact_size(egui::vec2(2000.0, 10.0), egui::Sense::hover());
}

#[test]
fn a_scene_wider_than_the_canvas_offers_to_widen_the_window_by_what_it_overflows() {
    let fits = shell(vec![]);
    assert!(
        fits.query_by_label("Fit width").is_none(),
        "a scene that fits has nothing to offer"
    );

    let mut harness = shell_at(vec![], wide, SHELL_HZ);
    harness.get_by_label("Fit width").click();
    harness.step();
    let root = &harness.output().viewport_output[&egui::ViewportId::ROOT];
    let asked = root
        .commands
        .iter()
        .find_map(|command| match command {
            egui::ViewportCommand::InnerSize(size) => Some(*size),
            _ => None,
        })
        .expect("the click asks for a size");
    assert_eq!(asked.y, 700.0, "only wider");

    harness.set_size(asked);
    harness.run();
    assert!(
        harness.query_by_label("Fit width").is_none(),
        "at the size asked for, the scene fits"
    );
}
