"""What the checks share: running a catalog, and saying what is not as it should be."""

import shlex
import subprocess
import sys
import traceback
from collections import Counter
from collections.abc import Iterable, Iterator, Mapping
from dataclasses import replace
from pathlib import Path
from typing import IO

from gallery_demo.catalog import Catalog
from gallery_demo.scaffold import Demo
from gallery_release.repo import ToolError, ended

from .verdicts import Run, function_of, meant_to_fail

# The patterns that read a test run know no colours,
# and either of the last two, if set, forces them into a pipe.
PLAIN = {"NO_COLOR": "1", "CLICOLOR_FORCE": "0", "FORCE_COLOR": "0"}


def say(message: str) -> None:
    print(message, file=sys.stderr)


def conclude(parts: Mapping[str, Iterable[str]], as_meant: str) -> None:
    """Exit with the problems of every part, also of those after one that broke off."""
    found: list[str] = []
    for part, problems in parts.items():
        try:
            for problem in problems:
                found.append(f"✗ {part}: {problem}")
        except subprocess.CalledProcessError as failed:
            found.append(f"✗ {part}: `{shlex.join(failed.cmd)}` {ended(failed.returncode)}")
        except (OSError, ToolError) as fault:
            found.append(f"✗ {part}: {fault}")
        except Exception as fault:
            traceback.print_exc()
            found.append(f"✗ {part}: {fault!r}, from the traceback above")
    if found:
        raise SystemExit("\n".join(found))
    say(f"✓ {as_meant}")


def explained(run: Run, problems: Iterable[str]) -> Iterator[str]:
    """`problems`, after showing what `run` said if there are any or finding them fails."""
    rest = iter(problems)
    try:
        first = next(rest, None)
    except Exception:
        say(run.output)
        raise
    if first is not None:
        say(run.output)
        yield first
        yield from rest


def scaffolded(repo: Path, demo: Demo, scenes: Iterable[Path] = ()) -> Catalog:
    """`demo` with `scenes` added, apart from the one `gallery-demo` may be running.

    Either would replace the other's files.
    Gradle leaves no daemon behind.
    """
    catalog = Catalog.of(repo, demo, scenes, name=f"check-{demo}")
    options = [catalog.env.get("GRADLE_OPTS"), "-Dorg.gradle.daemon=false"]
    return replace(catalog, env=catalog.env | {"GRADLE_OPTS": " ".join(filter(None, options))})


def capture(catalog: Catalog, recipe: Path, out: Path, stderr: IO[bytes] | None = None) -> int:
    """Take the shots of `recipe`, for the status it exits with."""
    command = catalog.cargo("run", "--quiet", "--", f"--capture={recipe}", f"--out={out}")
    return subprocess.run(command, env=catalog.env, stderr=stderr, check=False).returncode


def test_command(catalog: Catalog, *arguments: str) -> list[str]:
    return catalog.cargo("test", "--quiet", "--test=scenes", "--", *arguments)


def meant_to_crash(command: Iterable[str]) -> list[str]:
    """`command`, without the core dump a system may keep: with a JVM, some 300 MB each time."""
    return ["sh", "-c", 'ulimit -c 0; exec "$@"', "sh", *command]


def tests(catalog: Catalog, *arguments: str, crash: bool = False, **env: str) -> Run:
    """The catalog's tests, only those that match `arguments` if there are any.

    With `crash`, they are meant to.
    """
    command = test_command(catalog, *arguments)
    done = subprocess.run(
        meant_to_crash(command) if crash else command,
        env=catalog.env | PLAIN | env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    return Run(done.returncode, done.stdout)


def keep_results(catalog: Catalog, out: Path) -> None:
    """Have the catalog's tests write their results and report to `out`."""
    catalog.configure(f'\n[tests]\noutput = "{out}"\n')


def names(those: Iterable[str]) -> str:
    return ", ".join(sorted(those)) or "none"


def only_the_meant_failed(failed: Iterable[str], meant: Iterable[str]) -> Iterator[str]:
    # Counted, as two of the same name are two.
    failed, meant = Counter(failed), Counter(meant)
    if not meant:
        yield "nothing is marked as meant to fail"
    if unmeant := failed - meant:
        yield f"failed, and was not meant to: {names(unmeant.elements())}"
    if passed := meant - failed:
        yield f"was meant to fail, and did not: {names(passed.elements())}"


def only_the_meant_trials_failed(run: Run, *scenes: Path) -> Iterator[str]:
    if run.passed is None:
        yield f"they ended early: cargo {ended(run.status)}"
        return
    if run.failed and run.status == 0:
        yield "they exited with 0 though some failed"
    if run.crash:
        yield f"they crashed once they were over: {run.crash}"
    failed = [function_of(trial) for trial in run.failed]
    meant = [function for file in scenes for function in meant_to_fail(file)]
    yield from only_the_meant_failed(failed, meant)


def files_as_specified(folder: Path, spec: Path) -> Iterator[str]:
    checked = subprocess.run(
        ["dirspec", str(folder), "--spec", str(spec)], text=True, capture_output=True, check=False
    )
    if checked.returncode:
        say(checked.stdout + checked.stderr)
        yield f"{folder} is not as {spec.name} has it"
