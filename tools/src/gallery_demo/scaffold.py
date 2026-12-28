"""What each demo is, and the edits that make it of the template."""

import re
import shutil
import subprocess
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Literal, cast

import tomlkit

from gallery_release.repo import ToolError, ended, rewrite


@dataclass(frozen=True)
class Variant:
    renderer: str = "Wgpu"
    dependencies: Mapping[str, str] = field(default_factory=dict[str, str])
    # Added to the template's, by their paths in the repo.
    scenes: tuple[str, ...] = ()
    # Whether to have the Kotlin scenes and their module,
    # and only those in `KEPT` of the template's.
    kotlin: bool = False


Demo = Literal["wgpu", "femtovg", "with-kotlin", "with-kotlin-wgpu"]

VARIANTS: dict[Demo, Variant] = {
    "wgpu": Variant(),
    # The version clash is the point. femtovg 0.29.1 needs glow 0.18,
    # which the scene names too, while eframe 0.38 brings 0.17.
    # Only a raw C proc-address loader crosses between them,
    # so both in one binary prove that a scene's renderer is its own.
    "femtovg": Variant(
        renderer="Glow",
        dependencies={"femtovg": "0.29.1", "glow": "0.18"},
        scenes=("scripts/offscreen.scene.rs",),
    ),
    "with-kotlin": Variant(renderer="Glow", kotlin=True),
    "with-kotlin-wgpu": Variant(kotlin=True),
}

# `lib.rs` needs the globals.
KEPT = {"globals.scene.rs", "example.scene.rs", "knobs.scene.rs"}


def scaffold(repo: Path, name: str, variant: Variant, scenes: Iterable[Path] = ()) -> Path:
    """`variant` with `scenes` added, afresh in `.tmp/demo-<name>/`."""
    demo = repo / ".tmp" / f"demo-{name}"
    generate(repo / "template", demo, title=f"Gallery demo ({name})")
    depend_on_checkout(demo / "Cargo.toml", repo, variant)
    for file in ("main.rs", "tests/scenes.rs"):
        rewrite(demo / file, re.compile("(?<=Renderer::)Wgpu"), variant.renderer)
    if variant.kotlin:
        add_kotlin(demo, repo / "scripts/compose")
    for scene in (*variant.scenes, *scenes):
        add_scene(demo, repo / scene)
    return demo


def generate(template: Path, demo: Path, title: str) -> None:
    """As a consumer does it, but from this checkout's template.

    `--no-workspace` keeps the demo out of the repo's own workspace.
    """
    if demo.exists():
        shutil.rmtree(demo)
    demo.parent.mkdir(exist_ok=True)
    command = ["cargo", "generate", f"--path={template}", f"--destination={demo.parent}"]
    command += [f"--name={demo.name}", "--no-workspace", "--vcs=none", "--silent"]
    for define in ("gallery_git=LOCAL", "scene_globs=*.scene.rs", f"title={title}"):
        command += ["--define", define]
    # `--silent` still leaves its progress lines.
    done = subprocess.run(
        command, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False
    )
    if done.returncode:
        raise ToolError(f"`cargo generate` {ended(done.returncode)}\n{done.stdout}".strip())


def depend_on_checkout(manifest: Path, repo: Path, variant: Variant) -> None:
    """Point the manifest at `repo` for gallery, and add what the variant depends on."""
    cargo = tomlkit.parse(manifest.read_text())
    gallery = tomlkit.inline_table()
    gallery["path"] = str(repo)
    if variant.kotlin:
        gallery["features"] = ["kotlin"]
    build = tomlkit.inline_table()
    build["path"] = str(repo / "gallery-build")

    tables = cast(dict[str, dict[str, object]], cargo)
    tables["dependencies"].update({"gallery": gallery, **variant.dependencies})
    tables["build-dependencies"]["gallery-build"] = build
    manifest.write_text(tomlkit.dumps(cargo))


def add_kotlin(demo: Path, compose: Path) -> None:
    """The Kotlin scenes in place of most of the template's, with their Gradle module."""
    for scene in demo.glob("*.scene.rs"):
        if scene.name not in KEPT:
            scene.unlink()
    for scene in compose.glob("*.scene.rs"):
        add_scene(demo, scene)
    # An IDE may have built in the checkout,
    # and Gradle would take that up here.
    built = shutil.ignore_patterns(".gradle", "bin", "build")
    shutil.copytree(compose / "ui", demo / "ui", ignore=built)
    with (demo / "gallery.toml").open("a") as config:
        config.write((compose / "kotlin.toml").read_text())


def add_scene(demo: Path, scene: Path) -> None:
    """A scene file, with its snapshot references."""
    shutil.copy(scene, demo)
    references = Path("__snapshots__", scene.name.removesuffix(".scene.rs"))
    if (scene.parent / references).is_dir():
        failed = shutil.ignore_patterns("*.new.*", "*.diff.*")
        shutil.copytree(
            scene.parent / references, demo / references, ignore=failed, dirs_exist_ok=True
        )
