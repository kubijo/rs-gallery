"""Apply documented, version-scoped exceptions to what cargo-outdated and Gradle find outdated."""

import json
import os
import subprocess
import tomllib
from pathlib import Path
from typing import TypedDict, cast

import tyro

from .repo import command, gradle, root


class Dependency(TypedDict):
    name: str
    project: str
    latest: str
    compat: str


class ExceptionPolicy(TypedDict):
    packages: list[str]
    project: str
    latest: str
    reason: str


class Policy(TypedDict, total=False):
    exceptions: list[ExceptionPolicy]


class Report(TypedDict):
    dependencies: list[Dependency]


def check_updates(
    dependencies: list[Dependency], exceptions: list[ExceptionPolicy]
) -> tuple[list[str], list[str]]:
    """Return accepted updates and errors, keeping compatible updates and stale policy visible."""
    allowed: dict[tuple[str, str, str], str] = {}
    for exception in exceptions:
        reason = exception["reason"].strip()
        if not reason:
            raise ValueError("outdated exceptions require a reason")
        for package in exception["packages"]:
            allowed[package, exception["project"], exception["latest"]] = reason

    used: set[tuple[str, str, str]] = set()
    notes: list[str] = []
    errors: list[str] = []
    for dependency in dependencies:
        key = dependency["name"], dependency["project"], dependency["latest"]
        name, project, latest = key
        compat = dependency["compat"]
        update = f"{name}: {project} -> {latest} (compatible: {compat})"
        if key in allowed and compat == "---":
            used.add(key)
            notes.append(f"{update}\n  {allowed[key]}")
        else:
            errors.append(update)
    for name, project, latest in sorted(allowed.keys() - used):
        errors.append(f"unused outdated exception: {name} {project} -> {latest}")
    return notes, errors


def report(command: list[str], repo: Path, env: dict[str, str]) -> list[Dependency]:
    """What a command that prints cargo-outdated's JSON found."""
    done = subprocess.run(
        command,
        cwd=repo,
        env=os.environ | env,
        text=True,
        stdout=subprocess.PIPE,
        check=True,
    )
    return cast(Report, json.loads(done.stdout))["dependencies"]


def main() -> None:
    with command("gallery-outdated"):
        tyro.cli(outdated, prog="gallery-outdated")


def outdated() -> None:
    """Report the direct dependencies, Rust and Kotlin, that outdated.toml doesn't except."""
    repo = root()
    policy = cast(Policy, tomllib.loads((repo / "outdated.toml").read_text()))
    temporary = repo / ".tmp"
    temporary.mkdir(exist_ok=True)
    crates = report(
        ["cargo", "outdated", "--root-deps-only", "--format", "json"],
        repo,
        {"TMPDIR": str(temporary)},
    )
    gradle_home = temporary / "gradle"
    modules = report(
        [
            gradle(),
            "--quiet",
            "--console=plain",
            "--no-daemon",
            "--project-dir=scripts/compose/outdated",
            f"--project-cache-dir={gradle_home / 'outdated'}",
            "outdated",
        ],
        repo,
        {"GRADLE_USER_HOME": os.environ.get("GRADLE_USER_HOME", str(gradle_home))},
    )
    notes, errors = check_updates(crates + modules, policy.get("exceptions", []))
    for note in notes:
        print(f"note: {note}")
    for error in errors:
        print(f"error: {error}")
    raise SystemExit(bool(errors))
