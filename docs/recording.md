# Recording

A shot can record what it draws beside its PNG, as `saved.mp4`, `saved.apng` or `saved.gif`:

```toml
[[shot]]
name = "orbit"
scene = "orbit"
record = { fps = 60, seconds = 2 } # optional; `format = "apng"`, or both: `format = ["apng", "mp4"]`

[[shot]]
name = "saved"
scene = "form"
play = "saves_after_a_moment"
record = { fps = 30 } # a play shot records the whole play, so it takes no `seconds`
video = "failing" # optional; "always" unless set
# `hold = 0.5`: seconds the recording pauses at each step's end, 0 for none; `gallery.toml`'s unless set
# `glide = "cubic-out"`: glide the pointer to each gesture; `true` for `gallery.toml`'s easing, `false` for none
```

What a shot leaves unset, `gallery.toml`'s `[record]` sets for every recording of the catalog, and all but `format` for
its tests' videos, which are MP4; for `--render --record`, a flag overrides it for one run:

```toml
[record]
format = "mp4" # or "apng", "gif", or several: ["apng", "gif"]; `--record-format`
hold = 0.5 # `--record-hold`
input = "bottom-left" # the keys and mouse panel: a corner, or false for none
glide = false # or true (cubic-in-out), "linear", "cubic-in-out", "cubic-out", "off"; `--record-glide [EASING|off]`
glide_speed = 1200 # points a second
glide_time = [0.15, 0.6] # fewest and most seconds a glide takes, up to 5
glide_dwell = 0.2 # seconds resting after a glide before acting, up to 5
```

```bash
gallery --scene orbit --render orbit.png --record 60:2
```

Time is set, not measured: frame *n* is drawn at exactly *n* / fps, so a recording comes out the same however fast the
machine renders. egui's own animations and the text cursor's blink, off for stills, play in a recording.

## A play's recording

A play clicks in a couple of frames, too fast to follow, so its recording pauses on each step's last frame for `hold`
seconds (`--record-hold`). The pause is only in the file: the play draws the same frames whether it records or not.

That stops animations too. To keep them going, have the play rest instead, as `Pace::showcase()` does after each gesture
([plays](plays.md)), and record it with `record = { fps = 60, hold = 0 }`. Only a `glide` still stops them.

A gesture moves the pointer in one frame, so it jumps between widgets. With `glide` on, the recording first glides it
there along a slight arc, over the scene as it stands, taking time by distance (`glide_speed`, within `glide_time`),
then rests `glide_dwell` seconds before it presses, types or scrolls. Drags and the first pointer don't glide. Only the
file has it; the play draws the same frames.

A play's recording draws the pointer where it is, lit while a button is held and for 0.3 s after a press so a click can
be seen. It shows the input as a tutorial's screencast would: the keys pressed in the last moment and a mouse with its
pressed button lit, in a panel in the corner `input` names. Both are laid over the recorded frames only; the shot's PNG,
step screenshots and screenshot checks have no pointer, as a real screenshot has none.
[`studio.scene.rs`](../template/studio.scene.rs) is a scene to watch it on: a play that clicks, types, presses
shortcuts, drags and scrolls across a scene filling its stage. [`tasks.scene.rs`](../template/tasks.scene.rs), a task
board toured at `Pace::showcase()`, is the showcase; `just showcase` records it, gliding, as an MP4 and a GIF.

## The pointer

The pointer is gallery's own unless `gallery.toml` names one, for a showcase in a product's own look. It takes an SVG,
so it is sharp at any scale, and a second one for while a button is held. Each is drawn at its `width` and `height` in
points, so a 24×24 SVG makes a 24-point pointer; the hotspot is the point of both on the pointer, in those units, from
the top-left. Only shapes filled with a colour are drawn, so an SVG with anything else is refused, naming it: an element
that is not a shape, a group, `<use>` of one in the file, a title, description or metadata; a stroke, a gradient, a
clip, mask, filter, blend mode or group opacity; anything hidden; a conditional attribute. A cursor that is refused or
can't be read fails every play's recording and test video, naming the file; nothing else needs it:

```toml
[record]
cursor_default = "brand/cursor.svg"
cursor_pressed = "brand/cursor-pressed.svg"
cursor_hotspot = [1, 1]
```

## Formats

- **MP4** (H.264), the default: small, and seekable and pausable in any player, with a keyframe every second. Up to
  3840×2160 pixels, either way up. Encoded in Rust by [rusty_h264](https://crates.io/crates/rusty_h264), so a catalog
  needs no C++ compiler and no C++ runtime. Unoptimised it is slow, about 40 ms a frame at 960×540, which a
  `[profile.dev.package]` entry for its crates brings to 1 ms; the template's `Cargo.toml` has it. Its colours are
  BT.709 at limited range, which its stream says, so no player has to guess.
- **APNG**: lossless and byte-identical between runs, so a recording can itself be compared, but few players can pause
  or seek it. A frame that repeats lengthens the one before it, and only the rectangle that changed is written.
- **GIF**: shows anywhere an image does (chat, issues, READMEs), byte-identical between runs. Its limits:
  - *256 colours per recording.* Up to 256 come out exact; past that, one palette serves every frame, undithered, so
    close shades merge and gradients band.
  - *No transparency*, as in an MP4.
  - *At most 50 fps*: delays are whole hundredths, and browsers slow anything under 2. Up to 50 fps a frame lasts its
    time to the hundredth (10, 20, 25 and 50 fps are even, 30 mixes 3 and 4); faster, frames snap to 1/50 s slots and
    one landing on a taken slot is dropped, unless it is the last.
  - *Larger and slower than an MP4*: it records into a temporary APNG and reads it twice at the end.

Several formats (`--record-format apng,mp4`) are written from one run of the shot, every file from the same frames.

## When a recording fails

A recording that does not come out whole is removed and fails its shot, even one whose play passed, which then has no
image either; the run goes on, as after a play that fails. Without a play, it ends the run. A canvas that changes size
as it is recorded fails every format, since a recording's frames are all of one size. Where only one format fails, the
report points at the other, and a play shot's `lost_videos` say why. A recording that cannot be written where it goes
ends the run, and a file there that cannot be written over stays as it is.

The report's `videos` has an entry per format: its path, frames drawn, held, glided and written, and the average cost of
a frame to draw, render and read back, and encode.
