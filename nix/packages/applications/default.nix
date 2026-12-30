{
  pkgs,
  craneCtx,
  libraries,
  repoRoot ? ../../..,
}:
let
  spanner = import ./spanner.nix {
    inherit pkgs repoRoot;
    inherit (libraries) carbon-steel;
  };

  clover-lsp = import ./clover-lsp.nix {
    inherit craneCtx repoRoot;
  };

  linuxApps = pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux (
    let
      hub = import ./clover-hub.nix {
        inherit pkgs craneCtx repoRoot;
      };
    in
    {
      inherit (hub) clover-hub;
    }
    // pkgs.lib.optionalAttrs (pkgs.stdenv.hostPlatform.system == "x86_64-linux") {
      inherit (hub) clover-hub-aarch64;
    }
  );
in
{
  inherit spanner clover-lsp;
}
// linuxApps
