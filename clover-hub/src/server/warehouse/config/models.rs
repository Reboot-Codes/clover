use os_path::OsPath;
use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;

pub use carbon_composition::config::{
  default_core_repo,
  default_repos,
  RepoSpec,
  DEFAULT_CORE_REPO_ID,
};

use crate::server::modman::models::config::ModManConfig;
use crate::server::renderer::models::RendererConfig;

/// Clover Base Configuration, generally pulled from `/opt/clover/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
  /// Stable UUID identifying this Clover instance across one or more host nodes.
  #[serde(default)]
  pub instance_id: String,
  /// Optional human-friendly display name for this Clover instance.
  #[serde(default)]
  pub instance_name: Option<String>,
  /// Uses Podman by default.
  pub docker_daemon: String,
  pub repos: HashMap<String, RepoSpec>,
  #[serde(default)]
  pub data_dir: OsPath,
  pub primary_api_key: String,
  /// Default gesture pack to use
  pub default_gesture_pack: String,
  /// Hardware Configuration for Modman.
  pub modman: ModManConfig,
  /// Hardware Configuration for Renderer.
  pub renderer: RendererConfig,
}

impl Default for Config {
  fn default() -> Self {
    let repos = default_repos();

    Config {
      instance_id: uuid::Uuid::new_v4().to_string(),
      instance_name: None,
      docker_daemon: "/run/user/1000/podman/podman.sock".to_string(),
      repos,
      data_dir: OsPath::new(),
      primary_api_key: "CHANGE_ME".to_string(),
      default_gesture_pack: "com.reboot-codes.clover.CORE.default".to_string(),
      modman: Default::default(),
      renderer: Default::default(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_default_config_includes_core_repo() {
    let config = Config::default();
    let repo = config
      .repos
      .get("com.reboot-codes.clover.core")
      .expect("Default config should contain com.reboot-codes.clover.core");
    assert_eq!(repo.name.as_deref(), Some("C.O.R.E. (Unstable)"));
    assert_eq!(
      repo.src,
      "https://git.reboot-codes.com/Reboot-Codes/clover.git"
    );
    assert_eq!(repo.branch, "main");
  }
}
