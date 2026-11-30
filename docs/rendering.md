# Rendering scenes to images

A scene renders to a PNG with no window, so anyone without a screen — over SSH, in CI, an agent iterating on a layout —
can look at a component instead of asking for a screenshot:

```bash
just render Button /tmp/button.png         # the canvas at 1280x720
just render Button /tmp/button.png 480x320 # ...or at a size you pick
```

The scene is a whole key (`module_path::name`) or a case-insensitive regex over the keys, and must match exactly one.
The image is the canvas alone — no sidebar, controls or header — so it stays put when unrelated chrome moves.

A size is where the scene lays itself out, not a crop of the result. A scene that comes out bigger than the size asked
for — a wide table, a tall list — is captured whole, at the size it turned out to need, rather than cut off at the edge
the way the window would scroll it. The popups and windows over it count as drawn too, so a menu left open is in the
picture.

A size is in points, the unit a window lays out in; `scale` says how many device pixels go to one of them, as a
display's scale factor does. `--scale 2` is what a HiDPI screen shows: the same layout at four times the pixels. It
matters for anything a scene measures in device pixels rather than points — a shader drawing a fixed-pixel feature holds
its size while the rest of the picture grows — which is the one thing a window and a capture would otherwise silently
disagree about.

## Capture recipes

That uses the scene's default knobs. Pass `--knob` to render another state, or keep states in a capture recipe;
`just capture-init <scene>` writes one with the knobs already filled in, and `just capture` renders every shot in it:

```toml
out = "renders" # relative to this file; `just capture <file> <dir>` overrides it
size = "640x360" # in points, for any shot that doesn't state its own
scale = 2 # optional; device pixels to the point, one for one unless set
sheet = "sheet.png" # optional; gathers the run onto one captioned image as well
settle = true # optional; shoot each scene once it stops animating, `frames` being the most to draw
report = "capture.json" # optional; what the run came to, for something other than a person to read

[globals] # inherited by every shot
Theme = "Light"
Language = "English"

[[shot]]
name = "night" # the shot's identity, and its filename: renders/night.png
scene = "vehicle"
knobs = { night = true, "sunroof open" = true, "body style" = "SUV" }

[shot.globals] # optional; replaces matching root globals for this shot
Theme = "Dark"

[[shot]]
name = "spinning"
scene = "orbit"
frames = 40 # an animated scene draws a different frame each time; pick one
knobs = { dots = 96, accent = "#6C9CD8" }
```

`size`, `scale`, `trim`, `frames` and `prose_scale` go shot, recipe, then `gallery.toml`'s `[render]` for every shot of
the catalog; `--render` takes the flags, then `[render]`. A window never exits on `[render] frames`, only on `--frames`.

```toml
[render]
size = "1280x720"
scale = 1
trim = true # crop to what the scene drew; `--no-trim`
frames = 4 # drawn before a shot is taken, 2 or more
prose_scale = 1 # what prose's type is multiplied by, 0.8 to 1.5
```

`prose_scale` has no flag. A window starts from it too, until its reader sets their own in the
[title bar](window.md#the-title-bar); a shot never sees the reader's, so a capture is the same on every machine.

## Knobs and globals

The CLI accepts repeatable `--knob LABEL=VALUE` for `--render` and `--global LABEL=VALUE` for both `--render` and
`--capture`; capture knobs belong to the recipe because each shot can differ:

```bash
cargo run -- --scene vehicle --render /tmp/vehicle.png --knob 'sunroof open=true' --global Language=Finnish
cargo run -- --capture capture.toml --global Language=Finnish
cargo run -- --scene vehicle --init-capture --knob 'sunroof open=true' --global Language=Finnish
```

Globals layer from root `[globals]`, through `[shot.globals]`, to command-line `--global` for every shot; repeated
assignments to the same label use the last value. Assignments split at the first `=`, parsing the value as TOML when
possible and otherwise as a bare string, so `Scale=2`, `Enabled=true`, `Text='"quoted"'` and `Language=Finnish` need no
recipe edits. Quote the whole assignment when its label contains spaces. `--init-capture` and `--list-knobs` show the
overridden values too. With `--init-capture`, listings and image summaries go to stderr so stdout stays TOML.

A knob or global-control key is its label, or a regex over the labels — the exact label wins, so punctuation like
`width (chars)` needs no escaping, and a knob holding a value wins over a group or button of its label. Choices take an
option label, colours a hex string. A value its knob can't take yet — a number past the range, an option not offered, a
group or button standing in for a hidden knob of its label — waits, in case another knob brings it, and fails the shot
if it never lands. A key that lands on one knob and later on another — a key whose own knob is hidden at first, or
hidden later by a play, reads as a regex — fails too. Anchor it as `^…$` and escape its punctuation, even for an exact
label; a key can't follow a label that changes, so give each label its own key. `just knobs <scene>` prints global
controls first when the catalog declares them, followed by scene knobs, ready to paste:

```text
buttons "body style" = "sedan"  (sedan | suv | hatch)
slider  "speed" = 1  (0.1 ..= 2, step 0.1)
color   "accent" = #4caf50ff
```

A pattern or label matching none or several, or a value its kind won't take, stops the run: a clean render of the wrong
state is worse than none.

## Settling, the report and the sheet

`settle` replaces guessing a frame count. Without it a shot draws `frames` and captures whatever is on screen — too few
and it catches a scene mid-animation, too many and every settled scene in the set pays for the slowest one. With it, a
scene is shot once it stops asking egui to redraw it, and `frames` is only the ceiling. A scene that animates forever
never settles: it is captured at the ceiling and marked **still moving** in the run's report, so an unattended loop
neither hangs nor quietly diffs one arbitrary frame against another.

`report` writes that same outcome as JSON — a record per shot with its name, path, size, `settled`, the frames it drew
and resolved `globals` (including defaults and command-line overrides), plus the sheet's path if one was gathered. A
loop that renders a set and inspects the results reads that instead of scraping the text meant for a person.

`sheet` gathers the run onto one image beside the shots, so a change across a whole set is one thing to look at rather
than a directory to click through. The shots still write their own PNGs, and each panel is captioned with the shot that
made it. Packing is tight but not at any cost — a tall column and a long strip cover much the same area, and scaled to a
screen either leaves every panel unreadable — so a sheet is scored on its area *and* on how near it lands to a screen's
proportions. Both axes include captions, gutters and padding and stay within the active backend's texture limit. If
needed, gallery scales only the sheet copies; every individual PNG retains its requested resolution. One capture writes
no sheet and says so, a sheet of one image being the image.

## Renderers

Capture follows the renderer the instance configures. Under `Renderer::Glow` it paints through an OpenGL context taken
off an EGL device — no window, no display server — so a scene drawing with `ctx.offscreen(...)` captures its real
content. That needs an EGL driver present; without one the run stops and says so, rather than quietly producing a
picture the window would never show. Under `Renderer::Wgpu` the capture carries the render state a window does, so a
scene painting through a wgpu callback is captured rather than left out of the PNG.

A shot can also run a [play](plays.md#capturing-a-play) first, and [record](recording.md) what it draws.
