import subprocess
from collections.abc import Callable
from inspect import cleandoc
from pathlib import Path

import pytest
from conftest import StandIn

from gallery_release import cli
from gallery_release.repo import (
    UNRELEASED,
    VERSION_LINE,
    Level,
    ToolError,
    command,
    date_unreleased,
    declared_version,
    documented,
    fresh,
    next_version,
    rewrite,
    root,
    run,
    unreleased_notes,
)

CHANGELOG = f"""# Changelog

{UNRELEASED}

- a fix nobody has released yet

## [0.1.0] - 2026-08-15

- the first one

## 2026-08-14

- from before any of this was tagged
"""


def test_release_runs_every_gate(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    calls: list[tuple[tuple[str, ...], Path]] = []

    def run(*command: str, cwd: Path) -> str:
        calls.append((command, cwd))
        return ""

    monkeypatch.setattr(cli, "run", run)

    cli.run_release_checks(tmp_path)

    assert calls == [
        (("just", "dev::validate"), tmp_path),
        (("just", "dev::audit"), tmp_path),
        (("just", "dev::outdated"), tmp_path),
    ]


def test_input_that_ends_at_the_question_releases_nothing(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    manifest = tmp_path / "Cargo.toml"
    manifest.write_text('version = "0.1.0"\n')
    (tmp_path / "CHANGELOG.md").write_text(CHANGELOG)

    def run(*command: str, cwd: Path, capture: bool = False) -> str:
        assert capture, "only what reads the repo may run"
        return "main" if "branch" in command else ""

    def finds(answer: object) -> Callable[..., object]:
        return lambda *_: answer

    def ends(_: str = "") -> str:
        raise EOFError

    monkeypatch.setattr(cli, "root", lambda: tmp_path)
    monkeypatch.setattr(cli, "run", run)
    monkeypatch.setattr(cli, "declared_version", finds("0.1.0"))
    monkeypatch.setattr(cli, "check_inheritance", finds(None))
    monkeypatch.setattr(cli, "already_tagged", finds(False))
    monkeypatch.setattr("builtins.input", ends)
    monkeypatch.setattr("sys.argv", ["gallery-release", "tag", "minor"])

    with pytest.raises(SystemExit) as stopped:
        cli.main()

    assert stopped.value.code == "gallery-release: nothing done"
    assert manifest.read_text() == 'version = "0.1.0"\n'


@pytest.mark.parametrize(
    ("ends", "code"),
    [("exit 3", 3), ("kill -KILL $$", "gallery-demo: `sh` was ended: Killed")],
    ids=["exits", "is-killed"],
)
def test_a_command_that_was_killed_could_not_say_so_itself(ends: str, code: int | str):
    with pytest.raises(SystemExit) as stopped, command("gallery-demo"):
        subprocess.run(["sh", "-c", ends], check=True)
    assert stopped.value.code == code


def test_a_command_that_must_succeed_says_how_it_did_not(
    tmp_path: Path, stand_in: StandIn, capfd: pytest.CaptureFixture[str]
):
    stand_in("cargo", """echo '{"packages": [{"version": "1.2.3"}]}'""")
    assert declared_version(tmp_path) == "1.2.3"
    stand_in("cargo", "echo the manifest is broken >&2; exit 101")
    with pytest.raises(ToolError, match=r"^`cargo metadata .*` exited with 101$"):
        declared_version(tmp_path)
    assert capfd.readouterr().err == "the manifest is broken\n"
    stand_in("cargo", "kill -KILL $$")
    with pytest.raises(ToolError, match=r"^`cargo metadata .*` was ended: Killed$"):
        declared_version(tmp_path)

    stand_in("just", "echo checking")
    run("just", "dev::validate", cwd=tmp_path)
    assert capfd.readouterr().out == "checking\n"

    stand_in("git", "kill -KILL $$")
    with pytest.raises(ToolError, match=r"^`git rev-parse` was ended: Killed$"):
        root()


def test_a_folder_that_cannot_be_emptied_says_why(tmp_path: Path):
    kept = tmp_path / "out/kept"
    kept.mkdir(parents=True)
    (kept / "file").touch()
    kept.chmod(0o500)
    try:
        with pytest.raises(PermissionError, match="kept"):
            fresh(tmp_path / "out")
    finally:
        kept.chmod(0o700)
    assert not list(fresh(tmp_path / "out").iterdir())


def test_a_level_moves_its_own_part_and_resets_what_is_under_it():
    assert next_version("1.4.2", Level.major) == "2.0.0"
    assert next_version("1.4.2", Level.minor) == "1.5.0"
    assert next_version("1.4.2", Level.patch) == "1.4.3"


def test_the_notes_are_the_lines_under_unreleased_and_stop_at_the_next_section():
    assert unreleased_notes(CHANGELOG) == ["- a fix nobody has released yet"]


def test_an_unreleased_section_with_nothing_under_it_releases_nothing():
    changelog = cleandoc(f"""
        # Changelog

        {UNRELEASED}

        ## [0.1.0] - 2026-08-15
    """)
    assert unreleased_notes(changelog) == []


def test_a_changelog_without_the_section_is_a_fault_rather_than_an_empty_release():
    changelog = cleandoc("""
        # Changelog

        ## [0.1.0] - 2026-08-15
    """)
    with pytest.raises(ToolError):
        unreleased_notes(changelog)


def test_a_version_counts_as_documented_only_with_a_dated_heading_of_its_own():
    assert documented(CHANGELOG, "0.1.0")
    assert not documented(CHANGELOG, "0.2.0")
    # Dates alone headed the sections before any of this was released.
    assert not documented(CHANGELOG, "2026-08-14")


def test_a_rewrite_that_matched_once_lands(tmp_path: Path) -> None:
    manifest = tmp_path / "Cargo.toml"
    manifest.write_text(
        cleandoc("""
            [workspace.package]
            version = "0.1.0"
            edition = "2024"
        """)
    )

    rewrite(manifest, VERSION_LINE, 'version = "0.2.0"')

    assert 'version = "0.2.0"' in manifest.read_text()


@pytest.mark.parametrize(
    "manifest",
    [
        cleandoc("""
            [workspace.package]
            edition = "2024"
        """),
        cleandoc("""
            [workspace.package]
            version = "0.1.0"

            [other]
            version = "0.1.0"
        """),
    ],
    ids=["missing", "twice"],
)
def test_a_rewrite_that_did_not_match_exactly_once_is_a_fault(
    tmp_path: Path, manifest: str
) -> None:
    path = tmp_path / "Cargo.toml"
    path.write_text(manifest)

    with pytest.raises(ToolError):
        rewrite(path, VERSION_LINE, 'version = "0.2.0"')


def test_dating_unreleased_keeps_a_fresh_section_for_the_next_release(tmp_path: Path) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text(CHANGELOG)

    date_unreleased(changelog, "0.2.0", "2026-09-02")

    released = changelog.read_text()
    dated = cleandoc(f"""
        {UNRELEASED}

        ## [0.2.0] - 2026-09-02
    """)
    assert dated in released
    assert unreleased_notes(released) == []
    assert documented(released, "0.2.0")
    assert "- a fix nobody has released yet" in released
