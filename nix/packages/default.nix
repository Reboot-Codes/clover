{
  pkgs,
  craneCtx,
  repoRoot ? ../..,
}:
let
  libs = import ./libraries {
    inherit craneCtx repoRoot;
  };
  apps = import ./applications {
    inherit pkgs craneCtx repoRoot;
    libraries = libs;
  };
  containers = pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
    docs-builder-image = import ./containers/docs-builder.nix {
      inherit pkgs craneCtx;
    };
  };
in
libs
// apps
// containers
// {
  default = if pkgs.stdenv.hostPlatform.isLinux then apps.clover-hub else apps.spanner;
}
