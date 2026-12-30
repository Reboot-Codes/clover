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
  /// Human-readable display name for this repository or manifest.
  pub name: Option<String>,
  /// Semantic version of the manifest schema/package (e.g. `"1.0.0"`).
  pub version: String,
  /// Reverse-FQDN base prefix expanded wherever `@base` is used (e.g. `"com.reboot-codes.clover.CORE"`).
  pub base: Option<String>,
  /// Directory of modules, applications, and gesture packs exposed by this repository.
  #[serde(default)]
  pub directory: OptionalSingleManifestSpecEntry<RawDirectorySpec>,
}

/// Directory section listing modules, applications, and gesture packs in a repository manifest.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawDirectorySpec {
  /// Map of module IDs to module specifications (or `@import` directive).
  #[serde(default)]
  pub modules: OptionalListManifestSpecEntry<RawModuleSpec>,
  /// Map of application IDs to application specifications (or `@import` directive).
  #[serde(default)]
  pub applications: OptionalListManifestSpecEntry<RawApplicationSpec>,
  /// Map of gesture pack IDs to gesture pack specifications (or `@import` directive).
  #[cfg(feature = "core")]
  #[serde(rename = "gesture-packs", default)]
  pub gesture_packs: OptionalListManifestSpecEntry<RawGesturePackSpec>,
  /// Map of body archetype IDs (e.g. `@base.humanoid`) to area hierarchy specifications (or `@import` directive).
  #[cfg(feature = "core")]
  #[serde(default)]
  pub archetypes: OptionalListManifestSpecEntry<RawArchetypeSpec>,
}

/// Body archetype and area hierarchy specification (e.g. `humanoid`, `quadruped`, wireless props).
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawArchetypeSpec {
  /// Human-readable display name for this body archetype.
  pub name: Option<String>,
  /// Optional parent archetype ID (e.g. `@core.humanoid`) to inherit and extend areas from.
  #[serde(default)]
  pub extends: Option<String>,
  /// Nested tree of valid body area identifiers (e.g. `{ "torso": { "head": {} } }`).
  #[serde(default)]
  pub areas: Option<serde_json::Value>,
}

/// Hardware or software module entry in a manifest directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawModuleSpec {
  /// Human-readable display name for this module.
  pub name: Option<String>,
  /// Body location RFQDN/area path (e.g. `"torso.head.face.eyes"`).
  #[serde(default)]
  pub location: Option<String>,
  /// Whether this module is internal to the user (used for privacy/HUD rules).
  #[serde(default)]
  pub internal: OptionalSingleManifestSpecEntry<bool>,
}

/// Containerized or native application entry in a manifest directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawApplicationSpec {
  /// Human-readable application name shown in Spanner and AppD.
  pub name: String,
  /// Semantic version of the application (e.g. `"1.0.0"`).
  pub version: String,
  /// Map of intent/URL handler keys to target handlers or permissions.
  #[serde(default)]
  pub intents: OptionalStringListManifestSpecEntry,
  /// Map of container names to container build/interface specifications.
  #[serde(default)]
  pub containers: OptionalListManifestSpecEntry<RawContainerSpec>,
}

/// Container specification inside an application entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawContainerSpec {
  /// Whether this container exposes a user-facing UI/SystemUI interface.
  #[serde(default)]
  pub interface: OptionalSingleManifestSpecEntry<bool>,
  /// Container image or git build configuration.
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
  /// Human-readable name for this gesture pack.
  pub name: Option<String>,
  /// Short description of this gesture pack shown in Spanner.
  #[serde(default)]
  pub description: Option<String>,
  /// Map of gesture IDs (e.g. `@base.neutral`) to gesture definitions or `@import` directives.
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
  /// URL pointing to the static gesture asset.
  #[serde(rename = "static-url")]
  pub static_url: String,
}

/// Dynamic keyframe-driven gesture specification.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawDynamicGestureSpec {
  /// Human-readable gesture name shown in Spanner and SystemUI.
  pub name: Option<String>,
  /// Optional parent gesture ID (e.g. `@core.neutral` or `@base.idle`) to inherit and override `configs` from.
  #[serde(default)]
  pub extends: Option<String>,
  /// Per-archetype target configurations (e.g. `"*"` or `"com.reboot-codes.clover.CORE.humanoid"`).
  #[serde(default)]
  pub configs: OptionalListManifestSpecEntry<RawArchetypeTargetSpec>,
}

/// Body archetype target mapping inside a dynamic gesture.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawArchetypeTargetSpec {
  /// Map of body area glob patterns (e.g. `"torso.head.face.eyes.*"`, `"torso.**"`) to animations.
  #[serde(default)]
  pub targets: OptionalListManifestSpecEntry<RawAreaTargetSpec>,
}

/// Component-type filter for an area target (`types`: e.g. `["neopixels", "rgb"]`).
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawAreaFilterSpec {
  /// Component type/subtype tags allowed to receive this area's animation.
  #[serde(default)]
  pub types: Vec<String>,
}

/// Body area animation target inside an archetype configuration.
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawAreaTargetSpec {
  /// Keyframe or static animation specification for components matching this area target.
  #[serde(rename = "@animation", default)]
  pub animation: OptionalSingleManifestSpecEntry<RawAnimationSpec>,
  /// Optional component-type filter restricting which components in this area receive the animation.
  #[serde(rename = "@filter", default)]
  pub filter: OptionalSingleManifestSpecEntry<RawAreaFilterSpec>,
}

/// Keyframe animation parameters (`type`, `curve`, `duration`, `keyframes`).
#[cfg(feature = "core")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawAnimationSpec {
  /// Playback mode: `"once"`, `"loop"`, `"bounce"`, or `"static"`.
  #[serde(rename = "type", default)]
  pub anim_type: Option<String>,
  /// Easing curve: `"linear"`, `"ease_in"`, `"ease_out"`, or `"ease_in_out"`.
  #[serde(default)]
  pub curve: Option<String>,
  /// Total duration of one animation cycle in milliseconds.
  #[serde(default)]
  pub duration: Option<f64>,
  /// Array of keyframe objects (`r`, `g`, `b`, `brightness`, `fill_mode`, `x`..`w`) or static gamut config.
  #[serde(default)]
  pub keyframes: Option<serde_json::Value>,
}
