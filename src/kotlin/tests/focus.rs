//! What is on a stage as egui's widgets, and the keys
//! that go to it, over a host that is a form.

use std::sync::atomic::AtomicBool;

use egui::accesskit;
use kittest::NodeT as _;

use super::*;

/// Two fields and a text to select below them,
/// between which the focus goes as Compose has it go.
#[derive(Default)]
struct Form {
    /// By stage, what has the keys there.
    focus: Mutex<HashMap<u32, Focus>>,
    /// What egui gave the keys to, in order.
    given: Mutex<Vec<Focus>>,
    /// What each was typed into.
    typed: Mutex<Vec<(u32, Focus, Keyed)>>,
    /// What doesn't take the keys, though it is a node that could.
    refusing: Mutex<Vec<Focus>>,
    /// Whether it asks for the keys again when told they are elsewhere.
    clinging: AtomicBool,
    /// Whether it uses every key where it is,
    /// as a field of several lines does a Tab.
    absorbing: AtomicBool,
    opened: AtomicU32,
}

const NAME: Focus = Focus::On(1);
const TOWN: Focus = Focus::On(2);

impl Form {
    fn new() -> &'static Self {
        Box::leak(Box::default())
    }

    fn given(&self) -> Vec<Focus> {
        std::mem::take(&mut self.given.lock().unwrap())
    }

    fn typed(&self) -> Vec<(u32, Focus, Keyed)> {
        std::mem::take(&mut self.typed.lock().unwrap())
    }

    /// Have the composable move its own focus,
    /// as the next frame finds it.
    fn focus(&self, focus: Focus) {
        self.focus.lock().unwrap().insert(0, focus);
    }

    fn compose(&self, moment: &Moment) -> Layout {
        let mut all = self.focus.lock().unwrap();
        let focus = all.entry(moment.stage).or_insert(Focus::Elsewhere);
        if let Some(given) = moment.focus {
            self.given.lock().unwrap().push(given);
            let refused = self.refusing.lock().unwrap().contains(&given);
            *focus = if refused { Focus::Elsewhere } else { given };
            if given == Focus::Elsewhere && self.clinging.load(Ordering::Relaxed) {
                *focus = NAME;
            }
        }
        for pointer in &moment.pointers {
            if let Down(at) = pointer {
                *focus = match at.y {
                    ..15.0 => NAME,
                    ..30.0 => TOWN,
                    _ => Focus::Whole,
                };
            }
        }
        // What follows a key that leaves the stage is none of its own.
        let mut taken = Vec::new();
        for keyed in &moment.keys {
            if taken.contains(&false) {
                taken.push(false);
                continue;
            }
            let stage = moment.stage;
            self.typed
                .lock()
                .unwrap()
                .push((stage, *focus, keyed.clone()));
            let next = match keyed {
                _ if self.absorbing.load(Ordering::Relaxed) => Some(*focus),
                Keyed::Down(press) if press.key == "Escape" => None,
                Keyed::Down(press) if press.key == "Tab" => match (*focus, press.held.as_slice()) {
                    (NAME, []) => Some(TOWN),
                    (TOWN, [Held::Shift]) => Some(NAME),
                    _ => None,
                },
                _ => Some(*focus),
            };
            taken.push(next.is_some());
            *focus = next.unwrap_or(*focus);
        }
        let field = |id, label: &str, top| {
            let bounds = Area {
                left: 4,
                top,
                right: 24,
                bottom: top + 10,
            };
            Node {
                bounds,
                shown: bounds,
                ..node(id, Role::TextInput, label)
            }
        };
        Layout {
            taken,
            focus: *focus,
            nodes: Some(vec![field(1, "Name", 4), field(2, "Town", 18)]),
            ..still()
        }
    }
}

impl Host for Form {
    fn ask(&self, request: &Request, _: Option<&mut [u8]>) -> Result<Reply, Failure> {
        Ok(match request {
            Request::Compose(moment) => Reply::Composed(self.compose(moment)),
            _ => Reply::Done,
        })
    }

    fn open(&self) -> u32 {
        self.opened.fetch_add(1, Ordering::Relaxed)
    }

    fn skia(&self, _: Option<Drawing<'_>>) -> Option<u32> {
        None
    }
}

/// `form` between two buttons, and the presses
/// it left in its last frame.
fn between(form: &'static Form) -> (Harness<'static>, Rc<RefCell<Vec<egui::Key>>>) {
    let left = Rc::new(RefCell::new(Vec::new()));
    let harness = scene(form, {
        let left = left.clone();
        move |ctx, ui| {
            let _ = ui.button("before");
            let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
            let _ = ui.button("after");
            let pressed = |event: &egui::Event| match event {
                egui::Event::Key {
                    key, pressed: true, ..
                } => Some(*key),
                _ => None,
            };
            *left.borrow_mut() =
                ui.input(|input| input.events.iter().filter_map(pressed).collect());
        }
    });
    (harness, left)
}

fn focused(harness: &Harness<'_>) -> Option<String> {
    let nodes = harness.get_all(kittest::by());
    let focused = nodes.filter(|node| node.is_focused());
    let mut labels = focused.map(|node| node.accesskit_node().label().unwrap_or_default());
    labels.next()
}

fn key(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// Press `pressed` alone.
fn down(pressed: egui::Key) -> egui::Event {
    key(pressed, true, egui::Modifiers::NONE)
}

/// Press and let go of `stroked`, then let it come to rest.
fn stroke(harness: &mut Harness<'_>, modifiers: egui::Modifiers, stroked: egui::Key) {
    for pressed in [true, false] {
        harness.event(key(stroked, pressed, modifiers));
        harness.step();
    }
    rest(harness);
}

/// Draw the frames that are asked for, as a window does.
fn rest(harness: &mut Harness<'_>) {
    for _ in 0..10 {
        if !harness.ctx.has_requested_repaint() {
            return;
        }
        harness.step();
    }
    panic!("it never comes to rest");
}

fn click(harness: &mut Harness<'_>, at: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for pressed in [true, false] {
        harness.event(primary(at, pressed));
        harness.step();
    }
}

#[test]
fn what_is_on_a_stage_is_a_widget_where_it_is_drawn() {
    let said = Node {
        focusable: false,
        shown: Area {
            left: 4,
            top: 4,
            right: 24,
            bottom: 9,
        },
        ..every_word()
    };
    let drawn = Layout {
        nodes: Some(vec![said]),
        ..still()
    };
    let stub = Stub::answering([Ok(drawn)]);
    let mut harness = scene(stub, |ctx, ui| {
        ui.ctx().set_pixels_per_point(2.0);
        let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
    });
    harness.step();
    let image = harness.get_by_role(egui::Role::Image);
    assert_eq!(image.accesskit_node().label().as_deref(), Some("form"));
    let slider = image.get_by_role(egui::Role::Slider);
    let widget = slider.accesskit_node();
    assert_eq!(widget.label().as_deref(), Some("Timeout"));
    assert_eq!(widget.description().as_deref(), Some("in seconds"));
    assert_eq!(widget.value().as_deref(), Some("half a minute"));
    let range = [
        widget.min_numeric_value(),
        widget.numeric_value(),
        widget.max_numeric_value(),
    ];
    assert_eq!(range, [0.0, 30.5, 60.0].map(Some));
    assert_eq!(widget.toggled(), Some(accesskit::Toggled::Mixed));
    assert_eq!(widget.is_selected(), Some(false));
    assert!(widget.is_disabled());
    assert!(widget.data().is_read_only());
    slider.get_by_role(egui::Role::Label);

    let at = slider.rect().translate(-image.rect().min.to_vec2());
    let half = |x, y| egui::pos2(x, y) / 2.0;
    let whole = egui::Rect::from_min_max(half(4.0, 4.0), half(24.0, 14.0));
    assert_eq!(at, whole, "in points, clipped or not");
    let widget = nodes::widget(
        harness.ctx.viewport(|viewport| {
            let mut all = viewport.prev_pass.widgets.layers().flat_map(|(_, all)| all);
            let image = all.find(|widget| widget.sense.senses_drag());
            image.expect("the stage's image").id
        }),
        i32::MIN,
    );
    let shown = harness.ctx.read_response(widget).expect("a widget");
    assert!(
        (shown.interact_rect.height() - 2.5).abs() < 0.01,
        "a play aims at what shows: {:?}",
        shown.interact_rect
    );
}

#[test]
fn a_widget_stays_as_it_was_until_compose_tells_of_another() {
    let drawn = Layout {
        nodes: Some(vec![node(1, Role::Button, "Save")]),
        ..still()
    };
    let gone = Layout {
        nodes: Some(Vec::new()),
        ..still()
    };
    let stub = Stub::answering([Ok(drawn)]);
    let (mut harness, _) = alone(stub);
    harness.run_steps(3);
    harness.get_by_label("Save");
    stub.answers.lock().unwrap().push_back(Ok(gone));
    harness.step();
    assert!(harness.query_by_label("Save").is_none());
}

#[test]
fn what_the_scene_draws_next_is_the_same_whatever_is_on_the_stage() {
    let after = |nodes| {
        let layout = Layout {
            nodes: Some(nodes),
            ..still()
        };
        let next = Rc::new(Cell::new(egui::Id::NULL));
        let id = next.clone();
        let _harness = scene(Stub::answering([Ok(layout)]), move |ctx, ui| {
            let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
            id.set(ui.button("after").id);
        });
        next.get()
    };
    let crowd = vec![every_word(), every_word()];
    assert_eq!(after(Vec::new()), after(crowd));
}

#[test]
fn tab_goes_through_a_stage_on_its_way_through_the_scene() {
    let form = Form::new();
    let (mut harness, left) = between(form);
    harness.get_by_label("Collapse stage").focus();
    harness.step();
    for expected in ["Name", "Town", "after"] {
        harness.event(down(egui::Key::Tab));
        harness.step();
        let came_from_the_stage = expected != "Name";
        assert_eq!(
            left.borrow().is_empty(),
            came_from_the_stage,
            "one it has used is not gallery's, on the way to `{expected}`"
        );
        harness.run_steps(2);
        assert_eq!(focused(&harness).as_deref(), Some(expected));
    }
    assert_eq!(form.given(), [NAME, Focus::Elsewhere]);

    for expected in ["Town", "Name", "Collapse stage"] {
        stroke(&mut harness, egui::Modifiers::SHIFT, egui::Key::Tab);
        assert_eq!(focused(&harness).as_deref(), Some(expected), "and back");
    }
    assert_eq!(form.given(), [TOWN, Focus::Elsewhere]);
}

#[test]
fn a_tab_held_with_ctrl_leaves_a_stage_that_has_no_use_for_it_too() {
    let ctrl = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    for (from, modifiers, expected) in [
        ("Town", ctrl, "after"),
        ("Name", ctrl | egui::Modifiers::SHIFT, "Collapse stage"),
    ] {
        let (mut harness, _) = between(Form::new());
        harness.get_by_label(from).focus();
        harness.step();
        stroke(&mut harness, modifiers, egui::Key::Tab);
        assert_eq!(focused(&harness).as_deref(), Some(expected));
    }
}

#[test]
fn tab_goes_past_what_refuses_the_keys() {
    let (over, under) = ("Collapse stage", "after");
    for (refusing, on, back) in [
        (vec![NAME], "Town", "Town"),
        (vec![TOWN], "Name", "Name"),
        (vec![NAME, TOWN], under, over),
    ] {
        let form = Form::new();
        form.refusing.lock().unwrap().extend(&refusing);
        let (mut harness, _) = between(form);
        for (from, modifiers, expected) in [
            (over, egui::Modifiers::NONE, on),
            (under, egui::Modifiers::SHIFT, back),
        ] {
            harness.get_by_label(from).focus();
            harness.run_steps(2);
            stroke(&mut harness, modifiers, egui::Key::Tab);
            let came_to = focused(&harness);
            assert_eq!(came_to.as_deref(), Some(expected), "{refusing:?}");
            harness.step();
            assert!(!harness.ctx.has_requested_repaint(), "it comes to rest");
        }
    }
}

#[test]
fn what_is_typed_goes_to_the_stage_while_it_has_the_keys() {
    let form = Form::new();
    let (mut harness, left) = between(form);
    let typing = |harness: &mut Harness<'_>| {
        let press = down(egui::Key::ArrowLeft);
        let release = key(egui::Key::ArrowLeft, false, egui::Modifiers::NONE);
        let text = egui::Event::Text("ž".to_owned());
        let paste = egui::Event::Paste("b".to_owned());
        let events = [press, release, text, paste, egui::Event::Copy];
        harness.input_mut().events.extend(events);
        harness.step();
        form.typed()
    };
    assert_eq!(typing(&mut harness), [], "nothing has the keys");
    assert_eq!(*left.borrow(), [egui::Key::ArrowLeft]);

    harness.get_by_label("Town").focus();
    harness.step();
    assert_eq!(form.given(), [TOWN], "told once");
    let expected = [
        Keyed::Down(press("Left")),
        Keyed::Up(press("Left")),
        Keyed::Typed("ž".to_owned()),
        Keyed::Paste("b".to_owned()),
        Keyed::Copy,
    ];
    let expected = expected.map(|keyed| (0, TOWN, keyed));
    assert_eq!(typing(&mut harness), expected);
    assert!(left.borrow().is_empty(), "the stage has used it");
    harness.run_steps(2);
    assert_eq!(focused(&harness).as_deref(), Some("Town"));

    harness.get_by_label("after").focus();
    harness.step();
    assert_eq!(typing(&mut harness), [], "egui's own has them");
    assert_eq!(form.given(), [Focus::Elsewhere]);
}

#[test]
fn escape_leaves_a_stage_that_has_no_use_for_it() {
    let form = Form::new();
    let (mut harness, left) = between(form);
    harness.get_by_label("Name").focus();
    harness.run_steps(2);
    form.given();
    harness.event(down(egui::Key::Escape));
    harness.step();
    assert_eq!(*left.borrow(), [egui::Key::Escape], "gallery's to use");
    let escape = Keyed::Down(press("Escape"));
    assert_eq!(form.typed(), [(0, NAME, escape)], "but asked first");
    harness.step();
    assert_eq!(focused(&harness), None);
    assert_eq!(form.given(), [Focus::Elsewhere]);
}

#[test]
fn an_escape_in_the_frame_after_a_tab_is_the_stages_too() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    harness.get_by_label("Name").focus();
    harness.run_steps(2);
    form.typed();
    for pressed in [egui::Key::Tab, egui::Key::Escape] {
        harness.event(down(pressed));
        harness.step();
    }
    let expected = [(NAME, "Tab"), (TOWN, "Escape")];
    let expected = expected.map(|(focus, key)| (0, focus, Keyed::Down(press(key))));
    assert_eq!(form.typed(), expected);
    harness.step();
    assert_eq!(focused(&harness), None);
}

#[test]
fn a_composable_that_moves_its_focus_has_eguis_follow() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    for (focus, expected) in [
        (TOWN, Some("Town")),
        (NAME, Some("Name")),
        (Focus::Elsewhere, None),
        (Focus::Whole, Some("")),
    ] {
        form.focus(focus);
        harness.step();
        rest(&mut harness);
        assert_eq!(focused(&harness).as_deref(), expected, "{focus:?}");
    }
    let told = form.given();
    assert_eq!(told, [TOWN, Focus::Whole], "once each time it had none");
}

#[test]
fn a_composable_that_moves_its_focus_twice_in_a_row_keeps_it_there() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    for focus in [NAME, TOWN] {
        form.focus(focus);
        harness.step();
    }
    rest(&mut harness);
    assert_eq!(focused(&harness).as_deref(), Some("Town"));
    assert_eq!(form.given(), [TOWN]);
}

#[test]
fn a_composable_that_drops_the_keys_right_after_it_took_them_is_rid_of_them() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    for focus in [NAME, Focus::Elsewhere] {
        form.focus(focus);
        harness.step();
    }
    rest(&mut harness);
    assert_eq!(focused(&harness), None);
    assert_eq!(form.given(), []);
}

#[test]
fn a_field_given_the_keys_right_after_another_took_them_keeps_them() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    form.focus(NAME);
    harness.step();
    harness.get_by_label("Town").focus();
    harness.step();
    rest(&mut harness);
    assert_eq!(focused(&harness).as_deref(), Some("Town"));
    assert_eq!(form.given(), [TOWN]);
}

#[test]
fn a_field_that_asked_for_the_keys_as_a_tab_brought_them_is_told() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    harness.get_by_label("after").focus();
    harness.run_steps(2);
    form.focus(TOWN);
    harness.event(key(egui::Key::Tab, true, egui::Modifiers::SHIFT));
    harness.step();
    rest(&mut harness);
    assert_eq!(focused(&harness).as_deref(), Some("Town"));
    assert_eq!(form.given(), [TOWN]);
}

#[test]
fn a_field_that_was_pressed_is_told_of_the_press_alone() {
    let form = Form::new();
    let (mut harness, _) = between(form);
    let name = harness.get_by_label("Name").rect().center();
    click(&mut harness, name);
    rest(&mut harness);
    assert_eq!(focused(&harness).as_deref(), Some("Name"));
    assert_eq!(form.given(), []);
}

#[test]
fn a_composable_that_loses_the_keys_as_it_takes_them_is_told() {
    let form = Form::new();
    let takes = Rc::new(Cell::new(false));
    let mut harness = scene(form, {
        let takes = takes.clone();
        move |ctx, ui| {
            let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
            let button = ui.button("egui's");
            if takes.take() {
                button.request_focus();
            }
        }
    });
    form.focus(NAME);
    takes.set(true);
    harness.step();
    rest(&mut harness);
    assert_eq!(focused(&harness).as_deref(), Some("egui's"));
    assert_eq!(form.given(), [Focus::Elsewhere]);
}

#[test]
fn a_composable_that_takes_the_keys_leaves_a_field_of_eguis_its_own() {
    let form = Form::new();
    let mut text = String::new();
    let mut harness = scene(form, move |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
        ui.text_edit_singleline(&mut text).accessible_name("egui's");
    });
    let field = harness.get_by_label("egui's").rect().center();
    click(&mut harness, field);
    assert_eq!(focused(&harness).as_deref(), Some("egui's"));
    assert_eq!(form.given(), [Focus::Elsewhere], "told of any press");
    for focus in [Focus::Whole, NAME] {
        form.focus(focus);
        harness.step();
        rest(&mut harness);
        assert_eq!(focused(&harness).as_deref(), Some("egui's"), "{focus:?}");
        assert_eq!(form.given(), [Focus::Elsewhere], "it was refused");
    }
}

#[test]
fn a_composable_that_asks_for_the_keys_again_leaves_them_where_they_went() {
    let form = Form::new();
    form.clinging.store(true, Ordering::Relaxed);
    let text = Rc::new(RefCell::new(String::new()));
    let mut harness = scene(form, {
        let text = text.clone();
        move |ctx, ui| {
            let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
            let field = ui.text_edit_singleline(&mut *text.borrow_mut());
            field.accessible_name("egui's");
        }
    });
    let at = |harness: &Harness<'_>, label| harness.get_by_label(label).rect().center();
    let name = at(&harness, "Name");
    click(&mut harness, name);
    assert_eq!(focused(&harness).as_deref(), Some("Name"));
    let field = at(&harness, "egui's");
    click(&mut harness, field);
    form.typed();
    form.given();
    harness.event(egui::Event::Text("x".to_owned()));
    harness.run_steps(3);
    assert_eq!(focused(&harness).as_deref(), Some("egui's"));
    assert_eq!((&**text.borrow(), form.typed()), ("x", vec![]));
    assert_eq!(form.given(), [], "it is told once");

    click(&mut harness, name);
    assert_eq!(focused(&harness).as_deref(), Some("Name"), "a press is");
    harness.event(down(egui::Key::Escape));
    harness.run_steps(3);
    assert_eq!(focused(&harness), None, "Escape is no request of its own");
}

#[test]
fn two_tabs_back_in_one_frame_are_two_steps() {
    let (mut harness, _) = between(Form::new());
    harness.get_by_label("Town").focus();
    harness.run_steps(2);
    let back = key(egui::Key::Tab, true, egui::Modifiers::SHIFT);
    harness.input_mut().events.extend([back.clone(), back]);
    harness.run_steps(3);
    assert_eq!(focused(&harness).as_deref(), Some("Collapse stage"));
}

#[test]
fn a_tab_held_down_goes_past_all_that_refuse_the_keys() {
    for (from, modifiers, expected) in [
        ("Collapse stage", egui::Modifiers::NONE, "after"),
        ("after", egui::Modifiers::SHIFT, "Collapse stage"),
    ] {
        let form = Form::new();
        form.refusing.lock().unwrap().extend([NAME, TOWN]);
        let (mut harness, _) = between(form);
        harness.get_by_label(from).focus();
        harness.run_steps(2);
        harness.event(key(egui::Key::Tab, true, modifiers));
        harness.step();
        rest(&mut harness);
        assert_eq!(focused(&harness).as_deref(), Some(expected));
    }
}

#[test]
fn the_first_of_several_keys_that_leave_a_stage_decides() {
    let back = key(egui::Key::Tab, true, egui::Modifiers::SHIFT);
    for (first, expected) in [
        (back, Some("Collapse stage")),
        (down(egui::Key::Escape), None),
    ] {
        let (mut harness, _) = between(Form::new());
        harness.get_by_label("Name").focus();
        harness.run_steps(2);
        let events = &mut harness.input_mut().events;
        events.extend([first, down(egui::Key::Tab)]);
        harness.run_steps(3);
        assert_eq!(focused(&harness).as_deref(), expected);
    }
}

#[test]
fn a_key_used_where_it_is_moves_nothing() {
    for held_for in [1, 3] {
        for pressed in [egui::Key::Tab, egui::Key::ArrowDown, egui::Key::Escape] {
            let form = Form::new();
            form.absorbing.store(true, Ordering::Relaxed);
            let (mut harness, _) = between(form);
            harness.get_by_label("Name").focus();
            harness.run_steps(held_for);
            stroke(&mut harness, egui::Modifiers::NONE, pressed);
            let stays = focused(&harness);
            assert_eq!(stays.as_deref(), Some("Name"), "{pressed:?}");
        }
    }
}

#[test]
fn a_drag_over_a_label_takes_the_keys_from_a_stage() {
    let form = Form::new();
    let mut harness = scene(form, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
        ui.add(egui::Label::new("a label to select").selectable(true));
    });
    harness.get_by_label("Name").focus();
    harness.run_steps(2);
    let label = harness.get_by_label("a label to select").rect();
    let start = label.left_center() + egui::vec2(2.0, 0.0);
    let end = start + egui::vec2(40.0, 0.0);
    for event in [
        egui::Event::PointerMoved(start),
        primary(start, true),
        egui::Event::PointerMoved(end),
        primary(end, false),
    ] {
        harness.event(event);
        harness.step();
    }
    form.typed();
    harness.event(egui::Event::Copy);
    harness.step();
    assert_eq!(form.typed(), [], "the copy is of the label's text");
}

#[test]
fn a_press_takes_the_keys_to_where_it_lands() {
    let form = Form::new();
    let mut harness = scene(form, |ctx, ui| {
        let _ = ctx.compose_stage(ui, Stage::Fit, "first", Args::new());
        let _ = ctx.compose_stage(ui, Stage::Fit, "second", Args::new());
        let _ = ui.button("egui's");
        ui.add(egui::Label::new("a label").selectable(true));
    });
    let copied_from = |harness: &mut Harness<'_>| {
        form.typed();
        harness.event(egui::Event::Copy);
        harness.step();
        let typed = form.typed().into_iter();
        typed
            .map(|(stage, focus, _)| (stage, focus))
            .collect::<Vec<_>>()
    };
    let field = |harness: &Harness<'_>, stage| {
        let mut fields = harness.get_all_by_label("Name");
        fields.nth(stage).expect("one to a stage").rect().center()
    };
    assert_eq!(copied_from(&mut harness), [], "nothing was pressed");
    for stage in [0, 1, 0] {
        let at = field(&harness, stage);
        click(&mut harness, at);
        let stage = u32::try_from(stage).unwrap();
        assert_eq!(copied_from(&mut harness), [(stage, NAME)]);
        assert_eq!(copied_from(&mut harness), [(stage, NAME)], "again");
    }
    let button = harness.get_by_label("egui's").rect().center();
    click(&mut harness, button);
    assert_eq!(copied_from(&mut harness), [], "egui's was pressed");

    harness.get_by_label("egui's").focus();
    harness.step();
    let start = harness.get_by_label("first").rect().left_bottom() + egui::vec2(4.0, -4.0);
    let end = start + egui::vec2(15.0, 0.0);
    for event in [
        egui::Event::PointerMoved(start),
        primary(start, true),
        egui::Event::PointerMoved(end),
        primary(end, false),
    ] {
        harness.event(event);
        harness.step();
    }
    let selected = copied_from(&mut harness);
    assert_eq!(selected, [(0, Focus::Whole)], "text that a drag selected");

    let label = harness.get_by_label("a label").rect().center();
    for (at, expected) in [(start, vec![(0, Focus::Whole)]), (label, vec![])] {
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for button in [egui::PointerButton::Secondary, egui::PointerButton::Middle] {
            for pressed in [true, false] {
                harness.event(egui::Event::PointerButton {
                    pos: at,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                harness.step();
            }
            let copied = copied_from(&mut harness);
            assert_eq!(copied, expected, "clicked with {button:?}");
        }
    }
}

#[test]
fn a_disabled_stage_has_no_keys() {
    let form = Form::new();
    let enabled = Rc::new(Cell::new(true));
    let mut harness = scene(form, {
        let enabled = enabled.clone();
        move |ctx, ui| {
            ui.add_enabled_ui(enabled.get(), |ui| {
                let _ = ctx.compose_stage(ui, Stage::Fit, "form", Args::new());
            });
        }
    });
    harness.get_by_label("Name").focus();
    harness.step();
    enabled.set(false);
    harness.run_steps(3);
    assert_eq!(form.given(), [NAME, Focus::Elsewhere]);
    assert!(!harness.ctx.has_requested_repaint());

    form.focus(NAME);
    for _ in 0..3 {
        harness.event(egui::Event::Text("x".to_owned()));
        harness.step();
    }
    assert_eq!(form.typed(), [], "nor if its composable asks");
}

#[test]
fn a_disabled_component_takes_no_focus() {
    for (disabled, expected) in [(false, true), (true, false)] {
        let save = Node {
            focusable: true,
            disabled,
            ..node(1, Role::Button, "Save")
        };
        let drawn = Layout {
            nodes: Some(vec![save]),
            ..still()
        };
        let (mut harness, _) = alone(Stub::answering([Ok(drawn)]));
        harness.step();
        let widget = harness.get_by_label("Save").accesskit_node();
        let takes = widget.data().supports_action(accesskit::Action::Focus);
        assert_eq!(takes, expected, "disabled: {disabled}");
    }
}
