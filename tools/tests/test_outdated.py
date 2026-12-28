import json
from inspect import cleandoc
from pathlib import Path

import pytest
from conftest import StandIn

from gallery_release import outdated

REASON = "Keep scene dependencies compatible."
EXCEPTIONS: list[outdated.ExceptionPolicy] = [
    {
        "packages": ["egui"],
        "project": "0.36.2",
        "latest": "0.37.0",
        "reason": REASON,
    }
]


def dependency(
    *, name: str = "egui", project: str = "0.36.2", latest: str = "0.37.0", compat: str = "---"
) -> outdated.Dependency:
    return {"name": name, "project": project, "latest": latest, "compat": compat}


def test_only_the_documented_upgrade_is_accepted():
    notes, errors = outdated.check_updates([dependency()], EXCEPTIONS)
    assert not errors
    assert REASON in notes[0]


@pytest.mark.parametrize(
    "changes",
    [
        {"compat": "0.36.3"},
        {"latest": "0.37.1"},
        {"project": "0.36.3"},
        {"name": "another-crate"},
    ],
)
def test_new_updates_still_fail(changes: dict[str, str]) -> None:
    notes, errors = outdated.check_updates([dependency(**changes)], EXCEPTIONS)
    assert not notes
    assert errors


def test_obsolete_exceptions_fail():
    _, errors = outdated.check_updates([], EXCEPTIONS)
    assert errors == ["unused outdated exception: egui 0.36.2 -> 0.37.0"]


def test_updates_without_exceptions_fail():
    _, errors = outdated.check_updates([dependency()], [])
    assert errors == ["egui: 0.36.2 -> 0.37.0 (compatible: ---)"]


def test_no_updates_and_no_exceptions_pass():
    assert outdated.check_updates([], []) == ([], [])


def test_exceptions_require_reasons():
    with pytest.raises(ValueError, match="require a reason"):
        exception = EXCEPTIONS[0].copy()
        exception["reason"] = " "
        outdated.check_updates([], [exception])


EXCEPTED = cleandoc("""
    [[exceptions]]
    packages = ["egui"]
    project = "0.36.2"
    latest = "0.37.0"
    reason = "Keep scenes compatible."
""")
KOTLIN = dependency(name="kotlin", project="2.4.0", latest="2.5.0")

# What each tool has to be asked, else it exits with 99.
ASKED = {
    "cargo": '[ "$TMPDIR $*" = "$PWD/.tmp outdated --root-deps-only --format json" ]',
    "gradle": 'case "$GRADLE_USER_HOME $*" in '
    '"$PWD/.tmp/gradle "*" --project-dir=scripts/compose/outdated "*) ;; *) false ;; esac',
}


@pytest.mark.parametrize(
    ("policy", "crates", "modules", "ends", "expected", "told"),
    [
        ("", [], [], {}, 0, []),
        ("", [dependency()], [], {}, 1, ["error: egui:"]),
        (EXCEPTED, [dependency()], [], {}, 0, ["note: egui:"]),
        (EXCEPTED, [dependency()], [KOTLIN], {}, 1, ["note: egui:", "error: kotlin:"]),
        ("", [], [], {"cargo": "exit 1"}, 1, []),
        ("", [], [], {"gradle": "exit 2"}, 2, []),
        ("", [], [], {"cargo": "kill -KILL $$"}, "gallery-outdated: `cargo` was ended: Killed", []),
    ],
    ids=[
        "clean",
        "egui-is-outdated",
        "egui-is-excepted",
        "kotlin-is-outdated",
        "cargo-fails",
        "gradle-fails",
        "cargo-is-killed",
    ],
)
def test_command_keeps_its_tools_errors_and_applies_repo_policy(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    stand_in: StandIn,
    capsys: pytest.CaptureFixture[str],
    policy: str,
    crates: list[outdated.Dependency],
    modules: list[outdated.Dependency],
    ends: dict[str, str],
    expected: int | str,
    told: list[str],
) -> None:
    (tmp_path / "outdated.toml").write_text(policy)
    for tool, found in (("cargo", crates), ("gradle", modules)):
        says = f"echo '{json.dumps({'dependencies': found})}'"
        stand_in(tool, f"{ASKED[tool]} || exit 99\n{says}\n{ends.get(tool, '')}")
    monkeypatch.setattr(outdated, "root", lambda: tmp_path)
    monkeypatch.setenv("GRADLE", "gradle")
    monkeypatch.delenv("GRADLE_USER_HOME", raising=False)
    monkeypatch.setattr("sys.argv", ["gallery-outdated"])
    with pytest.raises(SystemExit) as stopped:
        outdated.main()
    assert stopped.value.code == expected
    # The reason for an exception is indented under it.
    said = [line.split() for line in capsys.readouterr().out.splitlines() if line[0] != " "]
    assert [f"{verdict} {name}" for verdict, name, *_ in said] == told


@pytest.mark.parametrize(("argument", "code"), [("--help", 0), ("--fix", 2)])
def test_an_argument_does_not_start_the_check(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, argument: str, code: int
) -> None:
    monkeypatch.setattr(outdated, "root", lambda: tmp_path)
    monkeypatch.setattr("sys.argv", ["gallery-outdated", argument])
    with pytest.raises(SystemExit) as stopped:
        outdated.main()
    assert stopped.value.code == code
