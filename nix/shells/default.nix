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

  androidComposition = pkgs.androidenv.composeAndroidPackages {
    platformVersions = [
      "34"
      "35"
      "36"
    ];
    buildToolsVersions = [
      "34.0.0"
      "35.0.0"
      "36.0.0"
    ];
    includeNDK = true;
    ndkVersions = [ "28.2.13676358" ];
    cmakeVersions = [ "3.22.1" ];
    abiVersions = [
      "arm64-v8a"
      "armeabi-v7a"
      "x86_64"
    ];
  };
  androidSdk = androidComposition.androidsdk;

  cloverFlutter = pkgs.writeShellScriptBin "clover-flutter" ''
    export ANDROID_SDK_ROOT="${androidSdk}/libexec/android-sdk"
    export ANDROID_HOME="$ANDROID_SDK_ROOT"
    export ANDROID_NDK_ROOT="$ANDROID_SDK_ROOT/ndk-bundle"
    export JAVA_HOME="${pkgs.jdk17.home}"
    export PATH="${
      pkgs.lib.makeBinPath (
        with pkgs;
        [
          flutter
          jdk17
          cargo-ndk
          clang
          cmake
          ninja
          pkg-config
        ]
      )
    }:$ANDROID_SDK_ROOT/platform-tools:$PATH"
    export PKG_CONFIG_PATH="${
      pkgs.lib.makeSearchPathOutput "dev" "lib/pkgconfig" libraries
    }:${
      pkgs.lib.makeSearchPath "lib/pkgconfig" libraries
    }:${
      pkgs.lib.makeSearchPath "share/pkgconfig" libraries
    }''${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    if [ -f "android/local.properties" ] && ! grep -q "^sdk.dir=$ANDROID_SDK_ROOT$" "android/local.properties"; then
      ${pkgs.gnused}/bin/sed -i "s|^sdk.dir=.*|sdk.dir=$ANDROID_SDK_ROOT|" "android/local.properties"
    fi
    if [ -f "$HOME/.config/flutter/settings" ] && grep -q '"/home/reboot/Android/Sdk"' "$HOME/.config/flutter/settings"; then
      env -u LD_LIBRARY_PATH ${pkgs.flutter}/bin/flutter config --android-sdk "$ANDROID_SDK_ROOT" >/dev/null 2>&1 || true
    fi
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

      # Docs & SDKs
      nodejs_22
      yarn-berry
      bun
      python3
      maturin

      # Spanner / Android
      flutter
      flutter_rust_bridge_codegen
      jdk17
      cargo-ndk
      androidSdk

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

  ANDROID_SDK_ROOT = "${androidSdk}/libexec/android-sdk";
  ANDROID_HOME = "${androidSdk}/libexec/android-sdk";
  ANDROID_NDK_ROOT = "${androidSdk}/libexec/android-sdk/ndk-bundle";
  JAVA_HOME = "${pkgs.jdk17.home}";
}
