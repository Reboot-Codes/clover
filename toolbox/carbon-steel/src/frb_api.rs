//! # Flutter Rust Bridge Adapter (`frb_api`)
//!
//! Thin wrapper around [`crate::CloverClient`] and [`crate::manifests`] for
//! `flutter_rust_bridge` v2 code generation in Spanner.

use std::{
  collections::HashMap,
  sync::{
    Arc,
    OnceLock,
  },
};
use tokio::sync::RwLock;

use crate::{
  client::CloverClient,
  manifests::{
    parse_manifest,
    serialize_manifest,
    validate_manifest,
    ManifestIssueSeverity,
  },
  models::{
    AppCommand,
    AppSummary,
    CloverLogRecord,
    ComponentAlertEvent,
    ComponentTargetInput,
    DashboardChangeEvent,
    DiscoveredInstance,
    DisplayFrameEvent,
    GestureCatalogItem,
    GestureStatusEvent,
    GestureUpdateCommand,
    InstanceStatus,
    ModuleSummary,
    SystemUiAction,
    SystemUiFocusEvent,
    SystemUiInputEvent,
  },
};

/// FRB-serializable port status summary (`uart` and `can_2` maps of port -> JSON status).
#[derive(Debug, Clone)]
pub struct FrbPortsSummary {
  pub uart: HashMap<String, String>,
  pub can_2: HashMap<String, String>,
}

/// FRB-serializable active gesture stacks and JSON-encoded state map.
#[derive(Debug, Clone)]
pub struct FrbActiveGesturesState {
  pub foreground: Vec<String>,
  pub background: Vec<String>,
  pub states_json: HashMap<String, String>,
}

/// FRB-serializable manifest diagnostic issue.
#[derive(Debug, Clone)]
pub struct FrbManifestIssue {
  pub is_error: bool,
  pub path: String,
  pub message: String,
}

/// FRB-serializable manifest validation report.
#[derive(Debug, Clone)]
pub struct FrbManifestValidationReport {
  pub valid: bool,
  pub issues: Vec<FrbManifestIssue>,
}

static ACTIVE_CLIENT: OnceLock<Arc<RwLock<Option<CloverClient>>>> = OnceLock::new();

fn client_slot() -> &'static Arc<RwLock<Option<CloverClient>>> {
  ACTIVE_CLIENT.get_or_init(|| Arc::new(RwLock::new(None)))
}

async fn current_client() -> Result<CloverClient, String> {
  client_slot()
    .read()
    .await
    .clone()
    .ok_or_else(|| "Not connected to any CloverHub instance".to_string())
}

/// Discovers CloverHub instances on the provided Zenoh endpoints (or local scouting if empty).
pub async fn frb_discover_instances(
  endpoints: Vec<String>,
  timeout_ms: u64,
) -> Result<Vec<DiscoveredInstance>, String> {
  CloverClient::discover_instances(endpoints, timeout_ms)
    .await
    .map_err(|e| e.to_string())
}

/// Connects the active CarbonSteel session to `instance_id`.
pub async fn frb_connect(endpoints: Vec<String>, instance_id: String) -> Result<(), String> {
  let client = CloverClient::connect(endpoints, instance_id)
    .await
    .map_err(|e| e.to_string())?;
  let mut guard = client_slot().write().await;
  if let Some(prev) = guard.take() {
    let _ = prev.close().await;
  }
  *guard = Some(client);
  Ok(())
}

/// Disconnects the active CarbonSteel session.
pub async fn frb_disconnect() -> Result<(), String> {
  let mut guard = client_slot().write().await;
  if let Some(prev) = guard.take() {
    prev.close().await.map_err(|e| e.to_string())?;
  }
  Ok(())
}

pub async fn frb_query_instance_status() -> Result<Vec<InstanceStatus>, String> {
  current_client()
    .await?
    .query_instance_status()
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_list_modules() -> Result<Vec<ModuleSummary>, String> {
  current_client()
    .await?
    .list_modules()
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_list_ports() -> Result<FrbPortsSummary, String> {
  let ports = current_client()
    .await?
    .list_ports()
    .await
    .map_err(|e| e.to_string())?;
  Ok(FrbPortsSummary {
    uart: ports
      .uart
      .into_iter()
      .map(|(k, v)| (k, v.to_string()))
      .collect(),
    can_2: ports
      .can_2
      .into_iter()
      .map(|(k, v)| (k, v.to_string()))
      .collect(),
  })
}

pub async fn frb_send_component_target(
  module_id: String,
  component_id: u8,
  target: ComponentTargetInput,
  transition_ms: u16,
) -> Result<(), String> {
  current_client()
    .await?
    .send_component_target(&module_id, component_id, target, transition_ms)
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_estop_all() -> Result<(), String> {
  current_client()
    .await?
    .estop_all()
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_submit_module_pin(module_id: String, pin: String) -> Result<(), String> {
  current_client()
    .await?
    .submit_module_pin(&module_id, &pin)
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_list_gestures() -> Result<Vec<GestureCatalogItem>, String> {
  current_client()
    .await?
    .list_gestures()
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_get_active_gestures() -> Result<FrbActiveGesturesState, String> {
  let active = current_client()
    .await?
    .get_active_gestures()
    .await
    .map_err(|e| e.to_string())?;
  Ok(FrbActiveGesturesState {
    foreground: active.foreground,
    background: active.background,
    states_json: active
      .states
      .into_iter()
      .map(|(k, v)| (k, v.to_string()))
      .collect(),
  })
}

pub async fn frb_send_gesture_update(cmd: GestureUpdateCommand) -> Result<(), String> {
  current_client()
    .await?
    .send_gesture_update(cmd)
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_list_apps() -> Result<Vec<AppSummary>, String> {
  current_client()
    .await?
    .list_apps()
    .await
    .map_err(|e| e.to_string())
}

pub async fn frb_control_app(app_id: String, cmd: AppCommand) -> Result<(), String> {
  current_client()
    .await?
    .control_app(&app_id, cmd)
    .await
    .map_err(|e| e.to_string())
}

/// Validates a `.clover.json` or `.clover.jsonc` manifest string.
pub fn frb_validate_manifest(input: String) -> FrbManifestValidationReport {
  let report = validate_manifest(&input);
  FrbManifestValidationReport {
    valid: report.valid,
    issues: report
      .issues
      .into_iter()
      .map(|i| FrbManifestIssue {
        is_error: i.severity == ManifestIssueSeverity::Error,
        path: i.path,
        message: i.message,
      })
      .collect(),
  }
}

/// Parses and formats a `.clover.json(c)` manifest string.
pub fn frb_format_manifest(input: String, pretty: bool) -> Result<String, String> {
  let spec = parse_manifest(&input).map_err(|e| e.to_string())?;
  serialize_manifest(&spec, pretty).map_err(|e| e.to_string())
}

/// Forwards items from a Tokio broadcast receiver to an FRB `StreamSink`,
/// tolerating `RecvError::Lagged` without terminating the stream.
fn forward_broadcast<T>(
  mut rx: tokio::sync::broadcast::Receiver<T>,
  sink: crate::frb_generated::StreamSink<T>,
) where
  T: Clone + crate::frb_generated::SseEncode + Send + 'static,
  crate::frb_generated::StreamSink<T>: Send + 'static,
{
  tokio::spawn(async move {
    loop {
      match rx.recv().await {
        Ok(item) => {
          if sink.add(item).is_err() {
            break;
          }
        }
        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
      }
    }
  });
}

/// Streams live server logs from the active session into Dart via `StreamSink`.
pub async fn frb_subscribe_logs(
  sink: crate::frb_generated::StreamSink<CloverLogRecord>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_logs()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Streams live component alerts from the active session into Dart via `StreamSink`.
pub async fn frb_subscribe_alerts(
  sink: crate::frb_generated::StreamSink<ComponentAlertEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_alerts()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Publishes a JSON alert payload to a component alert topic (e.g. simulated controls).
pub async fn frb_publish_component_alert(
  component_id: String,
  alert_json: String,
) -> Result<(), String> {
  current_client()
    .await?
    .publish_component_alert(&component_id, &alert_json)
    .await
    .map_err(|e| e.to_string())
}

/// Sends a semantic SystemUI navigation or focus event directly to
/// `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`.
pub async fn frb_send_system_ui_input(
  action: SystemUiAction,
  pressed: bool,
  auto_focus: bool,
  focus: Option<bool>,
) -> Result<(), String> {
  current_client()
    .await?
    .send_system_ui_input(&SystemUiInputEvent {
      action,
      pressed,
      auto_focus,
      focus,
    })
    .await
    .map_err(|e| e.to_string())
}

/// Streams live SystemUI focus state changes into Dart via `StreamSink`.
pub async fn frb_subscribe_system_ui_focus(
  sink: crate::frb_generated::StreamSink<SystemUiFocusEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_system_ui_focus()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Streams dashboard change notifications from watched Zenoh lifecycle topics into Dart.
pub async fn frb_subscribe_dashboard_updates(
  sink: crate::frb_generated::StreamSink<DashboardChangeEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_dashboard_updates()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Streams live display frames for `display_id` into Dart via `StreamSink`.
pub async fn frb_subscribe_display_frame(
  display_id: String,
  sink: crate::frb_generated::StreamSink<DisplayFrameEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_display_frame(&display_id)
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Streams live gesture status transitions from the active session into Dart via `StreamSink`.
pub async fn frb_subscribe_gesture_status(
  sink: crate::frb_generated::StreamSink<GestureStatusEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_gesture_status()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}
