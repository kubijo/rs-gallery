# Composables from Kotlin

A scene can put a [Compose Multiplatform](https://www.jetbrains.com/compose-multiplatform/) composable on a stage, set
its parameters from knobs, hear its callbacks, and be captured, recorded and played as any other scene.

```kotlin
@Embed("setting")
@Composable
fun Setting(title: String, on: Boolean, onChange: (Boolean) -> Unit) = Row {
    Text(title)
    Switch(on, onChange)
}
```

```rust
use gallery::prelude::*;

#[scene]
fn setting(ctx: &mut SceneCtx, ui: &mut Ui) {
    let on = ctx.toggle("on", false);
    let shown = ctx.compose_stage(
        ui,
        Stage::Fit,
        "setting",
        args! { title: "Wi-Fi", on: on.get() },
    );
    if let Some(changed) = shown.event("onChange") {
        on.set(changed);
    }
}
```

## Setting it up

The composables are in a Gradle module of yours, a Kotlin/JVM one with Compose 1.13.0 or newer. For those of a
multiplatform library, make it a small module that depends on the library. gallery compiles its own Kotlin side into the
module, with your Kotlin and against your Compose, so neither has to be the version gallery was built with.

gallery is built without any of this unless the catalog's `Cargo.toml` asks for it:

```toml
gallery = { git = "https://github.com/kubijo/rs-gallery", features = ["kotlin"] }
```

The feature goes there rather than behind one of the catalog's own, as gallery builds the scenes with the catalog's
default features alone.

The module and its runtimes go in `gallery.toml`:

```toml
[kotlin]
project = "ui" # the Gradle build, from this file
module = ":catalog" # the module in it
jdk.env = "JAVA_HOME" # or jdk.path = "/opt/jdk-25"
gradle.path = "ui/gradlew" # or gradle.env = "GRADLE"
# jvm_args = ["-Xmx1g", "-Djna.library.path={config_dir}/native"] # {config_dir} is where this file is
# hang = 10 # seconds until a composable that doesn't return is stopped, 0 for never
```

gallery looks for neither the JDK nor Gradle, and says which setting is missing. The one JDK, 17 or newer, runs Gradle,
compiles the module and draws, so a module whose toolchain asks for another version is refused.

In the module's `build.gradle.kts`, below a `plugins` block with Kotlin's and the Compose compiler's, apply gallery's
script from the checkout cargo uses. Here `Cargo.toml` is one directory above the Gradle build:

```kotlin
val metadata = providers.exec {
    val manifest = rootDir.resolveSibling("Cargo.toml")
    commandLine("cargo", "metadata", "--format-version=1", "--manifest-path=$manifest")
}
val found = groovy.json.JsonSlurper().parseText(metadata.standardOutput.asText.get()) as Map<*, *>
val gallery =
    (found["packages"] as List<*>).map { it as Map<*, *> }.single { it["name"] == "gallery" }

apply(from = File(gallery["manifest_path"] as String).resolveSibling("kotlin/gallery.gradle.kts"))
```

This runs cargo whenever Gradle configures the module, so in every build of the project. To build the rest where there
is no cargo, include the module in `settings.gradle.kts` only for gallery, which always sets the property
`gallery.report`:

```kotlin
if (providers.gradleProperty("gallery.report").isPresent) {
    include(":catalog")
}
```

The script adds libraries and a compiler plugin to the module. If the project locks or verifies its dependencies, run
the module's task `galleryReport` when you write the lock, with `-Pgallery.report=report.json` if the module is included
as above.

A run of the catalog then builds the module beside its scenes. A window starts the JVM in the background as it opens, at
some 200 MB, so that a composable needn't wait half a second for it, unless the window opens on one. If that ends the
window, as a mistake in `jvm_args` can, the window opens again and starts the JVM for the first composable it draws. A
headless run, a test and a window with `--frames` or `--one-process` always start it then.

## What a composable takes

`@Embed` goes on a composable at the top level of its file, and `args!` names its parameters. Those with a default can
be left out, and callbacks always are.

| Rust             | Kotlin                                  |
| ---------------- | --------------------------------------- |
| `bool`           | `Boolean`                               |
| `i32`, `i64`     | `Int`, `Long`                           |
| `f32`, `f64`     | `Float`, `Double`                       |
| `&str`, `String` | `String`, or an enum's constant by name |
| `Color32`        | `Color`                                 |

A parameter of any other type needs a default, or the module's build fails and names it.

A callback takes up to two values of the types in the table, none nullable, and returns nothing.
`shown.called("onClick")` says whether one that takes nothing was called this frame, `shown.event::<f32>("onValue")`
what one was last called with, and `shown.events` each call in order. For a component that looks different without one,
`args! { … }.without("onDelete")` leaves the callback to its own default.

A link you click in a composable opens in the browser, unless a `LocalUriHandler` of your own around it takes the
address. One without a scheme such as `https:` is refused, as is one with a dot in its scheme, which looks like a host
and its port. One a play clicks isn't opened.

Over a composable the pointer looks as Compose has it, such as a hand over a link or as `Modifier.pointerHoverIcon`
says.

Text in a `SelectionContainer` is selected by dragging over it, and copied, as text in a field is, by the usual
shortcut. What a composable puts on `LocalClipboard` itself goes on yours too, as text, but it always finds that empty;
the older `LocalClipboardManager` does nothing. While a play runs in the window, no composable copies.

The keys go to the component you click. From there Tab goes on to the next, and after the composable's last to the
scene's next widget. A field of several lines types the tab, and Ctrl+Tab leaves it. In the window, Tab goes on that way
from a stage or a text field alone; from anywhere else it [changes the scene](scenes.md#keyboard-ownership). Escape
closes a menu or a dialog of the composable's.

A composable that opens a menu or asks for the focus by itself doesn't take the keys from a widget of egui's.

State belongs to the call's place among the scene's `compose_stage`, `offscreen` and `render_pass` calls. When a scene
leaves one out, the next one takes its place, and its state too if both show the same composable.

A `Stage::Fit` is as large as the composable makes itself, in the width there is and at any height. As in a column that
scrolls, `fillMaxHeight()` then has nothing to fill: for a divider as tall as its row, give the row
`Modifier.height(IntrinsicSize.Min)`, or the stage a size. One that itself scrolls up and down, such as a `LazyColumn`,
fails there and needs a stage with a size, as Compose won't scroll what has no limit to its height. For a composable
that adapts to its window, that room is the window.

## In plays and snapshots

A [play](plays.md) finds what is in a composable as it finds egui's own widgets, and an
[AccessKit snapshot](snapshots.md#comparing-what-a-scene-says) has it too:

```rust
use gallery::prelude::*;

#[scene]
fn address(ctx: &mut SceneCtx, ui: &mut Ui) {
    let shown = ctx.compose_stage(ui, Stage::Fit, "address", args! {});
    if let Some(name) = shown.event::<String>("onSave") {
        action(format!("saved {name}"));
    }
}

#[play(address)]
fn is_filled_and_saved(p: &mut Play) -> PlayResult {
    p.fill("Name", "Ada")?;
    p.press("Tab")?;
    p.expect("Save").to_be_focused()?;
    p.press("Enter")?;
    p.expect_action("saved Ada")
}
```

A component goes by what Compose tells assistive technology of it: its text, else its `contentDescription`, with its
role, value and state. One that says nothing, such as a `Canvas`, is found once it has a
`Modifier.semantics { contentDescription = "…" }`. A Material field goes by its label, and by its placeholder after that
while it shows, for which there is `By::text_input().label_contains("Name")`.

The composable as a whole is an image by the name it is embedded under, for a play to click or scroll in the middle of.

## How it is drawn

| Renderer                    | Compose draws on | How                                                   |
| --------------------------- | ---------------- | ----------------------------------------------------- |
| glow                        | the GPU          | into the stage's own framebuffer, with nothing copied |
| wgpu on Vulkan              | the GPU          | into the stage's own texture, with nothing copied     |
| wgpu elsewhere, as on macOS | the CPU          | into memory, uploaded as a texture                    |

A run says which on stderr, and why when it is the CPU. If that is "the CPU, through llvmpipe", nothing is copied, but
wgpu or OpenGL itself has only Mesa's software renderer to draw with. In a dev shell of Nix's that is most likely for
want of [the machine's drivers](window.md#graphics-drivers-under-nix).

To share wgpu's Vulkan device with Compose, gallery picks the GPU before there is a window to ask about. If that one
can't show the window, as the discrete GPU of some laptops can't, the window takes another and Compose draws on the CPU;
`WGPU_POWER_PREF=low` picks the integrated GPU for both. The window takes another only if the GPU's driver says that it
can't show it. If the driver says that it can and the desktop then refuses its picture, the run ends with an error: pick
the other GPU yourself, with `WGPU_POWER_PREF=high` or `low`.

Of wgpu's variables, `WGPU_DISCARD_HAL_LABELS`, `WGPU_STRICT_WEBGPU_COMPLIANCE` and `WGPU_VALIDATION_INDIRECT_CALL` have
no effect on a shared device, and `WGPU_DEBUG` has only some of its own.

`delay` and animations follow the scene's clock, so a play or a recording comes out the same each time. In a still,
animations are at their end from the first frame, as egui's are. On Linux, text that names no font is in gallery's, so
that a capture does not depend on the system's.

**Kotlin** in the corner of the scenes panel opens what is in use: the JDK, Compose, what it draws on and the JVM's
heap. **Restart gallery** there builds the module again and comes back to the same scene and knobs, on
[the last build that worked](window.md#crashes) if this one fails.

## Hot reload

Under `--hot`, saving a file of the `project` builds the module again, apart from the scenes: neither waits for the
other. The window then draws the new composables in place of the old. Knobs keep their values, and the composables' own
state starts over. If the build fails, the bar over the canvas has what Gradle said, and the last ones that built stay
up. **Reload Kotlin**, beside **Restart gallery**, does the same with nothing edited.

Keep Gradle's daemon on, as it is unless your `gradle.properties` says otherwise. Without it, Gradle and the Kotlin
compiler start anew for each save, which then takes about 6 seconds in gallery's own demo. With it, the first save there
takes about 4 seconds, and later ones about 1.5.

A daemon can hold over a gigabyte. With nothing to build, one started by a `--hot` run stops after Gradle's three hours,
and one started by any other run after ten minutes. A `--hot` run that finds one of those running uses it, so a save
after a longer pause can have to start Gradle again. To choose the time yourself, set `org.gradle.daemon.idletimeout` in
a `gradle.properties`, the project's or your own, or in `GRADLE_OPTS`: it then goes for both.

A reload replaces the module's own classes and those of the `project`'s other modules. When more than that changed, the
bar says that it takes a restart: a resource file, a library, Compose, gallery's own Kotlin side or anything in
`[kotlin]`. It has a button for that, except under `--one-process` or `--frames`, where you start gallery again
yourself. Do that after a `cargo clean` too: it deletes what gallery loads, so no edit of the module reloads any more.

Libraries stay as they were loaded, and the bar can't tell when one doesn't work with the module's new classes. Restart
gallery if a composable fails or still runs old code after a reload, for example where:

- the module itself calls `System.load` or `System.loadLibrary`, as the JVM refuses to load a library again for the new
  classes; one opened through JNA has no such limit;
- a library looks up the module's classes by name, with `Class.forName`, and finds those that gallery started with;
- a library keeps something for the whole run, such as one that refuses to be started twice.

Only the `project` directory is watched. After changing a module that its build includes from elsewhere, use **Reload
Kotlin**. If the crate watched for the scenes has the `project` in it, saving a file there other than a `.kt`, `.kts` or
`.java` builds the scenes too, as one of them may draw it. One that reads a Kotlin source needs that in
`hot_watch_paths`.

Tests, headless runs and windows without `--hot` load composables from where Gradle writes them. Let such a run finish
before you save under `--hot`, or it may fail, or draw the edited code.

## When one fails

A composable that throws says so on its stage, with the Kotlin file and line; one called with what it doesn't take says
what it takes. The rest of the scene goes on, and a headless run fails. It is tried again once its arguments or its room
change, or by **Retry**; **Copy** copies the message and the stack.

One that doesn't return within `hang` seconds is stopped, and its stage says where it was stuck. Set `hang = 0` to sit
on a breakpoint in Kotlin.

Some can't be stopped, such as one waiting for a `synchronized` lock or for native code. Those end the window, as a
crash in Skia, a graphics driver or the JVM does, and it [opens again](window.md#crashes) without the scene. The report
then has the Kotlin stack, and the JVM's own is kept beside what gallery stores for its readers, in
`~/.local/share/gallery-readers/crashes/` on Linux.

A headless run or a test ends there. For a composable that couldn't be stopped, it says on stderr where that was and
exits with 124. After a crash the JVM names its report on stdout, below the paths of what was written by then.

From the JVM's start on, a stack overflow in Rust is a segfault that neither Rust nor the JVM explains. The window's
report says when a crash was probably one, if the JVM was running.

## Limits

- **Input methods**, as for Japanese, don't write into a field, nor on macOS does an accent typed with a key of its own.
- **Of the pointer's buttons** only the primary one reaches a composable.
- **A screen reader** reads what is in a composable and moves the focus there, but can't press or change it.
- **A cursor made from an image** fails its stage with a `HeadlessException`, as the JVM runs without a desktop.
- **A play** that clicks what a menu or a dialog of Compose's covers clicks that instead, and isn't told.
- **Popups and dialogs** are cut off at the stage's edge, and a `Stage::Fit` doesn't grow for them. One with nothing but
  a dialog comes to 0×0: give it a size. On a `Stage::Fit`, a list in one that is open from the first frame starts no
  later than 2048 pixels before its end, whatever its state says, so a shorter list starts at its top.
- **`Dispatchers.IO`, `Default` and `Main`** run on real time rather than the scene's, and so does `withTimeout`: when a
  tooltip closes in a recording depends on the machine.
