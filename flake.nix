{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
    crane.url = "github:ipetkov/crane";
    fenix.url = "github:nix-community/fenix";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs =
    {
      nixpkgs,
      flake-utils,
      ...
    }@inputs:
    let
      fenix = inputs.fenix.packages;
    in
    # Iterate over Arm, x86 for macOS and Linux
    (flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        crane = inputs.crane.mkLib pkgs;
        # Toolchain
        toolchain = fenix.${system}.fromToolchainFile {
          file = ./rust-toolchain.toml;
          sha256 = "sha256-TpJxH//QHhdKvCQEf8XbrliwFhqu5lETkU1w99HZ/+4=";
        };
        craneLib = crane.overrideToolchain toolchain;

        # Deps for all software packages
        buildInputs = with pkgs; [
          openssl.dev
          pkg-config
          wayland
        ];

        src = pkgs.lib.cleanSourceWith {
          src = craneLib.path ./.;
          filter = path: type: (pkgs.lib.hasInfix "/assets" path) || (craneLib.filterCargoSources path type);
        };
        commonArgs = {
          pname = "clover-workspace";
          version = "0.0.0";
          doCheck = false;
          inherit src buildInputs;
          nativeBuildInputs = libraries;
        };

        libraries = with pkgs; [
          openssl
          pkg-config
          vulkan-loader
          libxkbcommon
          wayland
          libX11
          libxcb
          alsa-lib
          udev
          vulkan-loader
          libXrandr
          libXcursor
          libXi
          at-spi2-atk
          atkmm
          cairo
          gdk-pixbuf
          glib
          gtk3
          harfbuzz
          librsvg
          libsoup_3
          pango
          webkitgtk_4_1
          fontconfig
          zlib
          mesa
          libglvnd
          libjpeg_turbo
        ];
        # Compile all artifacts
        appDeps = craneLib.buildDepsOnly commonArgs;

        appListings = [
          {
            name = "clover-hub";
            path = ./clover-hub/Cargo.toml;
          }
        ];

        mkLibraries =
          targetPkgs: with targetPkgs; [
            openssl
            pkg-config
            vulkan-loader
            libxkbcommon
            wayland
            libX11
            libxcb
            alsa-lib
            udev
            libXrandr
            libXcursor
            libXi
            at-spi2-atk
            atkmm
            cairo
            gdk-pixbuf
            glib
            gtk3
            harfbuzz
            librsvg
            libsoup_3
            pango
            webkitgtk_4_1
            fontconfig
            zlib
            mesa
            libglvnd
            libjpeg_turbo
          ];

        # Compile
        pkg =
          listing:
          craneLib.buildPackage (
            commonArgs
            // {
              cargoExtraArgs = "-p ${listing.name}";
              cargoArtifacts = appDeps;
              pname = listing.name;
              version = (fromTOML (builtins.readFile listing.path)).package.version;

              nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ pkgs.makeWrapper ];

              postInstall = ''
                wrapProgram $out/bin/${listing.name} \
                  --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath libraries}"
              '';
            }
          );

        carbonSteelPkg = craneLib.buildPackage (
          commonArgs
          // {
            pname = "carbon-steel";
            version = (fromTOML (builtins.readFile ./toolbox/carbon-steel/Cargo.toml)).package.version;
            cargoExtraArgs = "-p carbon-steel";
            cargoArtifacts = appDeps;
            doInstallCargoArtifacts = false;

            installPhaseCommand = ''
              mkdir -p $out/lib
              find target -maxdepth 3 -type f \( -name "libcarbon_steel.so" -o -name "libcarbon_steel.a" \) -exec cp {} $out/lib/ \;
            '';
          }
        );

        spannerPkg = pkgs.flutter.buildFlutterApplication {
          pname = "spanner";
          version = "1.0.0";
          src = ./toolbox/spanner;
          autoPubspecLock = ./toolbox/spanner/pubspec.lock;

          nativeBuildInputs = [ pkgs.cmake pkgs.ninja pkgs.pkg-config ];
          buildInputs = [ carbonSteelPkg pkgs.gtk3 ];

          cmakeFlags = [
            "-DCARBON_STEEL_PREBUILT_SO=${carbonSteelPkg}/lib/libcarbon_steel.so"
          ];
        };

        crossAarch64Pkgs = pkgs.pkgsCross.aarch64-multiplatform;
        crossAarch64Libraries = mkLibraries crossAarch64Pkgs;
        cloverHubAarch64Pkg = craneLib.buildPackage {
          pname = "clover-hub";
          version = (fromTOML (builtins.readFile ./clover-hub/Cargo.toml)).package.version;
          inherit src;
          doCheck = false;
          cargoExtraArgs = "-p clover-hub";

          CARGO_BUILD_TARGET = "aarch64-unknown-linux-gnu";
          TARGET_CC = "${crossAarch64Pkgs.stdenv.cc}/bin/${crossAarch64Pkgs.stdenv.cc.targetPrefix}cc";
          CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER =
            "${crossAarch64Pkgs.stdenv.cc}/bin/${crossAarch64Pkgs.stdenv.cc.targetPrefix}cc";

          depsBuildBuild = [ pkgs.qemu ];
          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.makeWrapper
            crossAarch64Pkgs.stdenv.cc
          ];
          buildInputs = crossAarch64Libraries;

          postInstall = ''
            wrapProgram $out/bin/clover-hub \
              --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath crossAarch64Libraries}"
          '';
        };

        app =
          listing:
          flake-utils.lib.mkApp {
            drv = pkg listing;
          };
      in
      {
        # nix build
        packages = {
          default = pkg (builtins.elemAt appListings 0);
          carbon-steel = carbonSteelPkg;
          spanner = spannerPkg;
          clover-hub-aarch64 = cloverHubAarch64Pkg;
        }
        // builtins.listToAttrs (
          map (listing: {
            name = listing.name;
            value = pkg listing;
          }) appListings
        );

        # nix run
        apps = {
          default = app (builtins.elemAt appListings 0);
        }
        // builtins.listToAttrs (
          map (listing: {
            name = listing.name;
            value = app listing;
          }) appListings
        );

        # nix develop
        devShells.default =
          let
            cloverCompose = pkgs.writeShellScriptBin "clover-up" ''
              CURRENT_REPO_ROOT=${pkgs.git}/bin/git rev-parse --show-toplevel 2>/dev/null

              # Fallback to the current working directory if not inside a git repo
              if [ -z "$CURRENT_REPO_ROOT" ]; then
                CURRENT_REPO_ROOT=$(pwd)
              fi

              # Verify the file actually exists before trying to pass it to process-compose
              PROCESS_COMPOSE_FILE="$CURRENT_REPO_ROOT/process-compose.yaml"
              if [ ! -f "$PROCESS_COMPOSE_FILE" ]; then
                echo "Fatal: Could not find process-compose.yaml at root target: $CURRENT_REPO_ROOT"
                exit 1
              fi

              # Ensure that libraries are actually passed to the development setup.
              LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath libraries}"

              exec ${pkgs.process-compose}/bin/process-compose up --no-server -f $PROCESS_COMPOSE_FILE
            '';

            cloverHubCMD = pkgs.writeShellScriptBin "clover-hub" ''
              # Ensure that libraries are actually passed to the development setup.
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath libraries}"
              export RUST_BACKTRACE=1
              export CLOVER_SIMULATED_CONTROLS="true"
              export CLOVER_MASTER_PRINT="true"

              exec ${toolchain}/bin/cargo run --bin="clover-hub" -- "$@"
            '';

            cloverCargo = pkgs.writeShellScriptBin "clover-cargo" ''
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath libraries}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              exec ${toolchain}/bin/cargo "$@"
            '';

            cloverFlutter = pkgs.writeShellScriptBin "clover-flutter" ''
              export PATH="${
                pkgs.lib.makeBinPath (
                  with pkgs;
                  [
                    flutter
                    clang
                    cmake
                    ninja
                    pkg-config
                  ]
                )
              }:$PATH"
              exec env -u LD_LIBRARY_PATH ${pkgs.flutter}/bin/flutter "$@"
            '';

            cloverHubZenoh = pkgs.writeShellScriptBin "clover-zenoh" ''
              RUST_LOG=info,zenohd=debug

              exec zenohd -l tcp/0.0.0.0:6699 --adminspace-permissions rw \
                --cfg='adminspace/enabled:true' \
                --cfg='adminspace/permissions/read:true' \
                --cfg='adminspace/permissions/write:true' \
                --cfg='timestamping/enabled/client:true'
            '';
          in
          craneLib.devShell {
            inherit buildInputs;

            packages = [
              toolchain
            ]
            ++ (with pkgs; [
              # Dev tools
              rust-analyzer
              tokio-console
              zenoh
              process-compose
              heaptrack
              clang
              cmake
              ninja

              # Run scripts
              cloverCompose
              cloverHubCMD
              cloverCargo
              cloverFlutter
              cloverHubZenoh

              # Docs
              nodejs_22
              yarn-berry
              bun

              # Spanner
              flutter

              # Embedded
              can-utils
              probe-rs-tools
              elf2uf2-rs
            ])
            ++ libraries;
          };
      }
    ))
    // {
      nixosModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        let
          cfg = config.services.clover-hub;
        in
        {
          options.services.clover-hub = {
            enable = lib.mkEnableOption "CloverHub hardware & gesture daemon";

            package = lib.mkOption {
              type = lib.types.package;
              default =
                if pkgs.stdenv.buildPlatform.system != pkgs.stdenv.hostPlatform.system
                && pkgs.stdenv.hostPlatform.system == "aarch64-linux" then
                  inputs.self.packages.${pkgs.stdenv.buildPlatform.system}.clover-hub-aarch64
                else
                  inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.clover-hub;
              description = "The clover-hub package to run (automatically cross-compiled for aarch64-linux when buildPlatform != hostPlatform).";
            };

            dataDir = lib.mkOption {
              type = lib.types.str;
              default = "/opt/clover";
              description = "Directory containing config.jsonc and Clover runtime data.";
            };

            port = lib.mkOption {
              type = lib.types.port;
              default = 6699;
              description = "Zenoh router port for CloverHub.";
            };
          };

          config = lib.mkIf cfg.enable {
            systemd.services.clover-hub = {
              description = "CloverHub Server";
              after = [ "network.target" ];
              wantedBy = [ "multi-user.target" ];
              serviceConfig = {
                ExecStart = "${cfg.package}/bin/clover-hub run --data-dir ${cfg.dataDir} --port ${toString cfg.port}";
                Restart = "on-failure";
                RestartSec = "5s";
              };
            };
          };
        };
    };
}
