# Authoring scenes

Scene files sit next to the components they show. Each file declares a tree title with `scene_meta!`; its scenes are
`#[scene]` functions:

```rust
// src/button.scene.rs
use gallery::prelude::*;

scene_meta! { title: "Components / Button" }

#[scene("enabled")]
fn enabled(ctx: &mut SceneCtx, ui: &mut Ui) {
    stage!(ctx, ui, |ui| {
        ui.button("Save");
    });
}

#[scene("disabled")]
fn disabled(ctx: &mut SceneCtx, ui: &mut Ui) {
    stage!(ctx, ui, |ui| {
        ui.add_enabled(false, egui::Button::new("Save"));
    });
}
```

A scene takes two things: the `Ui` to draw into, and a `SceneCtx`. The `Ui` comes separately rather than on the context
so that stages go wherever widgets go — inside an `egui::Grid`, `ui.columns(..)`, a `Frame` or a `CollapsingHeader`.
(One exception: a stage does not wrap in `ui.horizontal_wrapped(..)`, since egui breaks a row on a size the widget
declares up front and a stage's isn't known until it has drawn.)

What else the context gives a scene:

- [Knobs and actions](knobs.md): controls in the right-hand panel, and lines in the Actions panel.
- [Catalog globals](globals.md): controls every scene shares, such as a theme or a language.
- [Drawing with your own renderer](custom-rendering.md): femtovg, raw glow, wgpu pipelines and textures of your own.

## Stages

The canvas is plain, so a scene reads as a **document**: headings and prose go straight onto `ui`, and each thing you
are demonstrating goes in a **stage** — on the checkerboard, so transparency and bounds read against the shell,
captioned with its size and collapsible. A pinned size is for a component that behaves differently depending on how much
room it has — a wrapping layout, anything with a breakpoint:

| `stage!`'s size argument | the stage is sized              |
| ------------------------ | ------------------------------- |
| omitted, or `fit`        | to fit its content              |
| `(300.0, 200.0)`         | to a pinned 300×200 viewport    |
| `(300, 200)`             | the same — integers convert too |
| `200`                    | to a 200×200 square             |
| `fill`                   | to whatever canvas is left      |
| `scroll`                 | to the canvas, and it scrolls   |

`fill` measures what is left where it is called, so a single `fill` gets the whole canvas while one placed after other
content takes only the remainder.

Stages retain the dark transparency backdrop by default, so existing scenes need no changes. A caller can use
`Stage::Fit.on_light()` or select dynamically with `.checkerboard(..)`, including from a typed catalog global.

A stage whose content runs past it scrolls rather than growing — `scroll` is `fill` that scrolls, and any other size
takes `.scrollable()`, as in `Stage::Fixed(egui::vec2(300.0, 200.0)).scrollable()`. The box stays the size it declared
and the content scrolls inside it; [`example.scene.rs`](../template/example.scene.rs) shows them running.

For the common case of one component at several sizes, `ctx.matrix(ui, &sizes, |ui, at| ..)` puts each on its own stage
in as many columns as the pane holds, aligned in a grid and reflowing as the window resizes —
[`matrix.scene.rs`](../template/matrix.scene.rs). `ctx.matrix_with(ui, &sizes, |ctx, ui, at| ..)` gives the same columns
with the staging left to the caller, for a cell that needs the context back — a knob of its own, or a staging method the
host added to `SceneCtx` itself.

## The tree

The title's slashes build the sidebar tree; the scenes are children:

```text
Components
╰─ Button
   ├─ enabled
   ╰─ disabled
```

A file with a single scene can mark it `#[scene(default)]` (or bare `#[scene]`); its group then shows as one flat entry
instead of a group with a lone child.

Within a group, scenes sort by `(order, name)`. Pin one with `#[scene("name", order = N)]` (lower first); scenes with no
`order` fall to the end, alphabetically. Folders stay in title order.

## Keyboard ownership

Focused widgets get Tab, Shift+Tab and Escape before gallery navigation, in normal and hot mode. Use egui's
`set_focus_lock_filter` to retain focus, then consume handled events through `ui.input_mut(...)`: the filter alone does
not claim them. Consume Escape before surrendering focus so it cannot also clear the gallery filter.

Unconsumed Tab/Shift+Tab cycle filtered scenes; unconsumed Escape clears the filter. In `TextEdit`, Tab traverses
widgets or indents code instead. Cmd/Ctrl+F, Cmd/Ctrl+B and Cmd/Ctrl+Shift+L/R remain [gallery's](window.md).

[`keyboard.scene.rs`](../template/keyboard.scene.rs) demonstrates capture, focus release and text editing, with the last
key shown in the panel and an Actions log. A scaffolded instance has it: `cargo run -- --hot --scene keyboard`.
