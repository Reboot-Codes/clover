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
  pub gesture_id: String,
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
}
