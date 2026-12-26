{
  pkgs,
  craneCtx,
  repoRoot,
}:
let
  inherit (craneCtx) libraries;
  libraryPath = pkgs.lib.makeLibraryPath libraries;
in
pkgs.dockerTools.buildLayeredImage {
  name = "clover-app-ts";
  tag = "latest";

  contents =
    with pkgs;
    [
      bashInteractive
      coreutils
      cacert
      bun
      nodejs_22
    ]
    ++ libraries;

  config = {
    WorkingDir = "/opt/app";
    Cmd = [
      "/bin/bun"
      "run"
      "main.ts"
    ];
    Env = [
      "PATH=/bin"
      "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      "LD_LIBRARY_PATH=${libraryPath}"
      "CLOVER_TESSERACT_TS_DIR=/opt/clover/sdk/tesseract-ts"
    ];
  };
}
