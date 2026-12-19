//! # CarbonSteel Manifest Bindings
//!
//! Re-exports `.clover.json` / `.clover.jsonc` schema, validation, and modification
//! helpers from [`carbon_composition`] in an FFI-friendly surface.

pub use carbon_composition::{
  parse_manifest,
  serialize_manifest,
  validate_manifest,
  validate_manifest_spec,
  ManifestError,
  ManifestIssue,
  ManifestIssueSeverity,
  ManifestSpec,
  ManifestValidationReport,
  RawApplicationSpec,
  RawGesturePackSpec,
  RawModuleSpec,
};
