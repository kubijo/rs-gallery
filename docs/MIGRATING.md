# Migrating

## From 0.17

### egui 0.38

Scenes reach egui through gallery, so they move with it; a host that declares egui itself moves its own version too, and
so does any crate built on egui that the scenes use. Drawing code of your own can stay: wgpu is still 30, and eframe's
glow 0.17.

egui needs `unicode-properties` 0.1.5. If another crate, such as rustybuzz, keeps your lockfile at 0.1.4, cargo fails to
select a version for it until you update it too:

```bash
cargo update -p gallery -p gallery-build -p unicode-properties
```

What egui renamed is in its notes on [0.37](https://github.com/emilk/egui/releases/tag/0.37.0) and
[0.38](https://github.com/emilk/egui/releases/tag/0.38.0). Most often met:

| Before                                  | After                                                  |
| --------------------------------------- | ------------------------------------------------------ |
| `egui::WidgetType::Button`              | `egui::Role::Button`, and the renames below            |
| `egui::Id::new("list")`                 | `egui::Id::unique("list")`                             |
| `"list".into()` for an `Id`             | `egui::Id::unique("list")`                             |
| `ui.id()`                               | `ui.scope_id()`                                        |
| `ui.memory(\|m\| m.area_rect("menu"))`  | `ui.memory(\|m\| m.area_rect(id))`, with an `Id`       |
| `scroll.state.offset`                   | `scroll.state.clamped_offset()`                        |
| `visuals.code_bg_color`                 | `visuals.code.bg_color`                                |
| `image.size`, `image.pixels`            | `image.resolution()`, `pixels()` and `pixels_mut()`    |
| `egui::Atom::custom(id, size)`          | `egui::Atom::custom(IdSalt::new("icon"), size)`        |
| `Event::MouseWheel { unit, delta, … }`  | the same with a `source`, as `MouseWheelSource::Wheel` |
| `Screenshot(data)`, `Event::Screenshot` | `Screenshot(callback)`, which is handed the image      |

`WidgetType` still compiles, deprecated, for the roles that kept their name. These didn't:

| `WidgetType`       | `Role`               |
| ------------------ | -------------------- |
| `Checkbox`         | `CheckBox`           |
| `TextEdit`         | `TextInput`          |
| `DragValue`        | `SpinButton`         |
| `ColorButton`      | `ColorWell`          |
| `CollapsingHeader` | `DisclosureTriangle` |
| `SelectableLabel`  | `Button`             |
| `Panel`            | `Pane`               |
| `ResizeHandle`     | `Splitter`           |
| `Other`            | `Unknown`            |

A play can fail where it passed:

- `By::button().label("Advanced")` no longer finds a collapsing header, which is a `Role::DisclosureTriangle`;
- a bare `"Volume"` matches a slider named by `labelled_by` twice, as its number field now has that name too:
  `By::slider().label("Volume")`;
- a widget without a name now takes its hover text for one, so `"Settings"` also matches an icon button that says so;
- `By::new().role(Role::Label)` no longer finds a link, which is a `Role::Link`;
- a widget drawn with `add_visible(false, …)` is gone from the tree, so `to_exist` fails and `to_be_absent` holds;
- a widget `labelled_by` a label so hidden can't be found, not even by role, and fails every look-up by name in its
  scene and any snapshot of the scene's whole tree: name the widget with `accessible_name` instead;
- a click on "Collapse stage" fails in a test as out of sight, as tests draw stages [without their caption](testing.md).

References need taking again:

- images, as egui's rows are taller, its dark theme's buttons darker, and its inline code and tables look different, and
  as a catalog's tests now draw stages [without their caption](testing.md);
- accessibility trees, where popups, menus and tooltips have roles of their own and sit under what opened them, hover
  texts are descriptions, and a resizable panel has its edge, a `Splitter` named "Resize panel". A stage's "Collapse
  stage" button is no longer in them.

Some of what egui and eframe did unasked is behind features now. Gallery turns them on; an app built without it names
them itself:

- egui's `monochrome_emoji_fonts`, for emoji;
- if it turns eframe's default features off, egui's `default_fonts`, without which all text is boxes, and eframe's
  `clipboard`, without which copy and paste stay inside the window.

### googletest 0.15

`gallery::matchers` are written as before. A catalog with a matcher of its own moves its googletest to 0.15, and hands
the matcher a reference to what it checks: `fn matches(&self, actual: &T)`, and the same for `explain_match`.

### The pace of plays

`Pace` has a new field, `rest_frames`: how many frames the scene runs on after each gesture. One written out in full
needs it, and goes on as before with `rest_frames: 0`, or with `..Pace::default()` at its end.

`Pace::showcase()` now rests for half a second. A play at that pace takes longer, and:

- its recording stops twice after a step, as it also holds the step's last frame: record it with `hold = 0` in `record`,
  or with `--record-hold 0`, which the `showcase` recipe of an existing instance's `justfile` needs too;
- the [video of its test](testing.md#videos) is 2 s longer for each gesture, as it shows every frame at 15 a second;
- two clicks in a row are no longer a double click;
- what the scene does by itself goes on meanwhile, so a message that closes after a moment may be gone before the play
  looks for it;
- a `p.idle(…)` that let an animation end after a gesture may have nothing left to wait for.

`Pace { rest_frames: 0, ..Pace::showcase() }` is the pace it was.

### Plays registered by hand

`PlayEntry` has a new field, `video`: which [videos](testing.md#videos) the catalog's tests keep of the play. One
written out by hand needs it, and goes on as before with `video: None`. `#[play]` sets it by itself.

### The window's own process

`gallery::launch!` now runs the window as a child process, to open it again [after a crash](window.md#crashes). A host
that does nothing else, as the template's, needs no change. Otherwise:

- a host's own code around the macro runs in both processes, so what only one can have, such as a port or a lock, fails
  in the second: move it into the macro's setup closure, which the waiting process never runs;
- a debugger started on the host has the waiting process, which draws nothing: pass `--one-process`;
- the window's process gets no input, so a host that reads stdin before the macro waits there for good and opens no
  window, unless it is run with `--one-process`.

Headless runs, `--frames` and hosts that call `gallery::run` are one process, as they were.

## From 0.16

### Knob handles

`ctx.slider`, `toggle`, `text`, `color`, `select`, `radio`, `buttons` and `pad2d` return a `Knob<T>` handle: `get()`
reads it, `set(value)` writes it, snapped as its control would, from anywhere in the frame, a change callback included.

| Before                                                  | After                                                   |
| ------------------------------------------------------- | ------------------------------------------------------- |
| `let n = ctx.slider("n", 1.0, 0.0, 9.0, 1.0);`          | `let n = ctx.slider("n", 1.0, 0.0, 9.0, 1.0).get();`    |
| `ctx.set_slider`, `set_toggle`, `set_text`, `set_color` | `knob.set(value)` on the accessor's handle              |
| `ctx.set_select("mode", "auto")`                        | `mode.select("auto")`                                   |
| `ctx.set_select_index("mode", i)`                       | `mode.set(i)`                                           |
| `ctx.set_pad2d("aim", x, y)`                            | `aim.set(Pad2D { x, y })`                               |
| `gallery::Knob::Slider { .. }`, `&mut [Knob]`           | `gallery::KnobState::Slider { .. }`, `&mut [KnobState]` |

What behaves differently:

- `set` returns `false` for a value the knob can't take, not for a missing label: it always reaches its own knob.
- A handle is for its frame; kept longer, it refuses writes.
- In a capture, a knob the recipe or a play's `set_knob` holds refuses writes too, so the scene draws the held value and
  a `settle` shot settles; a catalog global it holds still takes `set_global`.
- A write stores what the panel's control would. A slider snaps as egui does, with no clamp after, so a step that
  doesn't divide the range can land past `max`: `set(10.0)` on `0..=1` step `0.4` stores `1.2`, where `set_slider`
  stored `1.0`. A colour goes through HSVA as the picker does, which changes only an invalid premultiplied colour.

### `just` recipes in modules

| Before                                                  | After                                      |
| ------------------------------------------------------- | ------------------------------------------ |
| `just validate`, `format`, `snapshots`, `audit`, `docs` | `just dev::validate`, `dev::format`, …     |
| `just outdated`, `profile`, `upgrade*`                  | `just dev::outdated`, `dev::profile`, …    |
| `just wgpu`, `femtovg`, `plays`, `shell-scenes`         | `just demo::wgpu`, `demo::femtovg`, …      |
| `just tag`, `just release-check`                        | `just release::tag`, `just release::check` |

### Catalog tests in an existing instance

A new instance has them; an older one gains them by copying from the template:

- `tests/scenes.rs` and its `[[test]]` entry in `Cargo.toml`;
- the `[profile.dev.package]` of the template's `Cargo.toml`, which makes recording a failing play cheaper;
- the `test` and `play` recipes of the template's `justfile`.

See [Testing a catalog](testing.md).
