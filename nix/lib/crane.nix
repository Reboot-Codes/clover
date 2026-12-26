{
  pkgs,
  fenix,
  crane,
  system,
  repoRoot ? ../..,
}:
let
  toolchain = fenix.${system}.fromToolchainFile {
    file = "${repoRoot}/rust-toolchain.toml";
    sha256 = "sha256-TpJxH//QHhdKvCQEf8XbrliwFhqu5lETkU1w99HZ/+4=";
  };
  craneLib = crane.overrideToolchain toolchain;

  src = pkgs.lib.cleanSourceWith {
    src = craneLib.path repoRoot;
    filter =
      path: type:
      (pkgs.lib.hasInfix "/assets" path) || (craneLib.filterCargoSources path type);
  };

  mkLibraries =
    targetPkgs:
    with targetPkgs;
    [
      openssl
      pkg-config
      zlib
      libjpeg_turbo
    ]
    ++ targetPkgs.lib.optionals targetPkgs.stdenv.hostPlatform.isLinux [
      vulkan-loader
      libxkbcommon
      wayland
      libX11
      libxcb
      alsa-lib
      udev
      libXrandr
      libXcursor
      libXi
      at-spi2-atk
      atkmm
      cairo
      gdk-pixbuf
      glib
      gtk3
      libayatana-appindicator
      libnotify
      harfbuzz
      librsvg
      libsoup_3
      pango
      webkitgtk_4_1
      fontconfig
      mesa
      libglvnd
    ];

  libraries = mkLibraries pkgs;

  buildInputs =
    with pkgs;
    [
      openssl.dev
      pkg-config
    ]
    ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
      wayland
    ];

  commonArgs = {
    pname = "clover-workspace";
    version = "0.0.0";
    doCheck = false;
    inherit src buildInputs;
    nativeBuildInputs = libraries;
  };

  # Compile host workspace dependencies (exclude embedded thumbv8m firmware crates).
  appDeps = craneLib.buildDepsOnly (
    commonArgs
    // {
      cargoExtraArgs = "--workspace --exclude blinkie --exclude two-phase-tail";
    }
  );
in
{
  inherit
    toolchain
    craneLib
    src
    mkLibraries
    libraries
    buildInputs
    commonArgs
    appDeps
    ;
}
