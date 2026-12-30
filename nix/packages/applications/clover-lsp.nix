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
    pname = "clover-lsp";
    version = (fromTOML (builtins.readFile "${repoRoot}/toolbox/clover-lsp/Cargo.toml")).package.version;
    cargoExtraArgs = "-p clover-lsp";
    cargoArtifacts = appDeps;
    doInstallCargoArtifacts = false;
  }
)
