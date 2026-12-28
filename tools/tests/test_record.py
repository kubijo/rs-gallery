import gzip
import signal
import subprocess
import tomllib
from collections.abc import Iterable
from pathlib import Path

import pytest
from conftest import StandIn

from gallery_demo import catalog
from gallery_demo.scaffold import Variant
from gallery_perf import cli, record
from gallery_release.repo import ToolError

# Shell that saves a profile where samply is told to.
SAVES = 'for word; do case "$word" in --output=*) echo cut short >"${word#--output=}" ;; esac; done'


@pytest.fixture
def ran(monkeypatch: pytest.MonkeyPatch, tmp_path: Path, stand_in: StandIn) -> Path:
    """The commands a recording ran, of a repo at `tmp_path` that lets samply sample."""
    log = tmp_path / "ran"
    log.touch()
    for tool in ("cargo", "samply"):
        stand_in(tool, f'echo "$GALLERY_SCENE_GLOBS {tool} $*" >>{log}\n{SAVES}')

    def scaffolded(repo: Path, name: str, _variant: Variant, _scenes: Iterable[Path]) -> Path:
        demo = repo / ".tmp" / f"demo-{name}"
        demo.mkdir(parents=True, exist_ok=True)
        (demo / "Cargo.toml").write_text('[package]\nname = "demo"\n')
        return demo

    monkeypatch.delenv("CARGO_TARGET_DIR", raising=False)
    monkeypatch.setattr(catalog, "scaffold", scaffolded)
    monkeypatch.setattr(record, "root", lambda: tmp_path)
    monkeypatch.setattr(record, "PARANOID", tmp_path / "perf_event_paranoid")
    return log


def test_what_is_built_with_symbols_is_what_is_recorded(tmp_path: Path, ran: Path):
    profile = record.record("orbit", "before", frames=60)
    assert profile == tmp_path / ".tmp/reports/before/profile.json.gz"

    [build, recording] = ran.read_text().splitlines()
    scenes = f"{tmp_path}/.tmp/demo-profile/*.scene.rs"
    assert build.startswith(f"{scenes} cargo ")
    assert "--profile=profiling" in build
    manifest = tomllib.loads((tmp_path / ".tmp/demo-profile/Cargo.toml").read_text())
    assert manifest["profile"]["profiling"] == {"inherits": "release", "debug": True}
    gallery = f"{tmp_path}/.tmp/target/demo-profile/profiling/gallery"
    assert recording == (
        f"{scenes} samply record --save-only --output={profile}"
        f" -- {gallery} --frames=60 --scene=orbit"
    )


def test_only_the_recording_finds_the_machines_drivers(
    monkeypatch: pytest.MonkeyPatch, ran: Path, stand_in: StandIn
):
    def with_drivers(env: dict[str, str]) -> dict[str, str]:
        return env | {"DRIVERS": "found"}

    monkeypatch.setattr(record, "with_drivers", with_drivers)
    for tool in ("cargo", "samply"):
        stand_in(tool, f'echo "{tool} $DRIVERS" >>{ran}\n{SAVES}')
    record.record("", record.LATEST, frames=60)
    assert ran.read_text() == "cargo \nsamply found\n"


def test_only_the_latest_report_is_replaced(tmp_path: Path, ran: Path):
    reports = tmp_path / ".tmp/reports"
    for name in (record.LATEST, "before"):
        (reports / name).mkdir(parents=True)
        (reports / name / "symbols.json").touch()

    with pytest.raises(ToolError, match="before already exists"):
        record.record("", "before", frames=60)
    assert (reports / "before/symbols.json").exists()
    assert not ran.read_text()

    for unnamed in (record.LATEST, ""):
        (reports / record.LATEST / "symbols.json").touch()
        record.record("", unnamed, frames=60)
        assert not (reports / record.LATEST / "symbols.json").exists()


def test_the_latest_report_stays_until_there_is_something_to_record(
    tmp_path: Path, ran: Path, stand_in: StandIn
):
    latest = tmp_path / ".tmp/reports" / record.LATEST
    latest.mkdir(parents=True)
    stand_in("cargo", "exit 101")
    with pytest.raises(subprocess.CalledProcessError):
        record.record("", record.LATEST, frames=60)
    assert latest.exists()
    assert not ran.read_text()


def test_a_recording_that_fails_or_saves_nothing_is_none(ran: Path, stand_in: StandIn):
    stand_in("samply", "exit 1")
    with pytest.raises(subprocess.CalledProcessError):
        record.record("", record.LATEST, frames=60)
    stand_in("samply", "exit 0")
    with pytest.raises(ToolError, match=r"saved no .*/00-latest/profile\.json\.gz"):
        record.record("", record.LATEST, frames=60)


def test_what_a_recording_needs_is_told_first(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, ran: Path
):
    level = tmp_path / "perf_event_paranoid"
    level.write_text("2\n")
    with pytest.raises(ToolError, match="perf_event_paranoid is 2"):
        record.record("", record.LATEST, frames=60)
    level.write_text("1\n")
    record.require_perf_events()

    monkeypatch.setenv("PATH", str(tmp_path))
    with pytest.raises(ToolError, match="samply is not on PATH"):
        record.record("", record.LATEST, frames=60)
    assert not ran.read_text()


@pytest.mark.parametrize("code", [0, 130])
def test_ctrl_c_ends_the_recording_and_keeps_it(ran: Path, stand_in: StandIn, code: int):
    stand_in("samply", f"kill -INT $PPID; sleep 0.2; {SAVES}; exit {code}")
    # A shell's background job starts with it ignored.
    signal.signal(signal.SIGINT, signal.default_int_handler)
    assert record.record("", record.LATEST, frames=60).exists()
    assert signal.getsignal(signal.SIGINT) is signal.default_int_handler


@pytest.mark.parametrize(
    "ends", ["kill -INT $PPID; sleep 0.2", SAVES], ids=["saves-none", "on-its-own"]
)
def test_only_an_interrupted_recording_may_fail(ran: Path, stand_in: StandIn, ends: str):
    stand_in("samply", f"{ends}; exit 130")
    signal.signal(signal.SIGINT, signal.default_int_handler)
    with pytest.raises(subprocess.CalledProcessError):
        record.record("", record.LATEST, frames=60)


@pytest.mark.parametrize("whole", [True, False], ids=["with-symbols", "without"])
def test_a_recording_is_told_of_even_without_its_symbols(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    whole: bool,
):
    profile = tmp_path / "profile.json.gz"
    profile.write_bytes(gzip.compress(b'{"libs": [], "threads": []}') if whole else b"cut short")
    asked: list[tuple[str, str, int]] = []

    def recorded(scene: str, report: str, frames: int) -> Path:
        asked.append((scene, report, frames))
        return profile

    monkeypatch.setattr(cli, "record_profile", recorded)
    monkeypatch.setattr(
        "sys.argv",
        ["gallery-perf", "record", "--scene=full canvas", "--report=before", "--frames=60"],
    )
    cli.main()
    assert asked == [("full canvas", "before", 60)]
    told = capsys.readouterr()
    assert told.err.partition("(")[0] == ("" if whole else "no symbols: BadGzipFile")
    assert (tmp_path / "symbols.json").exists() == whole
    assert f"samply load {profile}" in told.out
