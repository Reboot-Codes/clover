//! # Manifest Validation & Modification
//!
//! Provides `.clover.json` / `.clover.jsonc` parsing, structural/semantic validation,
//! and typed mutation helpers.

use std::collections::HashMap;

use serde::{
  Deserialize,
  Serialize,
};
use thiserror::Error;

use crate::models::{
  ManifestSpec,
  OptionalListManifestSpecEntry,
  OptionalSingleManifestSpecEntry,
  RawApplicationSpec,
  RawDirectorySpec,
  RawModuleSpec,
  RequiredSingleManifestEntry,
};

#[cfg(feature = "core")]
use crate::models::{
  RawGesturePackSpec,
  RawGestureSpec,
};

/// Errors produced when parsing or serializing a `.clover.json(c)` manifest.
#[derive(Debug, Error)]
pub enum ManifestError {
  #[error("Failed to parse manifest JSON/JSONC: {0}")]
  Parse(String),
  #[error("Failed to serialize manifest: {0}")]
  Serialize(String),
  #[error("Manifest directory is an unresolved @import directive")]
  UnresolvedDirectoryImport,
  #[error("Manifest section `{0}` is an unresolved @import directive")]
  UnresolvedSectionImport(&'static str),
}

/// Severity level for a validation diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManifestIssueSeverity {
  Error,
  Warning,
}

/// Individual validation diagnostic emitted by [`validate_manifest`] or [`validate_manifest_spec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestIssue {
  pub severity: ManifestIssueSeverity,
  pub path: String,
  pub message: String,
}

/// Validation summary for a `.clover.json(c)` manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestValidationReport {
  pub valid: bool,
  pub issues: Vec<ManifestIssue>,
}

/// Parses a `.clover.json` or `.clover.jsonc` string (comments & trailing commas allowed).
pub fn parse_manifest(input: &str) -> Result<ManifestSpec, ManifestError> {
  serde_json_lenient::from_str::<ManifestSpec>(input)
    .map_err(|e| ManifestError::Parse(e.to_string()))
}

/// Serializes a [`ManifestSpec`] to JSON.
pub fn serialize_manifest(manifest: &ManifestSpec, pretty: bool) -> Result<String, ManifestError> {
  if pretty {
    serde_json::to_string_pretty(manifest).map_err(|e| ManifestError::Serialize(e.to_string()))
  } else {
    serde_json::to_string(manifest).map_err(|e| ManifestError::Serialize(e.to_string()))
  }
}

/// Parses and validates a raw `.clover.json` or `.clover.jsonc` string.
pub fn validate_manifest(input: &str) -> ManifestValidationReport {
  match parse_manifest(input) {
    Ok(spec) => validate_manifest_spec(&spec),
    Err(err) => ManifestValidationReport {
      valid: false,
      issues: vec![ManifestIssue {
        severity: ManifestIssueSeverity::Error,
        path: "$".to_string(),
        message: err.to_string(),
      }],
    },
  }
}

/// Validates an already-parsed [`ManifestSpec`].
pub fn validate_manifest_spec(spec: &ManifestSpec) -> ManifestValidationReport {
  let mut issues = Vec::new();

  if spec.version.trim().is_empty() {
    issues.push(ManifestIssue {
      severity: ManifestIssueSeverity::Error,
      path: "$.version".to_string(),
      message: "Manifest `version` must not be empty.".to_string(),
    });
  }

  if spec.name.as_deref().map(str::trim).unwrap_or("").is_empty() {
    issues.push(ManifestIssue {
      severity: ManifestIssueSeverity::Warning,
      path: "$.name".to_string(),
      message: "Manifest `name` is missing or empty.".to_string(),
    });
  }

  if let OptionalSingleManifestSpecEntry::Some(ref dir) = spec.directory {
    if let OptionalListManifestSpecEntry::Some(ref modules) = dir.modules {
      for (id, entry) in modules {
        if id.trim().is_empty() {
          issues.push(ManifestIssue {
            severity: ManifestIssueSeverity::Error,
            path: "$.directory.modules".to_string(),
            message: "Module ID key must not be empty.".to_string(),
          });
        }
        if let RequiredSingleManifestEntry::Some(m) = entry {
          if m.name.as_deref().map(str::trim).unwrap_or("").is_empty() {
            issues.push(ManifestIssue {
              severity: ManifestIssueSeverity::Warning,
              path: format!("$.directory.modules.{id}.name"),
              message: "Module `name` is missing or empty.".to_string(),
            });
          }
        }
      }
    }

    if let OptionalListManifestSpecEntry::Some(ref apps) = dir.applications {
      for (id, entry) in apps {
        if let RequiredSingleManifestEntry::Some(app) = entry {
          if app.version.trim().is_empty() {
            issues.push(ManifestIssue {
              severity: ManifestIssueSeverity::Error,
              path: format!("$.directory.applications.{id}.version"),
              message: "Application `version` must not be empty.".to_string(),
            });
          }
        }
      }
    }

    #[cfg(feature = "core")]
    if let OptionalListManifestSpecEntry::Some(ref packs) = dir.gesture_packs {
      for (pack_id, pack_entry) in packs {
        if let RequiredSingleManifestEntry::Some(pack) = pack_entry {
          if let OptionalListManifestSpecEntry::Some(ref gestures) = pack.gestures {
            for (g_id, g_entry) in gestures {
              if let RequiredSingleManifestEntry::Some(RawGestureSpec::RawDynamicGestureSpec(dyn_g)) =
                g_entry
              {
                if let OptionalListManifestSpecEntry::Some(ref configs) = dyn_g.configs {
                  for (arch_id, arch_entry) in configs {
                    if let RequiredSingleManifestEntry::Some(arch) = arch_entry {
                      if let OptionalListManifestSpecEntry::Some(ref targets) = arch.targets {
                        for (area_id, area_entry) in targets {
                          if let RequiredSingleManifestEntry::Some(area) = area_entry {
                            if let OptionalSingleManifestSpecEntry::Some(ref anim) = area.animation
                            {
                              if let Some(dur) = anim.duration {
                                if dur <= 0.0 || !dur.is_finite() {
                                  issues.push(ManifestIssue {
                                    severity: ManifestIssueSeverity::Error,
                                    path: format!(
                                      "$.directory.gesture-packs.{pack_id}.gestures.{g_id}.configs.{arch_id}.targets.{area_id}.@animation.duration"
                                    ),
                                    message: "Animation `duration` must be a positive finite number.".to_string(),
                                  });
                                }
                              }
                            }
                          }
                        }
                      }
                    }
                  }
                }
              }
            }
          }
        }
      }
    }
  }

  let has_errors = issues
    .iter()
    .any(|i| i.severity == ManifestIssueSeverity::Error);

  ManifestValidationReport {
    valid: !has_errors,
    issues,
  }
}

fn ensure_directory_mut(spec: &mut ManifestSpec) -> Result<&mut RawDirectorySpec, ManifestError> {
  match spec.directory {
    OptionalSingleManifestSpecEntry::None => {
      spec.directory = OptionalSingleManifestSpecEntry::Some(RawDirectorySpec::default());
    }
    OptionalSingleManifestSpecEntry::ImportString(_) => {
      return Err(ManifestError::UnresolvedDirectoryImport);
    }
    OptionalSingleManifestSpecEntry::Some(_) => {}
  }
  match spec.directory {
    OptionalSingleManifestSpecEntry::Some(ref mut dir) => Ok(dir),
    _ => unreachable!(),
  }
}

impl ManifestSpec {
  /// Inserts or updates a module entry in `directory.modules`.
  pub fn upsert_module(&mut self, id: impl Into<String>, module: RawModuleSpec) -> Result<(), ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.modules {
      OptionalListManifestSpecEntry::None => {
        let mut map = HashMap::new();
        map.insert(id.into(), RequiredSingleManifestEntry::Some(module));
        dir.modules = OptionalListManifestSpecEntry::Some(map);
        Ok(())
      }
      OptionalListManifestSpecEntry::Some(ref mut map) => {
        map.insert(id.into(), RequiredSingleManifestEntry::Some(module));
        Ok(())
      }
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("modules"))
      }
    }
  }

  /// Removes a module entry from `directory.modules`, returning `true` if it existed.
  pub fn remove_module(&mut self, id: &str) -> Result<bool, ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.modules {
      OptionalListManifestSpecEntry::None => Ok(false),
      OptionalListManifestSpecEntry::Some(ref mut map) => Ok(map.remove(id).is_some()),
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("modules"))
      }
    }
  }

  /// Inserts or updates an application entry in `directory.applications`.
  pub fn upsert_application(
    &mut self,
    id: impl Into<String>,
    app: RawApplicationSpec,
  ) -> Result<(), ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.applications {
      OptionalListManifestSpecEntry::None => {
        let mut map = HashMap::new();
        map.insert(id.into(), RequiredSingleManifestEntry::Some(app));
        dir.applications = OptionalListManifestSpecEntry::Some(map);
        Ok(())
      }
      OptionalListManifestSpecEntry::Some(ref mut map) => {
        map.insert(id.into(), RequiredSingleManifestEntry::Some(app));
        Ok(())
      }
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("applications"))
      }
    }
  }

  /// Removes an application entry from `directory.applications`, returning `true` if it existed.
  pub fn remove_application(&mut self, id: &str) -> Result<bool, ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.applications {
      OptionalListManifestSpecEntry::None => Ok(false),
      OptionalListManifestSpecEntry::Some(ref mut map) => Ok(map.remove(id).is_some()),
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("applications"))
      }
    }
  }

  /// Inserts or updates a gesture pack entry in `directory.gesture-packs`.
  #[cfg(feature = "core")]
  pub fn upsert_gesture_pack(
    &mut self,
    id: impl Into<String>,
    pack: RawGesturePackSpec,
  ) -> Result<(), ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.gesture_packs {
      OptionalListManifestSpecEntry::None => {
        let mut map = HashMap::new();
        map.insert(id.into(), RequiredSingleManifestEntry::Some(pack));
        dir.gesture_packs = OptionalListManifestSpecEntry::Some(map);
        Ok(())
      }
      OptionalListManifestSpecEntry::Some(ref mut map) => {
        map.insert(id.into(), RequiredSingleManifestEntry::Some(pack));
        Ok(())
      }
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("gesture-packs"))
      }
    }
  }

  /// Removes a gesture pack entry from `directory.gesture-packs`, returning `true` if it existed.
  #[cfg(feature = "core")]
  pub fn remove_gesture_pack(&mut self, id: &str) -> Result<bool, ManifestError> {
    let dir = ensure_directory_mut(self)?;
    match dir.gesture_packs {
      OptionalListManifestSpecEntry::None => Ok(false),
      OptionalListManifestSpecEntry::Some(ref mut map) => Ok(map.remove(id).is_some()),
      OptionalListManifestSpecEntry::ImportString(_) => {
        Err(ManifestError::UnresolvedSectionImport("gesture-packs"))
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_parse_validate_and_modify_jsonc() {
    let raw = r#"{
      // JSONC comment
      "name": "Test Repo",
      "version": "1.0.0",
      "directory": {
        "modules": {
          "blinkie": { "name": "Blinkie", "location": "core/modules/blinkie" },
        },
      },
    }"#;

    let report = validate_manifest(raw);
    assert!(report.valid, "Expected valid manifest, got {:?}", report.issues);

    let mut spec = parse_manifest(raw).unwrap();
    spec
      .upsert_module(
        "tail",
        RawModuleSpec {
          name: Some("Tail".to_string()),
          location: None,
          internal: OptionalSingleManifestSpecEntry::None,
        },
      )
      .unwrap();
    assert!(spec.remove_module("blinkie").unwrap());

    let serialized = serialize_manifest(&spec, true).unwrap();
    assert!(validate_manifest(&serialized).valid);
  }

  #[test]
  fn test_validate_catches_empty_version() {
    let raw = r#"{ "name": "Broken", "version": "" }"#;
    let report = validate_manifest(raw);
    assert!(!report.valid);
    assert!(report
      .issues
      .iter()
      .any(|i| i.path == "$.version" && i.severity == ManifestIssueSeverity::Error));
  }
}
