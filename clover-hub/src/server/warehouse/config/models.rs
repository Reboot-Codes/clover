use os_path::OsPath;
use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;

pub use carbon_composition::config::{
  default_core_repo,
  default_imports,
  default_repos,
  RepoSpec,
  DEFAULT_CORE_REPO_ID,
};

use crate::server::modman::models::config::ModManConfig;
use crate::server::renderer::models::RendererConfig;

/// Role of this CloverHub node within a multi-node `instance_id` mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
  /// Primary node that holds the full configuration, manages repos/auth/ACLs,
  /// and responds to instance-wide listing/management queries.
  #[default]
  Dominant,
  /// Secondary/wireless node that pulls compiled configuration over Zenoh from
  /// the Dominant Warehouse node and only adopts modules assigned to its `node_id`.
  Submissive,
}

/// Clover Base Configuration, generally pulled from `/opt/clover/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
  /// Optional glob/file import list merged onto `config.json` in order.
  ///
  /// Defaults to `["./config.d/patch-*.json"]`.
  #[serde(default = "default_imports")]
  pub imports: Vec<String>,
  /// Stable UUID identifying this Clover instance across one or more host nodes.
  #[serde(default)]
  pub instance_id: String,
  /// Optional human-friendly display name for this Clover instance.
  #[serde(default)]
  pub instance_name: Option<String>,
  /// Node role within the instance (`dominant` or `submissive`).
  #[serde(default)]
  pub node_role: NodeRole,
  /// Optional unique identifier for this host node (used for multi-node module assignment).
  #[serde(default)]
  pub node_id: Option<String>,
  /// Optional Zenoh endpoint of the Dominant node when running in `submissive` mode.
  #[serde(default)]
  pub master_endpoint: Option<String>,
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
      imports: default_imports(),
      instance_id: uuid::Uuid::new_v4().to_string(),
      instance_name: None,
      node_role: NodeRole::Dominant,
      node_id: None,
      master_endpoint: None,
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
