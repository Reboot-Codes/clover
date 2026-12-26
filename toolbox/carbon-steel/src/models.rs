//! # CarbonSteel Data Models
//!
//! Plain, FFI-portable data structures representing CloverHub instances,
//! hardware modules, components, gestures, applications, alerts, and logs.
//!
//! These types intentionally avoid leaking `zenoh` or FFI-framework types so
//! any binding layer (`flutter_rust_bridge`, `PyO3`, `UniFFI`, C ABI, etc.)
//! can wrap them directly.

use std::collections::HashMap;

use carbon_fiber::commands::models::components::{
  movement::MovementTarget,
  ComponentTarget,
};
use serde::{
  Deserialize,
  Serialize,
};

/// Discovery metadata returned by a CloverHub host on
/// `com/reboot-codes/clover/hub/{instance_id}/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceStatus {
  pub instance_id: String,
  pub instance_name: Option<String>,
  pub host_id: String,
  pub services: Vec<String>,
  pub version: String,
}

/// Individual host node participating in a CloverHub instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceHostInfo {
  pub host_id: String,
  pub services: Vec<String>,
  pub version: String,
}

/// Logical CloverHub instance aggregated across one or more host nodes sharing an `instance_id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredInstance {
  pub instance_id: String,
  pub instance_name: Option<String>,
  pub hosts: Vec<InstanceHostInfo>,
}

/// Introspection summary for an individual component owned by a module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentSummary {
  pub id: String,
  pub name: String,
  pub location: String,
  pub critical: bool,
  pub internal: bool,
  pub component_kind: String,
  pub details_json: String,
}

/// Summary of a registered hardware or software module in ModMan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleSummary {
  pub id: String,
  pub module_type: String,
  pub module_name: String,
  pub custom_name: Option<String>,
  pub initialized: bool,
  pub registered_by: String,
  pub connection_type: String,
  pub components: Vec<(String, bool)>,
  #[serde(default)]
  pub component_details: Vec<ComponentSummary>,
}

/// Hardware bus port status snapshot returned by `.../modman/ports/all`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PortsSummary {
  #[serde(default)]
  pub uart: HashMap<String, serde_json::Value>,
  #[serde(default)]
  pub can_2: HashMap<String, serde_json::Value>,
}

/// Portable component command target input for controlling hardware components.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ComponentTargetInput {
  IndicatorBinary(bool),
  IndicatorDimmer(u8),
  IndicatorRgb { r: u8, g: u8, b: u8 },
  MovementOneDof(u32),
  MovementTwoDof(u32, u32),
  MovementThreeDof(u32, u32, u32),
  SpeakerTone { freq_hz: u16, volume: u8 },
  SpeakerSilence,
}

impl From<ComponentTargetInput> for ComponentTarget {
  fn from(value: ComponentTargetInput) -> Self {
    match value {
      ComponentTargetInput::IndicatorBinary(on) => ComponentTarget::IndicatorBinary(on),
      ComponentTargetInput::IndicatorDimmer(level) => ComponentTarget::IndicatorDimmer(level),
      ComponentTargetInput::IndicatorRgb { r, g, b } => {
        ComponentTarget::IndicatorRGB(r, g, b)
      }
      ComponentTargetInput::MovementOneDof(a) => {
        ComponentTarget::Movement(MovementTarget::OneDof(a))
      }
      ComponentTargetInput::MovementTwoDof(a, b) => {
        ComponentTarget::Movement(MovementTarget::TwoDof(a, b))
      }
      ComponentTargetInput::MovementThreeDof(a, b, c) => {
        ComponentTarget::Movement(MovementTarget::ThreeDof(a, b, c))
      }
      ComponentTargetInput::SpeakerTone { freq_hz, volume } => {
        ComponentTarget::SpeakerTone {
          frequency_hz: freq_hz,
          volume_percent: volume,
        }
      }
      ComponentTargetInput::SpeakerSilence => ComponentTarget::SpeakerSilence,
    }
  }
}

/// Catalog entry for an authored gesture in Warehouse/ModMan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GestureCatalogItem {
  pub id: String,
  #[serde(default)]
  pub name: String,
  #[serde(default)]
  pub pack_id: String,
  pub duration_ms: f64,
  pub anim_type: String,
  pub curve: String,
  #[serde(default)]
  pub keyframe_count: usize,
  #[serde(default)]
  pub keyframe_fractions: Vec<f64>,
  #[serde(default)]
  pub target_areas: Vec<String>,
}

/// Pixel/codec encoding used for a [`DisplayFrameEvent`] payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameEncoding {
  /// Raw uncompressed 24-bit RGB byte buffer (`width * height * 3` bytes, row-major).
  RawRgb,
  /// Baseline JPEG compressed byte buffer encoded with `turbojpeg`.
  Jpeg,
}

/// Live display frame envelope streamed from SystemUI for remote mirroring/control.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayFrameEvent {
  pub display_id: String,
  pub width: u32,
  pub height: u32,
  pub seq: u64,
  pub encoding: FrameEncoding,
  pub data: Vec<u8>,
}

/// Semantic navigation and interaction actions handled by Clover SystemUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemUiAction {
  Up,
  Down,
  Left,
  Right,
  Primary,
  Secondary,
  Home,
  Back,
  FocusToggle,
}

/// Wire payload sent to `.../renderer/system-ui/input`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemUiInputEvent {
  pub action: SystemUiAction,
  pub pressed: bool,
  #[serde(default)]
  pub auto_focus: bool,
  #[serde(default)]
  pub focus: Option<bool>,
}

/// Live SystemUI focus state change streamed from `.../renderer/system-ui/focus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemUiFocusEvent {
  pub focused: bool,
}

/// Category of dashboard state invalidated by a live Zenoh event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DashboardChangeKind {
  Modules,
  Ports,
  Apps,
  Status,
}

/// Lightweight change notification emitted when a watched Zenoh status/lifecycle key updates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardChangeEvent {
  pub kind: DashboardChangeKind,
  pub key_expr: String,
  pub payload: String,
}

/// Active gesture stacks and states returned by `.../modman/gestures/active`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ActiveGesturesState {
  #[serde(default)]
  pub foreground: Vec<String>,
  #[serde(default)]
  pub background: Vec<String>,
  #[serde(default)]
  pub states: HashMap<String, serde_json::Value>,
}

/// Lifecycle command sent to `.../modman/gestures/update`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GestureUpdateCommand {
  Begin {
    name: String,
    priority: u32,
    repeat: bool,
  },
  Pause {
    name: String,
  },
  Resume {
    name: String,
  },
  End {
    name: String,
  },
}

/// Live gesture status event emitted on `.../modman/gestures/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GestureStatusEvent {
  #[serde(default)]
  pub gesture_id: String,
  #[serde(default)]
  pub status: String,
  #[serde(default)]
  pub foreground: Vec<String>,
  #[serde(default)]
  pub background: Vec<String>,
}

/// Application summary managed by AppDaemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSummary {
  pub id: String,
  pub version: String,
  pub name: String,
  pub initialized: bool,
  #[serde(default)]
  pub running: bool,
  #[serde(default = "default_true")]
  pub load_on_startup: bool,
  #[serde(default)]
  pub requested_permissions: Vec<String>,
  #[serde(default)]
  pub granted_scopes: Vec<String>,
}

fn default_true() -> bool {
  true
}

/// Application entry discovered in a synced Warehouse repository catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoAppCatalogEntry {
  pub id: String,
  pub name: String,
  pub version: String,
  #[serde(default)]
  pub description: Option<String>,
  pub repo_id: String,
  pub manifest_path: String,
  #[serde(default)]
  pub requested_permissions: Vec<String>,
}

/// Compiled permission stack returned by Warehouse (`.../warehouse/config/apps/permissions`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledPermissionStack {
  pub effective_scopes: Vec<String>,
  pub denied_scopes: Vec<String>,
  pub zenoh_key_exprs: Vec<String>,
}

/// Lifecycle command for AppDaemon applications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppCommand {
  Start,
  Stop,
  Restart,
}

/// Structured log record emitted on `com/reboot-codes/clover/hub/{instance_id}/logs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloverLogRecord {
  pub timestamp: String,
  pub level: String,
  pub target: String,
  pub message: String,
  pub file: Option<String>,
  pub line: Option<u32>,
}

/// Component-level alert event emitted on `.../modman/components/by-id/{comp_id}/alerts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentAlertEvent {
  pub key_expr: String,
  pub payload_json: String,
}

/// Subject category for a Warehouse API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthSubjectType {
  Admin,
  Configurator,
  Service,
  Node,
  Application,
}

/// Persisted API key record returned by Warehouse auth endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyRecord {
  pub id: String,
  pub key: String,
  pub subject_type: AuthSubjectType,
  #[serde(default)]
  pub scopes: Vec<String>,
  #[serde(default)]
  pub node_id: Option<String>,
  #[serde(default)]
  pub app_id: Option<String>,
  #[serde(default)]
  pub created_at: String,
  #[serde(default)]
  pub revoked: bool,
}

/// Node role within a multi-node CloverHub instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
  #[default]
  Dominant,
  Submissive,
}

/// Registered host node in a CloverHub instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRecord {
  pub node_id: String,
  #[serde(default)]
  pub name: Option<String>,
  #[serde(default)]
  pub role: NodeRole,
  #[serde(default)]
  pub address: Option<String>,
  #[serde(default)]
  pub api_key_id: Option<String>,
  #[serde(default)]
  pub approved: bool,
}

/// Destructive-action confirmation prompt broadcast by Warehouse to SystemUI Overlay and Configurators.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationRequest {
  pub id: String,
  pub action: String,
  pub target: String,
  pub summary: String,
  #[serde(default)]
  pub requester: Option<String>,
}

/// Approval/denial response for a [`ConfirmationRequest`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationResponse {
  pub id: String,
  pub approved: bool,
  #[serde(default)]
  pub responder: Option<String>,
}

/// Polaris theme color & layout tokens loaded from `core/themes/*.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolarisThemeTokens {
  pub background: [u8; 4],
  pub surface: [u8; 4],
  pub primary: [u8; 4],
  pub text: [u8; 4],
  pub muted_text: [u8; 4],
  pub focus_border: [u8; 4],
  pub danger: [u8; 4],
  pub spacing: f32,
  pub font_size: f32,
}

/// Theme preset returned by Warehouse `.../warehouse/config/themes`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemThemePreset {
  pub id: String,
  pub name: String,
  pub brightness: String,
  pub polaris: PolarisThemeTokens,
}

fn rgba_to_argb(c: [u8; 4]) -> u32 {
  ((c[3] as u32) << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32)
}

/// FRB-friendly theme preset with 32-bit ARGB color integers for Flutter `Color(...)`.
#[derive(Debug, Clone)]
pub struct FrbThemePreset {
  pub id: String,
  pub name: String,
  pub brightness: String,
  pub background_argb: u32,
  pub surface_argb: u32,
  pub primary_argb: u32,
  pub text_argb: u32,
  pub muted_text_argb: u32,
  pub focus_border_argb: u32,
  pub danger_argb: u32,
}

/// Unhandled `open-url` event emitted by AppDaemon when no app handler is registered.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnhandledUrlEvent {
  pub url: String,
  #[serde(default)]
  pub source_app_id: Option<String>,
  pub timestamp: String,
}

impl From<SystemThemePreset> for FrbThemePreset {
  fn from(p: SystemThemePreset) -> Self {
    Self {
      id: p.id,
      name: p.name,
      brightness: p.brightness,
      background_argb: rgba_to_argb(p.polaris.background),
      surface_argb: rgba_to_argb(p.polaris.surface),
      primary_argb: rgba_to_argb(p.polaris.primary),
      text_argb: rgba_to_argb(p.polaris.text),
      muted_text_argb: rgba_to_argb(p.polaris.muted_text),
      focus_border_argb: rgba_to_argb(p.polaris.focus_border),
      danger_argb: rgba_to_argb(p.polaris.danger),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_component_target_input_conversions() {
    let binary: ComponentTarget = ComponentTargetInput::IndicatorBinary(true).into();
    assert!(matches!(binary, ComponentTarget::IndicatorBinary(true)));

    let rgb: ComponentTarget = ComponentTargetInput::IndicatorRgb {
      r: 10,
      g: 20,
      b: 30,
    }
    .into();
    assert!(matches!(rgb, ComponentTarget::IndicatorRGB(10, 20, 30)));

    let tone: ComponentTarget = ComponentTargetInput::SpeakerTone {
      freq_hz: 440,
      volume: 80,
    }
    .into();
    assert!(matches!(
      tone,
      ComponentTarget::SpeakerTone {
        frequency_hz: 440,
        volume_percent: 80
      }
    ));
  }

  #[test]
  fn test_gesture_status_event_deserializes_stack_only_payload() {
    let payload = r#"{"foreground":["blink"],"background":["idle"]}"#;
    let evt: GestureStatusEvent =
      serde_json::from_str(payload).expect("should deserialize stack-only gesture status");
    assert_eq!(evt.foreground, vec!["blink".to_string()]);
    assert_eq!(evt.background, vec!["idle".to_string()]);
  }
}
