//! # CarbonSteel
//!
//! Cross-platform Zenoh client & `.clover.json(c)` manifest toolkit for CloverHub instances.
//!
//! ## Architecture
//! - [`models`]: Plain, FFI-portable data types (`InstanceStatus`, `ModuleSummary`, `GestureCatalogItem`, etc.).
//! - [`client`]: [`CloverClient`] managing Zenoh discovery, multi-host `instance_id` aggregation,
//!   module/component control, gesture playback, app control, and reactive streams.
//! - [`manifests`]: `.clover.json(c)` manifest parsing, validation, and modification backed by [`carbon_composition`].
//! - `frb_api` (behind `--features frb`): Thin `flutter_rust_bridge` v2 adapter layer for Spanner.
//!   All core types and methods in [`client`], [`models`], and [`manifests`] remain independent of `flutter_rust_bridge`
//!   so other FFI crates (PyO3, UniFFI, C ABI, CLI/TUI) can bind to them directly.

#[cfg(feature = "frb")]
mod frb_generated;

pub mod client;
pub mod connections;
#[cfg(feature = "frb")]
pub mod frb_api;
pub mod manifests;
pub mod models;
pub mod repos;

pub use client::{
  CarbonSteelError,
  CloverClient,
};
pub use manifests::*;
pub use models::*;
