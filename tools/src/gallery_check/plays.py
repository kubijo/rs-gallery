"""The demo's plays, some of which fail on purpose: do just those, and is it told well?"""

import json
import re
import shutil
import subprocess
import sys
import tomllib
from collections.abc import Iterator
from pathlib import Path

from gallery_demo.catalog import Catalog
from gallery_release.repo import ended, fresh, root

from .run import (
    capture,
    conclude,
    explained,
    files_as_specified,
    keep_results,
    names,
    only_the_meant_failed,
    only_the_meant_trials_failed,
    say,
    scaffolded,
    test_command,
    tests,
)
from .verdicts import ReportPage, Run, function_of, stored


def plays() -> None:
    """Run the demo's plays through its scenes dylib, some of which fail on purpose.

    First in one capture, then as the catalog's tests, which alone compare snapshots.
    """
    repo = root()
    scripts = repo / "scripts"
    out = fresh(repo / ".tmp/plays")
    results = out / "tests"
    catalog = scaffolded(repo, "wgpu", [scripts / "plays.scene.rs"])
    keep_results(catalog, results)
    # Before any part, so that what doesn't compile is told once.
    catalog.build()
    catalog.build_tests()
    conclude(
        {
            "the capture": captured(catalog, scripts, out),
            "the tests": tested(catalog, scripts, results),
            # Before other runs leave theirs.
            "their files": files_as_specified(results, scripts / "plays-tests.dirspec.toml"),
            "failing snapshots": failing_snapshots_are_shown(catalog),
            "UPDATE_SNAPSHOTS": a_reference_is_taken_when_asked_for(catalog),
            "a panicking callback": a_panicking_callback_is_named(catalog, results),
            "[kotlin] without its feature": kotlin_is_refused(catalog, scripts),
        },
        as_meant="every play passed or failed as meant",
    )


def captured(catalog: Catalog, scripts: Path, out: Path) -> Iterator[str]:
    recipe = scripts / "plays.toml"
    status = capture(catalog, recipe, out)
    # Failed plays leave it to run on, and to exit with 1 at its end.
    # A crash exits otherwise.
    if status != 1:
        yield f"it {ended(status)}; after failed plays it exits with 1"

    shots = [shot["name"] for shot in tomllib.loads(recipe.read_text())["shot"]]
    # The report leaves out an empty list.
    failed = json.loads((out / "report.json").read_text()).get("failed_shots", [])
    yield from only_the_meant_failed(
        failed=[shot["name"] for shot in failed],
        meant=[name for name in shots if name.startswith("fails-")],
    )
    yield from files_as_specified(out, scripts / "plays.dirspec.toml")


def tested(catalog: Catalog, scripts: Path, out: Path) -> Iterator[str]:
    run = tests(catalog)
    # For CI to upload, whatever comes of the checks:
    # later runs of only some tests write the report anew.
    if out.exists():
        hidden = shutil.ignore_patterns(".*")
        try:
            shutil.copytree(out, out.with_name("report"), ignore=hidden)
        except OSError as fault:
            yield f"the report could not be copied: {fault}"

    scenes = scripts / "plays.scene.rs"
    yield from explained(run, the_trials_came_out_as_meant(run, scenes, out))


def the_trials_came_out_as_meant(run: Run, scenes: Path, out: Path) -> Iterator[str]:
    yield from only_the_meant_trials_failed(run, scenes)
    if run.passed is None:
        return
    page = ReportPage(out / "index.html")
    yield from results_and_report_have_every_trial(run, out, page)
    yield from a_screenshot_within_its_budget_is_tolerated(page)
    yield from a_panic_at_a_frames_end_is_told_at_its_line(run)
    yield from every_place_a_play_failed_in_is_told(run)


def results_and_report_have_every_trial(run: Run, out: Path, page: ReportPage) -> Iterator[str]:
    results = out / "app_gallery/results-wgpu"
    passed, failed = stored(results, "passed"), stored(results, "failed")
    if passed.total() != run.passed:
        yield f"{run.passed} passed, and {passed.total()} have a result that says so"
    if sorted(failed.elements()) != sorted(run.failed):
        yield f"{names(run.failed)} failed, and the results have {names(failed.elements())}"
    for verdict, kept in (("passed", passed), ("failed", failed)):
        shown = page.shown_as(verdict)
        if unlike := (kept - shown) + (shown - kept):
            yield f"report and results differ on what {verdict}: {names(unlike.elements())}"


def a_screenshot_within_its_budget_is_tolerated(page: ReportPage) -> Iterator[str]:
    tolerated = [function_of(trial) for trial in page.shown_as("tolerated").elements()]
    if tolerated != ["tolerates_what_its_budget_allows"]:
        yield f"the report has these as tolerated: {names(tolerated)}"


def a_panic_at_a_frames_end_is_told_at_its_line(run: Run) -> Iterator[str]:
    ended_the_process = "panicked after it was drawn" in run.output
    if ended_the_process or not re.search(r'\d .*panic!\("the frame', run.output):
        yield "a panic at a frame's end did not fail its play at the line that panics"


def every_place_a_play_failed_in_is_told(run: Run) -> Iterator[str]:
    if "4 of 4" not in run.output:
        yield "a play did not tell its panic after its three soft failures"


def failing_snapshots_are_shown(catalog: Catalog) -> Iterator[str]:
    """Not captured, so that a terminal has them in colour."""
    say("what failing snapshots look like:")
    command = test_command(catalog, "reference")
    status = subprocess.run(command, env=catalog.env, stdout=sys.stderr, check=False).returncode
    if status != 101:
        yield f"it {ended(status)}; after failed tests it exits with 101"


def a_reference_is_taken_when_asked_for(catalog: Catalog) -> Iterator[str]:
    """Its play then passes, both as the reference is taken and as it is compared with."""
    play = "compares_with_a_reference_never_taken"
    for update in ("1", "0"):
        run = tests(catalog, play, UPDATE_SNAPSHOTS=update)
        if run.status or run.passed != 1:
            yield from explained(run, [f"{play} did not pass with it at {update}"])
        elif (f"{play} took as its reference: " in run.output) != (update == "1"):
            yield from explained(run, [f"{play} did not say right what it took at {update}"])


def a_panicking_callback_is_named(catalog: Catalog, out: Path) -> Iterator[str]:
    """Only a paint callback could catch its own panic, so that ends the process."""
    play = "paints_with_a_callback"
    run = tests(catalog, play, crash=True, DEMO_CALLBACK_PANICS="1")
    said = "the callback panics" in run.output
    whose = re.search("scene .Calls back. panicked after it was drawn", run.output)
    if run.status == 0 or not said or not whose:
        yield from explained(run, ["the panic was not told with its scene"])
    unfinished = ReportPage(out / "index.html").shown_as("unfinished").elements()
    if (shown := [function_of(trial) for trial in unfinished]) != [play]:
        yield f"the report has {names(shown)} as unfinished, not {play}"


def kotlin_is_refused(catalog: Catalog, scripts: Path) -> Iterator[str]:
    config = catalog.folder / "gallery.toml"
    works = config.read_text()
    catalog.configure((scripts / "compose/kotlin.toml").read_text())
    run = tests(catalog, "--list")
    # The demo stays, for whoever looks into a failure.
    config.write_text(works)
    if run.status == 0 or 'features = ["kotlin"]' not in run.output:
        yield from explained(run, ["the table was not refused by the feature's name"])
