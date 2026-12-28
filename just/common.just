# Settings and helpers for every justfile here;
# modules don't inherit them, so each one imports this.

# List the importing Justfile and its submodules from both root and module entry points.
[default]
[private]
default:
    @just --justfile {{ quote(module_file()) }} --list --list-submodules

# Run a tool in the Nix dev shell, or directly when it is already on PATH.
[positional-arguments]
[private]
in-shell +cmd:
    #!/usr/bin/env bash
    set -euo pipefail
    if command -v "$1" >/dev/null 2>&1; then exec "$@"; fi
    exec nix develop --command "$@"
