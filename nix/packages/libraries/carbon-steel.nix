{
  craneCtx,
  repoRoot ? ../../..,
}:
let
  inherit (craneCtx) craneLib commonArgs appDeps;
in
craneLib.buildPackage (
  commonArgs
  // {
    pname = "carbon-steel";
    version = (fromTOML (builtins.readFile "${repoRoot}/toolbox/carbon-steel/Cargo.toml")).package.version;
    cargoExtraArgs = "-p carbon-steel";
    cargoArtifacts = appDeps;
    doInstallCargoArtifacts = false;

    installPhaseCommand = ''
      mkdir -p $out/lib
      find target -maxdepth 3 -type f \( -name "libcarbon_steel.so" -o -name "libcarbon_steel.a" -o -name "libcarbon_steel.dylib" \) -exec cp {} $out/lib/ \;
    '';
  }
)
