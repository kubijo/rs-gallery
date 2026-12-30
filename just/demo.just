# Demos: scaffolded catalogs run against this checkout,
# and gallery's own chrome. Recipes run from the repo root.
set working-directory := '..'

import 'common.just'

# Scaffold & run the wgpu demo
[positional-arguments]
wgpu *args:
    @just in-shell gallery-demo wgpu "$@"

# Scaffold & run the glow/femtovg demo
[positional-arguments]
femtovg *args:
    @just in-shell gallery-demo femtovg "$@"

# Scaffold & run a demo of a few Rust scenes and the Kotlin ones
[positional-arguments]
with-kotlin *args:
    @just in-shell gallery-demo with-kotlin "$@"

# Run the demo's plays through its scenes dylib, some of which fail on purpose
plays:
    @just in-shell gallery-check plays

# Record a scene headlessly (eg: `just demo::record femtovg apng`)
record backend='wgpu' format='mp4' scene='orbit' rate='60:2':
    @just in-shell gallery-demo {{ quote(backend) }} --scene {{ quote(scene) }} \
        --render {{ quote('.tmp/record' / backend / scene + '.png') }} \
        --record {{ quote(rate) }} --record-format {{ quote(format) }}

# Record the studio tour: input shown, checks tour, every video format, both backends
recordings:
    @just in-shell with-software-gl gallery-check recordings

# Check the Kotlin scenes under both renderers, some of which fail on purpose
[positional-arguments]
[private]
embeds *parts:
    @just in-shell with-software-gl gallery-check embeds "$@"

# Browse the shell's own components — every state of the chrome gallery draws around a scene.
[positional-arguments]
shell-scenes *args:
    @cp Cargo.lock shell-scenes/Cargo.lock
    @CARGO_TARGET_DIR="$PWD/.tmp/target/shell-scenes" cargo run --quiet --manifest-path shell-scenes/Cargo.toml -- --hot "$@"
