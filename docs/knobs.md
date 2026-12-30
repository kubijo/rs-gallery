# Knobs and actions

## Knobs

On the context, `ctx.slider(...)`, `ctx.toggle(...)`, `ctx.text(...)`, `ctx.color(...)`, `ctx.select(...)`,
`ctx.radio(...)`, `ctx.buttons(...)` and `ctx.pad2d(...)` declare **controls** (knobs). Calling one registers the
control in the right-hand panel *and* returns a `Knob` handle to it: `get()` reads the current value, so tweaking it
re-renders the scene, and `set(value)` writes it back, snapped as the control itself would.
[`knobs.scene.rs`](../template/knobs.scene.rs) exercises every kind. A momentary action uses
`ctx.button("Reset", || reset())`; its callback runs once per click and carries no state into capture recipes.

A handle is a cheap `Clone` that needs no `ctx` to write, so a fully controlled component reacts to interactions by
writing its change event back. The scene plays the parent that owns the state, and the panel follows:

```rust
use gallery::prelude::*;

fn switch(ui: &mut Ui, mut on: bool, on_change: Box<dyn Fn(bool)>) {
    if ui.checkbox(&mut on, "Power").changed() {
        on_change(on);
    }
}

#[scene]
fn controlled(ctx: &mut SceneCtx, ui: &mut Ui) {
    let power = ctx.toggle("power", false);
    let changed = power.clone();
    let on_change = Box::new(move |on| {
        changed.set(on);
    });
    stage!(ctx, ui, |ui| switch(ui, power.get(), on_change));
}
```

A write lands in the knob store when the scene returns. A handle kept past its frame refuses writes.

A capture sets knobs from its recipe or with `--knob`, by their labels: [Rendering scenes to images](rendering.md). A
play holds one with `set_knob`: [plays](plays.md#what-a-play-does).

## Actions

`gallery::action(...)` reports something worth seeing into the **Actions** panel — a free function, not a method, so a
scene can call it from inside a callback it hands a component: `picker(ui, |row| action(format!("picked {row}")))`. The
component keeps its own event type; the scene's closure decides what's worth a line.
