{
  description = "Copperweft: a PCB design CAD";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The toolchain is pinned in rust-toolchain.toml; rust-overlay reads that
    # file, so Nix builds with the same compiler as CI and `rustup`.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;
      # The window links eframe with X11 and Wayland, so only Linux is packaged
      # here. On macOS use cargo as described in README.md.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems =
        f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      toolchainFor = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      # Libraries eframe (glow), winit and xkbcommon open with dlopen at run
      # time. They are not linked, so they are added to the binary's RUNPATH.
      runtimeLibsFor =
        pkgs: with pkgs; [
          libGL
          libxkbcommon
          wayland
          libx11
          libxcursor
          libxi
          libxrandr
        ];

      # Used when the system has no fontconfig configuration of its own
      # (FONTCONFIG_FILE unset and no /etc/fonts), so that the Japanese,
      # Chinese and Korean window text has a font.
      fontsConfFor = pkgs: pkgs.makeFontsConf { fontDirectories = [ pkgs.noto-fonts-cjk-sans ]; };

      packageFor =
        pkgs:
        let
          toolchain = toolchainFor pkgs;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
          runtimeLibs = runtimeLibsFor pkgs;
          eglVendors = "${pkgs.mesa}/share/glvnd/egl_vendor.d";
          fontsConf = fontsConfFor pkgs;
        in
        rustPlatform.buildRustPackage {
          pname = "copperweft";
          version = (lib.importTOML ./Cargo.toml).workspace.package.version;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./.cargo
              ./rust-toolchain.toml
              ./crates
              ./xtask
              ./docs
              ./examples
            ];
          };

          cargoLock.lockFile = ./Cargo.lock;

          cargoBuildFlags = [
            "--package"
            "copperweft-app"
          ];

          # The test suite takes minutes in an optimised build, so it is not
          # run when the package is built. `nix flake check` runs it (checks.tests).
          doCheck = false;

          nativeBuildInputs = with pkgs; [
            pkg-config
            makeWrapper
          ];
          # keyring's `vendored` feature would build OpenSSL from source; use
          # the one from nixpkgs instead.
          buildInputs = [ pkgs.openssl ];
          env.OPENSSL_NO_VENDOR = "1";

          # After the fixup phase has shrunk the RUNPATH (it drops libraries
          # that are only opened with dlopen), add them back.
          postFixup = ''
            patchelf --add-rpath ${lib.makeLibraryPath runtimeLibs} $out/bin/copperweft-app
            # Outside NixOS there is no /run/opengl-driver, and the libEGL from
            # nixpkgs finds no driver ("failed to create EGLDisplay"). Point it at
            # Mesa's vendor file then, unless the user has chosen one.
            # Fonts for the CJK window text are looked up with fc-match; the
            # fontconfig from nixpkgs has no configuration of its own, so give it
            # the system's, or one with Noto CJK where the system has none.
            # rfd falls back to zenity when there is no desktop portal; curl is
            # used for KiCad part imports and distributor lookups.
            wrapProgram $out/bin/copperweft-app \
              --run 'if [ -z "''${__EGL_VENDOR_LIBRARY_DIRS-}" ] && [ ! -d /run/opengl-driver/share/glvnd/egl_vendor.d ]; then export __EGL_VENDOR_LIBRARY_DIRS=${eglVendors}; fi' \
              --run 'if [ -z "''${FONTCONFIG_FILE-}" ]; then if [ -e /etc/fonts/fonts.conf ]; then export FONTCONFIG_FILE=/etc/fonts/fonts.conf; else export FONTCONFIG_FILE=${fontsConf}; fi; fi' \
              --suffix PATH : ${
                lib.makeBinPath [
                  pkgs.curl
                  pkgs.fontconfig
                  pkgs.zenity
                ]
              }
          '';

          meta = {
            description = "A PCB design CAD: schematic and board as two views of one netlist, autorouting, checks, Gerber output";
            homepage = "https://github.com/tdaira/copperweft";
            # The application is GPL-3.0-or-later; the library crates it is built
            # from are MIT OR Apache-2.0 (LICENSING.md).
            license = with lib.licenses; [
              gpl3Plus
              mit
              asl20
            ];
            mainProgram = "copperweft-app";
            platforms = lib.platforms.linux;
          };
        };
    in
    {
      packages = forAllSystems (pkgs: rec {
        copperweft = packageFor pkgs;
        default = copperweft;
      });

      checks = forAllSystems (
        pkgs:
        let
          package = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        in
        {
          inherit package;
          # The workspace tests, in the optimised `ci` profile as in CI (the
          # speed thresholds only mean something there).
          tests = package.overrideAttrs (old: {
            pname = "copperweft-tests";
            doCheck = true;
            # Build in the same profile, so the tests reuse the compiled crates.
            cargoBuildType = "ci";
            cargoCheckType = "ci";
            cargoTestFlags = [ "--workspace" ];
            installPhase = "touch $out";
            postFixup = "";
            dontFixup = true;
          });
        }
      );

      devShells = forAllSystems (
        pkgs:
        let
          runtimeLibs = runtimeLibsFor pkgs;
          fontsConf = fontsConfFor pkgs;
        in
        {
          default = pkgs.mkShell {
            packages = [
              (toolchainFor pkgs)
              pkgs.pkg-config
              pkgs.openssl
              # fc-match, which finds the CJK window fonts, as in the package.
              pkgs.fontconfig
            ];
            env = {
              OPENSSL_NO_VENDOR = "1";
              LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibs;
            };
            shellHook = ''
              if [ -z "''${__EGL_VENDOR_LIBRARY_DIRS-}" ] && [ ! -d /run/opengl-driver/share/glvnd/egl_vendor.d ]; then
                export __EGL_VENDOR_LIBRARY_DIRS=${pkgs.mesa}/share/glvnd/egl_vendor.d
              fi
              if [ -z "''${FONTCONFIG_FILE-}" ]; then
                if [ -e /etc/fonts/fonts.conf ]; then
                  export FONTCONFIG_FILE=/etc/fonts/fonts.conf
                else
                  export FONTCONFIG_FILE=${fontsConf}
                fi
              fi
            '';
          };
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt-rfc-style);
    };
}
