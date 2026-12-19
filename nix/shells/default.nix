{
  pkgs,
  craneCtx,
}:
let
  inherit (craneCtx)
    craneLib
    toolchain
    buildInputs
    libraries
    ;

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

  packages =
    [
      toolchain
    ]
    ++ (with pkgs; [
      # Dev tools
      rust-analyzer
      tokio-console
      zenoh
      process-compose
      clang
      cmake
      ninja
      skopeo

      # Run scripts
      cloverCompose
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
      probe-rs-tools
      elf2uf2-rs
    ])
    ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux (
      with pkgs;
      [
        heaptrack
        can-utils
        cloverHubCMD
      ]
    )
    ++ libraries;
}
