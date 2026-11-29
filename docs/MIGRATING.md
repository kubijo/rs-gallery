# Migrating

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

See [Testing a catalog](../README.md#testing-a-catalog).
