# `with-software-gl <command>`: the command with a software GL stack attached.
# A CI runner has neither a GPU nor a system EGL; mesa supplies
# a software device through `EGL_MESA_device_software`, needing no display server.
# macOS has no EGL: the capture takes CGL's own software renderer instead.
#
# On a wrapper rather than the dev shell because `__EGL_VENDOR_LIBRARY_FILENAMES`
# *replaces* the driver list — shell-wide it would take the machine's own GPU
# away from `just run`.
{ pkgs }:
let
  inherit (pkgs) lib;
  inherit (pkgs.stdenv.hostPlatform) isDarwin;
in
pkgs.writeShellApplication {
  name = "with-software-gl";
  runtimeEnv = {
    # Pin the rasteriser, not just the driver: a reference image
    # is only worth comparing against if every machine draws
    # it identically, and llvmpipe from this pinned mesa does.
    # On macOS, the Apple Software Renderer.
    #
    # A GPU would render the same scene with its own antialiasing
    # and the snapshots would differ per developer.
    GALLERY_CAPTURE_RENDERER = if isDarwin then "Apple Software Renderer" else "llvmpipe";
  }
  // lib.optionalAttrs (!isDarwin) {
    # Where libglvnd finds mesa's EGL driver.
    # Without it there is no device enumeration to query.
    __EGL_VENDOR_LIBRARY_FILENAMES = "${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json";

    # Mesa's own libraries are opened at runtime, so they have to be findable.
    # So is Vulkan's loader, without which wgpu goes for OpenGL.
    # The dev shell's `VK_ADD_DRIVER_FILES` adds llvmpipe to its drivers.
    LD_LIBRARY_PATH = lib.makeLibraryPath [
      pkgs.mesa
      pkgs.libGL
      pkgs.vulkan-loader
    ];

    # A runner has no GPU to fall back on.
    LIBGL_ALWAYS_SOFTWARE = "1";
  };
  text = ''
    exec "$@"
  '';
}
