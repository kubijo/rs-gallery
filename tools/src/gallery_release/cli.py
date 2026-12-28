"""`gallery-release` — cut a release, or check that a tag names one."""

from pathlib import Path

import tyro
from rich.console import Console
from rich.markup import escape
from rich.panel import Panel
from rich.prompt import Confirm
from rich.table import Table
from tyro.conf import Positional

from .repo import (
    UNRELEASED,
    VERSION_LINE,
    Level,
    ToolError,
    already_tagged,
    check_inheritance,
    command,
    date_unreleased,
    declared_version,
    documented,
    next_version,
    rewrite,
    root,
    run,
    today,
    unreleased_notes,
)

HELP = (
    "Cut a release, or check that a tag names one. `just release::tag major|minor|patch` moves "
    "the one version the workspace declares, dates the changelog's Unreleased section, and — once "
    "you have seen what that comes to and said yes — commits and tags it. `just release::check` "
    "asks the same question of a tag that already exists, which is what CI runs on a tag push.\n\n"
    "Pushing is left to a human: git push --follow-tags"
)

out = Console()


def verify(tag: str) -> str:
    """That `tag` names the version the manifests carry and the CHANGELOG documents."""
    here = root()
    version = declared_version(here)
    check_inheritance(here)
    if tag != f"v{version}":
        raise ToolError(f"tag {tag} is not v{version}, which is what the manifests carry")
    if not documented((here / "CHANGELOG.md").read_text(), version):
        raise ToolError(f"CHANGELOG.md has no '## [{version}] - <date>' section")
    return version


def check(tag: Positional[str]) -> None:
    """Does this tag name what the manifests and the CHANGELOG say?

    Args:
        tag: the tag to hold the repo to, e.g. v0.1.0
    """
    verify(tag)
    out.print(f"[bold green]✓[/] {tag} matches the manifests and the CHANGELOG")


def tag(level: Positional[Level]) -> None:
    """Bump, show what that comes to, and — on confirmation — commit and tag.

    Args:
        level: which part of the version moves
    """
    here = root()
    if run("git", "status", "--porcelain", cwd=here, capture=True):
        raise ToolError("the tree is dirty — a release commit carries only the bump")
    if run("git", "branch", "--show-current", cwd=here, capture=True) != "main":
        raise ToolError("releases are cut from main")

    current = declared_version(here)
    check_inheritance(here)
    version = next_version(current, level)
    if already_tagged(here, version):
        raise ToolError(f"v{version} is already tagged")

    changelog = here / "CHANGELOG.md"
    notes = unreleased_notes(changelog.read_text())
    if not notes:
        raise ToolError(f"'{UNRELEASED}' is empty — write the notes first")
    date = today()

    out.print(Panel.fit(_plan(current, version, date), title=f"Cutting v{version} ({level})"))
    out.print(f"{len(notes)} line(s) of notes are ready to go out.\n")
    try:
        agreed = Confirm.ask("Go ahead?", default=False)
    except EOFError:
        agreed = False
    if not agreed:
        raise ToolError("nothing done")

    rewrite(here / "Cargo.toml", VERSION_LINE, f'version = "{version}"')
    date_unreleased(changelog, version, date)
    run("cargo", "update", "--workspace", "--quiet", cwd=here)

    out.rule("[bold]checking the release it came to")
    verify(f"v{version}")
    run_release_checks(here)

    run("git", "add", "-A", cwd=here)
    run("git", "commit", "-q", "-m", f"release: v{version}", cwd=here)
    # Annotated, and not for the notes alone: `git push --follow-tags` skips lightweight tags,
    # so a release would never leave the machine that cut it.
    run("git", "tag", "-a", f"v{version}", "-m", "\n".join([f"v{version}", "", *notes]), cwd=here)
    out.print(
        Panel.fit(
            f"[bold green]v{version}[/] is committed and tagged.\n"
            "Push it with [bold]git push --follow-tags[/]",
            title="done",
        )
    )


def run_release_checks(here: Path) -> None:
    for recipe in ("validate", "audit", "outdated"):
        out.rule(f"[bold]{recipe}")
        run("just", f"dev::{recipe}", cwd=here)


def _plan(current: str, version: str, date: str) -> Table:
    """What the release is about to do, before it does any of it."""
    plan = Table.grid(padding=(0, 2))
    plan.add_column(style="bold")
    plan.add_column()
    plan.add_row("Cargo.toml", f"workspace version {current} [bold]→[/] {version}")
    plan.add_row("CHANGELOG.md", escape(f"pending notes → ## [{version}] - {date}"))
    plan.add_row("Cargo.lock", "refreshed")
    plan.add_row("commit", f"release: v{version}")
    plan.add_row("tag", f"v{version}")
    return plan


def main() -> None:
    with command("gallery-release"):
        tyro.extras.subcommand_cli_from_dict(
            {"check": check, "tag": tag}, prog="gallery-release", description=HELP
        )
