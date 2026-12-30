import json
import os
import subprocess
from collections.abc import Callable, Iterable, Iterator, Mapping
from inspect import cleandoc
from pathlib import Path

import pytest
from conftest import StandIn

from gallery_check import cli, embeds, plays, recordings, run, verdicts
from gallery_check.verdicts import ReportPage, Run
from gallery_demo import catalog as catalogs
from gallery_demo.catalog import Catalog
from gallery_demo.scaffold import VARIANTS, Variant
from gallery_release.repo import ToolError

REPO = Path(__file__).parents[2]

FAILED = Run(
    101,
    cleandoc(
        """
        running 4 tests

        failures:

        ---- play::app::todo::Todo::counts_wrong ----
        376 │     panic!("the frame ended");
        4 of 4

        failures:
            smoke::app::panics::Ends Badly
            play::app::todo::Todo::counts_wrong

        test result: FAILED. 2 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out
        """
    ),
)
CRASHED = Run(134, "running 4 tests\nSegmentation fault")

# For a command that is meant to crash, and for one that isn't.
LEAVES_NO_DUMP = '[ "$(ulimit -Hc)" = 0 ] || exit 99'
OWN_LIMIT = subprocess.check_output(["sh", "-c", "ulimit -Hc"], text=True).strip()
MAY_LEAVE_A_DUMP = f'[ "$(ulimit -Hc)" = {OWN_LIMIT} ] || exit 99'

# How the trials of `FAILED` are in its report.
SHOWN = {
    "smoke::app::panics::Ends Badly": "failed",
    "play::app::todo::Todo::counts_wrong": "failed",
    "play::app::todo::Todo::counts_right": "passed",
    "play::app::todo::Todo::tolerates_what_its_budget_allows": "passed tolerated",
}


@pytest.fixture
def scripts(tmp_path: Path) -> Path:
    """A repo's scripts, with a capture and scenes of which some fail on purpose."""
    folder = tmp_path / "scripts"
    folder.mkdir()
    (folder / "plays.toml").write_text(
        cleandoc(
            """
            [[shot]]
            name = "saves"

            [[shot]]
            name = "fails-to-save"
            """
        )
    )
    (folder / "plays.scene.rs").write_text(
        cleandoc(
            """
            /// Fails: one of two is done,
            /// so the count is off.
            #[play(todo)]
            fn counts_wrong(p: &mut Play) -> PlayResult {}

            /// Passes.
            #[play(todo)]
            fn counts_right(p: &mut Play) -> PlayResult {}

            /// Fails: it panics.
            #[scene("Ends Badly")]
            fn ends_badly(ctx: &mut SceneCtx, ui: &mut Ui) {}
            """
        )
    )
    return folder


@pytest.fixture
def catalog(tmp_path: Path, stand_in: StandIn) -> Catalog:
    """A catalog in which every file is where it should be."""
    folder = tmp_path / "demo"
    folder.mkdir()
    (folder / "gallery.toml").touch()
    stand_in("dirspec", "exit 0")
    return Catalog(folder, dict(os.environ))


@pytest.fixture
def repo(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, catalog: Catalog, stand_in: StandIn
) -> Path:
    """A repo whose every demo is `catalog`, and builds."""

    def of(*_: object, name: str) -> Catalog:
        assert name.startswith("check-"), "a demo may be running in the others"
        return catalog

    stand_in("cargo", "exit 0")
    monkeypatch.setattr(Catalog, "of", of)
    for check in (plays, recordings, embeds):
        monkeypatch.setattr(check, "root", lambda: tmp_path)
    return tmp_path


def page(folder: Path, trials: dict[str, str]) -> ReportPage:
    """A report of these trials, each under its classes."""
    path = folder / "index.html"
    path.write_text(
        "".join(
            f'<details class="trial {classes}" id="app.wgpu.{trial}"><br></details>'
            f'<a class="trial {classes}" href="#app.wgpu.{trial}">in the outline</a>'
            for trial, classes in trials.items()
        )
    )
    return ReportPage(path)


def leave_results(folder: Path, trials: dict[str, str]) -> None:
    """What the tests of these trials leave in `folder`."""
    page(folder, trials)
    results = folder / "app_gallery/results-wgpu"
    (results / "trials").mkdir(parents=True)
    (results / "order.json").write_text("[]")
    for at, (trial, classes) in enumerate(trials.items()):
        result = {"trial": trial, "verdict": classes.split()[0]}
        (results / f"trials/{at}.json").write_text(json.dumps(result))


def says(run: Run) -> str:
    """Shell that ends as `run` did."""
    return f"cat <<'SAID'\n{run.output}\nSAID\nexit {run.status}"


def test_a_run_is_read_as_the_terminal_has_it():
    assert FAILED.passed == 2
    assert FAILED.failed == [
        "smoke::app::panics::Ends Badly",
        "play::app::todo::Todo::counts_wrong",
    ]
    assert (CRASHED.passed, CRASHED.failed) == (None, [])


def test_only_what_is_marked_may_fail(scripts: Path):
    scenes = scripts / "plays.scene.rs"

    def problems(run_: Run) -> list[str]:
        return list(run.only_the_meant_trials_failed(run_, scenes))

    assert not problems(FAILED)
    assert problems(CRASHED) == ["they ended early: cargo exited with 134"]
    assert problems(Run(-9, "")) == ["they ended early: cargo was ended: Killed"]
    assert problems(Run(0, FAILED.output)) == ["they exited with 0 though some failed"]
    for crash in (
        "process didn't exit successfully: `scenes` (signal: 6, SIGABRT)",
        "thread 'main' panicked at src/kotlin.rs:1:2:",
    ):
        ended = Run(101, f"{FAILED.output}\nCaused by:\n  {crash}\n")
        assert problems(ended) == [f"they crashed once they were over: {crash}"]

    other = "    play::app::other::Other::counts_wrong\n\ntest result"
    assert problems(Run(101, FAILED.output.replace("\ntest result", other))) == [
        "failed, and was not meant to: counts_wrong"
    ]

    marked = scenes.read_text()
    scenes.write_text(marked.replace("Fails: one", "One").replace("Passes", "Fails: no"))
    assert problems(FAILED) == [
        "failed, and was not meant to: counts_wrong",
        "was meant to fail, and did not: counts_right",
    ]
    scenes.write_text(marked.replace("Fails: ", ""))
    assert problems(Run(0, "test result: ok. 4 passed; 0 failed;")) == [
        "nothing is marked as meant to fail"
    ]


def test_a_trial_is_found_in_the_report_by_its_id(tmp_path: Path):
    path = tmp_path / "index.html"
    path.write_text('<span class="plain trial passed" id="app.wgpu.smoke::app::Two%20Words.5">')
    assert ReportPage(path).shown_as("passed") == {"smoke::app::Two Words.5": 1}


def test_a_result_the_report_or_the_results_lack_is_told(tmp_path: Path):
    ran = Run(101, "failures:\n    play::b\n\ntest result: FAILED. 1 passed; 1 failed;")
    trials = {"play::a": "passed", "play::b": "failed"}
    leave_results(tmp_path, trials)
    results = tmp_path / "app_gallery/results-wgpu"
    assert verdicts.stored(results, "passed") == {"play::a": 1}

    def problems(shown: dict[str, str]) -> list[str]:
        shown_as = page(tmp_path, shown)
        return list(plays.results_and_report_have_every_trial(ran, tmp_path, shown_as))

    assert not problems(trials)
    assert problems({"play::a": "passed"}) == ["report and results differ on what failed: play::b"]

    twice = page(tmp_path, trials)
    twice.trials.append(("play::a", {"trial", "passed"}))
    assert list(plays.results_and_report_have_every_trial(ran, tmp_path, twice)) == [
        "report and results differ on what passed: play::a"
    ]

    (results / "trials/0.json").unlink()
    assert problems(trials) == [
        "1 passed, and 0 have a result that says so",
        "report and results differ on what passed: play::a",
    ]

    (results / "trials/1.json").unlink()
    assert "play::b failed, and the results have none" in problems(trials)


def test_exactly_the_play_within_its_budget_is_tolerated(tmp_path: Path):
    within = "play::tolerates_what_its_budget_allows"

    def problems(trials: dict[str, str]) -> list[str]:
        return list(plays.a_screenshot_within_its_budget_is_tolerated(page(tmp_path, trials)))

    assert not problems({within: "passed tolerated", "play::other": "passed"})
    assert problems({within: "passed"})
    assert problems({within: "passed tolerated", "play::other": "passed tolerated"})


@pytest.mark.parametrize(
    ("output", "told"),
    [
        ('376 │     panic!("the frame ended");', True),
        ("the scene panicked", False),
        ('376 │ panic!("the frame ended");\nscene `Ends` panicked after it was drawn', False),
    ],
)
def test_a_frames_panic_is_its_plays(output: str, told: bool):
    assert bool(list(plays.a_panic_at_a_frames_end_is_told_at_its_line(Run(101, output)))) != told


@pytest.mark.parametrize(
    ("ends", "report", "problems"),
    [
        ("exit 1", {"failed_shots": [{"name": "fails-to-save"}]}, []),
        (
            "exit 0",
            {},
            [
                "it exited with 0; after failed plays it exits with 1",
                "was meant to fail, and did not: fails-to-save",
            ],
        ),
        (
            "exit 1",
            {"failed_shots": [{"name": "fails-to-save"}, {"name": "saves"}]},
            ["failed, and was not meant to: saves"],
        ),
        (
            "exit 101",
            {"failed_shots": [{"name": "fails-to-save"}]},
            ["it exited with 101; after failed plays it exits with 1"],
        ),
        (
            "kill -KILL $$",
            {"failed_shots": [{"name": "fails-to-save"}]},
            ["it was ended: Killed; after failed plays it exits with 1"],
        ),
    ],
    ids=["as-meant", "none-failed", "another-failed", "crashes", "is-killed"],
)
def test_a_capture_fails_just_the_shots_meant_to(
    tmp_path: Path,
    scripts: Path,
    catalog: Catalog,
    stand_in: StandIn,
    ends: str,
    report: dict[str, object],
    problems: list[str],
):
    out = tmp_path / "out"
    out.mkdir()
    reports = f"""echo '{json.dumps(report)}' >"${{argument#--out=}}/report.json" """
    stand_in(
        "cargo",
        f'for argument; do case "$argument" in --out=*) {reports};; esac; done; {ends}',
    )
    assert list(plays.captured(catalog, scripts, out)) == problems


@pytest.mark.parametrize(
    ("ran", "shown", "problems"),
    [
        (FAILED, SHOWN, []),
        (Run(0, FAILED.output), SHOWN, ["they exited with 0 though some failed"]),
        (CRASHED, SHOWN, ["they ended early: cargo exited with 134"]),
        (
            FAILED,
            {trial: classes.split()[0] for trial, classes in SHOWN.items()},
            ["the report has these as tolerated: none"],
        ),
        (
            Run(101, FAILED.output.replace("the frame", "a frame")),
            SHOWN,
            ["a panic at a frame's end did not fail its play at the line that panics"],
        ),
        (
            Run(101, FAILED.output.replace("4 of 4", "1 of 1")),
            SHOWN,
            ["a play did not tell its panic after its three soft failures"],
        ),
        (
            FAILED,
            {trial: classes for trial, classes in SHOWN.items() if "counts_right" not in trial},
            ["2 passed, and 1 have a result that says so"],
        ),
    ],
    ids=[
        "as-meant",
        "exits-with-0",
        "crashes",
        "tolerates-none",
        "loses-the-panic",
        "loses-a-failure",
        "loses-one",
    ],
)
def test_the_tests_of_the_plays_come_out_as_meant(
    tmp_path: Path,
    scripts: Path,
    catalog: Catalog,
    stand_in: StandIn,
    ran: Run,
    shown: dict[str, str],
    problems: list[str],
):
    out = tmp_path / "tests"
    out.mkdir()
    leave_results(out, shown)
    stand_in("cargo", says(ran))
    assert list(plays.tested(catalog, scripts, out)) == problems
    assert {path.name for path in (tmp_path / "report").iterdir()} == {"index.html", "app_gallery"}


def test_files_that_are_not_as_specified_are_told(
    tmp_path: Path, scripts: Path, catalog: Catalog, stand_in: StandIn
):
    stand_in("dirspec", "exit 1")
    (tmp_path / "report.json").write_text('{"failed_shots": [{"name": "fails-to-save"}]}')
    stand_in("cargo", "exit 1")
    assert list(plays.captured(catalog, scripts, tmp_path)) == [
        f"{tmp_path} is not as plays.dirspec.toml has it"
    ]


def test_a_report_that_cannot_be_copied_hides_nothing_else(
    tmp_path: Path, scripts: Path, catalog: Catalog, stand_in: StandIn
):
    out = tmp_path / "tests"
    out.mkdir()
    leave_results(out, SHOWN)
    (out / "video.mp4").symlink_to(tmp_path / "nowhere")
    stand_in("cargo", says(CRASHED))
    uncopied, crashed = plays.tested(catalog, scripts, out)
    assert uncopied.startswith("the report could not be copied: ")
    assert crashed == "they ended early: cargo exited with 134"


@pytest.mark.parametrize(
    ("file", "text", "fault"),
    [
        ("app_gallery/results-wgpu/trials/2.json", '{"tri', "JSONDecodeError"),
        ("app_gallery/results-wgpu/trials/2.json", "{}", "KeyError"),
        ("index.html", '<i class="trial" id="x">', "ValueError"),
    ],
    ids=["cut-short", "lacks-a-key", "odd-id"],
)
def test_a_misshapen_result_hides_nothing_else(
    tmp_path: Path,
    scripts: Path,
    catalog: Catalog,
    stand_in: StandIn,
    capsys: pytest.CaptureFixture[str],
    file: str,
    text: str,
    fault: str,
):
    out = tmp_path / "tests"
    out.mkdir()
    leave_results(out, SHOWN)
    (out / file).write_text(text)
    unmeant = "    play::app::todo::Todo::counts_right\n\ntest result"
    stand_in("cargo", says(Run(101, FAILED.output.replace("\ntest result", unmeant))))
    with pytest.raises(SystemExit) as ended:
        run.conclude({"tests": plays.tested(catalog, scripts, out)}, as_meant="fine")
    failed, broken_off = str(ended.value.code).splitlines()
    assert failed == "✗ tests: failed, and was not meant to: counts_right"
    assert broken_off.startswith(f"✗ tests: {fault}(")
    assert "the frame ended" in capsys.readouterr().err


def test_a_reference_has_to_hold_once_taken(tmp_path: Path, catalog: Catalog, stand_in: StandIn):
    def problems(ends: str) -> list[str]:
        stand_in("cargo", f'echo "$UPDATE_SNAPSHOTS" >>{tmp_path}/asked; {ends}')
        return list(plays.a_reference_is_taken_when_asked_for(catalog))

    play = "compares_with_a_reference_never_taken"
    passed = "echo 'test result: ok. 1 passed; 0 failed;'"
    took = f"echo '{play} took as its reference: saved.png'"
    passes = f"[ $UPDATE_SNAPSHOTS = 0 ] || {took}; {passed}"
    assert not problems(passes)
    assert (tmp_path / "asked").read_text() == "1\n0\n"

    wrongly_said = f"{play} did not say right what it took at"
    assert problems(passed) == [f"{wrongly_said} 1"]
    assert problems(f"{took}; {passed}") == [f"{wrongly_said} 0"]

    did_not_pass = f"{play} did not pass with it at"
    assert problems(f"{passes}; exit $((1 - UPDATE_SNAPSHOTS))") == [f"{did_not_pass} 0"]
    assert problems("echo 'test result: ok. 0 passed; 0 failed;'") == [
        f"{did_not_pass} 1",
        f"{did_not_pass} 0",
    ]


def test_a_callbacks_panic_ends_the_process_with_its_name(
    tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    play = "play::app::Calls back::paints_with_a_callback"
    page(tmp_path, {play: "unfinished"})
    panic, whose = "the callback panics", "scene `Calls back` panicked after it was drawn"
    said = f"{panic}\n{whose}"

    def problems(ran: Run) -> list[str]:
        panics = '[ "$DEMO_CALLBACK_PANICS" = 1 ] || exit 99'
        stand_in("cargo", f"{LEAVES_NO_DUMP}\n{panics}\n{says(ran)}")
        return list(plays.a_panicking_callback_is_named(catalog, tmp_path))

    assert not problems(Run(134, said))
    for untold in (Run(0, said), Run(134, panic), Run(134, whose)):
        assert problems(untold) == ["the panic was not told with its scene"]

    page(tmp_path, {play: "failed"})
    assert problems(Run(134, said)) == [
        "the report has none as unfinished, not paints_with_a_callback"
    ]


def test_a_kotlin_table_has_to_be_refused(catalog: Catalog, stand_in: StandIn):
    has_table = f"grep -q '^\\[kotlin\\]' {catalog.folder}/gallery.toml"

    def problems(ran: Run) -> list[str]:
        stand_in("cargo", f"{has_table} || exit 99\n{says(ran)}")
        return list(plays.kotlin_is_refused(catalog, REPO / "scripts"))

    refusal = 'give `gallery` in Cargo.toml `features = ["kotlin"]`'
    assert not problems(Run(1, refusal))
    assert not (catalog.folder / "gallery.toml").read_text(), "it is as it was"
    assert problems(Run(0, refusal)) == ["the table was not refused by the feature's name"]
    assert problems(Run(1, "no")) == ["the table was not refused by the feature's name"]


def test_a_video_is_whole_with_every_frame_and_its_pauses():
    def problems(*videos: Mapping[str, object]) -> list[str]:
        shot = {"play": {"frames": 9}, "videos": videos}
        return list(recordings.every_video_is_whole(shot, ["mp4", "gif"]))

    mp4 = {"format": "mp4", "frames": 9, "held": 2}
    assert not problems(mp4, {"format": "gif", "frames": 9, "held": 2})
    assert problems(mp4) == ["was recorded as mp4, not as gif, mp4"]
    assert problems(mp4, {"format": "gif", "frames": 8, "held": 0}) == [
        "has 8 frames as gif, and its play drew 9",
        "never pauses as gif",
    ]


def test_whatever_a_recording_lacks_is_told(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    (tmp_path / "scripts").symlink_to(REPO / "scripts")
    demos: list[str] = []

    def scaffolded(_repo: Path, name: str, variant: Variant, _scenes: Iterable[Path]) -> Path:
        assert variant is VARIANTS["femtovg"]
        demos.append(name)
        return catalog.folder

    monkeypatch.setattr(catalogs, "scaffold", scaffolded)
    report = {"shots": [{"name": "studio-tour", "play": {"frames": 9}}]}
    out = tmp_path / ".tmp/recordings/femtovg"
    captures = f"cd {out} && echo '{json.dumps(report)}' >report.json && echo no >tour.gif"
    stand_in("cargo", f"[ $1 = build ] || {{ {captures}; }}")
    stand_in("dirspec", "exit 1")
    assert list(recordings.recorded(tmp_path, "femtovg")) == [
        f"{out} is not as recordings.dirspec.toml has it",
        "studio-tour was recorded as none, not as apng, gif, mp4",
        "checks-tour was recorded as none, not as apng, gif, mp4",
        "tour.gif is no GIF",
    ]

    stand_in("cargo", "[ $1 = build ] || exit 1")
    assert list(recordings.recorded(tmp_path, "femtovg")) == ["the capture exited with 1"]
    assert not list(out.iterdir()), "what the last run left is gone"
    stand_in("cargo", "[ $1 = build ] || kill -KILL $$")
    assert list(recordings.recorded(tmp_path, "femtovg")) == ["the capture was ended: Killed"]
    assert demos == ["check-femtovg"] * 3


@pytest.mark.parametrize(
    ("run_", "frames", "ran", "failed", "problems"),
    [
        ("GPU", 10, "GPU", [], []),
        ("GPU; exit 1", 0, "GPU", [], ["the capture exited with 1"]),
        ("GPU; kill -KILL $$", 0, "GPU", [], ["the capture was ended: Killed"]),
        ("GPU", 0, "GPU", [], ["the spinner stood still, in 0 frames of 20"]),
        ("GPU", 10, "GPU", ["scrolls"], ["failed, and was not meant to: scrolls"]),
        (
            "CPU",
            10,
            "GPU",
            [],
            [
                "its capture never said that Compose draws on the GPU: ",
                "its capture said that Compose draws on the CPU: ",
            ],
        ),
        (
            "GPU",
            10,
            "CPU",
            [],
            [
                "its tests never said that Compose draws on the GPU: ",
                "its tests said that Compose draws on the CPU: ",
            ],
        ),
    ],
    ids=[
        "as-meant",
        "fails",
        "is-killed",
        "stands-still",
        "another-fails",
        "captures-on-cpu",
        "tests-on-cpu",
    ],
)
def test_composables_have_to_come_out_as_meant(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    catalog: Catalog,
    stand_in: StandIn,
    run_: str,
    frames: int,
    ran: str,
    failed: list[str],
    problems: list[str],
):
    (tmp_path / "scripts").symlink_to(REPO / "scripts")

    def as_meant(*_: object) -> list[str]:
        return []

    for ending in (
        "the_broken_drawing_spares_the_next",
        "the_deadlock_ends_the_run",
        "the_crash_leaves_a_report",
    ):
        monkeypatch.setattr(embeds, ending, as_meant)
    for scenes in ("compose_crashes.scene.rs", "compose_failures.scene.rs"):
        failed = failed + verdicts.meant_to_fail(REPO / "scripts/compose" / scenes)
    listed = "".join(f"    play::app::{name}\n" for name in failed)
    trials = f"failures:\n{listed}\ntest result: FAILED. 9 passed; {len(failed)} failed;"
    out = tmp_path / ".tmp/embeds/with-kotlin"
    out.mkdir(parents=True)
    (out / "left").touch()
    captures = cleandoc(
        f"""
        case "$*" in
        run*)
            echo '{"fcTL" * frames}' >{out}/spinner.apng
            echo Compose draws on the {run_.replace("PU", "PU: llvmpipe >&2")}
            exit ;;
        build* | *--no-run*) exit ;;
        esac
        """
    )
    tested = says(Run(101, f"Compose draws on the {ran}: llvmpipe\n{trials}"))
    stand_in("cargo", f"{captures}\n{tested}")

    assert list(embeds.embedded(catalog, tmp_path, "with-kotlin")) == problems
    assert not (out / "left").exists(), "what the last run left is gone"
    assert (out / "capture.log").read_text().startswith("Compose draws on the")
    if ";" not in run_:
        assert (out / "tests.log").read_text().endswith(f"{len(failed)} failed;\n")


@pytest.mark.parametrize(
    ("output", "right"),
    [
        ("gallery: Compose 1.13.0 draws on the GPU: NVIDIA GeForce RTX 4090", True),
        ("gallery: Compose 1.13.0 draws on the CPU, through llvmpipe", True),
        ("gallery: Compose draws on the CPU: wgpu draws with gl", False),
        ("", False),
    ],
)
def test_the_cpu_does_not_pass_for_the_gpu(output: str, right: bool):
    problems = list(embeds.compose_drew_on_the_gpu(Run(0, output), "capture"))
    assert (not problems) == right


def test_a_broken_drawing_has_to_spare_the_next(
    tmp_path: Path, catalog: Catalog, stand_in: StandIn, capsys: pytest.CaptureFixture[str]
):
    before, after = tmp_path / "before-broken.png", tmp_path / "after-broken.png"

    def problems(ends: str) -> list[str]:
        after.unlink(missing_ok=True)
        stand_in("cargo", f"{MAY_LEAVE_A_DUMP}\necho grey >{before}; {ends}")
        recipe = tmp_path / "broken.toml"
        return list(embeds.the_broken_drawing_spares_the_next(catalog, recipe, tmp_path))

    told = "echo thrown while drawn"
    drawn = f"echo grey >{after}"
    assert not problems(f"{told}; {drawn}; exit 1")
    assert problems(f"{told}; {drawn}") == ["the broken drawing exited with 0, not with 1"]
    assert problems(f"{told}; kill -KILL $$") == [
        "the broken drawing was ended: Killed, not with 1",
        "the broken drawing is not between two others",
    ]
    assert problems(f"{drawn}; exit 1") == [
        "the broken drawing was not told as `thrown while drawn`"
    ]
    assert problems(f"{told}; echo blank >{after}; exit 1") == [
        f"the broken drawing changed the next: {after} is not as before-broken.png"
    ]
    capsys.readouterr()
    assert problems(f"{told}; echo no luck; exit 1") == [
        "the broken drawing is not between two others"
    ]
    assert "no luck" in capsys.readouterr().err


def test_a_deadlock_has_to_end_its_run_and_be_told(
    tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    def problems(ends: str) -> list[str]:
        stand_in("cargo", f"{MAY_LEAVE_A_DUMP}\n{ends}")
        return list(embeds.the_deadlock_ends_the_run(catalog, tmp_path))

    told = "a composable is stuck: it didn't return, and couldn't be stopped (at Crashes.kt:36)"
    assert not problems(f'echo "gallery: {told}" >&2; exit 124')
    untold = f"the deadlock was not told as `{embeds.STUCK_AT.pattern}`"
    assert problems("exit 124") == [untold]
    assert problems("exit 0") == ["the deadlock exited with 0, not with 124", untold]


def test_a_crash_has_to_leave_a_report_with_its_kotlin_stack(
    tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    report = tmp_path / "crash-1.log"

    def problems(stack: str) -> list[str]:
        report.write_text(stack)
        stand_in("cargo", f'{LEAVES_NO_DUMP}\necho "# {report}"; kill -ABRT $$')
        return list(embeds.the_crash_leaves_a_report(catalog, tmp_path))

    assert not problems("j  demo.CrashesKt.Crashes(Z)V+9")
    assert not report.exists(), "each run would leave another"
    assert problems("") == [f"the crash's report has no Kotlin stack: {report}"]

    stand_in("cargo", "kill -SEGV $$")
    assert list(embeds.the_crash_leaves_a_report(catalog, tmp_path)) == [
        "the crash was ended: Segmentation fault, not with -6",
        f"the crash was not told as `{embeds.REPORT.pattern}`",
    ]


def test_a_spinner_that_stands_still_is_told(tmp_path: Path):
    recording = tmp_path / "spinner.apng"
    assert list(embeds.the_spinner_turned(recording)) == [
        "the spinner stood still, in 0 frames of 20"
    ]
    recording.write_bytes(b"fcTL....")
    assert list(embeds.the_spinner_turned(recording)) == [
        "the spinner stood still, in 1 frames of 20"
    ]
    recording.write_bytes(b"fcTL...." * 10)
    assert not list(embeds.the_spinner_turned(recording))


def test_kotlin_tests_have_to_run_and_to_pass(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    results = catalog.folder / "ui/catalog/build/test-results/test"
    results.mkdir(parents=True)
    (tmp_path / "kotlin/runtime/src/test").mkdir(parents=True)

    reruns = 'case "$*" in *" :catalog:test --rerun") ;; *) exit 98 ;; esac'

    def problems(ends: str) -> list[str]:
        stand_in("gradle", f'[ -d "$GALLERY_KOTLIN_TESTS" ] || exit 99\n{reruns}\n{ends}')
        return list(embeds.kotlin_tests_pass(catalog, tmp_path))

    monkeypatch.setenv("GRADLE", "gradle")
    assert problems("exit 3") == ["Gradle exited with 3"]
    assert problems("kill -KILL $$") == ["Gradle was ended: Killed"]
    assert problems("exit 0") == ["Gradle found no tests to run"]
    suite = """echo '<testsuite><testcase name="a"/></testsuite>'"""
    assert not problems(f"{suite} >{results}/TEST-a.xml")

    monkeypatch.delenv("GRADLE")
    with pytest.raises(ToolError, match="GRADLE is not set"):
        problems("exit 0")


def test_a_check_leaves_no_gradle_daemon(catalog: Catalog, repo: Path):
    def options() -> str:
        return run.scaffolded(repo, "with-kotlin").env["GRADLE_OPTS"]

    catalog.env.pop("GRADLE_OPTS", None)
    assert options() == "-Dorg.gradle.daemon=false"
    catalog.env["GRADLE_OPTS"] = "-Xmx64m"
    assert options() == "-Xmx64m -Dorg.gradle.daemon=false"


def test_the_reload_is_of_the_catalog_and_in_gallerys_own_builds(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, catalog: Catalog, stand_in: StandIn
):
    monkeypatch.setenv("CARGO_TARGET_DIR", "/gallerys")
    its = {"CARGO_TARGET_DIR": "/its", "GRADLE_USER_HOME": "/gradle", "GRADLE_OPTS": "-Dits"}
    catalog.env.update(its)
    told = "$CARGO_TARGET_DIR $GRADLE_USER_HOME $GRADLE_OPTS $GALLERY_TEST_CATALOG"
    meant = f"/gallerys /gradle -Dits {catalog.folder}"
    stand_in("gallery-test", f'[ "{told}" = "{meant}" ] || exit 99')
    assert not list(embeds.an_edit_is_drawn(catalog, tmp_path))

    # As nextest does when no test has the name.
    stand_in("gallery-test", "exit 4")
    told = f"`{embeds.RELOADS}` exited with 4"
    assert list(embeds.an_edit_is_drawn(catalog, tmp_path)) == [told]
    assert f"fn {embeds.RELOADS}()" in (REPO / "src/kotlin/tests/reload.rs").read_text()


@pytest.mark.parametrize(
    ("asked", "done", "demos"),
    [
        (
            [],
            ["with-kotlin", "with-kotlin-wgpu", "kotlin-tests", "reload"],
            ["with-kotlin", "with-kotlin-wgpu"],
        ),
        (["with-kotlin-wgpu"], ["with-kotlin-wgpu"], ["with-kotlin-wgpu"]),
        (["reload", "kotlin-tests"], ["kotlin-tests", "reload"], ["with-kotlin"]),
    ],
)
def test_the_embeds_are_checked_in_part(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    catalog: Catalog,
    asked: list[str],
    done: list[str],
    demos: list[str],
):
    made: list[str] = []
    ran: list[str] = []

    def scaffolded(_repo: Path, demo: str) -> Catalog:
        made.append(demo)
        return catalog

    def part(name: str) -> Iterator[str]:
        ran.append(name)
        yield from ()

    def embedded(_catalog: Catalog, _repo: Path, demo: str) -> Iterator[str]:
        return part(demo)

    def tests(_catalog: Catalog, _repo: Path) -> Iterator[str]:
        return part("kotlin-tests")

    def edit(_catalog: Catalog, _repo: Path) -> Iterator[str]:
        return part("reload")

    monkeypatch.setattr(embeds, "root", lambda: tmp_path)
    monkeypatch.setattr(embeds, "scaffolded", scaffolded)
    monkeypatch.setattr(embeds, "embedded", embedded)
    monkeypatch.setattr(embeds, "kotlin_tests_pass", tests)
    monkeypatch.setattr(embeds, "an_edit_is_drawn", edit)
    monkeypatch.setattr("sys.argv", ["gallery-check", "embeds", *asked])
    cli.main()
    assert ran == done, "the reload last, as it edits the catalog"
    assert made == demos, "another part may be running in the rest"


def test_every_parts_problems_are_told_at_the_end(capsys: pytest.CaptureFixture[str]):
    def breaks_off() -> Iterator[str]:
        yield "one"
        subprocess.run(["false"], check=True)

    def lacks_a_file() -> Iterator[str]:
        yield Path("/nowhere/report.json").read_text()

    def misreads_a_file() -> Iterator[str]:
        yield json.loads("{}")["shots"]

    def is_killed() -> Iterator[str]:
        yield subprocess.check_output(["sh", "-c", "kill -KILL $$"], text=True)

    parts = {
        "wgpu": breaks_off(),
        "glow": is_killed(),
        "report": lacks_a_file(),
        "shots": misreads_a_file(),
        "femtovg": ["two"],
    }
    with pytest.raises(SystemExit) as ended:
        run.conclude(parts, as_meant="fine")
    assert ended.value.code == cleandoc(
        """
        ✗ wgpu: one
        ✗ wgpu: `false` exited with 1
        ✗ glow: `sh -c 'kill -KILL $$'` was ended: Killed
        ✗ report: [Errno 2] No such file or directory: '/nowhere/report.json'
        ✗ shots: KeyError('shots'), from the traceback above
        ✗ femtovg: two
        """
    )
    assert "in misreads_a_file" in capsys.readouterr().err
    run.conclude({"wgpu": []}, as_meant="fine")
    assert capsys.readouterr().err == "✓ fine\n"


@pytest.mark.parametrize(
    ("check", "parts"),
    [
        (
            plays.plays,
            {
                "the capture": "captured",
                "the tests": "tested",
                "their files": "files_as_specified",
                "failing snapshots": "failing_snapshots_are_shown",
                "UPDATE_SNAPSHOTS": "a_reference_is_taken_when_asked_for",
                "a panicking callback": "a_panicking_callback_is_named",
                "[kotlin] without its feature": "kotlin_is_refused",
            },
        ),
        (recordings.recordings, {"wgpu": "recorded wgpu", "femtovg": "recorded femtovg"}),
        (
            embeds.embeds,
            {
                "with-kotlin": "embedded with-kotlin",
                "with-kotlin-wgpu": "embedded with-kotlin-wgpu",
                "kotlin-tests": "kotlin_tests_pass",
                "reload": "an_edit_is_drawn",
            },
        ),
    ],
    ids=["plays", "recordings", "embeds"],
)
def test_a_check_has_all_its_parts(
    monkeypatch: pytest.MonkeyPatch, repo: Path, check: Callable[[], None], parts: dict[str, str]
):
    def tells_its_demo(part: str) -> Callable[..., list[str]]:
        return lambda *given: [" ".join([part, *(one for one in given if isinstance(one, str))])]

    for part in {told.split()[0] for told in parts.values()}:
        monkeypatch.setattr(f"{check.__module__}.{part}", tells_its_demo(part))
    with pytest.raises(SystemExit) as ended:
        check()
    assert str(ended.value.code).splitlines() == [
        f"✗ {part}: {told}" for part, told in parts.items()
    ]


def test_failing_snapshots_have_to_fail_and_to_be_shown(
    catalog: Catalog, stand_in: StandIn, capfd: pytest.CaptureFixture[str]
):
    def problems(ends: str) -> list[str]:
        stand_in("cargo", f'echo "$*"; {ends}')
        return list(plays.failing_snapshots_are_shown(catalog))

    assert not problems("exit 101")
    assert capfd.readouterr().err.endswith(" -- reference\n")
    meant = "after failed tests it exits with 101"
    assert problems("exit 0") == [f"it exited with 0; {meant}"]
    assert problems("exit 1") == [f"it exited with 1; {meant}"]
    assert problems("kill -KILL $$") == [f"it was ended: Killed; {meant}"]


def test_plays_are_not_judged_by_an_earlier_runs_report(
    monkeypatch: pytest.MonkeyPatch, repo: Path
):
    report = repo / ".tmp/plays/report.json"
    report.parent.mkdir(parents=True)
    report.touch()

    def concluded(*_: object, as_meant: str) -> None:
        assert not report.exists(), as_meant

    monkeypatch.setattr(plays, "conclude", concluded)
    plays.plays()
    assert report.parent.is_dir()


def test_what_a_run_said_is_shown_only_for_a_problem(capsys: pytest.CaptureFixture[str]):
    ran = Run(1, "said")
    assert not list(run.explained(ran, []))
    assert not capsys.readouterr().err
    assert list(run.explained(ran, ["wrong", "also"])) == ["wrong", "also"]
    assert capsys.readouterr().err == "said\n"
    with pytest.raises(json.JSONDecodeError):
        list(run.explained(ran, (json.loads(text) for text in ["{"])))
    assert capsys.readouterr().err == "said\n"


def test_a_test_run_is_read_without_colours(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, stand_in: StandIn
):
    monkeypatch.setenv("CLICOLOR_FORCE", "1")
    monkeypatch.setenv("FORCE_COLOR", "1")
    stand_in("cargo", 'echo "$NO_COLOR $CLICOLOR_FORCE $FORCE_COLOR"')
    assert run.tests(Catalog(tmp_path, dict(os.environ))).output == "1 0 0\n"


@pytest.mark.parametrize("check", ["plays", "recordings", "embeds"])
def test_each_check_goes_by_its_name(monkeypatch: pytest.MonkeyPatch, check: str):
    ran: list[str] = []

    def checked() -> None:
        """Check."""
        ran.append(check)

    monkeypatch.setattr(cli, check, checked)
    monkeypatch.setattr("sys.argv", ["gallery-check", check])
    cli.main()
    assert ran == [check]
