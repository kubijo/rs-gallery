"""The demo's composables under both renderers: does Compose draw, and on the GPU?"""

import os
import re
import signal
import subprocess
import sys
from collections.abc import Callable, Iterator
from functools import cache
from itertools import chain
from pathlib import Path
from typing import Literal, get_args

from tyro.conf import Positional

from gallery_demo.catalog import Catalog
from gallery_demo.scaffold import Demo
from gallery_release.repo import ended, fresh, gradle, root

from .run import (
    PLAIN,
    capture,
    conclude,
    explained,
    keep_results,
    meant_to_crash,
    names,
    only_the_meant_trials_failed,
    say,
    scaffolded,
    tests,
)
from .verdicts import Run

Part = Literal["with-kotlin", "with-kotlin-wgpu", "kotlin-tests", "reload"]
PARTS: tuple[Part, ...] = get_args(Part)

GPU = "draws on the GPU: "
# The same path, with Mesa's software renderer for a GPU.
SOFTWARE = "draws on the CPU, through "
# The fallback, with the reason for it.
CPU = "draws on the CPU: "

# What `throws-drawing` throws.
BROKEN = re.compile("thrown while drawn")

# What a run ends with once a composable
# can't be stopped, and says of it.
STUCK = 124
STUCK_AT = re.compile(
    r"^gallery: a composable is stuck: .* couldn't be stopped \(at Crashes\.kt:\d+\)$",
    re.MULTILINE,
)
# How the JVM names its report of a crash.
REPORT = re.compile(r"^# (/.+/crash-\d+\.log)$", re.MULTILINE)

# The test of gallery's own that edits a catalog.
RELOADS = "an_edited_composable_is_drawn_in_place_of_the_last"


def embeds(parts: Positional[tuple[Part, ...]] = PARTS) -> None:
    """Capture and test the composables under both renderers.

    Then run gallery's Kotlin tests, and edit a composable as `--hot` watches.

    Args:
        parts: Which of these to do.
    """
    repo = root()

    @cache
    def catalog(demo: Demo) -> Catalog:
        return scaffolded(repo, demo)

    checks: dict[Part, Callable[[], Iterator[str]]] = {
        "with-kotlin": lambda: embedded(catalog("with-kotlin"), repo, "with-kotlin"),
        "with-kotlin-wgpu": lambda: embedded(catalog("with-kotlin-wgpu"), repo, "with-kotlin-wgpu"),
        "kotlin-tests": lambda: kotlin_tests_pass(catalog("with-kotlin"), repo),
        # Last, as it leaves the module with what it edited.
        "reload": lambda: an_edit_is_drawn(catalog("with-kotlin"), repo),
    }
    conclude(
        {part: check() for part, check in checks.items() if part in parts},
        as_meant=f"as meant: {names(parts)}",
    )


def embedded(catalog: Catalog, repo: Path, demo: Demo) -> Iterator[str]:
    compose = repo / "scripts/compose"
    out = fresh(repo / ".tmp/embeds" / demo)
    keep_results(catalog, out / "tests")

    say(f"{demo}: the first build compiles it all and downloads what Gradle needs…")
    catalog.build()
    shots = logged_capture(catalog, compose / "embeds.toml", out)
    if shots.status:
        yield f"the capture {ended(shots.status)}"
        return
    yield from the_spinner_turned(out / "spinner.apng")

    catalog.build_tests()
    say(f"{demo}: running its tests…")
    trials = tests(catalog, "compose")
    (out / "tests.log").write_text(trials.output)
    problems = chain(
        only_the_meant_trials_failed(
            trials, compose / "compose_crashes.scene.rs", compose / "compose_failures.scene.rs"
        ),
        compose_drew_on_the_gpu(shots, "capture"),
        compose_drew_on_the_gpu(trials, "tests"),
    )
    yield from explained(trials, problems)

    say(f"{demo}: drawing the three that go wrong…")
    yield from the_broken_drawing_spares_the_next(catalog, compose / "broken.toml", out)
    yield from the_deadlock_ends_the_run(catalog, out)
    yield from the_crash_leaves_a_report(catalog, out)


def logged_capture(catalog: Catalog, recipe: Path, out: Path) -> Run:
    """A capture whose words are shown as they come, and kept in a log."""
    log = out / "capture.log"
    with subprocess.Popen(["tee", log], stdin=subprocess.PIPE, stdout=sys.stderr) as tee:
        status = capture(catalog, recipe, out, stderr=tee.stdin)
    return Run(status, log.read_text())


def the_broken_drawing_spares_the_next(catalog: Catalog, recipe: Path, out: Path) -> Iterator[str]:
    ends = gone_wrong(catalog, f"--capture={recipe}", f"--out={out}")
    before, after = (out / f"{when}-broken.png" for when in ("before", "after"))
    problems = chain(ended_as(ends, "the broken drawing", 1, BROKEN), drawn_alike(before, after))
    yield from explained(ends, problems)


def drawn_alike(before: Path, after: Path) -> Iterator[str]:
    if not (before.exists() and after.exists()):
        yield "the broken drawing is not between two others"
    elif before.read_bytes() != after.read_bytes():
        yield f"the broken drawing changed the next: {after} is not as {before.name}"


def the_deadlock_ends_the_run(catalog: Catalog, out: Path) -> Iterator[str]:
    ends = drawn_at_once(catalog, "Deadlocks", out)
    yield from explained(ends, ended_as(ends, "the deadlock", STUCK, STUCK_AT))


def the_crash_leaves_a_report(catalog: Catalog, out: Path) -> Iterator[str]:
    ends = drawn_at_once(catalog, "Crashes", out, crash=True)
    yield from explained(ends, ended_as(ends, "the crash", -signal.SIGABRT, REPORT))
    if named := REPORT.search(ends.output):
        report = Path(named[1])
        if "demo.CrashesKt.Crashes" not in report.read_text():
            yield f"the crash's report has no Kotlin stack: {report}"
        else:
            report.unlink()


def ended_as(run: Run, what: str, status: int, words: re.Pattern[str]) -> Iterator[str]:
    if run.status != status:
        yield f"{what} {ended(run.status)}, not with {status}"
    if not words.search(run.output):
        yield f"{what} was not told as `{words.pattern}`"


def drawn_at_once(catalog: Catalog, scene: str, out: Path, crash: bool = False) -> Run:
    """A render of the crash scene `scene` as it goes wrong."""
    which = f"--scene=compose_crashes::{scene}"
    render = f"--render={out / 'none.png'}"
    return gone_wrong(catalog, which, "--knob=now=true", render, crash=crash)


def gone_wrong(catalog: Catalog, *arguments: str, crash: bool = False) -> Run:
    command = catalog.cargo("run", "--quiet", "--", *arguments)
    done = subprocess.run(
        meant_to_crash(command) if crash else command,
        env=catalog.env | PLAIN,
        text=True,
        stdout=subprocess.PIPE,
        # The JVM tells of a crash on stdout, gallery of a deadlock on stderr.
        stderr=subprocess.STDOUT,
        check=False,
    )
    return Run(done.returncode, done.stdout)


def the_spinner_turned(recording: Path) -> Iterator[str]:
    # An APNG has a chunk of this name for each frame unlike the last.
    turned = recording.read_bytes().count(b"fcTL") if recording.exists() else 0
    if turned < 10:
        yield f"the spinner stood still, in {turned} frames of 20"


def compose_drew_on_the_gpu(run: Run, what: str) -> Iterator[str]:
    if GPU not in run.output and SOFTWARE not in run.output:
        yield f"its {what} never said that Compose {GPU}"
    if CPU in run.output:
        yield f"its {what} said that Compose {CPU}"


def kotlin_tests_pass(catalog: Catalog, repo: Path) -> Iterator[str]:
    say("running gallery's own Kotlin tests…")
    project = catalog.folder / "ui"
    command = [gradle(), "--quiet", "--console=plain", f"--project-dir={project}"]
    # The build cache would answer for tests that passed once.
    command += [":catalog:test", "--rerun"]
    done = subprocess.run(
        command,
        env=catalog.env | {"GALLERY_KOTLIN_TESTS": str(repo / "kotlin/runtime/src/test")},
        check=False,
    )
    if done.returncode:
        yield f"Gradle {ended(done.returncode)}"
        return
    # Gradle passes a module without any.
    results = (project / "catalog/build/test-results/test").glob("*.xml")
    if not any("<testcase " in result.read_text() for result in results):
        yield "Gradle found no tests to run"


def an_edit_is_drawn(catalog: Catalog, repo: Path) -> Iterator[str]:
    say("editing a composable and drawing it again…")
    # In gallery's own target directory, not the catalog's,
    # which has none of its tests.
    env = os.environ | {
        "GRADLE_USER_HOME": catalog.env["GRADLE_USER_HOME"],
        "GRADLE_OPTS": catalog.env["GRADLE_OPTS"],
        "GALLERY_TEST_CATALOG": str(catalog.folder),
    }
    command = ["gallery-test", "--run-ignored", "only", RELOADS]
    done = subprocess.run(command, cwd=repo, env=env, check=False)
    if done.returncode:
        yield f"`{RELOADS}` {ended(done.returncode)}"
