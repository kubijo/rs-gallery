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
declares up front and a stage's isn't known until it has drawn. [`ctx.flow`](#laying-out-several-stages) is the row that
wraps.)

What else the context gives a scene:

- [Knobs and actions](knobs.md): controls in the right-hand panel, and lines in the Actions panel.
- [Catalog globals](globals.md): controls every scene shares, such as a theme or a language.
- [Drawing with your own renderer](custom-rendering.md): femtovg, raw glow, wgpu pipelines and textures of your own.

## Prose

The canvas is plain, so a scene reads as a **document**: prose between its stages, written as Markdown.

```rust
use gallery::prelude::*;

#[scene]
fn round(ctx: &mut SceneCtx, ui: &mut Ui) {
    ctx.prose(
        ui,
        "
        ## How much the mask covers

        Wholly unless told: `mask_opacity(0.82)` leaves the corners showing through.

        | opacity | corners       |
        | ------: | ------------- |
        |     1.0 | covered       |
        |    0.82 | faintly there |
        ",
    );
    let round = Stage::from(120).padding(0).mask(Mask::Circle);
    ctx.stage(ui, round.mask_opacity(0.82), |ui| {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, egui::Color32::DARK_GREEN);
    });
}
```

It draws headings, paragraphs, bullet, numbered and task lists, block quotes, tables, rules and fenced code, with
emphasis, strong, `code`, struck-out text and links inside them. A fence marked `rust`, `rs` or `json` is coloured as
the test report colours code; one in another language, or in none, is set plain. Images and raw HTML have no look and
show as their text. A heading has three looks, and one deeper than the third is set as the third. The indentation the
lines share is taken off first, so the text can sit indented with the code around it.

Formulas are written in LaTeX: `$…$` inline, and `$$` on a line of its own either side, or a fence marked `math`, for a
block of its own. They are typeset by [latex-rust](https://crates.io/crates/latex-rust) in STIX Two Math, in the primary
text colour unless the formula sets its own with `\color`; in a block quote it is dimmed with the quote, and in a link
it is the link's colour and opens it. A paragraph with a formula taller than a line of it, a fraction say, has every
line as much taller as that formula needs, and the formula on the baseline of the copy beside it. A formula that cannot
be typeset is shown as its source instead, with the error under a block formula and on hover over an inline one. Two
dollar signs on the same line are read as a formula, so write a literal dollar as `\$`. A formula in a table cell is
shown as its source.

Prose is a block of its own wherever it is called. At a scene's root, which runs top to bottom, it stacks with the
stages. In a row that wraps it takes a whole row, ending the one before it. Inside one block of a
[`ctx.flow`](#laying-out-several-stages) it is as wide as that block, which is the author's to choose and rarely what a
row of stages wants: name a stage on the stage itself.

A paragraph wraps at a width that reads, about 70 characters, however wide the pane is. A table's columns are as wide as
their content and set left, right or middle as its row of dashes says; a table and a code block may run wider than a
paragraph. A table too wide for its place narrows its wide columns, and scrolls sideways once none can give more. A
fence is a band across the whole pane with its lines on the prose's left edge, headed by its tag as written when it has
one, so a capture of a scene with one is as wide as its canvas; prose given a narrower place, a `ctx.flow` block say,
keeps the band to that place. A link you click opens in the browser, in a paragraph or in a table's cell, and a
selection runs through a table as through the text around it; copied, it has a list's numbers in it and neither a bullet
nor a formula. Prose is set in the shell's type, whatever the staged component is styled as, on fills of its own for a
dark style and for a light one. A screen reader is told what is a heading and of which level, a list and its items, a
table with its rows and cells, and what a task's box is the box of. [`prose.scene.rs`](../template/prose.scene.rs) has
every construct once.

## Stages

Each thing you are demonstrating goes in a **stage** — on the checkerboard, so transparency and bounds read against the
shell, captioned with its size and collapsible. A pinned size is for a component that behaves differently depending on
how much room it has — a wrapping layout, anything with a breakpoint:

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

`.padding(points)` sets how much checkerboard shows around the content, `PADDING` unless set. `.padding(0)` is for
content whose own edge is the thing looked at, where a margin reads as a frame it hasn't got.

`.mask(Mask::Circle)` shows the content in the circle inscribed in its box, as a round display shows a square render,
and covers the rest of the stage's box with the canvas's colour, padding included, so pair it with `.padding(0)`.
`.mask_opacity(0.8)` covers it less than wholly, so a widget drawn where the display would cut it off stays there to be
noticed. The content is covered, not cut: a widget drawn there still takes the pointer.
[`padding.scene.rs`](../template/padding.scene.rs) shows both.

### Laying out several stages

For the common case of one component at several sizes, `ctx.matrix(ui, &sizes, |ui, at| ..)` puts each on its own stage
in as many columns as the pane holds, aligned in a grid and reflowing as the window resizes —
[`matrix.scene.rs`](../template/matrix.scene.rs). `ctx.matrix_with(ui, &sizes, |ctx, ui, at| ..)` gives the same columns
with the staging left to the caller, for a cell that needs the context back — a knob of its own, or a staging method the
host added to `SceneCtx` itself.

`ctx.flow(ui, items, |item| width, |ctx, ui, item| ..)` is a row that wraps: a block for each item, as wide as its width
says, breaking onto a new row where the next would overrun, so stages of unlike sizes pack where a matrix would give
each the widest one's column. Each item is handed to the last closure whole, so it can hold what staging it uses up. A
stage says how wide it will be before it is drawn: `spec.outer_size(content)` is the size of its checkerboard box, the
content and its padding, with the caption above not counted. [`flow.scene.rs`](../template/flow.scene.rs) lays five out.

```rust
use gallery::prelude::*;

#[scene]
fn mixed_widths(ctx: &mut SceneCtx, ui: &mut Ui) {
    let blocks = [(360.0, 60.0), (120.0, 120.0), (240.0, 160.0)].map(|size| {
        let size = egui::Vec2::from(size);
        (size, Stage::Fixed(size).padding(8))
    });
    ctx.flow(
        ui,
        blocks,
        |(size, stage)| stage.outer_size(*size).x,
        |ctx, ui, (size, stage)| {
            ctx.stage(ui, stage, |ui| {
                ui.label(format!("{} wide", size.x));
            });
        },
    );
}
```

`matrix_with` counts its columns by the default padding, whatever its cells' stages ask for.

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
