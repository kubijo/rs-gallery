//! Stages over a host that is no JVM: it answers
//! as it is told, and keeps what it was asked.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use egui_kittest::{Harness, kittest::Queryable as _};

use super::{wire::Pointed::*, *};
use crate::{SceneCtx, Stage, StageSpec};

const SIDE: u32 = 40;

struct Stub {
    asked: Mutex<Vec<Request>>,
    opened: AtomicU32,
    /// What to answer the next requests
    /// to compose, then [`still`] to every other.
    answers: Mutex<VecDeque<Result<Layout, Failure>>>,
}

/// A layout with nothing going on in it.
fn still() -> Layout {
    Layout {
        size: Size {
            width: SIDE,
            height: SIDE,
        },
        callbacks: vec!["onClick".to_owned(), "onMove".to_owned()],
        events: Vec::new(),
        links: Vec::new(),
        copied: None,
        cursor: Cursor::Arrow,
        stale: false,
        scrolled: false,
        wakes: None,
    }
}

impl Stub {
    fn answering(answers: impl IntoIterator<Item = Result<Layout, Failure>>) -> &'static Self {
        Box::leak(Box::new(Self {
            asked: Mutex::default(),
            opened: AtomicU32::new(0),
            answers: Mutex::new(answers.into_iter().collect()),
        }))
    }

    fn take(&self) -> Vec<Request> {
        std::mem::take(&mut *self.asked.lock().expect("no test panics holding it"))
    }

    /// What the pointer did, of everything
    /// asked since the last look.
    fn pointers(&self) -> Vec<Pointed> {
        let asked = self.take();
        let moments = moments(&asked).into_iter();
        moments.flat_map(|moment| moment.pointers.clone()).collect()
    }
}

impl Host for Stub {
    fn ask(&self, request: &Request, memory: Option<&mut [u8]>) -> Result<Reply, Failure> {
        let mut asked = self.asked.lock().expect("no test panics holding it");
        asked.push(request.clone());
        match request {
            Request::Compose(_) => {
                let mut answers = self.answers.lock().expect("no test panics holding it");
                let answer = answers.pop_front().unwrap_or_else(|| Ok(still()));
                answer.map(Reply::Composed)
            }
            Request::Paint(_) => {
                let memory = memory.expect("a stage with no GPU lends memory");
                memory.as_chunks_mut().0.fill([0x80, 0x80, 0x80, 0xFF]);
                Ok(Reply::Done)
            }
            Request::Forget(_) | Request::WarmUp => Ok(Reply::Done),
        }
    }

    fn open(&self) -> u32 {
        self.opened.fetch_add(1, Ordering::Relaxed)
    }

    fn skia(&self, _: Option<Drawing<'_>>) -> Option<u32> {
        None
    }
}

/// A scene over `stub`, drawn a frame at a time.
fn scene<'a>(
    stub: &'static Stub,
    mut scene: impl FnMut(&mut SceneCtx<'_>, &mut egui::Ui) + 'a,
) -> Harness<'a> {
    let mut stages = Stages {
        host: stub,
        kept: HashMap::new(),
        in_window: true,
    };
    let harness = Harness::builder().with_size([300.0, 300.0]);
    let mut harness = harness.build_ui(move |ui| {
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        ctx.lend_kotlin(Some(&mut stages));
        scene(&mut ctx, ui);
    });
    harness.step();
    harness
}

/// `button` alone on a stage, and where that was drawn.
fn alone(stub: &'static Stub) -> (Harness<'static>, egui::Rect) {
    let harness = scene(stub, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
    });
    let rect = harness.get_by_label("button").rect();
    stub.take();
    (harness, rect)
}

fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn moments(asked: &[Request]) -> Vec<&Moment> {
    let moments = asked.iter().filter_map(|asked| match asked {
        Request::Compose(moment) => Some(moment),
        _ => None,
    });
    moments.collect()
}

fn failure(message: &str) -> Failure {
    Failure {
        message: message.to_owned(),
        file: Some("Button.kt".to_owned()),
        line: Some(12),
        stack: None,
    }
}

fn event(name: &str, values: Vec<Value>) -> Event {
    Event {
        name: name.to_owned(),
        values,
    }
}

/// A composable that was called back with `events`.
fn composed(events: Vec<Event>) -> Composed {
    Composed {
        response: None,
        embed: "button".to_owned(),
        callbacks: Some(still().callbacks),
        events,
    }
}

fn panics(of: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let panic = std::panic::catch_unwind(of).expect_err("it panics");
    *panic.downcast().expect("with a formatted message")
}

#[test]
fn arguments_go_by_parameter_name_with_a_keyword_as_kotlin_has_it() {
    let args = crate::args! {
        label: "Save",
        r#type: 3,
        size: 4_i64,
        tint: egui::Color32::from_rgba_unmultiplied(1, 2, 3, 255),
    }
    .without("onDelete");
    let expected = [
        ("label", Value::Text("Save".to_owned())),
        ("type", Value::Whole(3)),
        ("size", Value::Wide(4)),
        ("tint", Value::Colour(0xFF01_0203)),
        ("onDelete", Value::Default),
    ];
    let expected = expected.map(|(name, value)| Arg {
        name: name.to_owned(),
        value,
    });
    assert_eq!(args, Args(expected.into()));
}

#[test]
fn a_callback_gives_its_values_as_the_types_asked_for() {
    let shown = composed(vec![
        event("onMove", vec![Value::Whole(1), Value::Real(0.5)]),
        event("onClick", vec![]),
        event("onMove", vec![Value::Whole(2), Value::Real(1.5)]),
    ]);
    assert!(shown.called("onClick"));
    let moves = shown.events::<(i32, f32)>("onMove");
    assert_eq!(moves, [(1, 0.5), (2, 1.5)]);
    assert_eq!(shown.event("onMove"), moves.last().copied());
    assert_eq!(composed(vec![]).event::<bool>("onMove"), None);
}

#[test]
fn asking_for_what_a_callback_is_not_says_what_it_is() {
    let unknown = panics(|| _ = composed(vec![]).called("onPress"));
    assert_eq!(
        unknown,
        "`button` has no callback `onPress` a scene can hear; it has `onClick`, `onMove`"
    );
    for (values, message) in [
        (
            vec![Value::Flag(true)],
            "`onMove` of `button` was called with `bool`, not `i32`",
        ),
        (
            vec![Value::Whole(1), Value::Real(0.5)],
            "`onMove` of `button` was called with `(i32, f32)`, not `i32`",
        ),
    ] {
        let moved = event("onMove", values);
        let mistyped = panics(|| _ = composed(vec![moved]).event::<i32>("onMove"));
        assert_eq!(mistyped, message);
    }
    assert!(
        !Composed::default().called("onPress"),
        "one that was folded or failed can't say what it has"
    );
}

#[test]
fn a_stage_is_painted_when_stale_and_not_otherwise() {
    let painted = |stub: &Stub| {
        let asked = stub.take();
        let paints = asked.iter().filter(|a| matches!(a, Request::Paint(_)));
        paints.count()
    };
    let stub = Stub::answering([]);
    let mut harness = scene(stub, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
    });
    assert_eq!(painted(stub), 1, "with nothing to show yet");
    harness.step();
    assert_eq!(painted(stub), 0, "still showing what it was");
    let stale = Layout {
        stale: true,
        ..still()
    };
    stub.answers.lock().unwrap().push_back(Ok(stale));
    harness.step();
    assert_eq!(painted(stub), 1);
    let size = Size {
        width: SIDE,
        height: SIDE / 2,
    };
    let resized = Layout { size, ..still() };
    stub.answers.lock().unwrap().push_back(Ok(resized));
    harness.step();
    assert_eq!(painted(stub), 1, "its pixels are of another size");
}

/// egui lays out in 1/32 of a point, which at a scale
/// of 1.5 ends a stage a little short of a pixel.
#[test]
fn a_stage_is_shown_at_the_size_it_was_drawn_at() {
    for right in 0..32_u8 {
        let harness = scene(Stub::answering([]), move |ctx, ui| {
            ui.ctx().set_pixels_per_point(1.5);
            ui.horizontal(|ui| {
                ui.add_space(f32::from(right) / 4.0);
                let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
            });
        });
        let shapes = harness.output().shapes.iter();
        let mut images = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => Some(mesh.calc_bounds() * 1.5),
            _ => None,
        });
        let image = images.next().expect("the stage's image");
        let [left, width] = [image.left(), image.width()];
        assert!(
            (left - left.round()).abs() < 1e-3,
            "{left} is no whole pixel"
        );
        assert!(
            (width - 40.0).abs() < 1e-3,
            "{width} wide, {right} from the left"
        );
    }
}

#[test]
fn the_pointer_is_told_in_the_stages_pixels_until_it_leaves() {
    let stub = Stub::answering([]);
    let (mut harness, rect) = alone(stub);
    let at = |x, y| rect.min + egui::vec2(x, y);
    let mut after = |event: egui::Event| {
        harness.input_mut().events.push(event);
        harness.step();
        stub.pointers()
    };
    let spot = |x, y| Spot { x, y };
    assert_eq!(
        after(egui::Event::PointerMoved(at(5.0, 6.0))),
        [Move(spot(5.0, 6.0))],
        "with no button down"
    );
    assert_eq!(after(primary(at(5.0, 6.0), true)), [Down(spot(5.0, 6.0))]);
    let outside = at(-3.0, 6.0);
    assert_eq!(
        after(egui::Event::PointerMoved(outside)),
        [Move(spot(-3.0, 6.0))],
        "still held by the press"
    );
    assert_eq!(
        after(primary(outside, false)),
        [Up(spot(-3.0, 6.0)), Leave],
        "let go of outside"
    );
    assert_eq!(after(egui::Event::PointerMoved(at(-9.0, 6.0))), []);

    after(primary(at(5.0, 6.0), true));
    assert_eq!(after(egui::Event::PointerGone), [], "out of the window");
    assert_eq!(
        after(primary(outside, false)),
        [Up(spot(-3.0, 6.0)), Leave],
        "let go of out there"
    );
}

#[test]
fn links_a_composable_follows_are_eguis_to_open() {
    let stub = Stub::answering([]);
    let (mut harness, rect) = alone(stub);
    let opened = |harness: &mut Harness<'_>, answers: Vec<Layout>| {
        let mut queue = stub.answers.lock().expect("no test panics holding it");
        queue.extend(answers.into_iter().map(Ok));
        drop(queue);
        harness.step();
        let commands = harness.output().platform_output.commands.iter();
        let links = commands.filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
        links.collect::<Vec<_>>()
    };
    let following = |links: &[&str]| Layout {
        links: links.iter().map(ToString::to_string).collect(),
        ..still()
    };
    let nothing = Size {
        width: 0,
        height: 0,
    };
    let two = opened(&mut harness, vec![following(&["first", "second"])]);
    assert_eq!(two, ["first", "second"]);
    let empty = Layout {
        size: nothing,
        ..following(&["with nothing to show"])
    };
    let empty = opened(&mut harness, vec![empty]);
    assert_eq!(empty, ["with nothing to show"]);

    // Back on its stage, for the pointer to be over.
    harness.step();
    harness.hover_at(rect.center());
    let both = vec![following(&["before the pointer"]), following(&["under it"])];
    let both = opened(&mut harness, both);
    assert_eq!(both, ["before the pointer", "under it"]);
}

#[test]
fn a_copy_is_of_the_stage_pressed_last() {
    let stub = Stub::answering([]);
    let mut harness = scene(stub, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "first", Args::new());
        let _ = ctx.compose_stage(ui, Stage::Fit, "second", Args::new());
        let _ = ui.button("egui's");
        ui.add(egui::Label::new("a label").selectable(true));
    });
    let copied_from = |harness: &mut Harness<'_>| {
        stub.take();
        harness.event(egui::Event::Copy);
        harness.step();
        let asked = stub.take();
        let copies = moments(&asked).into_iter().filter(|moment| moment.copies);
        copies
            .map(|moment| moment.embed.clone())
            .collect::<Vec<_>>()
    };
    let press = |harness: &mut Harness<'_>, label: &str| {
        let at = harness.get_by_label(label).rect().center();
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for pressed in [true, false] {
            harness.event(primary(at, pressed));
            harness.step();
        }
    };
    assert_eq!(copied_from(&mut harness), [""; 0], "nothing pressed");
    for embed in ["first", "second"] {
        press(&mut harness, embed);
        assert_eq!(copied_from(&mut harness), [embed]);
        assert_eq!(copied_from(&mut harness), [embed], "again");
    }
    harness.get_by_label("egui's").focus();
    harness.step();
    assert_eq!(copied_from(&mut harness), [""; 0], "egui's has the keys");
    press(&mut harness, "first");
    press(&mut harness, "egui's");
    assert_eq!(copied_from(&mut harness), [""; 0], "pressed elsewhere");

    harness.get_by_label("egui's").focus();
    harness.step();
    let start = harness.get_by_label("first").rect().center();
    for event in [
        egui::Event::PointerMoved(start),
        primary(start, true),
        egui::Event::PointerMoved(start + egui::vec2(15.0, 0.0)),
        primary(start + egui::vec2(15.0, 0.0), false),
    ] {
        harness.event(event);
        harness.step();
    }
    let selected = copied_from(&mut harness);
    assert_eq!(selected, ["first"], "a drag takes the keys");

    let secondary = |pos| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    for (label, expected) in [("first", vec!["first"]), ("a label", vec![])] {
        let at = harness.get_by_label(label).rect().center();
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        harness.event(secondary(at));
        harness.step();
        let copied = copied_from(&mut harness);
        assert_eq!(copied, expected, "a right click on {label}");
    }
}

#[test]
fn what_a_composable_copies_goes_on_the_clipboard_unless_a_play_runs() {
    let copying = |text: &str| {
        Ok(Layout {
            copied: Some(text.to_owned()),
            ..still()
        })
    };
    let stub = Stub::answering([]);
    let (mut harness, _) = alone(stub);
    let mut copied = |playing: bool| {
        let mut answers = stub.answers.lock().expect("no test panics holding it");
        answers.push_back(copying("Ada"));
        drop(answers);
        live::note_playing(&harness.ctx, playing);
        harness.step();
        let commands = harness.output().platform_output.commands.iter();
        let texts = commands.filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    assert_eq!(copied(false), ["Ada"]);
    assert_eq!(copied(true), [""; 0]);
}

#[test]
fn the_composables_cursor_shows_over_its_stage_alone() {
    let hand = || {
        Ok(Layout {
            cursor: Cursor::Hand,
            ..still()
        })
    };
    let stub = Stub::answering(std::iter::repeat_with(hand).take(20));
    let (mut harness, rect) = alone(stub);
    let mut over = |event: egui::Event| {
        harness.event(event);
        harness.step();
        harness.output().platform_output.cursor_icon
    };
    let outside = egui::Event::PointerMoved(rect.max + egui::Vec2::splat(20.0));
    let inside = egui::Event::PointerMoved(rect.center());
    assert_eq!(over(outside.clone()), egui::CursorIcon::Default);
    assert_eq!(over(inside), egui::CursorIcon::PointingHand);
    over(primary(rect.center(), true));
    assert_eq!(
        over(outside.clone()),
        egui::CursorIcon::PointingHand,
        "still held by the press"
    );
    over(primary(rect.max + egui::Vec2::splat(20.0), false));
    assert_eq!(over(outside), egui::CursorIcon::Default);
}

#[test]
fn a_cursor_is_that_of_the_pointers_own_frame() {
    let stub = Stub::answering([]);
    let (mut harness, rect) = alone(stub);
    let hand = Layout {
        cursor: Cursor::Hand,
        ..still()
    };
    let answers = [still(), hand].map(Ok);
    stub.answers.lock().unwrap().extend(answers);
    harness.hover_at(rect.center());
    harness.step();
    let shown = harness.output().platform_output.cursor_icon;
    assert_eq!(shown, egui::CursorIcon::PointingHand);
}

#[test]
fn composes_arrow_leaves_the_scenes_own_cursor() {
    let mut harness = scene(Stub::answering([]), |ctx, ui| {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Wait);
        let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
    });
    harness.hover_at(harness.get_by_label("button").rect().center());
    harness.step();
    let shown = harness.output().platform_output.cursor_icon;
    assert_eq!(shown, egui::CursorIcon::Wait);
}

#[test]
fn each_cursor_is_eguis_own_for_it() {
    use egui::CursorIcon as Icon;
    for (cursor, icon) in [
        (Cursor::Arrow, Icon::Default),
        (Cursor::Crosshair, Icon::Crosshair),
        (Cursor::Caret, Icon::Text),
        (Cursor::Wait, Icon::Wait),
        (Cursor::Hand, Icon::PointingHand),
        (Cursor::Move, Icon::Move),
        (Cursor::North, Icon::ResizeNorth),
        (Cursor::NorthEast, Icon::ResizeNorthEast),
        (Cursor::East, Icon::ResizeEast),
        (Cursor::SouthEast, Icon::ResizeSouthEast),
        (Cursor::South, Icon::ResizeSouth),
        (Cursor::SouthWest, Icon::ResizeSouthWest),
        (Cursor::West, Icon::ResizeWest),
        (Cursor::NorthWest, Icon::ResizeNorthWest),
    ] {
        assert_eq!(Icon::from(cursor), icon, "{cursor:?}");
    }
}

#[test]
fn a_press_that_ends_while_the_stage_is_away_is_cancelled() {
    let stub = Stub::answering([]);
    let away = Rc::new(Cell::new(false));
    let mut harness = scene(stub, {
        let away = away.clone();
        move |ctx, ui| {
            if !away.get() {
                let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
            }
        }
    });
    let center = harness.get_by_label("button").rect().center();
    harness.event(primary(center, true));
    harness.step();
    stub.take();
    away.set(true);
    harness.event(primary(center, false));
    harness.step();
    away.set(false);
    harness.step();
    assert_eq!(stub.pointers(), [Cancel, Leave]);
}

/// `button`, its middle, and whether
/// there is a label above it.
fn below_a_label(stub: &'static Stub) -> (Harness<'static>, egui::Pos2, Rc<Cell<bool>>) {
    let above = Rc::new(Cell::new(false));
    let harness = scene(stub, {
        let above = above.clone();
        move |ctx, ui| {
            if above.get() {
                ui.label("above");
            }
            let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        }
    });
    let center = harness.get_by_label("button").rect().center();
    (harness, center, above)
}

#[test]
fn a_press_is_still_held_once_a_widget_turns_up_above() {
    let stub = Stub::answering([]);
    let (mut harness, center, above) = below_a_label(stub);
    harness.event(primary(center, true));
    harness.step();
    above.set(true);
    harness.step();
    stub.take();
    harness.event(primary(center, false));
    harness.step();
    let released = stub.pointers();
    assert!(matches!(released[..], [Up(_), ..]), "{released:?}");
}

#[test]
fn a_pointer_at_rest_is_told_where_it_is_once_the_stage_moves() {
    let stub = Stub::answering([]);
    let (mut harness, center, above) = below_a_label(stub);
    harness.hover_at(center);
    harness.step();
    let [Move(before)] = stub.pointers()[..] else {
        panic!("hovered once");
    };
    let top = harness.get_by_label("button").rect().top();
    above.set(true);
    harness.run_steps(3);
    let down = harness.get_by_label("button").rect().top() - top;
    let after = Spot {
        y: before.y - down,
        ..before
    };
    assert_eq!(stub.pointers(), [Move(after)], "once, and without leaving");
}

#[test]
fn a_pointer_at_rest_is_over_a_stage_that_turns_up_under_it() {
    let stub = Stub::answering([]);
    let hidden = Rc::new(Cell::new(false));
    let covered = Rc::new(Cell::new(false));
    let mut harness = scene(stub, {
        let (hidden, covered) = (hidden.clone(), covered.clone());
        move |ctx, ui| {
            if !hidden.get() {
                let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
            }
            if covered.get() {
                egui::Area::new(egui::Id::unique("cover"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(egui::Pos2::ZERO)
                    .show(ui.ctx(), |ui| {
                        ui.allocate_exact_size(egui::Vec2::splat(200.0), egui::Sense::click())
                    });
            }
        }
    });
    harness.hover_at(harness.get_by_label("button").rect().center());
    harness.step();
    let over = stub.pointers();
    assert!(matches!(over[..], [Move(_)]), "{over:?}");
    for away in [covered, hidden] {
        for is_away in [true, false] {
            away.set(is_away);
            // egui finds what the pointer is over a frame late.
            harness.run_steps(3);
        }
        assert_eq!(stub.pointers(), [Leave, over[0]]);
    }
}

#[test]
fn an_image_tells_a_layout_its_size() {
    let _ = scene(Stub::answering([]), |ctx, ui| {
        let shown = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        let image = shown.response.expect("the stub answers with a size");
        assert_eq!(image.intrinsic_size(), Some(image.rect.size()));
    });
}

#[test]
fn pointing_at_a_stage_does_not_change_its_room() {
    let stub = Stub::answering([]);
    let (mut harness, rect) = alone(stub);
    harness.hover_at(rect.center());
    harness.step();
    let asked = stub.take();
    let [first, pointed] = moments(&asked)[..] else {
        panic!("composed to lay out and again to point: {asked:?}");
    };
    assert_eq!(pointed.pointers.len(), 1);
    assert_eq!(pointed.room, first.room);
}

#[test]
fn a_covered_stage_is_not_pressed_through_what_covers_it() {
    let stub = Stub::answering([]);
    let mut harness = scene(stub, |ctx, ui| {
        let shown = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        let rect = shown.response.expect("drawn").rect;
        egui::Area::new(egui::Id::unique("cover"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                ui.allocate_exact_size(rect.size(), egui::Sense::click())
            });
    });
    harness.run_steps(2);
    stub.take();
    let center = harness.get_by_label("button").rect().center();
    harness.hover_at(center);
    harness.step();
    harness.drag_at(center);
    harness.step();
    assert_eq!(stub.pointers(), []);
}

#[test]
fn a_scroll_stays_with_a_stage_that_takes_it() {
    for scrolled in [true, false] {
        let stub = Stub::answering([]);
        let left = Rc::new(Cell::new(egui::Vec2::ZERO));
        let mut harness = scene(stub, {
            let left = left.clone();
            move |ctx, ui| {
                let _ = ctx.compose_stage(ui, Stage::Fit, "list", Args::new());
                left.set(ui.input(|input| input.smooth_scroll_delta()));
            }
        });
        harness.hover_at(harness.get_by_label("list").rect().center());
        harness.run_steps(2);
        stub.take();
        // The frame composes once to lay out,
        // and again with the pointer.
        let taken = Layout {
            scrolled,
            ..still()
        };
        stub.answers
            .lock()
            .unwrap()
            .extend([Ok(still()), Ok(taken)]);
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
        let pointers = stub.pointers();
        let [Scroll(turn)] = pointers.as_slice() else {
            panic!("one scroll, not {pointers:?}");
        };
        assert!(turn.by.y > 0.0, "down is positive to Compose: {turn:?}");
        assert_eq!(left.get() == egui::Vec2::ZERO, scrolled);
    }
}

#[test]
fn a_failure_stays_until_the_arguments_or_the_room_change() {
    let stub = Stub::answering([Err(failure("no luck"))]);
    let given = Rc::new(Cell::new((f32::NAN, 200.0)));
    let failed = Rc::new(RefCell::new(None));
    let mut harness = scene(stub, {
        let (given, failed) = (given.clone(), failed.clone());
        move |ctx, ui| {
            let (progress, width) = given.get();
            ui.set_max_width(width);
            let args = crate::args! { progress: progress };
            let shown = ctx.compose_stage(ui, Stage::Fit, "button", args);
            *failed.borrow_mut() = ctx.take_panic();
            assert_eq!(shown.response.is_none(), failed.borrow().is_some());
        }
    });
    let panic = failed.borrow().clone().expect("the scene failed");
    assert_eq!(panic.to_string(), "no luck (at Button.kt:12)");
    stub.take();

    harness.run_steps(3);
    assert_eq!(*failed.borrow(), Some(panic), "and goes on failing");
    assert_eq!(stub.take(), [], "without being asked again");
    assert!(!harness.ctx.has_requested_repaint());

    stub.answers.lock().unwrap().push_back(Err(failure("yet")));
    given.set((f32::NAN, 150.0));
    harness.step();
    assert!(failed.borrow().is_some());
    let asked = stub.take();
    assert_eq!(asked[0], Request::Forget(0));
    assert_eq!(moments(&asked)[0].stage, 1, "it starts over");

    harness.run_steps(3);
    given.set((0.5, 150.0));
    harness.step();
    assert_eq!(*failed.borrow(), None);
    assert!(
        harness.ctx.has_requested_repaint(),
        "its mask is a frame late"
    );
}

#[test]
fn a_stage_that_failed_can_be_copied_and_asked_again() {
    let threw = Failure {
        stack: Some("java.lang.Error: no luck".to_owned()),
        ..failure("no luck")
    };
    let stub = Stub::answering([Err(threw)]);
    let mut harness = scene(stub, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        ctx.take_panic();
    });
    harness.get_by_label("no luck (at Button.kt:12)");

    harness.get_by_label("Copy").click();
    harness.step();
    let text = "no luck (at Button.kt:12)\n\njava.lang.Error: no luck";
    let copy = egui::OutputCommand::CopyText(text.to_owned());
    assert_eq!(harness.output().platform_output.commands, [copy]);

    harness.get_by_label("Retry").click();
    harness.run_steps(2);
    harness.get_by_label("button");
    assert!(harness.query_by_label("Retry").is_none());
}

#[test]
fn a_folded_stage_costs_nothing_and_moves_no_other() {
    let stub = Stub::answering([]);
    let folded = Rc::new(Cell::new(false));
    let fold = folded.clone();
    let mut harness = scene(stub, move |ctx, ui| {
        // As the caret of the first stage does.
        let first = ui.scope_id().with(("gallery-stage", 0_usize));
        ui.data_mut(|data| data.insert_temp(first, !fold.get()));
        let first = ctx.compose_stage(ui, Stage::Fit, "one", Args::new());
        assert_eq!(first.response.is_none(), fold.get());
        let _ = ctx.compose_stage(ui, Stage::Fit, "two", Args::new());
    });
    let stage_of = |asked: &[Request], embed: &str| {
        let moments = moments(asked);
        let of = moments.iter().find(|moment| moment.embed == embed);
        of.map(|moment| moment.stage)
    };
    let asked = stub.take();
    let two = stage_of(&asked, "two");
    assert!(stage_of(&asked, "one").is_some() && two.is_some());
    folded.set(true);
    harness.step();
    let asked = stub.take();
    assert_eq!(stage_of(&asked, "one"), None);
    assert_eq!(stage_of(&asked, "two"), two);
}

#[test]
fn a_stage_lays_out_in_the_room_it_has() {
    let room_of = |spec: StageSpec| {
        let stub = Stub::answering([]);
        let _harness = scene(stub, move |ctx, ui| {
            ui.ctx().set_pixels_per_point(1.0);
            let _ = ctx.compose_stage(ui, spec, "button", Args::new());
        });
        let asked = stub.take();
        let moment = moments(&asked)[0];
        (moment.room, moment.fit)
    };
    let (room, fit) = room_of(Stage::Fit.into());
    assert!(fit && (200..300).contains(&room.width), "{room:?}");
    let (room, fit) = room_of((120, 80).into());
    let fixed = Size {
        width: 120,
        height: 80,
    };
    assert_eq!((room, fit), (fixed, false));
}

#[test]
fn a_stage_with_more_to_draw_asks_for_the_frame_it_is_due_in() {
    for (wakes, due) in [(None, false), (Some(0.0), true)] {
        let layout = || Ok(Layout { wakes, ..still() });
        let stub = Stub::answering(std::iter::repeat_with(layout).take(20));
        let mut harness = scene(stub, |ctx, ui| {
            let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        });
        harness.run_steps(5);
        assert_eq!(harness.ctx.has_requested_repaint(), due, "at {wakes:?}");
    }
}

#[test]
fn a_size_with_nothing_to_paint_or_too_much_says_so() {
    let sized = |spec: StageSpec, width, height| {
        let size = Size { width, height };
        let layout = || Ok(Layout { size, ..still() });
        let stub = Stub::answering(std::iter::repeat_with(layout).take(20));
        let failed = Rc::new(RefCell::new(None));
        let failing = failed.clone();
        let harness = scene(stub, move |ctx, ui| {
            ui.ctx().set_pixels_per_point(1.0);
            let _ = ctx.compose_stage(ui, spec, "button", Args::new());
            *failing.borrow_mut() = ctx.take_panic();
        });
        let asked = stub.take();
        assert!(!asked.iter().any(|a| matches!(a, Request::Paint(_))));
        let nothing = "`button` came to 0×40: give its stage a size";
        let empty = harness.query_by_label(nothing).is_some();
        let failed = failed.take().map(|failure| failure.to_string());
        (empty, failed)
    };
    assert_eq!(sized(Stage::Fit.into(), 0, 40), (true, None));
    let too_large = |came, instead| {
        let limit = "2048 is the most to a side here";
        let said = format!("`button` {came} pixels, and {limit}: {instead}");
        (false, Some(said))
    };
    assert_eq!(
        sized(Stage::Fit.into(), 40, 3000),
        too_large("came to 40×3000", "give its stage a fixed size")
    );
    assert_eq!(
        sized((3000, 40).into(), 40, 40),
        too_large("has a stage of 3000×40", "give its stage a smaller size")
    );
}

/// Standing in for Gradle is a program that only fails.
#[test]
fn a_module_that_fails_to_build_is_built_once_a_run() {
    let config = gallery_build::Kotlin {
        project: "ui".into(),
        module: ":catalog".to_owned(),
        jdk: gallery_build::Runtime::Env("JAVA_HOME".to_owned()),
        gradle: gallery_build::Runtime::Env("GRADLE".to_owned()),
        jvm_args: Vec::new(),
        hang: 0,
    };
    let dir = crate::test_support::temp_dir().join("a-module-that-fails");
    let _ = std::fs::remove_dir_all(&dir);
    let build = || {
        let built = gradle::build(&config, "jdk".into(), "false".into(), &dir);
        built.expect_err("fails").why
    };
    let failed = "Gradle failed to build `:catalog` of `ui`; what it said is above";
    assert_eq!(build(), failed);
    let nextest = std::env::var_os("NEXTEST_RUN_ID");
    let kept = nextest.map_or("", |_| ", in the first test to need it");
    assert_eq!(build(), format!("{failed}{kept}"));
}

/// Standing in for Gradle is a script that compiles
/// a library and then either the module or an error.
#[test]
fn a_build_that_fails_half_way_leaves_the_one_kept_before_it() {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    let scratch = tempfile::tempdir().expect("a directory");
    let root = camino::Utf8Path::from_path(scratch.path()).expect("UTF-8");
    let script = root.join("gradle");
    let config = gallery_build::Kotlin {
        project: "ui".into(),
        module: ":catalog".to_owned(),
        jdk: gallery_build::Runtime::Env("JAVA_HOME".to_owned()),
        gradle: gallery_build::Runtime::Env("GRADLE".to_owned()),
        jvm_args: Vec::new(),
        hang: 0,
    };
    let kept = root.join("kept");
    let build = |name: &str, compiles: &str| {
        let text = indoc::formatdoc! {r#"
            #!/bin/sh
            for arg; do case "$arg" in -Pgallery.report=*) report="${{arg#*=}}"; esac; done
            mkdir -p {root}/classes/main/demo
            echo {name} > {root}/lib.jar
            {compiles}
            echo {name} > {root}/classes/main/demo/DialKt.class
            echo '{{"classpath":["{root}/classes/main","{root}/lib.jar","/compose.jar"],
                "own":["{root}/lib.jar","{root}/classes/main"],
                "facades":["{name}"],"compose":"1.13.0"}}' > "$report"
        "#};
        fs::write(&script, text).expect("written");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("executable");
        // A directory for each, as one test run otherwise builds once.
        let built = gradle::build(&config, "jdk".into(), &script, &root.join(name));
        gradle::or_kept(built, &kept)
    };

    let (none, failure) = build("never", "exit 1");
    let why = none.expect_err("nothing was kept yet");
    assert!(why.starts_with("Gradle failed to build"), "{why}");
    assert_eq!(failure, Some(why), "a stage says what the window does");
    let (first, failure) = build("first", "");
    assert_eq!(failure, None);
    assert_eq!(first.expect("a build").facades, ["first"]);

    let error = "echo 'e: Dial.kt:3:5'; echo 'FAILURE' >&2; exit 1";
    let (last, failure) = build("second", error);
    let said = "e: Dial.kt:3:5\nFAILURE\n\nGradle failed to build `:catalog` of `ui`; \
                what it said is above";
    assert_eq!(failure.as_deref(), Some(said));
    let last = last.expect("the build before it");
    assert_eq!(last.facades, ["first"]);
    let [classes, library, compose] = last.classpath.as_slice() else {
        panic!("as long as it was: {:?}", last.classpath);
    };
    let read = |path| fs::read_to_string(path).expect("a copy");
    assert_eq!(read(classes.join("demo/DialKt.class")), "first\n");
    assert_eq!(read(library.clone()), "first\n", "though it was built anew");
    assert_eq!(compose, "/compose.jar", "a download stays where it is");
}

#[test]
fn a_catalog_without_kotlin_is_told_what_to_add() {
    let harness = Harness::new_ui(|ui| {
        let mut knobs = Vec::new();
        let mut ctx = SceneCtx::new(&mut knobs, None, None);
        let _ = ctx.compose_stage(ui, Stage::Fit, "button", Args::new());
        assert_eq!(ctx.take_panic(), None);
    });
    harness.get_by_label("compose_stage() needs a `[kotlin]` table in gallery.toml");
}

/// One of every message, for `WireTest.kt` to read and write back.
#[test]
fn every_message_is_as_kotlins_tests_have_it() {
    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    struct Messages {
        requests: Vec<Request>,
        replies: Vec<Reply>,
    }

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/kotlin/runtime/src/test/resources/messages.json"
    );
    let messages = Messages {
        requests: every_request(),
        replies: every_reply(),
    };
    let mut written = serde_json::to_string_pretty(&messages).expect("JSON");
    written.push('\n');
    if std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|update| update == "1") {
        std::fs::write(path, &written).expect("the messages, written");
    }
    let kept = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        kept == written,
        "{path} is out of date: run `just dev::wire`"
    );
    let read: Messages = serde_json::from_str(&kept).expect("the messages");
    let [read, messages] = [read, messages].map(|messages| format!("{messages:?}"));
    assert_eq!(read, messages, "as text, in which a NaN is itself");
}

fn every_value() -> Vec<Value> {
    vec![
        Value::Flag(true),
        Value::Whole(i32::MIN),
        Value::Wide(i64::MAX),
        Value::Real(0.5),
        Value::Real(f32::NAN),
        Value::Precise(-1.25),
        Value::Precise(f64::NEG_INFINITY),
        Value::Text("„quoted“ \" \\ \u{1F980}".to_owned()),
        Value::Colour(0xFF2F_6FDE),
        Value::Default,
    ]
}

fn every_request() -> Vec<Request> {
    let spot = Spot { x: 1.5, y: -2.5 };
    let size = Size {
        width: 640,
        height: u32::MAX,
    };
    let args = every_value().into_iter().map(|value| Arg {
        name: format!("{value:?}").to_lowercase(),
        value,
    });
    let canvas = |target| {
        Request::Paint(Canvas {
            stage: 7,
            size,
            target,
        })
    };
    vec![
        Request::Compose(Moment {
            stage: u32::MAX,
            embed: "primary-button".to_owned(),
            args: args.collect(),
            pointers: vec![
                Move(spot),
                Down(spot),
                Up(spot),
                Cancel,
                Leave,
                Scroll(Turn { at: spot, by: spot }),
            ],
            copies: true,
            room: size,
            fit: true,
            scale: 1.5,
            seconds: 12.75,
            animates: true,
        }),
        canvas(Target::Gl(Framebuffer {
            context: 0,
            name: 3,
        })),
        canvas(Target::Vulkan(Image {
            context: 1,
            handle: i64::MIN,
        })),
        canvas(Target::Memory),
        Request::Forget(7),
        Request::WarmUp,
    ]
}

fn every_reply() -> Vec<Reply> {
    let layout = Layout {
        events: vec![event("onMove", every_value()), event("onClick", vec![])],
        links: vec!["https://example.com/guide?a=1&b=ž".to_owned()],
        copied: Some("two\n\"lines\"".to_owned()),
        cursor: Cursor::NorthEast,
        stale: true,
        wakes: Some(0.25),
        ..still()
    };
    let failure = Failure {
        stack: Some("java.lang.IllegalStateException: no luck".to_owned()),
        ..failure("no luck")
    };
    vec![
        Reply::Composed(layout),
        Reply::Composed(still()),
        Reply::Done,
        Reply::Failed(failure),
        Reply::Failed(refused("nothing is marked".to_owned())),
    ]
}
