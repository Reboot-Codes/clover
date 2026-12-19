//! # CarbonComposition Manifest Schema Types
//!
//! Raw `.clover.json` / `.clover.jsonc` manifest entry types and wrappers.

use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;

/// A required single manifest entry that may either be an inline value `T` or an `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequiredSingleManifestEntry<T> {
  Some(T),
  ImportString(String),
}

/// An optional single manifest entry that may be an inline value `T`, an `@import` directive string, or absent.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalSingleManifestSpecEntry<T> {
  Some(T),
  ImportString(String),
  #[default]
  None,
}

/// Optional string-keyed map of `T`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalStrTHashMap<T> {
  Some(HashMap<String, T>),
  #[default]
  None,
}

/// Required string-keyed map of [`RequiredSingleManifestEntry<T>`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequiredStrTHashMap<T>(pub HashMap<String, RequiredSingleManifestEntry<T>>);

/// Optional boolean field.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalBoolean {
  Some(bool),
  #[default]
  None,
}

/// Required boolean field that may also be an `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequiredBoolean {
  Some(bool),
  ImportString(String),
}

/// Optional map of manifest entries, or an `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalListManifestSpecEntry<T> {
  Some(HashMap<String, RequiredSingleManifestEntry<T>>),
  ImportString(String),
  #[default]
  None,
}

/// Required map of manifest entries, or an `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequiredListManifestSpecEntry<T> {
  Some(HashMap<String, RequiredSingleManifestEntry<T>>),
  ImportString(String),
}

/// Generic manifest entry wrapper covering single and list variants.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ManifestEntry<T> {
  RequiredSingleManifestEntry(RequiredSingleManifestEntry<T>),
  OptionalSingleManifestEntry(OptionalSingleManifestSpecEntry<T>),
  RequiredListManifestEntry(RequiredListManifestSpecEntry<T>),
  OptionalListManifestEntry(OptionalListManifestSpecEntry<T>),
}

/// Optional string-to-string map.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalStrStrHashMap {
  Some(HashMap<String, String>),
  #[default]
  None,
}

/// Optional string-to-string map or `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalStringListManifestSpecEntry {
  Some(HashMap<String, String>),
  ImportString(String),
  #[default]
  None,
}

/// Optional string field.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum OptionalString {
  Some(String),
  #[default]
  None,
}

/// Optional compiled value that may also be an unresolved `@import` directive string.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum Optional<T> {
  Some(T),
  ImportString(String),
  #[default]
  None,
}

/// Required string newtype used in compiled manifest structs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct RequiredString(pub String);

// ---------- ***RAW*** Manifest Entry Types ----------

/// Root `.clover.json` / `.clover.jsonc` manifest specification.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ManifestSpec {
  pub name: Option<String>,
  pub version: String,
  pub base: Option<String>,
  #[serde(default)]
  pub directory: OptionalSingleManifestSpecEntry<RawDirectorySpec>,
}

/// Directory section listing modules, applications, and gesture packs in a repository manifest.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawDirectorySpec {
  #[serde(default)]
  pub modules: OptionalListManifestSpecEntry<RawModuleSpec>,
  #[serde(default)]
  pub applications: OptionalListManifestSpecEntry<RawApplicationSpec>,
  #[cfg(feature = "core")]
  #[serde(rename = "gesture-packs", default)]
  pub gesture_packs: OptionalListManifestSpecEntry<RawGesturePackSpec>,
}

/// Hardware or software module entry in a manifest directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawModuleSpec {
  pub name: Option<String>,
  #[serde(default)]
  pub location: Option<String>,
  #[serde(default)]
  pub internal: OptionalSingleManifestSpecEntry<bool>,
}

/// Containerized or native application entry in a manifest directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawApplicationSpec {
  pub name: String,
  pub version: String,
  #[serde(default)]
  pub intents: OptionalStringListManifestSpecEntry,
  #[serde(default)]
  pub containers: OptionalListManifestSpecEntry<RawContainerSpec>,
}

/// Container specification inside an application entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawContainerSpec {
  #[serde(default)]
  pub interface: OptionalSingleManifestSpecEntry<bool>,
  #[serde(default)]
  pub build: OptionalSingleManifestSpecEntry<RawBuildConfig>,
}

/// Container build source configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawBuildConfig {
  /// URL to either container repo, or source git repo.
  pub url: String,
  /// Optional repository credentials.
  #[serde(default)]
  pub creds: OptionalSingleManifestSpecEntry<RawRepoCreds>,
}

/// Repository authentication credentials.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawRepoCreds {
  /// Optional username if the login scheme requires it.
  pub username: Option<String>,
  /// Either API key or password.
  pub key: String,
}

/// Collection of authored gestures targeting body archetypes and areas.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawGesturePackSpec {
  pub name: Option<String>,
  #[serde(default)]
  pub description: Option<String>,
  #[serde(default)]
  pub gestures: OptionalListManifestSpecEntry<RawGestureSpec>,
}

/// Gesture entry (either static URL reference or dynamic keyframe animation).
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RawGestureSpec {
  RawStaticGestureSpec(RawStaticGestureSpec),
  RawDynamicGestureSpec(RawDynamicGestureSpec),
}

/// Static gesture referencing an external asset URL.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawStaticGestureSpec {
  #[serde(rename = "static-url")]
  pub static_url: String,
}

/// Dynamic keyframe-driven gesture specification.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawDynamicGestureSpec {
  pub name: Option<String>,
  #[serde(default)]
  pub configs: OptionalListManifestSpecEntry<RawArchetypeTargetSpec>,
}

/// Body archetype target mapping inside a dynamic gesture.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawArchetypeTargetSpec {
  #[serde(default)]
  pub targets: OptionalListManifestSpecEntry<RawAreaTargetSpec>,
}

/// Body area animation target inside an archetype configuration.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawAreaTargetSpec {
  #[serde(rename = "@animation", default)]
  pub animation: OptionalSingleManifestSpecEntry<RawAnimationSpec>,
}

/// Keyframe animation parameters (`type`, `curve`, `duration`, `keyframes`).
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawAnimationSpec {
  #[serde(rename = "type", default)]
  pub anim_type: Option<String>,
  #[serde(default)]
  pub curve: Option<String>,
  #[serde(default)]
  pub duration: Option<f64>,
  #[serde(default)]
  pub keyframes: Option<serde_json::Value>,
}
