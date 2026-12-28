"""`gallery-check` — run a demo end to end, and check what comes of it."""

import tyro

from gallery_release.repo import command

from .embeds import embeds
from .plays import plays
from .recordings import recordings


def main() -> None:
    with command("gallery-check"):
        tyro.extras.subcommand_cli_from_dict(
            {"plays": plays, "recordings": recordings, "embeds": embeds},
            prog="gallery-check",
            description="Run a demo end to end, without a window, and check what comes of it.",
        )
