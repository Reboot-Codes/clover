{ inputs }:
let
  inherit (inputs)
    self
    nixpkgs
    crane
    flake-utils
    ;
  fenix = inputs.fenix.packages;
  repoRoot = ../.;
in
(flake-utils.lib.eachDefaultSystem (
  system:
  let
    pkgs = import nixpkgs {
      inherit system;
      config = {
        allowUnfree = true;
        android_sdk.accept_license = true;
      };
    };
    craneLibBase = crane.mkLib pkgs;
    craneCtx = import ./lib/crane.nix {
      inherit
        pkgs
        fenix
        system
        repoRoot
        ;
      crane = craneLibBase;
    };
    packages = import ./packages {
      inherit pkgs craneCtx repoRoot;
    };
  in
  {
    inherit packages;

    apps =
      {
        default = flake-utils.lib.mkApp {
          drv = packages.default;
        };
      }
      // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
        clover-hub = flake-utils.lib.mkApp {
          drv = packages.clover-hub;
        };
      };

    devShells.default = import ./shells/default.nix {
      inherit pkgs craneCtx;
    };
  }
))
// {
  nixosModules = import ./nixos { inherit self; };
}
