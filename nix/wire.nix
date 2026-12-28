# `gallery-wire`: generate the Kotlin half
# of the messages in `src/kotlin/wire.rs`.
{ pkgs }:
pkgs.writeShellApplication {
  name = "gallery-wire";
  runtimeInputs = [
    pkgs.typeshare
    pkgs.gnused
  ];
  text = ''
    kotlin=kotlin/runtime/src/main/kotlin/gallery/wire/Wire.kt
    typeshare "$NIX_TOOLS_SOURCE_ROOT/src/kotlin/wire.rs" \
      --lang=kotlin --java-package=gallery.wire --output-file="$kotlin"
    # typeshare 1.13 has no option for their visibility,
    # and a consumer's module compiles them as its own.
    sed -i -E 's/^(data|enum|sealed) class /internal &/' "$kotlin"
  '';
}
