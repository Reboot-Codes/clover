//! # Clover Base Configuration (`config.json`)
//!
//! Shared schema, parsing, validation, serialization, and migration helpers for
//! Clover's `config.json` / `config.jsonc` configuration files.

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde::{
  Deserialize,
  Serialize,
};
use serde_json::Value;
use thiserror::Error;

/// Canonical repository identifier for the default C.O.R.E. repository.
pub const DEFAULT_CORE_REPO_ID: &str = "com.reboot-codes.clover.core";

/// Errors produced when parsing, validating, or serializing a Clover `config.json`.
#[derive(Debug, Error)]
pub enum ConfigError {
  /// Failed to parse JSON/JSONC configuration input.
  #[error("Config JSON parse error: {0}")]
  Parse(String),
  /// Failed to serialize configuration output.
  #[error("Config JSON serialize error: {0}")]
  Serialize(String),
}

/// Repository source entry in `config.json` (`repos` map).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSpec {
  /// Friendly user-set name. (Can override the repo-name if the user so chooses.)
  pub name: Option<String>,
  /// The source for this repo, be it a local directory, or a remote git repository via HTTP(S) or SSH.
  pub src: String,
  /// The branch to clone and merge.
  pub branch: String,
}

/// Returns the default C.O.R.E. repository specification included in fresh `config.json` files.
pub fn default_core_repo() -> RepoSpec {
  RepoSpec {
    name: Some("C.O.R.E. (Unstable)".to_string()),
    src: "https://git.reboot-codes.com/Reboot-Codes/clover.git".to_string(),
    branch: "main".to_string(),
  }
}

/// Returns the default `repos` map containing [`DEFAULT_CORE_REPO_ID`].
pub fn default_repos() -> HashMap<String, RepoSpec> {
  let mut repos = HashMap::new();
  repos.insert(DEFAULT_CORE_REPO_ID.to_string(), default_core_repo());
  repos
}

/// Validation report for a Clover `config.json` document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigValidationReport {
  /// `true` when `errors` is empty.
  pub valid: bool,
  /// Blocking schema or value errors.
  pub errors: Vec<String>,
  /// Non-blocking recommendations (e.g., missing `instance_id` or default repo).
  pub warnings: Vec<String>,
}

/// Parses a `config.json` / `config.jsonc` string into any `DeserializeOwned` config struct
/// using `serde_json_lenient` (supporting comments and trailing commas).
pub fn parse_config<T: DeserializeOwned>(input: &str) -> Result<T, ConfigError> {
  serde_json_lenient::from_str::<T>(input).map_err(|e| ConfigError::Parse(e.to_string()))
}

/// Serializes a Clover config struct to JSON (pretty-printed when `pretty` is `true`).
pub fn serialize_config<T: Serialize>(config: &T, pretty: bool) -> Result<String, ConfigError> {
  if pretty {
    serde_json_lenient::to_string_pretty(config).map_err(|e| ConfigError::Serialize(e.to_string()))
  } else {
    serde_json_lenient::to_string(config).map_err(|e| ConfigError::Serialize(e.to_string()))
  }
}

/// Validates a parsed `config.json` [`Value`] for structural correctness.
pub fn validate_config_value(val: &Value) -> ConfigValidationReport {
  let mut errors = Vec::new();
  let mut warnings = Vec::new();

  let Some(obj) = val.as_object() else {
    errors.push("Root config.json value must be a JSON object.".to_string());
    return ConfigValidationReport {
      valid: false,
      errors,
      warnings,
    };
  };

  if obj
    .get("instance_id")
    .and_then(|v| v.as_str())
    .is_none_or(|s| s.trim().is_empty())
  {
    warnings.push("instance_id is missing or empty; CloverHub will generate one on startup.".to_string());
  }

  if let Some(repos) = obj.get("repos") {
    match repos.as_object() {
      Some(repo_map) => {
        for (id, spec) in repo_map {
          if let Err(e) = serde_json::from_value::<RepoSpec>(spec.clone()) {
            errors.push(format!("repos['{id}'] is invalid: {e}"));
          }
        }
      }
      None => errors.push("repos must be an object mapping repo IDs to RepoSpec.".to_string()),
    }
  } else {
    warnings.push("repos section is missing; default C.O.R.E. repo will be used.".to_string());
  }

  if !obj.contains_key("modman") {
    errors.push("Missing required 'modman' configuration object.".to_string());
  }

  if !obj.contains_key("renderer") {
    warnings.push("Missing 'renderer' section; defaults will be applied.".to_string());
  }

  ConfigValidationReport {
    valid: errors.is_empty(),
    errors,
    warnings,
  }
}

/// Parses and validates a raw `config.json` / `config.jsonc` string.
pub fn validate_config_str(input: &str) -> Result<ConfigValidationReport, ConfigError> {
  let val: Value = parse_config(input)?;
  Ok(validate_config_value(&val))
}

/// Migrates `repos` and `modman.static_modules` / `modman.static_components` entries
/// from a backup `config.json.bak` JSON object into `target`, preserving existing keys
/// in `target` and ensuring [`DEFAULT_CORE_REPO_ID`] is present.
pub fn migrate_repos_and_modules(target: &mut Value, backup: &Value) {
  let Some(target_obj) = target.as_object_mut() else {
    return;
  };

  let repos_entry = target_obj
    .entry("repos")
    .or_insert_with(|| Value::Object(Default::default()));
  if let Some(target_repos) = repos_entry.as_object_mut() {
    if !target_repos.contains_key(DEFAULT_CORE_REPO_ID) {
      if let Ok(core_val) = serde_json::to_value(default_core_repo()) {
        target_repos.insert(DEFAULT_CORE_REPO_ID.to_string(), core_val);
      }
    }
    if let Some(bak_repos) = backup.get("repos").and_then(|v| v.as_object()) {
      for (k, v) in bak_repos {
        target_repos.entry(k.clone()).or_insert_with(|| v.clone());
      }
    }
  }

  if let Some(bak_modman) = backup.get("modman").and_then(|v| v.as_object()) {
    let modman_entry = target_obj
      .entry("modman")
      .or_insert_with(|| Value::Object(Default::default()));
    if let Some(target_modman) = modman_entry.as_object_mut() {
      for key in ["static_modules", "static_components"] {
        if let Some(bak_map) = bak_modman.get(key).and_then(|v| v.as_object()) {
          let dst_entry = target_modman
            .entry(key)
            .or_insert_with(|| Value::Object(Default::default()));
          if let Some(dst_map) = dst_entry.as_object_mut() {
            for (k, v) in bak_map {
              dst_map.entry(k.clone()).or_insert_with(|| v.clone());
            }
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn test_default_core_repo_and_validation() {
    let cfg = json!({
      "instance_id": "abc-123",
      "repos": default_repos(),
      "modman": {},
      "renderer": {}
    });
    let report = validate_config_value(&cfg);
    assert!(report.valid);
    assert!(report.errors.is_empty());
  }

  #[test]
  fn test_migrate_repos_and_modules() {
    let mut target = json!({ "repos": {}, "modman": {} });
    let backup = json!({
      "repos": { "custom.repo": { "name": "Custom", "src": "https://example.com/r.git", "branch": "main" } },
      "modman": { "static_modules": { "blinkie": { "module_name": "Blinkie" } } }
    });
    migrate_repos_and_modules(&mut target, &backup);
    assert!(target["repos"].get(DEFAULT_CORE_REPO_ID).is_some());
    assert!(target["repos"].get("custom.repo").is_some());
    assert!(target["modman"]["static_modules"].get("blinkie").is_some());
  }
}
