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

## Crashes

A scene that panics says so on the canvas. One that takes the whole process with it, by a segfault or a panic in a paint
callback, brings the window back: it opens again on the same scene, whose canvas shows a report in the scene's place.

- **Run again** draws the scene with the knobs it crashed with, **Run with its defaults** without them.
- **Copy report** copies what is shown: the signal or the panic's message, the knobs, the globals and the running play.
- **Open the full log** is there when [Kotlin](kotlin.md#when-one-fails) was running and the JVM left a report.

The other scenes work meanwhile. What the scene's own code kept in memory is gone, and so are the window's size and
place. Where a native crash came from is in the system's core dump, as for any program.

The catalog is built again on the way. If it no longer builds, the window opens on the last build that worked, and a bar
over the canvas opens what the build said.

For this, `gallery::launch!` runs the window as a child process and waits for it, so the host's own code around the
macro runs in both. The window's process gets no input: host code that reads stdin before the macro waits there for as
long as the window's process runs. Ctrl-C and the exit code pass through. A window that ends before it draws a scene
isn't opened again, unless it was [Kotlin](kotlin.md) that ended it as it started.

To set breakpoints, or look at a crash in a debugger, run without the second process:

```bash
cargo run -- --one-process
```

`--frames` runs, and a host that calls `gallery::run` itself, are always one process.

## Hot reload

A `--hot` run says where it has got to in the window: a chip in the scenes panel's corner follows the cycle — watching,
changed, building with its elapsed, reloaded — and a failed build puts a bar over the canvas that opens what it said.
The terminal still gets cargo's output as it always did.

Hot reload watches the gallery crate, its `gallery.toml` and every transitive local Cargo path dependency, so changing
component code in a sibling crate rebuilds without another setting. Non-Cargo inputs can opt in with config-relative
paths in `gallery.toml`, for example `hot_watch_paths = ["../shared/assets", "../theme.json"]`. These paths do not
discover scenes; `scene_globs` remains the sole source of scene discovery.

A catalog's Kotlin module is watched and built by itself: [its hot reload](kotlin.md#hot-reload).

A scene's plays run on its canvas too: [Watching a play in the window](plays.md#watching-a-play-in-the-window).

## Graphics drivers under Nix

Outside NixOS, a program built in a dev shell of Nix's doesn't find the machine's graphics drivers. wgpu then draws on
the CPU, with Mesa's llvmpipe, or finds nothing to draw with: the window is slow, and the GPU idle.

For `Renderer::Wgpu` on Linux, this shell gives it the drivers of AMD's, Intel's and NVIDIA's GPUs:

```nix
pkgs.mkShell {
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
    pkgs.libGL
    pkgs.libxkbcommon
    pkgs.wayland
    pkgs.vulkan-loader
    pkgs.libx11
    pkgs.libxcursor
    pkgs.libxi
    pkgs.libxrandr
    # What NVIDIA's driver opens as it runs.
    pkgs.libdrm
    pkgs.libxcb
    pkgs.libxext
  ];
  # Mesa's, the last of which draws on the CPU,
  # for a machine without a GPU.
  VK_ADD_DRIVER_FILES =
    pkgs.lib.concatMapStringsSep ":"
      (
        driver:
        "${pkgs.mesa}/share/vulkan/icd.d/${driver}_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json"
      )
      [
        "radeon"
        "intel"
        "lvp"
      ];
  # NVIDIA's has to match the machine's kernel module, so it is the machine's own.
  # Only its files are linked, as the others beside them would replace Nix's.
  shellHook = ''
    nvidia=$(/sbin/ldconfig -p 2>/dev/null | sed -n 's/.*libGLX_nvidia\.so\.0 (libc6,[^ )]*64.*) => //p' | head -n 1)
    if [ -n "$nvidia" ]; then
      mkdir -p .nvidia
      ln -sf "$(dirname "$nvidia")"/lib*nvidia*.so* .nvidia/
      export LD_LIBRARY_PATH="$LD_LIBRARY_PATH:$PWD/.nvidia"
    fi
  '';
}
```

Leave `.nvidia/` out of git. `vulkaninfo --summary`, of the package `vulkan-tools`, lists the GPUs found in the shell.
