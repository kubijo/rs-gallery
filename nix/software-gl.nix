# `with-software-gl <command>`: the command with a GL stack attached.
# A CI runner has neither a GPU nor a system EGL; mesa supplies
# a software device through `EGL_MESA_device_software`, needing no display server.
#
# On a wrapper rather than the dev shell because `__EGL_VENDOR_LIBRARY_FILENAMES`
# *replaces* the driver list — shell-wide it would take the machine's own GPU
# away from `just run`.
{ pkgs }:
pkgs.writeShellApplication {
  name = "with-software-gl";
  runtimeEnv = {
    # Where libglvnd finds mesa's EGL driver.
    # Without it there is no device enumeration to query.
    __EGL_VENDOR_LIBRARY_FILENAMES = "${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json";

    # Mesa's own libraries are opened at runtime,
    # so they have to be findable.
    #
    # libstdc++ too, which openh264 links against: a linker a developer's own
    # cargo config names, such as `-fuse-ld=mold`, skips the nixpkgs ld wrapper
    # that writes its store path into the binary's RUNPATH.
    LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
      pkgs.mesa
      pkgs.libGL
      pkgs.stdenv.cc.cc.lib
    ];

    # A runner has no GPU to fall back on.
    LIBGL_ALWAYS_SOFTWARE = "1";

    # Pin the rasteriser, not just the driver: a reference image
    # is only worth comparing against if every machine draws
    # it identically, and llvmpipe from this pinned mesa does.
    #
    # A GPU would render the same scene with its own antialiasing
    # and the snapshots would differ per developer.
    GALLERY_CAPTURE_RENDERER = "llvmpipe";
  };
  text = ''
    exec "$@"
  '';
}
