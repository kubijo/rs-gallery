"""What came of a catalog's tests, as the terminal, the results and the HTML report have it."""

import json
import re
from collections import Counter
from dataclasses import dataclass
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote

SUMMARY = re.compile(r"^test result: \w+\. (\d+) passed; \d+ failed;", re.MULTILINE)
FAILURES = re.compile(r"^failures:\n((?: {4}\S.*\n)+)", re.MULTILINE)
MEANT = re.compile(r"^/// Fails:.*?^fn (\w+)", re.MULTILINE | re.DOTALL)
# Cargo prints the first for any end but exit code 101,
# which is what failed tests give.
CRASH = re.compile(r"process didn't exit successfully: .*|.*\bpanicked at .*")


@dataclass(frozen=True)
class Run:
    """A command that ended, and what it said."""

    status: int
    output: str

    @property
    def passed(self) -> int | None:
        """How many trials passed, or `None` without a summary, as after a crash."""
        summary = SUMMARY.search(self.output)
        return int(summary[1]) if summary else None

    @property
    def failed(self) -> list[str]:
        """The trials in the list a failed run ends with."""
        listed = FAILURES.search(self.output)
        return [line.strip() for line in listed[1].splitlines()] if listed else []

    @property
    def crash(self) -> str | None:
        """What it said of a crash after its summary, as when it shuts down.

        Cargo exits with 101 then, as it does after failed tests.
        """
        summary = SUMMARY.search(self.output)
        crash = CRASH.search(self.output, summary.end()) if summary else None
        return crash[0].strip() if crash else None


def function_of(trial: str) -> str:
    """The function a trial runs: a play goes by its name, a scene by its title."""
    return trial.rpartition("::")[2].lower().replace(" ", "_")


def meant_to_fail(scenes: Path) -> list[str]:
    """The function under each `/// Fails:`, a scene's or a play's."""
    return MEANT.findall(scenes.read_text())


def stored(results: Path, verdict: str) -> Counter[str]:
    """The trials whose result is `verdict`."""
    # Beside the folders of results is a list of all the tests.
    kept = [json.loads(file.read_text()) for file in results.glob("*/**/*.json")]
    return Counter(result["trial"] for result in kept if result["verdict"] == verdict)


class ReportPage(HTMLParser):
    """The trials on the page of the report, which has none if it is missing."""

    def __init__(self, page: Path) -> None:
        super().__init__()
        self.trials: list[tuple[str, set[str]]] = []
        if page.exists():
            self.feed(page.read_text())

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        marks = dict(attrs)
        classes = set((marks.get("class") or "").split())
        place = marks.get("id")
        if place and "trial" in classes:
            _crate, _renderer, trial = unquote(place).split(".", 2)
            self.trials.append((trial, classes))

    def shown_as(self, look: str) -> Counter[str]:
        """The trials with the class `look`, one shown twice counting as two."""
        return Counter(trial for trial, classes in self.trials if look in classes)
