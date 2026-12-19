{
  pkgs,
  craneCtx,
  repoRoot ? ../../..,
}:
let
  inherit (craneCtx)
    craneLib
    commonArgs
    appDeps
    libraries
    src
    mkLibraries
    ;

  version = (fromTOML (builtins.readFile "${repoRoot}/clover-hub/Cargo.toml")).package.version;

  clover-hub = craneLib.buildPackage (
    commonArgs
    // {
      pname = "clover-hub";
      inherit version;
      cargoExtraArgs = "-p clover-hub";
      cargoArtifacts = appDeps;

      nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ pkgs.makeWrapper ];

      postInstall = ''
        wrapProgram $out/bin/clover-hub \
          --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath libraries}"
      '';

      meta = {
        platforms = pkgs.lib.platforms.linux;
      };
    }
  );

  crossAarch64Pkgs = pkgs.pkgsCross.aarch64-multiplatform;
  crossAarch64Libraries = mkLibraries crossAarch64Pkgs;
  crossAarch64CommonArgs = {
    pname = "clover-hub";
    inherit version src;
    doCheck = false;
    cargoExtraArgs = "-p clover-hub";

    CARGO_BUILD_TARGET = "aarch64-unknown-linux-gnu";
    PKG_CONFIG_ALLOW_CROSS = "1";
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
  };
  crossAarch64Deps = craneLib.buildDepsOnly crossAarch64CommonArgs;

  clover-hub-aarch64 = craneLib.buildPackage (
    crossAarch64CommonArgs
    // {
      cargoArtifacts = crossAarch64Deps;

      postInstall = ''
        wrapProgram $out/bin/clover-hub \
          --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath crossAarch64Libraries}"
      '';

      meta = {
        platforms = [ "x86_64-linux" ];
      };
    }
  );
in
{
  inherit clover-hub clover-hub-aarch64;
}
