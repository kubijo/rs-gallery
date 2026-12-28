"""`gallery-perf` — record a profile, and say where its frames went."""

import json
import sys
from pathlib import Path
from typing import Annotated

import tyro
from tyro.conf import Positional, arg

from gallery_release.repo import command

from .analyze import Breakdown, breakdown, busiest_thread, load
from .record import LATEST
from .record import record as record_profile
from .symbolicate import apply_symbols
from .symbolicate import symbolicate as symbols_of


def _truncate(text: str, width: int = 88) -> str:
    return text if len(text) <= width else text[: width - 1] + "…"


def _rows(counts: dict[str, int], total: int, limit: int) -> list[tuple[str, int, float]]:
    ranked = sorted(counts.items(), key=lambda kv: kv[1], reverse=True)[:limit]
    return [(name, n, 100.0 * n / total) for name, n in ranked]


def _print_analysis(report: Breakdown, top: int) -> None:
    sampled = report.total + report.waiting
    if report.waiting:
        share = 100.0 * report.waiting / sampled
        print(
            f"{report.waiting} of {sampled} samples ({share:.1f}%) were parked on the event loop, "
            f"not drawing — excluded below.\n"
        )

    print(f"=== Crate / library breakdown — self ({report.total} samples of work) ===\n")
    for name, _, pct in _rows(report.crates, report.total, 15):
        print(f"{pct:5.1f}%  {name}")

    print(f"\n=== Top functions — inclusive ({report.total} samples) ===\n")
    for name, n, pct in _rows(report.inclusive, report.total, top):
        print(f"{pct:5.1f}% ({n:5d})  {_truncate(name)}")

    print(f"\n=== Top functions — self ({report.total} samples) ===\n")
    for name, n, pct in _rows(report.own, report.total, top):
        print(f"{pct:5.1f}% ({n:5d})  {_truncate(name)}")


def _default_symbols(profile: Path) -> Path:
    return profile.parent / "symbols.json"


def record(scene: str = "", report: str = LATEST, frames: int = 600) -> None:
    """Record a profile of one scene under samply, into .tmp/reports/.

    The number of frames is fixed, which makes the sample counts of two runs comparable:
    record before a change and after it, into reports of different names.
    It is also what gets any samples: a shell nobody touches renders nothing.

    Args:
        scene: a fragment of the scene's key, as `orbit`; the first scene if empty
        report: what to name it; only 00-latest is ever replaced
        frames: how many to draw
    """
    profile = record_profile(scene, report, frames)
    try:
        symbolicate(profile)
    except Exception as fault:
        print(f"no symbols: {fault!r}", file=sys.stderr)
    print(f"view it:     samply load {profile}")
    print(f"analyse it:  gallery-perf analyze {profile}")


def symbolicate(
    profile: Positional[Path], output: Annotated[Path | None, arg(aliases=["-o"])] = None
) -> None:
    """Resolve the profile's addresses into a symbols.json beside it.

    Run this before rebuilding: it reads the binaries the recording points at.

    Args:
        profile: reports/<name>/profile.json.gz
        output: where to write, if not beside the profile
    """
    symbols = symbols_of(load(profile))
    out = output or _default_symbols(profile)
    out.write_text(json.dumps(symbols, separators=(",", ":")))
    resolved = sum(len(v) for v in symbols.values())
    print(f"resolved {resolved} addresses across {len(symbols)} libraries → {out}")


def analyze(
    profile: Positional[Path],
    top: Annotated[int, arg(aliases=["-n"])] = 20,
    symbols: Path | None = None,
    process: str | None = None,
) -> None:
    """Break one profile down by crate and by function.

    Args:
        profile: reports/<name>/profile.json.gz
        top: functions per table
        symbols: the symbols.json, if not beside the profile
        process: the process to analyse, if not the recorded command
    """
    recorded = load(profile)

    symbols_path = symbols or _default_symbols(profile)
    if symbols_path.exists():
        rewritten = apply_symbols(recorded, json.loads(symbols_path.read_text()))
        print(f"({rewritten} symbols from {symbols_path.name})\n")

    thread = busiest_thread(recorded, process)
    if thread is None:
        raise SystemExit("profile has no samples — was the run too short to sample?")

    report = breakdown(thread, recorded.get("libs"))
    if report.total == 0:
        raise SystemExit("profile has no attributable samples")

    _print_analysis(report, top)


def main() -> None:
    with command("gallery-perf"):
        tyro.extras.subcommand_cli_from_dict(
            {"record": record, "analyze": analyze, "symbolicate": symbolicate},
            prog="gallery-perf",
            description="Record a CPU profile of a scene, and say where its frames went.",
        )
