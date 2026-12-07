# The window

The scenes panel on the left holds the tree and its filter, the canvas in the middle shows the selected scene, and the
controls panel on the right holds its knobs. The header over the canvas has the rest:

- **Preview** and **Source** switch the canvas between the scene and its source, highlighted.
- **Actions** opens a panel under the canvas with what the scene reports through `gallery::action`.
- **Perf** opens the performance window: what a frame costs the CPU to build, averaged over the last 30 frames, and the
  95th percentile, with a bar per frame against the 60 and 30 fps budgets. It is a window of its own on its own clock,
  so watching it draws no frame of the shell's. An idle shell draws none either: the numbers hold and say how long.
- **Debug** turns on egui's debug overlay, in a dev build.
- **Fit width** shows up while the scene is wider than the canvas, and widens the window by what it overflows. The
  window grows to the right, never past the monitor's width, and stays where it is: egui knows the monitor's size but
  not where it sits on the desktop.

The filter clears from the x at its end while it holds text, as Escape clears it from the keyboard.

| Shortcut          | Does                                           |
| ----------------- | ---------------------------------------------- |
| Cmd/Ctrl+F        | focuses the scenes filter                      |
| Cmd/Ctrl+B        | opens or closes the performance window         |
| Cmd/Ctrl+Shift+L  | shows or hides the scenes panel                |
| Cmd/Ctrl+Shift+R  | shows or hides the controls panel              |
| Tab and Shift+Tab | go to the next and the previous filtered scene |
| Escape            | clears the filter                              |

A focused widget of the scene gets Tab, Shift+Tab and Escape first: [Keyboard ownership](scenes.md#keyboard-ownership).

## The title bar

The host can override `gallery.toml`'s window title and optionally supply an icon in its launch settings. A missing or
blank title displays as `Gallery`; the icon appears natively and beside the custom title bar only when supplied. Custom
chrome uses grab and pointer cursors, stays stable across compositor focus changes, and outlines overlapping windows.
Generated instances demonstrate the setting with `assets/window-icon.png`; replace it with the application's icon. The
performance window and the popped-out Interactions window carry the same title bar. Right-click the main title bar for
the native window menu on Wayland and Windows. This is unavailable on X11 and in those other windows; the desktop's
window-menu shortcut remains available.

Beside the catalog's globals, the title bar sizes [prose](scenes.md#prose): a slider steps its type by tenths, between
80% and 150% of prose's own size. It starts at what the catalog sets with `[render] prose_scale`. A size the reader
chose is shown in the link colour, and a click on it or a double click on the slider goes back to the catalog's, as does
a step that lands on the catalog's own. Only prose is scaled; the shell and the staged components keep their size.

The choice is the one thing the window remembers between runs, and only once one is made: a file for each catalog in the
system's place for an application's data, `~/.local/share/gallery-readers/<id>.ron` on Linux. The `id` is the one
`gallery.toml` sets, which a catalog made from the template has from its project's name; without one it is the package's
name, and for a host that calls `gallery::run` itself, its title. A play runs at the catalog's own scale whatever the
reader chose, as its test does, and so does a window run for `--frames`, which reads and keeps no choice.

## Hot reload

A `--hot` run says where it has got to in the window: a chip in the scenes panel's corner follows the cycle — watching,
changed, building with its elapsed, reloaded — and a failed build puts a bar over the canvas that opens what cargo said.
The terminal still gets cargo's output as it always did.

Hot reload watches the gallery crate and every transitive local Cargo path dependency, so changing component code in a
sibling crate rebuilds without another setting. Non-Cargo inputs can opt in with config-relative paths in
`gallery.toml`, for example `hot_watch_paths = ["../shared/assets", "../theme.json"]`. These paths do not discover
scenes; `scene_globs` remains the sole source of scene discovery.

A scene's plays run on its canvas too: [Watching a play in the window](plays.md#watching-a-play-in-the-window).
