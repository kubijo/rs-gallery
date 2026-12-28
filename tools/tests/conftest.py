import os
import signal
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest

StandIn = Callable[[str, str], None]


@pytest.fixture(autouse=True)
def interruptible() -> Iterator[None]:
    """A tool's `main` takes away the handler that lets Ctrl+C stop the tests."""
    kept = signal.getsignal(signal.SIGINT)
    yield
    signal.signal(signal.SIGINT, kept)


@pytest.fixture(autouse=True)
def without_drivers(monkeypatch: pytest.MonkeyPatch) -> None:
    """Else a stand-in gets the dev shell's glibc, and `sh` crashes if the machine's is another."""
    monkeypatch.delenv("NIX_RUNTIME_LIBRARIES", raising=False)


@pytest.fixture
def stand_in(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> StandIn:
    """Puts a command of a name first on PATH, to run the given lines of shell."""
    folder = tmp_path / "bin"
    folder.mkdir()
    monkeypatch.setenv("PATH", f"{folder}:{os.environ['PATH']}")

    def put(name: str, script: str) -> None:
        command = folder / name
        command.write_text(f"#!/bin/sh\n{script}\n")
        command.chmod(0o755)

    return put
