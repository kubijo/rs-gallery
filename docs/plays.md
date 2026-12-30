# Driving a scene with plays

Knobs set a scene's inputs; they cannot hover a button, focus a field or type into it. A play does that, the way a
person would, finding widgets by their accessible label or role rather than by where they happen to be drawn:

```rust
use gallery::prelude::*;

#[scene]
fn form(ctx: &mut SceneCtx, ui: &mut Ui) {
    let name = ctx.text("name", "");
    let saving = ui.make_persistent_id("saving");
    stage!(ctx, ui, |ui| {
        let label = ui.label("Name");
        let mut typed = name.get();
        let field = ui.text_edit_singleline(&mut typed);
        if field.labelled_by(label.id).changed() {
            name.set(typed);
        }
        let now = ui.input(|input| input.time);
        if ui.button("Save").clicked() {
            ui.data_mut(|data| data.insert_temp(saving, now));
            action(format!("saving {}", name.get()));
        }
        if let Some(since) = ui.data(|data| data.get_temp::<f64>(saving)) {
            if now - since < 0.5 {
                ui.ctx().request_repaint();
            } else {
                ui.label(format!("Saved {}", name.get()));
            }
        }
    });
}

#[play(form)]
fn saves_after_a_moment(p: &mut Play) -> PlayResult {
    p.fill("Name", "Ada")?;
    p.expect("Name").to_have_value("Ada")?;
    p.click(By::button().label("Save"))?;
    p.expect_action("saving Ada")?;
    p.step("the save lands", |p| p.expect("Saved Ada").to_exist())
}
```

A scene can have several plays, each known by its function's name. `#[play(form, video = "off")]` keeps a play's test
from leaving a [video](testing.md#videos).

A play runs in three places: a [capture](#capturing-a-play), which keeps the picture it leaves or
[records](recording.md) it; the [window](#watching-a-play-in-the-window), to watch it; and the
[catalog's tests](testing.md), which also compare its [snapshots](snapshots.md).

## What a play does

A bare string is a label; `By` narrows by role, a label fragment or a value when that alone is ambiguous, and
`By::button()`, `slider()`, `checkbox()`, `combo_box()` and `text_input()` start from a role, and `By::new().role(…)`
from any other. A slider's number field has the slider's name, so a play means one of them by its role:
`By::slider().label("Volume")`. What is in a composable [from Kotlin](kotlin.md#in-plays-and-snapshots) is found the
same way.

A gesture waits, a frame at a time, for exactly one widget to match, and fails naming what was on screen if none does;
`set_wait_frames` sets how long, 60 frames by default. A play's frame is a 60th of a second of the scene's clock
(`PLAY_FRAME_SECONDS`), headless and in the window alike, so the default wait is a second of it wherever the play runs;
a recording's frames are its own, at the rate it records.

| Call                   | Does                                                             |
| ---------------------- | ---------------------------------------------------------------- |
| `click(by)`            | clicks the widget with the primary button                        |
| `hover(by)`            | moves the pointer onto it                                        |
| `drag(by, [x, y])`     | presses where a click would, moves by so many points and lets go |
| `scroll(by, [x, y])`   | scrolls the content under it by so many points                   |
| `focus(by)`            | gives it keyboard focus, as assistive technology would           |
| `fill(by, text)`       | focuses it and replaces what it holds                            |
| `type_text(text)`      | types into whatever has focus                                    |
| `press("Shift+Tab")`   | presses and releases a key, its modifiers held                   |
| `idle(frames)`         | draws so many frames with no input                               |
| `wait_for(ready)`      | draws frames until `ready`, a closure over the play, holds       |
| `set_knob(key, value)` | holds a knob at a value, written as `--knob` takes it            |

`press` takes a shortcut as written — `"Enter"`, `"Shift+Tab"`, `"Cmd+A"` — by egui's key names and `Cmd`, `Ctrl`, `Alt`
and `Shift`, in any case; plays press keys as Linux and Windows do, so `Cmd` and `Ctrl` are one key. A typo fails the
press, suggesting the name it most likely meant. `press_with(modifiers, key)` takes egui's own `Modifiers` and `Key`,
which the prelude brings along with `Role`.

A pointer gesture aims at the middle of what shows of its widget, and fails at once if none of it does, scrolled away or
past the canvas's edge. Scroll it into view first, with `scroll` at a widget that does show, as `scroll` aims like any
other pointer gesture. It fails too, naming what covers it, if a window or popup lies over the point it aims at, which
would take the gesture instead.

Each gesture is a fixed sequence of frames — a click is a move, a frame held still to see what lies under the pointer, a
press, a release and a frame to settle — so a play draws the same frames on any machine. Drags ease in and out.
`set_pace` sets how many frames drags, scrolls and typing take, how many the scene rests after each gesture, and whether
gestures aim off-centre: quick and dead centre by default, `Pace::showcase()` for a recording someone watches (at 60
fps, a drag in ¾ s, 20 characters a second, ½ s of rest, each gesture near its widget's middle at a point its label
fixes).

Two clicks in a row are a double click at the default pace. At `Pace::showcase()` they are two single ones, as egui
allows 0.3 s between them and the rest is longer: set `rest_frames: 0` for the pair.
[Slowed in the window](#watching-a-play-in-the-window), they are two single ones at any pace.

`step` names part of the script and takes the blame for any panic in it. `set_knob` holds its knob over whatever the
recipe set. A held scene knob, the recipe's or the play's, refuses the scene's own `set`; a `set_knob` value that never
lands fails the play.

`query(by)`, `get(by)` and `query_all(by)` hand back the widgets a locator matches, and `actions()` what the scene has
reported through `gallery::action`, for a `wait_for` or an `expect_value` to read.

## What a play expects

`p.expect(by)` checks the widget `by` matches, drawing frames until the check holds — within the play's wait budget, or
`.within(frames)` — so no check needs a wait around it:

| Matcher                                      | Holds when                                |
| -------------------------------------------- | ----------------------------------------- |
| `to_exist`, `to_be_absent`                   | one widget matches; none does             |
| `to_have_count(n)`                           | as many match                             |
| `to_have_value`, `to_have_label`             | its value or accessible name matches      |
| `to_have_description`, `to_have_placeholder` | its description or empty-field text does  |
| `to_have_numeric_value`                      | a slider's or drag value's number matches |
| `to_be_focused`                              | it has keyboard focus                     |
| `to_be_disabled`, `to_be_enabled`            | as named                                  |
| `to_be_checked`, `to_be_partially_checked`   | a checkbox is on, or mixed                |
| `to_be_selected`, `to_be_expanded`           | as named                                  |
| `to_be_visible`, `to_be_hidden`              | it has a place on screen; none, or absent |

[`checks.scene.rs`](../template/checks.scene.rs) is the reference: a form whose play passes every matcher in turn.
egui's own widgets report a placeholder, focus, disabled, checked and a value, the text of `on_hover_text` as their
description, and a `CollapsingHeader` whether it is expanded; one drawn with `add_visible(false, …)` is absent. A widget
that has more to say does it itself, as that scene's do:
`ui.ctx().accesskit_node_builder(response.id, |node| node.set_expanded(open))`.

`.not()` expects the opposite, and `.because("…")` puts the check in the play's own words. A plain value means equality;
anything else is one of googletest's matchers, re-exported as `gallery::matchers`:
`to_have_value(contains_substring("Ad"))`, `to_have_numeric_value(gt(0.0))`, `to_have_count(all![gt(1), lt(5)])`.
`p.expect_value(|p| …, matcher)` polls any value the play can compute, and `p.expect_action(…)` waits for the scene to
report an action through `gallery::action`. A failure says what was expected, what was found, and points at the line; a
plain `assert!` still fails its step, without the two.

## Soft checks

A check that fails ends its play, so those after it don't run, though what they'd find may point to the cause: was only
the action wrong, or what the scene shows too? After `soft()` a check that fails lets the play go on, and the play fails
at its end:

```rust
use gallery::prelude::*;

#[scene]
fn lamp(ctx: &mut SceneCtx, ui: &mut Ui) {
    let brightness = ctx.slider("brightness", 70.0, 0.0, 100.0, 1.0);
    stage!(ctx, ui, |ui| {
        if ui.button("Brighter").clicked() {
            brightness.set(brightness.get() + 10.0);
            action(format!("brightness {}", brightness.get()));
        }
        ui.label(format!("{}%", brightness.get()));
    });
}

#[play(lamp)]
fn brightens(p: &mut Play) -> PlayResult {
    p.click("Brighter")?;
    p.soft().expect_action("brightness 80")?;
    p.soft().expect("80%").to_exist()?;
    p.soft().expect(Canvas).to_match_screenshot("brighter")
}

#[track_caller]
fn is_at(p: &mut Play, percent: u32) -> PlayResult {
    p.expect_action(format!("brightness {percent}"))?;
    p.expect(format!("{percent}%")).to_exist()
}

#[play(lamp)]
fn brightens_twice(p: &mut Play) -> PlayResult {
    p.click("Brighter")?;
    p.softly(|p| is_at(p, 80))?;
    p.click("Brighter")?;
    p.softly(|p| is_at(p, 90))
}
```

`soft()` goes before `expect`, `expect_value` and `expect_action` alike, and `.not()`, `.because()` and `.within()`
chain as ever. A failed one returns `Ok`, and marks the steps it is in as failed. The play's failure then names each
with its step and its line, and last what ended the play, if something did. Only a check's verdict is soft: a gesture
that fails, a panic or a frame that can't be drawn still ends the play, as does `wait_for`. A frame that was drawn but
can't be made into a picture to compare, as it is larger than the renderer allows, fails its check alone.

`softly` makes every check in it soft, those of a helper like `is_at` too. With `#[track_caller]` on a helper, a failure
points at the line that called it rather than at one inside it.

Leave a check hard when later ones rely on it. If a click opens a dialog, check outside `softly` and without `soft()`
that the dialog is there: when it isn't, every check of what is in it fails too, each after waiting out its whole budget
of frames.

## Capturing a play

A shot captures the state a play leaves behind:

```bash
just play form saves_after_a_moment /tmp/saved.png
```

```toml
[[shot]]
name = "saved"
scene = "form"
play = "saves_after_a_moment"
trace = "always" # optional; "failing" unless set
```

While a capture runs, each play's log — its steps, gestures and checks, with the frames each drew — shows on stderr. On
a terminal the running play's tree is redrawn in place, and a play that passed folds to one line; through a pipe, in CI,
on a dumb terminal or under an agent's harness each play is printed once it is over, the same lines without redrawing.
`--steps` keeps a passing play's whole tree, as a single `--play` always does; `--log live|linear|off`, or
`GALLERY_LOG`, overrides the choice for a harness that pretends to be a terminal. `gallery.toml`'s `[plays]` sets both
for every run, below the flags and `GALLERY_LOG`: `steps = true`, `log = "linear"`. `GALLERY_LOG_PACE=300` holds each
live redraw for 300 ms, slow enough to follow a run or record it.

A play that fails does not stop the run: the other shots still run, the summary marks each shot passed or failed, and
each failure follows in a panel that names the step and shows the play's own failing line. A failed play keeps a
screenshot after every step in a directory beside the shot, `renders/saved.steps/01-fill-name.png` and on, which
`trace = "always"` keeps for a passing play too. The run exits non-zero. The report's `play` gives its `steps` and its
whole `log`, each check with what it expected and found; `failed_shots` adds the `check` that failed, and under
`also_failed` what failed after it, when [soft checks](#soft-checks) let the play go on.

A capture makes pictures and recordings, at whatever size, scale and knobs its shots ask for. What a play expects still
has to hold, as that is also how a play waits; its [snapshots](snapshots.md) are not compared, and its log says so.

Screenshots show no pointer, as a real one doesn't; a [recording](recording.md) draws it. What it does shows in both: a
play that ends on a hover leaves the widget hovered in the final shot.

[`form.scene.rs`](../template/form.scene.rs) and [`keyboard.scene.rs`](../template/keyboard.scene.rs) carry plays to
start from.

## Watching a play in the window

A scene with plays shows an Interactions section under its canvas: its plays on the left, in a list widened by its edge,
where picking one shows it and its green button runs it on the live canvas from a fresh scene (knobs at their defaults,
and the widgets the scene draws in its own `Ui` with no memory; state kept under a global id, such as an
`egui::Window`'s, carries over), the running one marked orange in its place, and the run on the right. Its log fills in
as it goes, the same tree the terminal shows, and each failure says why, in which step, from which line, with what was
on screen.

While a play runs, the window is the play's: the scene's header turns orange in place of its toggles and names the play,
its step and its progress; the canvas is outlined; the play's pointer is drawn where it is, as a recording draws it,
pressed while it holds a button; none of your pointer or keyboard reaches the window, and its shortcuts wait. A link the
play clicks isn't opened. Space pauses the play once its gesture is over, Space again resumes it, and Esc stops it.
Paused, your pointer works anywhere but the canvas: Resume, Step to the next step's end, Restart and Stop are buttons
then, and once the play is over, Run again repeats it and Reset clears it. The canvas never moves under a play that is
going: the panels around it and the window keep their size, and can be sized again while it is paused, as a play resumed
aims afresh. The panels stay open and the global knobs hold still until it is over. A play takes over with nothing of
yours held down, lets go of what it held when it stops, and hands your modifiers back. New scene code under `--hot`, or
a reloaded composable, runs the last play again. Pop out moves the section into a window of its own, whose buttons work
while the play goes on.

A step in the run's log is a button: a click stands the play paused at that step's end. For a step already over the play
runs again from the start, at full speed whatever its pace is set to; for one still ahead it plays on from where it is.
The steps ahead are listed dimmed, as the play's longest run so far logged them. To watch a step happen, go to the one
before it and Step. Resume, Step, a pause or a stop on the way there end the errand.

A play is over in a second or two, too fast to follow, so the section's header has a slider to slow it by, its speed
shown on hover: at a half, a quarter or an eighth each of the play's frames takes two, four or eight times as long, and
the play rests before each gesture and at each step's end. The rest that `set_pace` puts after a gesture isn't slowed. A
click stays a click, and the play draws the frames it would at full speed. A click on the speed it reads, or a double
click on the slider, goes back to full speed. The pace can be changed while a play is paused, or from the popped-out
window as it goes. It is the window's alone and lasts as long as the window is open: a test, a capture and a recording
run as they always did.

A live run is for watching and debugging; the headless run's verdict is the one that counts. At full speed a play's
frame takes a 60th of a second of the window's clock on any display, as many of its frames as that is, so a scene that
keeps time sees what it does headless. Slowed, the scene's clock still runs at its own speed, so a wait that runs out at
full speed may not slowed. A screenshot or tree check is skipped, showing its committed reference instead.

## Known limits

What egui, egui-winit or the platform leave out of gallery's reach:

- A panic in gallery's own code under a scenes-dylib play, such as inside `egui_kittest`'s frame step, aborts the run
  after printing its message. A panic can only be caught by the `std` that raised it, and catching it on gallery's side
  would also catch the scene's own panics, raised by the dylib's `std`, and abort on those instead.
- A live play stopped mid-drag lets go after moving its pointer past egui's click distance and back, so no click lands
  and the widget ends where it was; a scene reading raw pointer moves still sees that move.
- After a live play, a key it kept from the window drops the text typed with its next repeat. A dead key egui-winit
  names by where it sits, such as `=` on a Czech layout, and Numpad 5 with NumLock off look like keys that type, so text
  from a key egui has no name for, right behind one of them in the same frame, is dropped with it.
- Ctrl+V pressed during a live play with the clipboard empty reaches gallery as nothing at all, so V held past the
  play's end with Ctrl let go of repeats as a fresh press and types "v".
- A clipboard shortcut a live play took is let go of by a release of any key that makes it, as egui-winit's cut, copy
  and paste events don't say which key did: Ctrl+C held past the play's end, Ctrl let go of and Insert tapped (on
  Windows; a dedicated Copy key elsewhere) lets C's next repeat type "c".
- A link a live play clicked opens in the browser if its component only follows it once the play is over, more than a
  frame later: it can't be told from one you clicked.
- A pointer gesture looks for what covers its widget among egui's areas, by their rects. A widget that a bare `Area`
  places outside its own rect, as `ui.place` can, isn't seen over what lies beneath it there: a gesture aimed at the
  widget beneath goes to it instead, and the play fails at its next check, not at the gesture.
- `scroll` passes at a widget on a layer made by hand, with `UiBuilder::layer_id`, though a `ScrollArea` on that layer
  ignores the wheel: egui finds the pointer over the area beneath, and that scroll area can't be told from one on the
  area beneath, which does scroll. A disabled widget's tooltip on such a layer stays shut for the same reason.
