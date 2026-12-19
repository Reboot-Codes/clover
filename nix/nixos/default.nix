{ self }:
let
  cloverHubModule = import ./clover-hub.nix { inherit self; };
in
{
  default = cloverHubModule;
  clover-hub = cloverHubModule;
}
