//! # CarbonComposition
//!
//! Shared `.clover.json` / `.clover.jsonc` manifest and `config.json` schema,
//! validation, migration, and modification library.
//!
//! Used by both `clover-hub` (Warehouse repository compilation and configuration)
//! and `carbon-steel` / `spanner` (manifest & config authoring, validation, and editing).

pub mod config;
pub mod models;
pub mod validation;

pub use config::*;
pub use models::*;
pub use validation::*;
