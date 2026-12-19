{ self }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.clover-hub;
in
{
  options.services.clover-hub = {
    enable = lib.mkEnableOption "CloverHub hardware & gesture daemon";

    package = lib.mkOption {
      type = lib.types.package;
      # Automatically cross-compiled for aarch64-linux when buildPlatform != hostPlatform
      default =
        if
          pkgs.stdenv.buildPlatform.system != pkgs.stdenv.hostPlatform.system
          && pkgs.stdenv.hostPlatform.system == "aarch64-linux"
        then
          self.packages.${pkgs.stdenv.buildPlatform.system}.clover-hub-aarch64
        else
          self.packages.${pkgs.stdenv.hostPlatform.system}.clover-hub;
      description = "The clover-hub package to run.";
    };

    dataDir = lib.mkOption {
      type = lib.types.str;
      default = "/opt/clover";
      description = "Directory containing config.jsonc and Clover runtime data.";
    };

    manageDataDir = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Whether to create and manage permissions (0770 clover:clover) on dataDir via systemd-tmpfiles.";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 6699;
      description = "Zenoh router port for CloverHub.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = pkgs.stdenv.hostPlatform.isLinux;
        message = "services.clover-hub is only supported on Linux.";
      }
    ];

    users.groups.clover = { };

    users.users.clover = {
      isSystemUser = true;
      group = "clover";
      description = "CloverHub service user";
    };

    systemd.tmpfiles.rules = lib.mkIf cfg.manageDataDir [
      "d '${cfg.dataDir}' 0770 clover clover - -"
    ];

    systemd.services.clover-hub = {
      description = "CloverHub Server";
      after = [ "network.target" ];
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        User = "clover";
        Group = "clover";
        ExecStart = "${cfg.package}/bin/clover-hub run --data-dir ${cfg.dataDir} --port ${toString cfg.port}";
        Restart = "on-failure";
        RestartSec = "5s";
      };
    };
  };
}
