# Snapshots

A [play](plays.md) can compare what it sees against a committed reference: the canvas as an image, or its accessibility
tree as text. Both are judged in the [catalog's tests](testing.md).

## Comparing screenshots

In the [catalog's tests](testing.md), `p.expect(Canvas)` checks the canvas against a reference image — the scene's
content and any popup or window over it. A canvas too small for them grows to hold them, and the play goes on with it
grown:

```rust
use gallery::prelude::*;

#[scene]
fn form(ctx: &mut SceneCtx, ui: &mut Ui) {
    let saved = ctx.toggle("saved", false);
    stage!(ctx, ui, |ui| {
        if ui.button("Save").clicked() {
            saved.set(true);
        }
        if saved.get() {
            ui.label("Saved");
        }
        ui.menu_button("More", |ui| ui.button("Discard"));
    });
}

#[play(form)]
fn saves(p: &mut Play) -> PlayResult {
    p.click("Save")?;
    p.expect(Canvas).to_match_screenshot("saved")?;
    p.click("More")?;
    p.expect(Canvas)
        .to_match_screenshot(Screenshot::named("menu-open").tolerance(400))
}
```

References sit beside the play's file, by module, play and the check's name, one per renderer, since wgpu and glow never
draw a pixel alike: `__snapshots__/form/saves/saved.wgpu.png`. The check's name is lower-cased and dashed, `"Menu open"`
as `menu-open`; the module and the play are as written. Of two scene files with one name the second in the build is
numbered, as `form_1`, so adding or renaming one can move the other's references. The tests run every play at 1280×720
and scale 1 with the scene's own knobs and the catalog's own `prose_scale`, so a reference means one thing.

A canvas that already matches passes without drawing a frame. Otherwise frames are drawn until the scene stops asking
for them, as a shot's `settle` does, and that frame is judged. A canvas not settled when the wait budget runs out is
judged as it is, says so, and is never taken as a reference: a scene that animates for ever can only pass against one it
already has.

A check with no reference yet fails, as does one that differs past its budget, and leaves what it saw as
`saved.wgpu.new.png`, with a `.diff.png` marking each pixel that differs in red over the reference in grey. There is no
diff if the two differ in size: the failure then gives both sizes. Look at what it saw, then take that with
`UPDATE_SNAPSHOTS=1 just test`; `UPDATE_SNAPSHOTS=force` retakes every reference that differs at all, within budget or
not. The variable takes the values `egui_kittest` gives it. A play that fails on something else keeps the references it
took, and its failure lists them: look at each before committing it, as it may show what went wrong.

A catalog ignores the leftovers with `**/__snapshots__/**/*.new.*` and `**/__snapshots__/**/*.diff.*` in its
`.gitignore`. As these come and go, cargo does not watch a scenes' directory with snapshots beneath it, only the scene
files: one added there is found with the next edit to another.

The budget is set once in `gallery.toml`, and per renderer over it; a check's own `Screenshot` outranks both:

```toml
[snapshots]
threshold = 0.1 # how far apart two pixels' colours may be and still count as alike, 0 to 1; the default
tolerance = 0 # how many pixels may differ; the default

[snapshots.wgpu]
tolerance = 200 # GPUs differ from each other and from CI's software Vulkan
```

A pixel that differs only as antialiasing does is not counted, and is yellow in the diff; `threshold = 0` counts every
pixel. A failure says what the comparison came to, `312 pixels differ, 400 allowed`, and lists the reference, what was
seen and the diff. It ends the play, unless the check is [soft](plays.md#soft-checks).

A check that passes with pixels differing, within its budget, is *tolerated*: it passes, and says so, marked `≈` with
how many differ, in the terminal, the JSON report and the HTML report, whose filter picks out the tests it passed. A
drift that is starting shows before it fails.

## Comparing what a scene says

An AccessKit snapshot compares the accessibility tree instead: what the scene says rather than how it is drawn. Colours,
fonts and drivers leave it alone, and a change reads as lines in a review. It is of the canvas, or of one widget and
what is inside it:

```rust
use gallery::prelude::*;

#[scene]
fn form(ctx: &mut SceneCtx, ui: &mut Ui) {
    let name = ctx.text("name", "");
    let label = ui.label("Name");
    let mut typed = name.get();
    let field = ui.text_edit_singleline(&mut typed);
    if field.labelled_by(label.id).changed() {
        name.set(typed);
    }
    let settings = egui::Window::new("Settings").collapsible(false);
    settings.show(ui.ctx(), |ui| ui.checkbox(&mut true, "Newsletter"));
}

#[play(form)]
fn says_what_is_filled_in(p: &mut Play) -> PlayResult {
    p.fill("Name", "Ada")?;
    p.expect(Canvas).to_match_accesskit_snapshot("saved")?;
    p.expect("Settings").to_match_accesskit_snapshot("settings") // a window, by its title
}
```

The reference is JSON in the shape `egui_inspection_tools` gives a tree for `egui_mcp`, without its ids and with the
states it leaves out, named as AccessKit names them. This is `saved`:

```json
[
  {
    "role": "Label",
    "value": "Name"
  },
  {
    "role": "TextInput",
    "label": "Name",
    "value": "Ada",
    "focused": true
  },
  {
    "role": "Window",
    "label": "Settings",
    "children": [
      {
        "role": "CheckBox",
        "label": "Newsletter",
        "toggled": "True"
      }
    ]
  }
]
```

A widget may also have `numeric_value` with its `min_` and `max_`, `selected`, `expanded`, `disabled`, `read_only`,
`required`, `placeholder` and `description`. What groups others and says nothing itself, what is hidden, and a window's
resize handles are left out.

It waits, fails and is taken as a screenshot is, into `saved.accesskit.json`, one for both renderers; a formatter may
lay it out as it likes. A failure shows the lines that changed, and `.diff.txt` keeps them. `.not()` has no meaning for
it and fails.
