"""What the repo says about its own version, the edits that move it, and how its tools end.

Kept apart from the CLIs so the parts worth testing can be.
"""

import json
import os
import re
import shutil
import signal
import subprocess
import tomllib
from collections.abc import Generator
from contextlib import contextmanager
from datetime import UTC, datetime
from enum import StrEnum
from pathlib import Path

MEMBERS = ("gallery-macros", "gallery-build")
UNRELEASED = "## [Unreleased]"

# The one line that carries a version. Anchored at the start of a line, which no dependency's
# `version = ` is, so a miss means the manifest stopped declaring it there.
VERSION_LINE = re.compile(r'^version = "[^"]+"$', re.MULTILINE)


class ToolError(Exception):
    """Something a tool cannot proceed past, phrased for whoever ran it."""


@contextmanager
def command(name: str) -> Generator[None]:
    """Run the command `name`, which tells a fault in a line and ends at Ctrl+C."""
    # Bash stops at Ctrl+C only if what it ran died of the signal:
    # after an exit, a script goes on to its next command.
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    try:
        yield
    except subprocess.CalledProcessError as failed:
        if failed.returncode < 0:
            raise SystemExit(f"{name}: `{failed.cmd[0]}` {ended(failed.returncode)}") from None
        # What it ran has said why.
        raise SystemExit(failed.returncode) from None
    except (OSError, ToolError) as fault:
        raise SystemExit(f"{name}: {fault}") from None


def ended(status: int) -> str:
    """How a command came to `status`, which is below zero after a signal."""
    if status < 0:
        return f"was ended: {signal.strsignal(-status)}"
    return f"exited with {status}"


class Level(StrEnum):
    """Which part of the version a release moves."""

    major = "major"
    minor = "minor"
    patch = "patch"


def root() -> Path:
    """The repo this is being run against.

    Asked of git rather than derived from `__file__`: installed, this module lives in a nix store
    venv that knows nothing about where the checkout is.
    """
    found = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], text=True, capture_output=True, check=False
    )
    if found.returncode != 0:
        said = found.stderr.strip().removeprefix("fatal: ")
        raise ToolError(said or f"`git rev-parse` {ended(found.returncode)}")
    return Path(found.stdout.strip())


def gradle() -> str:
    """The Gradle to run, which the dev shell names."""
    if named := os.environ.get("GRADLE"):
        return named
    raise ToolError("GRADLE is not set: enter the dev shell, which sets it")


def fresh(folder: Path) -> Path:
    """`folder`, with nothing in it."""
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)
    return folder


def run(*command: str, cwd: Path, capture: bool = False) -> str:
    """A command that must succeed, and what it printed if that is captured."""
    # Never stderr, where it says why it failed.
    stdout = subprocess.PIPE if capture else None
    done = subprocess.run(command, cwd=cwd, text=True, stdout=stdout, check=False)
    if done.returncode != 0:
        raise ToolError(f"`{' '.join(command)}` {ended(done.returncode)}")
    return done.stdout.strip() if capture else ""


def declared_version(root: Path) -> str:
    """The version every crate resolves to, which is one version or a fault.

    Asked of cargo, which resolves `version.workspace`.
    """
    metadata = json.loads(
        run("cargo", "metadata", "--no-deps", "--format-version", "1", cwd=root, capture=True)
    )
    versions = {package["version"] for package in metadata["packages"]}
    if len(versions) != 1:
        raise ToolError(f"the crates disagree on a version: {', '.join(sorted(versions))}")
    return versions.pop()


def check_inheritance(root: Path) -> None:
    """That the members take that version rather than declaring one of their own."""
    for member in MEMBERS:
        manifest = tomllib.loads((root / member / "Cargo.toml").read_text())
        if manifest["package"].get("version") != {"workspace": True}:
            raise ToolError(f"{member} declares a version instead of inheriting it")


def next_version(current: str, level: Level) -> str:
    """`current` with `level` moved on, and everything below it reset."""
    major, minor, patch = (int(part) for part in current.split("."))
    if level is Level.major:
        return f"{major + 1}.0.0"
    if level is Level.minor:
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def unreleased_notes(changelog: str) -> list[str]:
    """The lines written under `## [Unreleased]`, which are what a release releases."""
    lines = changelog.splitlines()
    if UNRELEASED not in lines:
        raise ToolError(f"CHANGELOG.md has no '{UNRELEASED}' section")
    start = lines.index(UNRELEASED) + 1
    after = next(
        (at for at, line in enumerate(lines[start:], start) if line.startswith("## ")),
        len(lines),
    )
    return [line for line in lines[start:after] if line.strip()]


def documented(changelog: str, version: str) -> bool:
    """Whether the CHANGELOG carries a dated section for `version`."""
    heading = rf"^## \[{re.escape(version)}\] - \d{{4}}-\d{{2}}-\d{{2}}$"
    return re.search(heading, changelog, re.MULTILINE) is not None


def date_unreleased(path: Path, version: str, date: str) -> None:
    """Move the pending notes into a dated release, leaving a fresh section above them."""
    rewrite(
        path,
        re.compile(rf"^{re.escape(UNRELEASED)}$", re.MULTILINE),
        f"{UNRELEASED}\n\n## [{version}] - {date}",
    )


def already_tagged(root: Path, version: str) -> bool:
    return (
        subprocess.run(
            ["git", "rev-parse", "-q", "--verify", f"refs/tags/v{version}"],
            cwd=root,
            capture_output=True,
            check=False,
        ).returncode
        == 0
    )


def rewrite(path: Path, pattern: re.Pattern[str], replacement: str) -> None:
    """Exactly one substitution, or a fault.

    A pattern that missed would say nothing, and one that matched twice would mean the file had
    grown a second place to say the same thing.
    """
    before = path.read_text()
    found = len(pattern.findall(before))
    if found != 1:
        raise ToolError(f"{path.name}: {pattern.pattern!r} matched {found} times, want 1")
    path.write_text(pattern.sub(replacement, before))


def today() -> str:
    return datetime.now(UTC).date().isoformat()
