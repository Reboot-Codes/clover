//! # SensorFusion Configuration Persistence
//!
//! Saves and restores [`FusionPersistedConfig`] (all configured [`FusionDomain`]s,
//! recorded baseline centroids, and tuning parameters) across restarts.

use std::path::Path;

use serde::{
  Deserialize,
  Serialize,
};

use crate::domain::FusionDomain;

/// Serializable SensorFusion configuration persisted across restarts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionPersistedConfig {
  #[serde(default)]
  pub domains: Vec<FusionDomain>,
  #[serde(default = "default_one")]
  pub sensitivity: f32,
  #[serde(default = "default_true")]
  pub auto_gestures_enabled: bool,
}

fn default_one() -> f32 {
  1.0
}

fn default_true() -> bool {
  true
}

impl Default for FusionPersistedConfig {
  fn default() -> Self {
    Self {
      domains: vec![FusionDomain::default()],
      sensitivity: 1.0,
      auto_gestures_enabled: true,
    }
  }
}

/// Loads [`FusionPersistedConfig`] from `path` if it exists and parses cleanly.
pub fn load_persisted_config(path: &Path) -> Option<FusionPersistedConfig> {
  let raw = std::fs::read_to_string(path).ok()?;
  serde_json::from_str::<FusionPersistedConfig>(&raw).ok()
}

/// Atomically writes [`FusionPersistedConfig`] to `path` (creating parent dirs as needed).
pub fn save_persisted_config(path: &Path, cfg: &FusionPersistedConfig) -> std::io::Result<()> {
  if let Some(parent) = path.parent() {
    std::fs::create_dir_all(parent)?;
  }
  let json = serde_json::to_string_pretty(cfg)
    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
  let tmp_path = path.with_extension("json.tmp");
  std::fs::write(&tmp_path, json)?;
  std::fs::rename(&tmp_path, path)?;
  Ok(())
}
