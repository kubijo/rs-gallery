"""Record a CPU profile of a demo under samply."""

import shutil
import signal
import subprocess
import sys
from collections.abc import Generator
from contextlib import contextmanager
from pathlib import Path

from gallery_demo.catalog import Catalog, with_drivers
from gallery_release.repo import ToolError, fresh, root

PARANOID = Path("/proc/sys/kernel/perf_event_paranoid")

# The report each recording replaces.
# One of any other name was meant to be kept.
LATEST = "00-latest"

# A debug build profiles the wrong thing,
# and a plain release has no symbols to tell samples apart by.
PROFILE = """
[profile.profiling]
inherits = "release"
debug = true
"""


def record(scene: str, report: str, frames: int) -> Path:
    require_tools()
    require_perf_events()
    repo = root()
    report = report or LATEST
    out = repo / ".tmp/reports" / report
    if out.exists() and report != LATEST:
        raise ToolError(f"{out} already exists: name it differently, or remove it")

    catalog = Catalog.of(repo, "wgpu", name="profile")
    with (catalog.folder / "Cargo.toml").open("a") as manifest:
        manifest.write(PROFILE)
    # The launcher builds the scenes as it starts.
    # Built here with the same globs, they are cached,
    # and no compiler gets into the recording.
    env = catalog.env | {"GALLERY_SCENE_GLOBS": f"{catalog.folder.resolve()}/*.scene.rs"}
    subprocess.run(catalog.cargo("build", "--profile=profiling"), env=env, check=True)

    fresh(out)
    print(f"recording {frames} frames of {scene or 'the first scene'}…", file=sys.stderr)
    profile = out / "profile.json.gz"
    gallery = [f"{env['CARGO_TARGET_DIR']}/profiling/gallery", f"--frames={frames}"]
    if scene:
        gallery.append(f"--scene={scene}")
    samply = ["samply", "record", "--save-only", f"--output={profile}"]
    with left_to_samply() as interrupts:
        recording = subprocess.run([*samply, "--", *gallery], env=with_drivers(env), check=False)
    # A gallery that draws nothing, as on another workspace,
    # exits with 130 at Ctrl+C, and samply may do so after it.
    if not (interrupts and profile.exists()):
        recording.check_returncode()
    if not profile.exists():
        raise ToolError(f"samply ended well, but saved no {profile}")
    return profile


@contextmanager
def left_to_samply() -> Generator[list[int]]:
    """At Ctrl+C samply ends the recording, and saves what there is.

    `SIG_IGN` would not do, as samply would inherit it.
    """
    interrupts: list[int] = []

    def interrupted(number: int, _frame: object) -> None:
        interrupts.append(number)

    kept = signal.signal(signal.SIGINT, interrupted)
    try:
        yield interrupts
    finally:
        signal.signal(signal.SIGINT, kept)


def require_tools() -> None:
    for tool in ("samply", "addr2line"):
        if not shutil.which(tool):
            raise ToolError(f"{tool} is not on PATH: enter the dev shell, which has it")


def require_perf_events() -> None:
    """samply samples through them, and the kernel allows it only at level 1 or lower."""
    level = int(PARANOID.read_text()) if PARANOID.exists() else 0
    if level > 1:
        raise ToolError(
            f"perf_event_paranoid is {level}, and samply needs 1 or lower. Run:\n"
            f"    echo -1 | sudo tee {PARANOID}"
        )
