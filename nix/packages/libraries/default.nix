{
  craneCtx,
  repoRoot ? ../../..,
}:
{
  carbon-steel = import ./carbon-steel.nix {
    inherit craneCtx repoRoot;
  };
}
