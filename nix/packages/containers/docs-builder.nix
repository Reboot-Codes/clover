{
  pkgs,
  craneCtx,
}:
let
  inherit (craneCtx) toolchain libraries buildInputs;

  pkgConfigPath = pkgs.lib.makeSearchPathOutput "dev" "lib/pkgconfig" (
    libraries ++ buildInputs ++ [ pkgs.sqlite ]
  );
  libraryPath = pkgs.lib.makeLibraryPath (libraries ++ [ pkgs.sqlite ]);
in
pkgs.dockerTools.buildLayeredImage {
  name = "clover-docs-builder";
  tag = "latest";

  contents =
    with pkgs;
    [
      bashInteractive
      coreutils
      findutils
      gnugrep
      gnused
      gawk
      git
      rsync
      cacert
      curl
      pkg-config
      clang
      gcc
      binutils
      cmake
      gnumake
      bun
      nodejs_22
      sqlite
      toolchain
    ]
    ++ libraries
    ++ buildInputs;

  config = {
    Cmd = [ "/bin/bash" ];
    Env = [
      "PATH=/bin"
      "TMPDIR=/tmp"
      "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      "PKG_CONFIG_PATH=${pkgConfigPath}"
      "LD_LIBRARY_PATH=${libraryPath}"
      "TURBOJPEG_SOURCE=pkg-config"
      "ASTRO_TELEMETRY_DISABLED=1"
    ];
  };

  extraCommands = ''
    mkdir -p tmp usr/bin
    chmod 1777 tmp
    ln -sf /bin/env usr/bin/env
  '';
}
