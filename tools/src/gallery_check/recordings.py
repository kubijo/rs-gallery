"""The demo's two tours, recorded on both backends: is every video there, and whole?"""

import json
import tomllib
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from gallery_demo.scaffold import Demo
from gallery_release.repo import ended, fresh, root

from .run import capture, conclude, files_as_specified, names, scaffolded

BACKENDS: tuple[Demo, ...] = ("wgpu", "femtovg")


def recordings() -> None:
    """Record the studio and checks tours in every video format, on both backends."""
    repo = root()
    conclude(
        {backend: recorded(repo, backend) for backend in BACKENDS},
        as_meant="both tours were recorded in every format on both backends",
    )


def recorded(repo: Path, backend: Demo) -> Iterator[str]:
    recipe = repo / "scripts/recordings.toml"
    out = fresh(repo / ".tmp/recordings" / backend)
    catalog = scaffolded(repo, backend)
    catalog.build()
    if status := capture(catalog, recipe, out):
        yield f"the capture {ended(status)}"
        return
    yield from files_as_specified(out, repo / "scripts/recordings.dirspec.toml")

    shots = {shot["name"]: shot for shot in json.loads((out / "report.json").read_text())["shots"]}
    for tour in tomllib.loads(recipe.read_text())["shot"]:
        shot = shots.get(tour["name"], {})
        for problem in every_video_is_whole(shot, tour["record"]["format"]):
            yield f"{tour['name']} {problem}"
    for gif in out.glob("*.gif"):
        if not gif.read_bytes().startswith(b"GIF89a"):
            yield f"{gif.name} is no GIF"


def every_video_is_whole(shot: dict[str, Any], formats: list[str]) -> Iterator[str]:
    """There is one of each format, with every frame its play drew and with pauses."""
    # A shot without a recording has no such list.
    videos = {video["format"]: video for video in shot.get("videos", [])}
    if videos.keys() != set(formats):
        yield f"was recorded as {names(videos)}, not as {names(formats)}"
    for name, video in videos.items():
        if video["frames"] != (drawn := shot["play"]["frames"]):
            yield f"has {video['frames']} frames as {name}, and its play drew {drawn}"
        if not video["held"]:
            yield f"never pauses as {name}"
