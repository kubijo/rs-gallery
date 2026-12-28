"""`gallery-demo` — scaffold a demo and run it."""

import os
import sys
from dataclasses import dataclass

import tyro
from tyro.conf import Positional

from gallery_release.repo import command, root

from .catalog import Catalog, with_drivers
from .scaffold import VARIANTS, Demo


@dataclass(frozen=True)
class Arguments:
    """Scaffold and run the template against this checkout, in .tmp/demo-VARIANT/.

    What follows the variant is the demo's: `gallery-demo wgpu --scene keyboard`.
    """

    variant: Positional[Demo]
    """The renderer, and what is added to the template."""


def main() -> None:
    ours, demos = sys.argv[1:2], sys.argv[2:]
    if demos[:1] == ["--"]:
        del demos[0]
    with command("gallery-demo"):
        variant = tyro.cli(Arguments, prog="gallery-demo", args=ours).variant
        catalog = Catalog.of(root(), variant)
        catalog.build()
        run = catalog.cargo("run", "--quiet", "--", *demos)
        os.execvpe("cargo", run, with_drivers(catalog.env, jvm=VARIANTS[variant].kotlin))
