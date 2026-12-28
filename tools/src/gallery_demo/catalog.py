"""A scaffolded demo, as Cargo is run on it."""

import os
import platform
import re
import subprocess
import sys
from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path
from typing import Self

from .scaffold import VARIANTS, Demo, scaffold

LDCONFIG = Path("/sbin/ldconfig")
NIXOS_DRIVERS = Path("/run/opengl-driver")

# `ldconfig (Ubuntu GLIBC 2.44-1ubuntu2.3) 2.44`
GLIBC = re.compile(r"ldconfig \(.+\) (\d+(?:\.\d+)+)$", re.MULTILINE)

# `libEGL_mesa.so.0 (libc6,x86-64) => /usr/lib/x86_64-linux-gnu/libEGL_mesa.so.0`,
# and not the 32-bit ones, which are just `(libc6)`.
DRIVER = re.compile(r"libEGL_\w+\.so\.0 \(libc6,(?:x86-64|AArch64)\b.*\) => (/.+)/")


@dataclass(frozen=True)
class Catalog:
    folder: Path
    env: dict[str, str]

    @classmethod
    def of(cls, repo: Path, demo: Demo, scenes: Iterable[Path] = (), name: str = "") -> Self:
        """`demo` with `scenes` of the repo's added, in a folder by its own name or `name`."""
        folder = scaffold(repo, name or demo, VARIANTS[demo], scenes)
        return cls(folder, environment(repo, folder))

    def configure(self, toml: str) -> None:
        """Add `toml` to its gallery.toml."""
        with (self.folder / "gallery.toml").open("a") as config:
            config.write(toml)

    def cargo(self, command: str, *arguments: str) -> list[str]:
        manifest = f"--manifest-path={self.folder / 'Cargo.toml'}"
        return ["cargo", command, manifest, *arguments]

    def build(self) -> None:
        self._compile("build", self.folder.name)

    def build_tests(self) -> None:
        self._compile("test", f"the tests of {self.folder.name}", "--test=scenes", "--no-run")

    def _compile(self, command: str, what: str, *arguments: str) -> None:
        # On stderr: a headless demo's stdout is the paths it wrote.
        print(f"building {what}…", file=sys.stderr)
        subprocess.run(self.cargo(command, "--quiet", *arguments), env=self.env, check=True)


def environment(repo: Path, demo: Path) -> dict[str, str]:
    """Builds and downloads outside the demo, which each run wipes."""
    targets = os.environ.get("CARGO_TARGET_DIR") or repo / ".tmp/target"
    gradle = os.environ.get("GRADLE_USER_HOME") or repo / ".tmp/gradle"
    return os.environ | {
        "CARGO_TARGET_DIR": f"{targets}/{demo.name}",
        "GRADLE_USER_HOME": str(gradle),
    }


def with_drivers(env: dict[str, str], *, jvm: bool = False) -> dict[str, str]:
    """`env`, in which a program linked by Nix also finds the machine's graphics drivers.

    Nix's loader searches no system folder, so it finds none by itself:
    a window then gets no OpenGL at all, and Vulkan only on the CPU.
    NixOS has them where Nix looks, and software GL is asked for by naming its driver.
    """
    runtime = env.get("NIX_RUNTIME_LIBRARIES")
    if not runtime or "__EGL_VENDOR_LIBRARY_FILENAMES" in env or NIXOS_DRIVERS.exists():
        return env
    glibc = GLIBC.match(ldconfig("--version"))
    folders = list(dict.fromkeys(DRIVER.findall(ldconfig("-p"))))
    if not glibc or not folders:
        return env
    # A program looks in this path before the folders it names itself,
    # so a JVM takes GTK from the machine too,
    # and doesn't start if that was built for a newer glibc than Nix's.
    machine, nix = glibc[1], platform.libc_ver()[1]
    if jvm and numbers(machine) > numbers(nix):
        print(
            f"running without graphics drivers: this machine's glibc {machine}"
            f" is newer than Nix's {nix}; `just dev::upgrade-nix` may bring a newer one",
            file=sys.stderr,
        )
        return env
    path = [env.get("LD_LIBRARY_PATH"), runtime, *folders]
    return env | {"LD_LIBRARY_PATH": ":".join(filter(None, path))}


def ldconfig(option: str) -> str:
    """What the machine's own prints, nothing if it has none."""
    if not LDCONFIG.exists():
        return ""
    command = [LDCONFIG, option]
    return subprocess.run(command, text=True, stdout=subprocess.PIPE, check=False).stdout


def numbers(version: str) -> list[int]:
    return [int(number) for number in version.split(".")]
