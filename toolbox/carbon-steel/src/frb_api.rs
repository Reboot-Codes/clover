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
    ApiKeyRecord,
    AppCommand,
    AppSummary,
    AuthSubjectType,
    CloverLogRecord,
    CompiledPermissionStack,
    ComponentAlertEvent,
    ComponentTargetInput,
    ConfirmationRequest,
    ConfirmationResponse,
    DashboardChangeEvent,
    DiscoveredInstance,
    DisplayFrameEvent,
    FrbThemePreset,
    GestureCatalogItem,
    GestureStatusEvent,
    GestureUpdateCommand,
    InstanceStatus,
    ModuleSummary,
    NodeRecord,
    RepoAppCatalogEntry,
    SystemUiAction,
    SystemUiFocusEvent,
    SystemUiInputEvent,
    UnhandledUrlEvent,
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

/// FRB-serializable repository configuration entry.
#[derive(Debug, Clone)]
pub struct FrbRepoEntry {
  pub id: String,
  pub name: Option<String>,
  pub src: String,
  pub branch: String,
}

/// Connects the active CarbonSteel session to `instance_id`.
pub async fn frb_connect(endpoints: Vec<String>, instance_id: String) -> Result<(), String> {
  frb_connect_with_auth(endpoints, instance_id, None, None).await
}

/// Connects the active CarbonSteel session to `instance_id` using optional
/// Zenoh `auth_usrpwd` credentials (`auth_id`, `api_key`).
pub async fn frb_connect_with_auth(
  endpoints: Vec<String>,
  instance_id: String,
  auth_id: Option<String>,
  api_key: Option<String>,
) -> Result<(), String> {
  let client = CloverClient::connect_with_auth(endpoints, instance_id, auth_id, api_key)
    .await
    .map_err(|e| e.to_string())?;
  let prev = {
    let mut guard = client_slot().write().await;
    guard.replace(client)
  };
  if let Some(prev) = prev {
    tokio::spawn(async move {
      let _ = prev.close().await;
    });
  }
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

/// Pairs this Spanner client with the active CloverHub instance using `primary_api_key`.
pub async fn frb_pair_with_instance(
  primary_api_key: String,
  id: Option<String>,
  scopes: Vec<String>,
) -> Result<ApiKeyRecord, String> {
  current_client()
    .await?
    .pair_with_instance(
      &primary_api_key,
      AuthSubjectType::Configurator,
      id.as_deref(),
      scopes,
    )
    .await
    .map_err(|e| e.to_string())
}

/// Lists configured repositories from Warehouse.
pub async fn frb_list_repos() -> Result<Vec<FrbRepoEntry>, String> {
  let repos = current_client()
    .await?
    .list_repos(None)
    .await
    .map_err(|e| e.to_string())?;
  Ok(
    repos
      .into_iter()
      .map(|(id, spec)| FrbRepoEntry {
        id,
        name: spec.name,
        src: spec.src,
        branch: spec.branch,
      })
      .collect(),
  )
}

/// Adds or updates a repository in Warehouse (`./config.d/patch-repos.json`).
pub async fn frb_upsert_repo(
  id: String,
  name: Option<String>,
  src: String,
  branch: String,
) -> Result<(), String> {
  let spec = carbon_composition::config::RepoSpec {
    name,
    src,
    branch,
  };
  current_client()
    .await?
    .upsert_repo(&id, spec, None)
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Removes a repository from Warehouse (triggers dual confirmation).
pub async fn frb_remove_repo(id: String) -> Result<(), String> {
  current_client()
    .await?
    .remove_repo(&id, None)
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Lists registered host nodes from Warehouse.
pub async fn frb_list_nodes() -> Result<Vec<NodeRecord>, String> {
  let nodes = current_client()
    .await?
    .list_nodes(None)
    .await
    .map_err(|e| e.to_string())?;
  Ok(nodes.into_values().collect())
}

/// Removes a host node from Warehouse (triggers dual confirmation).
pub async fn frb_remove_node(node_id: String) -> Result<(), String> {
  current_client()
    .await?
    .remove_node(&node_id, None)
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Issues a scoped API key via Warehouse.
pub async fn frb_issue_api_key(
  subject_type: AuthSubjectType,
  scopes: Vec<String>,
  id: Option<String>,
  node_id: Option<String>,
  app_id: Option<String>,
) -> Result<ApiKeyRecord, String> {
  current_client()
    .await?
    .issue_api_key(
      subject_type,
      scopes,
      id.as_deref(),
      node_id.as_deref(),
      app_id.as_deref(),
      None,
    )
    .await
    .map_err(|e| e.to_string())
}

/// Revokes a previously issued API key via Warehouse.
pub async fn frb_revoke_api_key(id: String) -> Result<bool, String> {
  current_client()
    .await?
    .revoke_api_key(&id, None)
    .await
    .map_err(|e| e.to_string())
}

/// Streams destructive-action confirmation requests from Warehouse into Dart.
pub async fn frb_subscribe_confirmation_requests(
  sink: crate::frb_generated::StreamSink<ConfirmationRequest>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_confirmation_requests()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}

/// Responds to a pending Warehouse confirmation request.
pub async fn frb_respond_to_confirmation(
  id: String,
  approved: bool,
  responder: Option<String>,
) -> Result<bool, String> {
  current_client()
    .await?
    .respond_to_confirmation(ConfirmationResponse {
      id,
      approved,
      responder,
    })
    .await
    .map_err(|e| e.to_string())
}

/// Requests a service restart on `{instance_id}/{service}/restart`.
pub async fn frb_restart_service(service: String) -> Result<(), String> {
  current_client()
    .await?
    .restart_service(&service)
    .await
    .map_err(|e| e.to_string())
}

/// FFI-friendly SensorFusion response configuration entry.
#[derive(Debug, Clone)]
pub struct FrbSensorFusionResponse {
  pub id: String,
  pub json_value: String,
}

/// Lists known applications indexed from synced Warehouse repositories.
pub async fn frb_list_app_catalog() -> Result<Vec<RepoAppCatalogEntry>, String> {
  let client = current_client().await?;
  client
    .list_app_catalog(client.api_key())
    .await
    .map_err(|e| e.to_string())
}

/// Installs an application from the Warehouse repo catalog into `patch-apps.json`.
pub async fn frb_install_app(
  app_id: String,
  repo_id: Option<String>,
  load_on_startup: bool,
) -> Result<RepoAppCatalogEntry, String> {
  let client = current_client().await?;
  client
    .install_app(&app_id, repo_id.as_deref(), load_on_startup, client.api_key())
    .await
    .map_err(|e| e.to_string())
}

/// Compiles and updates an application's permission stack and `load_on_startup` setting.
pub async fn frb_set_app_permissions(
  app_id: String,
  granted_scopes: Option<Vec<String>>,
  denied_scopes: Vec<String>,
  load_on_startup: Option<bool>,
) -> Result<CompiledPermissionStack, String> {
  let client = current_client().await?;
  client
    .set_app_permissions(
      &app_id,
      granted_scopes,
      denied_scopes,
      load_on_startup,
      client.api_key(),
    )
    .await
    .map_err(|e| e.to_string())
}

/// Registers or updates a host node in Warehouse (`patch-nodes.json`).
pub async fn frb_upsert_node(node: NodeRecord) -> Result<Vec<NodeRecord>, String> {
  let client = current_client().await?;
  let map = client
    .upsert_node(node, client.api_key())
    .await
    .map_err(|e| e.to_string())?;
  let mut list: Vec<NodeRecord> = map.into_values().collect();
  list.sort_by(|a, b| a.node_id.cmp(&b.node_id));
  Ok(list)
}

/// Requests a CloverHub host/service restart for `node_id` (e.g. `@master`).
pub async fn frb_restart_node(node_id: String) -> Result<bool, String> {
  let client = current_client().await?;
  client
    .restart_node(&node_id, client.api_key())
    .await
    .map_err(|e| e.to_string())
}

/// Sets a custom pretty name on an adopted module in Warehouse (`patch-modules.json`).
pub async fn frb_rename_module(module_id: String, custom_name: String) -> Result<(), String> {
  let client = current_client().await?;
  client
    .rename_module(&module_id, &custom_name, client.api_key())
    .await
    .map_err(|e| e.to_string())
}

/// Removes an adopted module from Warehouse (`patch-modules.json`).
pub async fn frb_remove_module(module_id: String) -> Result<(), String> {
  let client = current_client().await?;
  client
    .remove_module(&module_id, client.api_key())
    .await
    .map_err(|e| e.to_string())
}

/// Lists SensorFusion response entries from Warehouse (`patch-sensor_fusion.json`).
pub async fn frb_list_sensor_fusion_responses() -> Result<Vec<FrbSensorFusionResponse>, String> {
  let client = current_client().await?;
  let map = client
    .list_sensor_fusion_responses(client.api_key())
    .await
    .map_err(|e| e.to_string())?;
  let mut list: Vec<FrbSensorFusionResponse> = map
    .into_iter()
    .map(|(id, val)| FrbSensorFusionResponse {
      id,
      json_value: serde_json::to_string_pretty(&val).unwrap_or_default(),
    })
    .collect();
  list.sort_by(|a, b| a.id.cmp(&b.id));
  Ok(list)
}

/// Upserts a SensorFusion response entry in Warehouse (`patch-sensor_fusion.json`).
pub async fn frb_upsert_sensor_fusion_response(
  id: String,
  json_value: String,
) -> Result<(), String> {
  let client = current_client().await?;
  let val: serde_json::Value =
    serde_json::from_str(&json_value).map_err(|e| format!("Invalid JSON: {e}"))?;
  client
    .upsert_sensor_fusion_response(&id, val, client.api_key())
    .await
    .map_err(|e| e.to_string())?;
  Ok(())
}

/// Removes a SensorFusion response entry from Warehouse (`patch-sensor_fusion.json`).
pub async fn frb_remove_sensor_fusion_response(id: String) -> Result<(), String> {
  let client = current_client().await?;
  client
    .remove_sensor_fusion_response(&id, client.api_key())
    .await
    .map_err(|e| e.to_string())?;
  Ok(())
}

/// Lists SystemUI & Spanner theme presets from Warehouse (`core/themes/`).
pub async fn frb_list_themes() -> Result<Vec<FrbThemePreset>, String> {
  let list = current_client()
    .await?
    .list_themes()
    .await
    .map_err(|e| e.to_string())?;
  Ok(list.into_iter().map(FrbThemePreset::from).collect())
}

/// Streams unhandled `open-url` events from AppDaemon into Dart via `StreamSink`.
pub async fn frb_subscribe_unhandled_urls(
  sink: crate::frb_generated::StreamSink<UnhandledUrlEvent>,
) -> Result<(), String> {
  let rx = current_client()
    .await?
    .subscribe_unhandled_urls()
    .await
    .map_err(|e| e.to_string())?;
  forward_broadcast(rx, sink);
  Ok(())
}
