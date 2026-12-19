{
  pkgs,
  carbon-steel,
  repoRoot ? ../../..,
}:
pkgs.flutter.buildFlutterApplication {
  pname = "spanner";
  version = "1.0.0";
  src = "${repoRoot}/toolbox/spanner";
  autoPubspecLock = "${repoRoot}/toolbox/spanner/pubspec.lock";

  nativeBuildInputs = [
    pkgs.cmake
    pkgs.ninja
    pkgs.pkg-config
  ];
  dontUseCmakeConfigure = true;
  buildInputs = [ carbon-steel ] ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.gtk3 ];

  CARBON_STEEL_PREBUILT_SO = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux
    "${carbon-steel}/lib/libcarbon_steel.so";

  cmakeFlags = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
    "-DCARBON_STEEL_PREBUILT_SO=${carbon-steel}/lib/libcarbon_steel.so"
  ];
}
