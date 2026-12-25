//! # Clover Base Configuration (`config.json`)
//!
//! Shared schema, parsing, validation, serialization, and migration helpers for
//! Clover's `config.json` / `config.jsonc` configuration files.

use std::collections::{
  HashMap,
  HashSet,
};
use std::path::{
  Path,
  PathBuf,
};

use serde::de::DeserializeOwned;
use serde::{
  Deserialize,
  Serialize,
};
use serde_json::Value;
use thiserror::Error;

/// Canonical repository identifier for the default C.O.R.E. repository.
pub const DEFAULT_CORE_REPO_ID: &str = "com.reboot-codes.clover.core";

/// Default `imports` glob list applied on top of `config.json`.
pub const DEFAULT_CONFIG_IMPORTS: &[&str] = &["./config.d/patch-*.json"];

/// Returns the default `imports` list (`["./config.d/patch-*.json"]`).
pub fn default_imports() -> Vec<String> {
  DEFAULT_CONFIG_IMPORTS
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

/// Errors produced when parsing, validating, merging, or serializing a Clover `config.json`.
#[derive(Debug, Error)]
pub enum ConfigError {
  /// Failed to parse JSON/JSONC configuration input.
  #[error("Config JSON parse error: {0}")]
  Parse(String),
  /// Failed to serialize configuration output.
  #[error("Config JSON serialize error: {0}")]
  Serialize(String),
  /// Filesystem I/O or glob expansion error.
  #[error("Config I/O error: {0}")]
  Io(String),
  /// Validation error rejecting a candidate configuration or patch.
  #[error("Config validation failed: {0}")]
  Validation(String),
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

/// Applies an RFC 7396 JSON Merge Patch (`patch`) onto `base` in place.
///
/// - When `patch` is a JSON object, keys with `null` values are removed from `base`,
///   and nested objects are merged recursively.
/// - Non-object `patch` values (and arrays) replace `base` directly.
pub fn merge_json(base: &mut Value, patch: &Value) {
  match (base, patch) {
    (Value::Object(base_map), Value::Object(patch_map)) => {
      for (k, v) in patch_map {
        if v.is_null() {
          base_map.remove(k);
        } else if let Some(existing) = base_map.get_mut(k) {
          merge_json(existing, v);
        } else {
          let mut inserted = Value::Null;
          merge_json(&mut inserted, v);
          base_map.insert(k.clone(), inserted);
        }
      }
    }
    (base_slot, patch_val) => {
      *base_slot = patch_val.clone();
    }
  }
}

/// Resolves and merges all `imports` patterns declared on `base_val` (defaulting to
/// [`DEFAULT_CONFIG_IMPORTS`] when `imports` is omitted) relative to `base_dir`.
///
/// Matched files are applied in sorted lexicographical path order. Returns the list
/// of imported file paths that were merged.
pub fn resolve_imports(base_dir: &Path, base_val: &mut Value) -> Result<Vec<PathBuf>, ConfigError> {
  let patterns: Vec<String> = base_val
    .get("imports")
    .and_then(|v| v.as_array())
    .map(|arr| {
      arr
        .iter()
        .filter_map(|v| v.as_str().map(ToString::to_string))
        .collect()
    })
    .unwrap_or_else(default_imports);

  let mut imported_paths = Vec::new();
  let mut seen = HashSet::new();

  for pattern in patterns {
    let full_pattern = if Path::new(&pattern).is_absolute() {
      pattern
    } else {
      base_dir.join(&pattern).to_string_lossy().into_owned()
    };

    let entries = glob::glob(&full_pattern)
      .map_err(|e| ConfigError::Io(format!("Invalid import glob '{full_pattern}': {e}")))?;

    let mut matched: Vec<PathBuf> = entries.filter_map(Result::ok).collect();
    matched.sort();

    for path in matched {
      if !path.is_file() {
        continue;
      }
      let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
      if !seen.insert(canonical) {
        continue;
      }
      let contents = std::fs::read_to_string(&path)
        .map_err(|e| ConfigError::Io(format!("Failed to read import '{}': {e}", path.display())))?;
      let patch_val: Value = parse_config(&contents)?;
      merge_json(base_val, &patch_val);
      imported_paths.push(path);
    }
  }

  Ok(imported_paths)
}

/// Loads `config_path`, merges all resolved `imports` (including `./config.d/patch-*.json`),
/// and deserializes the resulting effective configuration into `T`.
pub fn load_layered_config<T: DeserializeOwned>(
  config_path: &Path,
) -> Result<(T, Value, Vec<PathBuf>), ConfigError> {
  let contents = std::fs::read_to_string(config_path)
    .map_err(|e| ConfigError::Io(format!("Failed to read '{}': {e}", config_path.display())))?;
  let mut effective: Value = parse_config(&contents)?;
  let base_dir = config_path.parent().unwrap_or_else(|| Path::new("."));
  let imported = resolve_imports(base_dir, &mut effective)?;
  let typed = serde_json::from_value::<T>(effective.clone())
    .map_err(|e| ConfigError::Parse(format!("Effective config deserialization failed: {e}")))?;
  Ok((typed, effective, imported))
}

/// Validates and persists a scoped RFC 7396 Merge Patch to
/// `{data_dir}/config.d/patch-{scope}.json`.
///
/// Merges `patch` into any existing `patch-{scope}.json`, verifies the resulting
/// effective configuration (`base_config_path` + imports + updated patch) passes
/// [`validate_config_value`], and writes the scoped patch file.
pub fn apply_scoped_patch(
  base_config_path: &Path,
  data_dir: &Path,
  scope: &str,
  patch: &Value,
) -> Result<(PathBuf, Value), ConfigError> {
  if scope.is_empty()
    || !scope
      .chars()
      .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
  {
    return Err(ConfigError::Validation(format!(
      "Invalid patch scope '{scope}'; expected [a-zA-Z0-9_-]+"
    )));
  }
  if !patch.is_object() {
    return Err(ConfigError::Validation(
      "Scoped config patch must be a JSON object.".to_string(),
    ));
  }

  let config_dir = data_dir.join("config.d");
  let patch_path = config_dir.join(format!("patch-{scope}.json"));

  let mut scoped_patch = if patch_path.exists() {
    let existing = std::fs::read_to_string(&patch_path)
      .map_err(|e| ConfigError::Io(format!("Failed to read '{}': {e}", patch_path.display())))?;
    parse_config::<Value>(&existing)?
  } else {
    Value::Object(Default::default())
  };

  merge_json(&mut scoped_patch, patch);

  // Validate candidate effective config before persisting.
  let base_contents = std::fs::read_to_string(base_config_path)
    .map_err(|e| ConfigError::Io(format!("Failed to read '{}': {e}", base_config_path.display())))?;
  let mut candidate: Value = parse_config(&base_contents)?;
  let base_dir = base_config_path.parent().unwrap_or_else(|| Path::new("."));
  let _ = resolve_imports(base_dir, &mut candidate)?;
  merge_json(&mut candidate, &scoped_patch);

  let report = validate_config_value(&candidate);
  if !report.valid {
    return Err(ConfigError::Validation(report.errors.join("; ")));
  }

  std::fs::create_dir_all(&config_dir)
    .map_err(|e| ConfigError::Io(format!("Failed to create '{}': {e}", config_dir.display())))?;
  let serialized = serialize_config(&scoped_patch, true)?;
  std::fs::write(&patch_path, serialized.as_bytes())
    .map_err(|e| ConfigError::Io(format!("Failed to write '{}': {e}", patch_path.display())))?;

  Ok((patch_path, candidate))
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

  #[test]
  fn test_layered_imports_and_scoped_patch() {
    let dir = std::env::temp_dir().join(format!("clover_cfg_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("config.d")).unwrap();

    let base_path = dir.join("config.json");
    std::fs::write(
      &base_path,
      r#"{
        "instance_id": "inst-1",
        "repos": {},
        "modman": { "restart_gestures": false },
        "renderer": { "mirror_displays": false }
      }"#,
    )
    .unwrap();

    std::fs::write(
      dir.join("config.d/patch-renderer.json"),
      r#"{ "renderer": { "mirror_displays": true } }"#,
    )
    .unwrap();

    let (loaded, _eff, imported): (Value, Value, Vec<PathBuf>) =
      load_layered_config(&base_path).unwrap();
    assert_eq!(imported.len(), 1);
    assert_eq!(loaded["renderer"]["mirror_displays"], true);

    let (_patch_path, candidate) = apply_scoped_patch(
      &base_path,
      &dir,
      "modman",
      &json!({ "modman": { "restart_gestures": true } }),
    )
    .unwrap();
    assert_eq!(candidate["modman"]["restart_gestures"], true);
    assert_eq!(candidate["renderer"]["mirror_displays"], true);

    let _ = std::fs::remove_dir_all(&dir);
  }
}
