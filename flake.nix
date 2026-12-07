{
  description = "gallery — an egui-shelled component catalog with Storybook-style scene discovery";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    nix-tools.url = "github:kubijo/nix-tools/v0.12.0";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # `tools/` builds from the same `uv.lock` uv resolves, not a nix-side restatement of it.
    pyproject-nix = {
      url = "github:pyproject-nix/pyproject.nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    uv2nix = {
      url = "github:pyproject-nix/uv2nix";
      inputs = {
        pyproject-nix.follows = "pyproject-nix";
        nixpkgs.follows = "nixpkgs";
      };
    };
    pyproject-build-systems = {
      url = "github:pyproject-nix/build-system-pkgs";
      inputs = {
        pyproject-nix.follows = "pyproject-nix";
        uv2nix.follows = "uv2nix";
        nixpkgs.follows = "nixpkgs";
      };
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      nix-tools,
      rust-overlay,
      pyproject-nix,
      uv2nix,
      pyproject-build-systems,
    }:
    let
      inherit (nixpkgs) lib;

      # x86_64-darwin is absent because nixpkgs 26.11 dropped it.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      pythonToolsFor =
        pkgs:
        let
          workspace = uv2nix.lib.workspace.loadWorkspace { workspaceRoot = ./tools; };
          pythonSet =
            (pkgs.callPackage pyproject-nix.build.packages { python = pkgs.python314; }).overrideScope
              (
                lib.composeManyExtensions [
                  pyproject-build-systems.overlays.default
                  (workspace.mkPyprojectOverlay { sourcePreference = "wheel"; })
                ]
              );
        in
        # `deps.all` takes the dev group with it, which is what runs the tests.
        pythonSet.mkVirtualEnv "gallery-tools-env" workspace.deps.all;

      each = lib.genAttrs systems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [
              rust-overlay.overlays.default
              (final: prev: {
                # Keep the fixture compiler and coverage tools on the same pinned toolchain.
                cargo-llvm-cov =
                  (prev.cargo-llvm-cov.override {
                    rustPlatform = final.makeRustPlatform {
                      cargo = rustToolchain;
                      rustc = rustToolchain;
                    };
                  }).overrideAttrs
                    (old: {
                      env = (old.env or { }) // {
                        LLVM_COV = "${rustLlvmTools}/llvm-cov";
                        LLVM_PROFDATA = "${rustLlvmTools}/llvm-profdata";
                      };
                    });
              })
            ];
          };
          rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustLlvmTools = "${rustToolchain}/lib/rustlib/${pkgs.stdenv.hostPlatform.rust.rustcTarget}/bin";
          softwareVulkanIcd = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
          pythonTools = pythonToolsFor pkgs;
          toolPkgs = nix-tools.lib.toolPkgsFor system;
          softwareGl = import ./nix/software-gl.nix { inherit pkgs; };
          test = import ./nix/test.nix { inherit pkgs softwareGl; };

          project = nix-tools.lib.configure {
            inherit system;
            src = self;
            # The svg formatter runs on it; nothing else here does.
            nodejs = pkgs.nodejs_24;

            format = {
              # `onUnmatched = "fatal"`, so whatever no formatter claims has to be named here.
              exclude = [
                # `png` stays off besides: tests/snapshots/ holds byte-compared references.
                "*.png"
                "*.ttf"
                # Cargo-generate removes `.liquid`;
                # keeping the source inert stops vendors parsing it.
                "template/Cargo.toml.liquid"
                # Kept as received: this repo's licence, and the fonts' own.
                "UNLICENSE"
                "fonts/*/OFL.txt"
              ];
              # nixpkgs' rustfmt would drag in a second toolchain beside the pinned one.
              rust = {
                exe = lib.getExe' rustToolchain "rustfmt";
                configFile = ./rustfmt.toml;
              };
              # Kept over the library's: it would reflow to 120 columns and single quotes,
              # and drop the rule selection under `[tool.ruff.lint]`.
              python.configFile = ./tools/pyproject.toml;
              askama.includes = [ "templates/*.html" ];
              css = true;
              javascript = true;
              svg.configFile = ./svgo.config.js;
            };

            lint = {
              python.configFile = ./tools/pyproject.toml;
              javascript = true;
              askama.includes = [ "*.html" ];
              links.extraOptions = [ "--include-fragments" ];
              deptry.projects.tools = {
                root = "tools";
                sourceRoots = [ "src" ];
              };
              basedpyright.projects.tools = {
                configFile = "tools/pyproject.toml";
                python = pythonTools;
              };
              extraCheckers = {
                # nix-tools lints JavaScript with biome but has no toggle for CSS.
                css = {
                  command = lib.getExe toolPkgs.biome;
                  options = [
                    "lint"
                    "--error-on-warnings"
                    "--config-path=${nix-tools.lib.conf.biome}"
                  ];
                  includes = [ "*.css" ];
                  batch = true;
                };
                # The report's script has its types in JSDoc.
                types = {
                  command = lib.getExe' toolPkgs.typescript "tsc";
                  options = [
                    "--noEmit"
                    "--allowJs"
                    "--checkJs"
                    "--strict"
                    "--noUncheckedIndexedAccess"
                    "--target"
                    "es2024"
                    "--lib"
                    "es2024,dom,dom.iterable"
                  ];
                  includes = [ "page.js" ];
                };
              };
            };

            validate = {
              runtimeInputs = [
                rustToolchain
                pkgs.cargo-llvm-cov
                pkgs.cargo-nextest
                test
                pythonTools
              ];
              steps = [
                "cargo clippy --workspace --all-targets -- -D warnings"
                # egui gates `Style::debug` on `debug_assertions`, so code touching it compiles
                # in dev and fails in release.
                "cargo clippy --workspace --release --all-targets -- -D warnings"
                # The forwarded `egui_extras` gates are off by default, so nothing else builds them.
                "cargo clippy --workspace --all-targets --all-features -- -D warnings"
                {
                  # Outside the workspace, so nothing above builds it.
                  # On the root's lockfile, as `just demo::shell-scenes` runs it.
                  name = "the shell-scenes catalog";
                  run = lib.concatStringsSep " && " [
                    "cp Cargo.lock shell-scenes/Cargo.lock"
                    "CARGO_TARGET_DIR=\"$PWD/.tmp/target/shell-scenes\" cargo check --quiet --manifest-path shell-scenes/Cargo.toml"
                  ];
                }
                "(cd tools && pytest -q)"
                {
                  name = "tests under coverage";
                  # One step: the gate keeps going after a failure, and a report built
                  # on a failed test run is noise.
                  run = lib.concatStringsSep " && " [
                    # `--no-report` accumulates into the target dir by design: without the clean,
                    # the reports merge every earlier run and count code that is gone.
                    "cargo llvm-cov clean --workspace"
                    # Through the wrapper, which carries the GL stack the capture tests render on.
                    "gallery-test"
                    "cargo llvm-cov report"
                    # A report to read rather than build output, hence .tmp over the target dir.
                    "cargo llvm-cov report --html --output-dir .tmp/coverage"
                    "cargo llvm-cov report --lcov --output-path .tmp/coverage/lcov.info"
                    "cargo llvm-cov report --cobertura --output-path .tmp/coverage/cobertura.xml"
                  ];
                }
              ];
            };
          };
        in
        {
          inherit (project) formatter checks apps;

          devShell = pkgs.mkShell (
            {
              packages = project.packages ++ [
                pkgs.just
                rustToolchain
                pkgs.cargo-nextest
                pkgs.cargo-llvm-cov
                test
                softwareGl
                pkgs.cargo-outdated
                pkgs.cargo-deny
                pkgs.cargo-generate
                pythonTools
                # Kept beside the built environment,
                # to maintain the lockfile it is built from.
                pkgs.uv
                # The pinned ones, so what a shell or an editor
                # reports is what the gate enforces.
                toolPkgs.ruff
                toolPkgs.basedpyright
                (nix-tools.lib.packagesFor pkgs).dirspec
                pkgs.samply
                pkgs.binutils
                pkgs.pkg-config
                # The demo scripts read their reports with it.
                pkgs.jq
                # A ~/.cargo/config.toml may name mold as the linker
                # (`-fuse-ld=mold`) and sccache as the wrapper, both looked up on PATH;
                # these keep either from resolving to the host's.
                pkgs.mold
                pkgs.sccache
              ];
              # rustls's aws-lc-sys from its own sources with
              # this shell's C compiler, never the host's:
              # unset, it links a system AWS-LC it finds,
              # and falls back to whatever cmake is on PATH.
              AWS_LC_SYS_USE_SYSTEM = "0";
              AWS_LC_SYS_CMAKE_BUILDER = "0";
            }
            # Linux only: macOS links its own frameworks, and wayland/X11 don't evaluate there.
            // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              # egui/wgpu dlopen these at runtime (examples, or a consumer's binary).
              LD_LIBRARY_PATH = lib.makeLibraryPath [
                pkgs.libGL
                pkgs.libxkbcommon
                pkgs.wayland
                pkgs.vulkan-loader
                pkgs.libx11
                pkgs.libxcursor
                pkgs.libxi
                pkgs.libxrandr
              ];
              # Make headless Vulkan available alongside the host's GPU drivers.
              VK_ADD_DRIVER_FILES = softwareVulkanIcd;
            }
          );
        }
      );

      pick = attr: lib.mapAttrs (_: perSystem: perSystem.${attr}) each;
    in
    {
      formatter = pick "formatter";
      checks = pick "checks";
      apps = pick "apps";
      devShells = lib.mapAttrs (_: perSystem: { default = perSystem.devShell; }) each;
    };
}
