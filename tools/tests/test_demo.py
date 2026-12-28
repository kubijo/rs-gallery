import os
import shutil
import signal
import subprocess
import sys
import time
import tomllib
from collections.abc import Iterable
from pathlib import Path

import pytest
from conftest import StandIn

from gallery_demo import catalog, cli, scaffold
from gallery_demo.catalog import Catalog, with_drivers
from gallery_demo.scaffold import KEPT, VARIANTS, Demo, Variant
from gallery_release.repo import ToolError

REPO = Path(__file__).parents[2]

# What each demo is there to be drawn with.
RENDERERS: dict[Demo, str] = {
    "wgpu": "Wgpu",
    "femtovg": "Glow",
    "with-kotlin": "Glow",
    "with-kotlin-wgpu": "Wgpu",
}


@pytest.fixture
def repo(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> Path:
    """This repo's template and scenes, with a `.tmp` of the test's own."""
    for name in ("template", "scripts"):
        (tmp_path / name).symlink_to(REPO / name)

    def generate(template: Path, demo: Path, title: str) -> None:
        shutil.rmtree(demo, ignore_errors=True)
        shutil.copytree(template, demo)
        (demo / "Cargo.toml.liquid").rename(demo / "Cargo.toml")

    monkeypatch.setattr(scaffold, "generate", generate)
    return tmp_path


def scenes(folder: Path) -> set[str]:
    return {scene.name for scene in folder.glob("*.scene.rs")}


@pytest.mark.parametrize("name", VARIANTS)
def test_only_what_a_variant_changes_differs_from_the_template(repo: Path, name: Demo) -> None:
    variant = VARIANTS[name]
    demo = scaffold.scaffold(repo, name, variant)

    template = (REPO / "template/Cargo.toml.liquid").read_text()
    manifest = (demo / "Cargo.toml").read_text()
    wanted = tomllib.loads(template)
    features = {"features": ["kotlin"]} if variant.kotlin else {}
    wanted["dependencies"] |= {"gallery": {"path": str(repo), **features}, **variant.dependencies}
    wanted["build-dependencies"] = {"gallery-build": {"path": f"{repo}/gallery-build"}}
    assert tomllib.loads(manifest) == wanted

    for file in ("main.rs", "tests/scenes.rs"):
        assert f"gallery::Renderer::{RENDERERS[name]}" in (demo / file).read_text()
    config = tomllib.loads((demo / "gallery.toml").read_text())
    assert ("kotlin" in config) == (demo / "ui").is_dir() == variant.kotlin


def test_each_variant_has_its_scenes(repo: Path):
    def of(name: Demo) -> set[str]:
        return scenes(Catalog.of(repo, name).folder)

    template = scenes(REPO / "template")
    assert of("wgpu") == template
    assert of("femtovg") == template | {"offscreen.scene.rs"}
    assert of("with-kotlin") == KEPT | scenes(REPO / "scripts/compose")
    with_plays = Catalog.of(repo, "wgpu", [Path("scripts/plays.scene.rs")])
    assert scenes(with_plays.folder) == template | {"plays.scene.rs"}


def test_a_scene_brings_its_own_references_and_not_what_failed_beside_them(tmp_path: Path):
    demo = tmp_path / "demo"
    demo.mkdir()
    (tmp_path / "plays.scene.rs").touch()
    for image in ("plays/a/one.png", "plays/a/one.new.png", "plays/a/one.diff.png", "other/b.png"):
        reference = tmp_path / "__snapshots__" / image
        reference.parent.mkdir(parents=True, exist_ok=True)
        reference.touch()
    scaffold.add_scene(demo, tmp_path / "plays.scene.rs")
    copied = {str(path.relative_to(demo)) for path in demo.rglob("*") if path.is_file()}
    assert copied == {"plays.scene.rs", "__snapshots__/plays/a/one.png"}


def test_what_was_built_in_the_checkout_stays_there(tmp_path: Path):
    compose, demo = tmp_path / "compose", tmp_path / "demo"
    for folder in (demo, compose / "ui/.gradle", compose / "ui/ui/build", compose / "ui/ui/src"):
        folder.mkdir(parents=True)
    (compose / "compose.scene.rs").touch()
    (compose / "kotlin.toml").touch()
    scaffold.add_kotlin(demo, compose)
    assert {path.name for path in (demo / "ui").rglob("*")} == {"ui", "src"}


def test_a_demo_is_generated_outside_the_repos_workspace(tmp_path: Path, stand_in: StandIn):
    demo = tmp_path / ".tmp/demo-wgpu"
    demo.mkdir(parents=True)
    (demo / "left.scene.rs").touch()
    stand_in("cargo", f'echo "$*" >{tmp_path}/ran')
    scaffold.generate(REPO / "template", demo, title="Demo")
    ran = (tmp_path / "ran").read_text().split()
    assert "--no-workspace" in ran
    assert f"--destination={tmp_path}/.tmp" in ran
    assert not demo.exists(), "what an earlier run left is gone"

    stand_in("cargo", "echo no such template; exit 1")
    with pytest.raises(ToolError, match=r"`cargo generate` exited with 1\nno such template$"):
        scaffold.generate(REPO / "template", demo, title="Demo")
    stand_in("cargo", "kill -KILL $$")
    with pytest.raises(ToolError, match=r"`cargo generate` was ended: Killed$"):
        scaffold.generate(REPO / "template", demo, title="Demo")


@pytest.mark.parametrize(
    ("given", "target", "gradle"),
    [
        ({}, "{repo}/.tmp/target/demo-wgpu", "{repo}/.tmp/gradle"),
        (
            {"CARGO_TARGET_DIR": "/builds", "GRADLE_USER_HOME": "/gradle"},
            "/builds/demo-wgpu",
            "/gradle",
        ),
    ],
    ids=["in-the-repo", "as-the-environment-has-it"],
)
def test_each_demo_builds_in_a_folder_of_its_own(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    given: dict[str, str],
    target: str,
    gradle: str,
):
    for name in ("CARGO_TARGET_DIR", "GRADLE_USER_HOME"):
        monkeypatch.delenv(name, raising=False)
    for name, value in given.items():
        monkeypatch.setenv(name, value)
    env = catalog.environment(tmp_path, tmp_path / ".tmp/demo-wgpu")
    assert env["CARGO_TARGET_DIR"] == target.format(repo=tmp_path)
    assert env["GRADLE_USER_HOME"] == gradle.format(repo=tmp_path)


@pytest.fixture
def started(monkeypatch: pytest.MonkeyPatch, tmp_path: Path, stand_in: StandIn) -> list[list[str]]:
    """What `cargo run` was called with, of a demo that builds."""
    calls: list[list[str]] = []

    def execute(_file: str, command: list[str], _env: dict[str, str]) -> None:
        calls.append(command)

    def scaffolded(repo: Path, name: str, _variant: Variant, _scenes: Iterable[Path]) -> Path:
        return repo / name

    stand_in("cargo", "exit 0")
    monkeypatch.setattr(cli, "root", lambda: tmp_path)
    monkeypatch.setattr(catalog, "scaffold", scaffolded)
    monkeypatch.setattr(cli.os, "execvpe", execute)
    monkeypatch.setattr("sys.argv", ["gallery-demo", "wgpu"])
    return calls


@pytest.mark.parametrize("dashes", [[], ["--"]], ids=["bare", "after-dashes"])
def test_everything_after_the_variant_is_the_demos(
    monkeypatch: pytest.MonkeyPatch, started: list[list[str]], dashes: list[str]
):
    demos = ["--help", "--", "--knob", "a=b c"]
    monkeypatch.setattr("sys.argv", ["gallery-demo", "wgpu", *dashes, *demos])
    cli.main()
    [command] = started
    assert command[command.index("--") + 1 :] == demos


@pytest.mark.parametrize(
    ("given", "code", "told"),
    [
        (["--help"], 0, "gallery-demo wgpu --scene keyboard"),
        (["--hot", "wgpu"], 2, "Missing value for argument 'variant'"),
        ([], 2, "with-kotlin"),
    ],
)
def test_a_demo_has_to_be_named_first(
    monkeypatch: pytest.MonkeyPatch,
    started: list[list[str]],
    capsys: pytest.CaptureFixture[str],
    given: list[str],
    code: int,
    told: str,
):
    monkeypatch.setattr("sys.argv", ["gallery-demo", *given])
    with pytest.raises(SystemExit) as stopped:
        cli.main()
    assert stopped.value.code == code
    said = capsys.readouterr()
    assert told in said.out + said.err
    assert not started


def test_a_demo_that_does_not_build_is_not_run(started: list[list[str]], stand_in: StandIn):
    stand_in("cargo", "exit 101")
    with pytest.raises(SystemExit) as stopped:
        cli.main()
    assert stopped.value.code == 101
    assert not started


@pytest.fixture
def machine(monkeypatch: pytest.MonkeyPatch, tmp_path: Path, stand_in: StandIn) -> Path:
    """A machine that isn't NixOS, whose ldconfig answers `-p` with the file `ldconfig-p`."""
    (tmp_path / "ldconfig-p").write_text("""
        libEGL_nvidia.so.0 (libc6,x86-64) => /usr/lib64/libEGL_nvidia.so.0
        libEGL_mesa.so.0 (libc6,x86-64, OS ABI: Linux 3.2.0) => /usr/lib64/libEGL_mesa.so.0
        libEGL.so.1 (libc6,x86-64) => /opt/lib/libEGL.so.1
    """)
    (tmp_path / "ldconfig--version").write_text("ldconfig (GNU libc) 2.44\nCopyright (C) 2026\n")
    stand_in("ldconfig", f'cat "{tmp_path}/ldconfig$1"')
    monkeypatch.setattr(catalog, "LDCONFIG", tmp_path / "bin/ldconfig")
    monkeypatch.setattr(catalog, "NIXOS_DRIVERS", tmp_path / "opengl-driver")
    monkeypatch.setattr(catalog.platform, "libc_ver", lambda: ("glibc", "2.44"))
    return tmp_path


@pytest.fixture
def searched(monkeypatch: pytest.MonkeyPatch, machine: Path, started: list[list[str]]) -> list[str]:
    """The library paths `cargo run` was given, in a dev shell on `machine`."""
    paths: list[str] = []

    def execute(_file: str, _command: list[str], env: dict[str, str]) -> None:
        paths.append(env["LD_LIBRARY_PATH"])

    monkeypatch.setattr(cli.os, "execvpe", execute)
    monkeypatch.setenv("LD_LIBRARY_PATH", "/nix/a:/nix/b")
    monkeypatch.setenv("NIX_RUNTIME_LIBRARIES", "/nix/glibc:/nix/gcc")
    monkeypatch.delenv("__EGL_VENDOR_LIBRARY_FILENAMES", raising=False)
    return paths


def test_only_a_running_demo_finds_the_machines_drivers(
    machine: Path, searched: list[str], stand_in: StandIn
):
    stand_in("cargo", f'echo "$LD_LIBRARY_PATH" >{machine}/built-with')
    cli.main()
    assert (machine / "built-with").read_text() == "/nix/a:/nix/b\n"
    assert searched == ["/nix/a:/nix/b:/nix/glibc:/nix/gcc:/usr/lib64"]


def test_only_a_kotlin_demo_goes_without_drivers_for_a_newer_glibc(
    monkeypatch: pytest.MonkeyPatch, machine: Path, searched: list[str]
):
    (machine / "ldconfig--version").write_text("ldconfig (GNU libc) 2.45\n")
    for demo in VARIANTS:
        monkeypatch.setattr("sys.argv", ["gallery-demo", demo])
        cli.main()
    found = {
        demo: path.endswith("/usr/lib64") for demo, path in zip(VARIANTS, searched, strict=True)
    }
    assert found == {demo: not variant.kotlin for demo, variant in VARIANTS.items()}


def test_drivers_are_added_only_where_they_are_missing(
    monkeypatch: pytest.MonkeyPatch, machine: Path
):
    shell = {"NIX_RUNTIME_LIBRARIES": "/nix/glibc"}
    assert with_drivers(shell) == shell | {"LD_LIBRARY_PATH": "/nix/glibc:/usr/lib64"}
    software = shell | {"__EGL_VENDOR_LIBRARY_FILENAMES": "/nix/mesa.json"}
    assert with_drivers(software) == software
    outside = {"LD_LIBRARY_PATH": "/opt/lib"}
    assert with_drivers(outside) == outside, "not in the dev shell"

    monkeypatch.setattr(catalog, "LDCONFIG", machine / "nowhere")
    assert with_drivers(shell) == shell
    monkeypatch.setattr(catalog, "LDCONFIG", machine / "bin/ldconfig")
    (machine / "opengl-driver").mkdir()
    assert with_drivers(shell) == shell, "on NixOS"


@pytest.mark.parametrize("option", ["-p", "--version"])
def test_an_ldconfig_that_fails_finds_no_drivers(machine: Path, option: str):
    shell = {"NIX_RUNTIME_LIBRARIES": "/nix/glibc"}
    (machine / f"ldconfig{option}").unlink()
    assert with_drivers(shell) == shell


@pytest.mark.parametrize(
    ("abi", "found"),
    [("libc6,x86-64", True), ("libc6,AArch64", True), ("libc6", False), ("libc6,x32", False)],
)
def test_drivers_are_those_for_64_bits(machine: Path, abi: str, found: bool):
    (machine / "ldconfig-p").write_text(f"\tlibEGL_mesa.so.0 ({abi}) => /lib/libEGL_mesa.so.0\n")
    shell = {"NIX_RUNTIME_LIBRARIES": "/nix/glibc"}
    assert (with_drivers(shell) != shell) == found


@pytest.mark.parametrize(
    ("glibc", "newer"), [("2.9", False), ("2.44", False), ("2.44.9000", True), ("2.100", True)]
)
def test_a_jvm_goes_without_drivers_built_for_a_newer_glibc(
    machine: Path, capsys: pytest.CaptureFixture[str], glibc: str, newer: bool
):
    (machine / "ldconfig--version").write_text(f"ldconfig (Ubuntu GLIBC 2.1-1) {glibc}\n")
    shell = {"NIX_RUNTIME_LIBRARIES": "/nix/glibc"}
    assert (with_drivers(shell, jvm=True) == shell) == newer
    assert (f"glibc {glibc} is newer than Nix's 2.44" in capsys.readouterr().err) == newer
    assert with_drivers(shell) != shell, "without a JVM"


def test_ctrl_c_ends_it_as_a_signal_does(tmp_path: Path):
    subprocess.run(["git", "init", "--quiet", tmp_path], check=True)
    cargo = tmp_path / "cargo"
    cargo.write_text("#!/bin/sh\ntouch started\nexec sleep 60\n")
    cargo.chmod(0o755)
    running = subprocess.Popen(
        [sys.executable, "-c", "from gallery_demo.cli import main; main()", "wgpu"],
        cwd=tmp_path,
        env=os.environ
        | {"PATH": f"{tmp_path}:{os.environ['PATH']}", "PYTHONPATH": str(REPO / "tools/src")},
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    )
    while not (tmp_path / "started").exists():
        assert running.poll() is None, "it ended before it called cargo"
        time.sleep(0.01)
    os.killpg(running.pid, signal.SIGINT)
    _, said = running.communicate(timeout=10)
    assert (running.returncode, said) == (-signal.SIGINT, "")


def test_a_fault_is_told_in_a_line(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, stand_in: StandIn
):
    # The tests' folder may itself be in a checkout, whose demo this would run.
    monkeypatch.setenv("GIT_CEILING_DIRECTORIES", str(tmp_path.parent))
    stand_in("cargo", "exit 99")
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["gallery-demo", "wgpu"])
    with pytest.raises(SystemExit) as stopped:
        cli.main()
    assert str(stopped.value.code).startswith("gallery-demo: not a git repository")
