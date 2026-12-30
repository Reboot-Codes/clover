//! # CarbonSteel Zenoh Client
//!
//! Async Zenoh client for discovering, connecting to, and controlling a
//! CloverHub instance (including multi-host instances sharing an `instance_id`).
//!
//! ## Zenoh Endpoints Consumed
//!
//! | Key Expression | Operation | Purpose |
//! | :--- | :--- | :--- |
//! | `com/reboot-codes/clover/hub/*/status` | Query | Discover active CloverHub instances & hosts |
//! | `com/reboot-codes/clover/hub/{instance_id}/status` | Query | Query hosts for a specific instance |
//! | `.../{instance_id}/modman/modules/all` | Query | Aggregate modules across hosts |
//! | `.../{instance_id}/modman/ports/all` | Query | Aggregate bus port statuses |
//! | `.../{instance_id}/modman/modules/by-id/{id}/send` | Query | Dispatch Postcard `BusMessage` command |
//! | `.../{instance_id}/modman/modules/by-id/{id}/pin` | Put | Submit pairing PIN for adoption |
//! | `.../{instance_id}/modman/gestures/all` | Query | Fetch authored gesture catalog |
//! | `.../{instance_id}/modman/gestures/active` | Query | Fetch active priority stacks |
//! | `.../{instance_id}/modman/gestures/update` | Query | Command gesture playback (`Begin`/`Pause`/`Resume`/`End`) |
//! | `.../{instance_id}/modman/gestures/status` | Subscribe | Stream gesture lifecycle events |
//! | `.../{instance_id}/modman/components/by-id/*/alerts` | Subscribe | Stream component alerts |
//! | `.../{instance_id}/logs` | Subscribe | Stream structured server logs |

use std::{
  collections::HashMap,
  sync::Arc,
  time::Duration,
};

use carbon_fiber::{
  commands::models::components::GestureTargetCommand,
  comms::models::{
    BusMessage,
    RawContentMessage,
  },
  module::comms::CommsToModule,
};
use thiserror::Error;
use tokio::sync::broadcast;
use tracing::warn;
use zenoh::query::QueryTarget;

use crate::models::{
  ActiveGesturesState,
  AppCommand,
  AppSummary,
  CloverLogRecord,
  ComponentAlertEvent,
  ComponentTargetInput,
  DashboardChangeEvent,
  DashboardChangeKind,
  DiscoveredInstance,
  DisplayFrameEvent,
  FrameEncoding,
  GestureCatalogItem,
  GestureStatusEvent,
  GestureUpdateCommand,
  InstanceHostInfo,
  InstanceStatus,
  ModuleSummary,
  PortsSummary,
  SystemUiFocusEvent,
  SystemUiInputEvent,
};

/// Errors returned by [`CloverClient`] operations.
#[derive(Debug, Error)]
pub enum CarbonSteelError {
  #[error("Zenoh configuration error: {0}")]
  Config(String),
  #[error("Zenoh connection/query error: {0}")]
  Zenoh(String),
  #[error("Serialization error: {0}")]
  Serialization(String),
  #[error("Invalid response from CloverHub: {0}")]
  InvalidResponse(String),
}

fn build_zenoh_config(
  endpoints: &[String],
  auth: Option<(&str, &str)>,
) -> Result<zenoh::Config, CarbonSteelError> {
  let mut config = zenoh::Config::default();
  if !endpoints.is_empty() {
    let json_endpoints = serde_json::to_string(endpoints)
      .map_err(|e| CarbonSteelError::Config(e.to_string()))?;
    config
      .insert_json5("connect/endpoints", &json_endpoints)
      .map_err(|e| CarbonSteelError::Config(e.to_string()))?;
    config
      .insert_json5("mode", "\"client\"")
      .map_err(|e| CarbonSteelError::Config(e.to_string()))?;
  }
  if let Some((user, password)) = auth {
    let user_json =
      serde_json::to_string(user).map_err(|e| CarbonSteelError::Config(e.to_string()))?;
    let pass_json =
      serde_json::to_string(password).map_err(|e| CarbonSteelError::Config(e.to_string()))?;
    config
      .insert_json5("transport/auth/usrpwd/user", &user_json)
      .map_err(|e| CarbonSteelError::Config(e.to_string()))?;
    config
      .insert_json5("transport/auth/usrpwd/password", &pass_json)
      .map_err(|e| CarbonSteelError::Config(e.to_string()))?;
  }
  Ok(config)
}

/// Async client connected to a logical CloverHub instance (`instance_id`).
#[derive(Clone)]
pub struct CloverClient {
  session: Arc<zenoh::Session>,
  instance_id: String,
  auth_id: Option<String>,
  api_key: Option<String>,
  timeout: Duration,
}

impl CloverClient {
  /// Connects to a CloverHub instance over Zenoh.
  ///
  /// Pass empty `endpoints` to use Zenoh peer scouting on the local network,
  /// or explicit endpoints like `["tcp/192.168.1.50:6699"]`.
  pub async fn connect(
    endpoints: Vec<String>,
    instance_id: impl Into<String>,
  ) -> Result<Self, CarbonSteelError> {
    Self::connect_with_auth(endpoints, instance_id, None, None).await
  }

  /// Connects to a CloverHub instance over Zenoh using optional `auth_usrpwd`
  /// credentials (`auth_id`, `api_key`) for Zenoh ACLs and Warehouse permission checks.
  pub async fn connect_with_auth(
    endpoints: Vec<String>,
    instance_id: impl Into<String>,
    auth_id: Option<String>,
    api_key: Option<String>,
  ) -> Result<Self, CarbonSteelError> {
    let auth_tuple = match (&auth_id, &api_key) {
      (Some(u), Some(p)) if !u.trim().is_empty() && !p.trim().is_empty() => {
        Some((u.as_str(), p.as_str()))
      }
      _ => None,
    };
    let config = build_zenoh_config(&endpoints, auth_tuple)?;
    let session = match zenoh::open(config).await {
      Ok(s) => s,
      Err(e) if auth_tuple.is_some() => {
        tracing::warn!(
          "Zenoh open with auth_usrpwd failed ({e}); retrying without transport auth while keeping Warehouse API key"
        );
        let fallback_cfg = build_zenoh_config(&endpoints, None)?;
        zenoh::open(fallback_cfg)
          .await
          .map_err(|err| CarbonSteelError::Zenoh(err.to_string()))?
      }
      Err(e) => return Err(CarbonSteelError::Zenoh(e.to_string())),
    };

    Ok(Self {
      session: Arc::new(session),
      instance_id: instance_id.into(),
      auth_id,
      api_key,
      timeout: Duration::from_millis(1500),
    })
  }

  /// Returns the target `instance_id` for this client.
  pub fn instance_id(&self) -> &str {
    &self.instance_id
  }

  /// Returns the configured API key (if any).
  pub fn api_key(&self) -> Option<&str> {
    self.api_key.as_deref()
  }

  /// Returns the configured auth subject ID (if any).
  pub fn auth_id(&self) -> Option<&str> {
    self.auth_id.as_deref()
  }

  /// Discovers all reachable CloverHub instances on `endpoints` (or via scouting if empty),
  /// grouping multiple host nodes that share the same `instance_id`.
  pub async fn discover_instances(
    endpoints: Vec<String>,
    timeout_ms: u64,
  ) -> Result<Vec<DiscoveredInstance>, CarbonSteelError> {
    let config = build_zenoh_config(&endpoints, None)?;
    let session = zenoh::open(config)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let replies = session
      .get("com/reboot-codes/clover/hub/*/status")
      .target(QueryTarget::All)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let mut grouped: HashMap<String, DiscoveredInstance> = HashMap::new();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms.max(200));

    loop {
      let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
      if remaining.is_zero() {
        break;
      }
      match tokio::time::timeout(remaining, replies.recv_async()).await {
        Ok(Ok(reply)) => {
          if let Ok(sample) = reply.into_result() {
            if let Ok(text) = sample.payload().try_to_string() {
              if let Ok(info) = serde_json::from_str::<InstanceStatus>(&text) {
                let entry = grouped
                  .entry(info.instance_id.clone())
                  .or_insert_with(|| DiscoveredInstance {
                    instance_id: info.instance_id.clone(),
                    instance_name: info.instance_name.clone(),
                    hosts: Vec::new(),
                  });
                if entry.instance_name.is_none() && info.instance_name.is_some() {
                  entry.instance_name = info.instance_name.clone();
                }
                if !entry.hosts.iter().any(|h| h.host_id == info.host_id) {
                  entry.hosts.push(InstanceHostInfo {
                    host_id: info.host_id,
                    services: info.services,
                    version: info.version,
                  });
                }
              }
            }
          }
        }
        _ => break,
      }
    }

    let _ = session.close().await;
    Ok(grouped.into_values().collect())
  }

  fn hub_prefix(&self) -> String {
    format!("com/reboot-codes/clover/hub/{}", self.instance_id)
  }

  fn modman_prefix(&self) -> String {
    format!("{}/modman", self.hub_prefix())
  }

  fn appd_prefix(&self) -> String {
    format!("{}/appdaemon", self.hub_prefix())
  }

  async fn query_all_json_strings(&self, key_expr: &str) -> Result<Vec<String>, CarbonSteelError> {
    let replies = self
      .session
      .get(key_expr)
      .target(QueryTarget::All)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let mut out = Vec::new();
    let deadline = tokio::time::Instant::now() + self.timeout;
    loop {
      let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
      if remaining.is_zero() {
        break;
      }
      match tokio::time::timeout(remaining, replies.recv_async()).await {
        Ok(Ok(reply)) => {
          if let Ok(sample) = reply.into_result() {
            if let Ok(text) = sample.payload().try_to_string() {
              out.push(text.to_string());
            }
          }
        }
        _ => break,
      }
    }
    Ok(out)
  }

  /// Queries all hosts responding for this `instance_id`.
  pub async fn query_instance_status(&self) -> Result<Vec<InstanceStatus>, CarbonSteelError> {
    let key = format!("{}/status", self.hub_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut hosts = Vec::new();
    for p in payloads {
      if let Ok(info) = serde_json::from_str::<InstanceStatus>(&p) {
        hosts.push(info);
      }
    }
    Ok(hosts)
  }

  /// Lists all registered modules across all hosts belonging to this `instance_id`.
  pub async fn list_modules(&self) -> Result<Vec<ModuleSummary>, CarbonSteelError> {
    let key = format!("{}/modules/all", self.modman_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut modules = Vec::new();
    for p in payloads {
      if let Ok(mut list) = serde_json::from_str::<Vec<ModuleSummary>>(&p) {
        modules.append(&mut list);
      }
    }
    Ok(modules)
  }

  /// Queries hardware port statuses across all hosts belonging to this `instance_id`.
  pub async fn list_ports(&self) -> Result<PortsSummary, CarbonSteelError> {
    let key = format!("{}/ports/all", self.modman_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut merged = PortsSummary::default();
    for p in payloads {
      if let Ok(part) = serde_json::from_str::<PortsSummary>(&p) {
        merged.uart.extend(part.uart);
        merged.can_2.extend(part.can_2);
      }
    }
    Ok(merged)
  }

  /// Sends a component target command (encoded as Postcard `BusMessage::Content`)
  /// to `.../modman/modules/by-id/{module_id}/send`.
  pub async fn send_component_target(
    &self,
    module_id: &str,
    component_id: u8,
    target: ComponentTargetInput,
    transition_ms: u16,
  ) -> Result<(), CarbonSteelError> {
    let cmd = GestureTargetCommand {
      component_id,
      transition_ms,
      flags: None,
      target: target.into(),
    };
    let cmd_bytes = postcard::to_allocvec(&cmd)
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    self.send_raw_module_payload(module_id, &cmd_bytes).await
  }

  /// Triggers an emergency stop (`CommsToModule::EmergencyStop`) on all known modules.
  pub async fn estop_all(&self) -> Result<(), CarbonSteelError> {
    let estop_bytes = postcard::to_allocvec(&CommsToModule::EmergencyStop)
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    let modules = self.list_modules().await?;
    for m in modules {
      if let Err(e) = self.send_raw_module_payload(&m.id, &estop_bytes).await {
        warn!("Failed to dispatch E-Stop to module {}: {e}", m.id);
      }
    }
    Ok(())
  }

  async fn send_raw_module_payload(
    &self,
    module_id: &str,
    inner_bytes: &[u8],
  ) -> Result<(), CarbonSteelError> {
    let raw = RawContentMessage {
      nonce: [0u8; 12],
      data: inner_bytes,
      hmac: [0u8; 32],
    };
    let bus_msg = BusMessage::Content(raw);
    let payload = postcard::to_allocvec(&bus_msg)
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;

    let key = format!("{}/modules/by-id/{module_id}/send", self.modman_prefix());
    let replies = self
      .session
      .get(&key)
      .payload(payload)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    match tokio::time::timeout(self.timeout, replies.recv_async()).await {
      Ok(Ok(reply)) => match reply.into_result() {
        Ok(sample) => {
          let text = sample.payload().try_to_string().unwrap_or_default();
          if text.contains(r#""status":"error""#) {
            return Err(CarbonSteelError::InvalidResponse(text.to_string()));
          }
          Ok(())
        }
        Err(e) => Err(CarbonSteelError::Zenoh(format!("{e:?}"))),
      },
      Ok(Err(e)) => Err(CarbonSteelError::Zenoh(e.to_string())),
      Err(_) => Err(CarbonSteelError::Zenoh(format!(
        "Timed out waiting for module '{module_id}' send reply"
      ))),
    }
  }

  /// Stores a pairing PIN for `module_id` in Warehouse storage.
  pub async fn submit_module_pin(&self, module_id: &str, pin: &str) -> Result<(), CarbonSteelError> {
    let key = format!(
      "{}/warehouse/db/modman/modules/by-id/{module_id}/pin",
      self.hub_prefix()
    );
    self
      .session
      .put(&key, pin.as_bytes())
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))
  }

  /// Lists all authored gestures from `.../modman/gestures/all`.
  pub async fn list_gestures(&self) -> Result<Vec<GestureCatalogItem>, CarbonSteelError> {
    let key = format!("{}/gestures/all", self.modman_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut items = Vec::new();
    for p in payloads {
      if let Ok(mut list) = serde_json::from_str::<Vec<GestureCatalogItem>>(&p) {
        items.append(&mut list);
      }
    }
    Ok(items)
  }

  /// Queries active foreground & background gesture stacks from `.../modman/gestures/active`.
  pub async fn get_active_gestures(&self) -> Result<ActiveGesturesState, CarbonSteelError> {
    let key = format!("{}/gestures/active", self.modman_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut merged = ActiveGesturesState::default();
    for p in payloads {
      if let Ok(state) = serde_json::from_str::<ActiveGesturesState>(&p) {
        merged.foreground.extend(state.foreground);
        merged.background.extend(state.background);
        merged.states.extend(state.states);
      }
    }
    Ok(merged)
  }

  /// Sends a gesture lifecycle command (`Begin`, `Pause`, `Resume`, `End`) to `.../modman/gestures/update`.
  pub async fn send_gesture_update(
    &self,
    cmd: GestureUpdateCommand,
  ) -> Result<(), CarbonSteelError> {
    let key = format!("{}/gestures/update", self.modman_prefix());
    let payload = match cmd {
      GestureUpdateCommand::Begin {
        name,
        priority,
        repeat,
      } => serde_json::json!({
        "gesture_id": name,
        "command": {
          "state": {
            "command": "begin",
            "intensity": 1.0,
            "speed": 1.0,
            "background": repeat,
          },
          "priority": priority,
        }
      }),
      GestureUpdateCommand::Pause { name } => serde_json::json!({
        "gesture_id": name,
        "command": {
          "state": { "command": "pause" }
        }
      }),
      GestureUpdateCommand::Resume { name } => serde_json::json!({
        "gesture_id": name,
        "command": {
          "state": { "command": "unpause" }
        }
      }),
      GestureUpdateCommand::End { name } => serde_json::json!({
        "gesture_id": name,
        "command": {
          "state": { "command": "end" }
        }
      }),
    };
    let replies = self
      .session
      .get(&key)
      .payload(payload.to_string())
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let _ = tokio::time::timeout(self.timeout, replies.recv_async()).await;
    Ok(())
  }

  /// Publishes a JSON alert payload to `.../modman/components/by-id/{component_id}/alerts`
  /// (used for emulating simulated controls for SystemUI).
  pub async fn publish_component_alert(
    &self,
    component_id: &str,
    alert_json: &str,
  ) -> Result<(), CarbonSteelError> {
    let key = format!(
      "{}/components/by-id/{component_id}/alerts",
      self.modman_prefix()
    );
    self
      .session
      .put(&key, alert_json)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))
  }

  /// Subscribes to live split-encoded (`RawRgb` / `Jpeg`) display frame envelopes on
  /// `.../modman/components/by-id/{display_id}/display/frame`.
  pub async fn subscribe_display_frame(
    &self,
    display_id: &str,
  ) -> Result<broadcast::Receiver<DisplayFrameEvent>, CarbonSteelError> {
    let topic = format!(
      "{}/components/by-id/{display_id}/display/frame",
      self.modman_prefix()
    );
    let subscriber = self
      .session
      .declare_subscriber(&topic)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let display_id_owned = display_id.to_string();
    let (tx, rx) = broadcast::channel(8);
    tokio::spawn(async move {
      while let Ok(sample) = subscriber.recv_async().await {
        if let Ok(text) = sample.payload().try_to_string() {
          if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            let encoding = match val.get("encoding").and_then(|v| v.as_str()) {
              Some("raw_rgb") => FrameEncoding::RawRgb,
              _ => FrameEncoding::Jpeg,
            };
            let data: Vec<u8> = val
              .get("data")
              .and_then(|v| v.as_array())
              .map(|arr| {
                arr
                  .iter()
                  .filter_map(|b| b.as_u64().map(|n| n as u8))
                  .collect()
              })
              .unwrap_or_default();

            let evt = DisplayFrameEvent {
              display_id: display_id_owned.clone(),
              width: val.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
              height: val.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
              seq: val.get("seq").and_then(|v| v.as_u64()).unwrap_or(0),
              encoding,
              data,
            };
            if tx.send(evt).is_err() && tx.receiver_count() == 0 {
              break;
            }
          }
        }
      }
    });
    Ok(rx)
  }

  /// Sends a semantic SystemUI navigation or focus event directly to
  /// `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`.
  pub async fn send_system_ui_input(
    &self,
    event: &SystemUiInputEvent,
  ) -> Result<(), CarbonSteelError> {
    let key = format!(
      "com/reboot-codes/clover/hub/{}/renderer/system-ui/input",
      self.instance_id
    );
    let payload = serde_json::to_string(event)
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    self
      .session
      .put(&key, payload)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))
  }

  /// Queries applications managed by AppDaemon (returns empty list if AppDaemon queryable is not yet active).
  pub async fn list_apps(&self) -> Result<Vec<AppSummary>, CarbonSteelError> {
    let key = format!("{}/apps/all", self.appd_prefix());
    let payloads = self.query_all_json_strings(&key).await?;
    let mut apps = Vec::new();
    for p in payloads {
      if let Ok(mut list) = serde_json::from_str::<Vec<AppSummary>>(&p) {
        apps.append(&mut list);
      }
    }
    Ok(apps)
  }

  /// Sends an application lifecycle command (`Start`, `Stop`, `Restart`) to AppDaemon.
  pub async fn control_app(&self, app_id: &str, cmd: AppCommand) -> Result<(), CarbonSteelError> {
    let action = match cmd {
      AppCommand::Start => "start",
      AppCommand::Stop => "stop",
      AppCommand::Restart => "restart",
    };
    let launch_key = format!("{}/apps/{app_id}/launch", self.appd_prefix());
    let launch_payload = serde_json::json!({
      "action": action,
      "activity": format!("{app_id}#primary"),
    });
    self
      .session
      .put(&launch_key, launch_payload.to_string())
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    Ok(())
  }

  /// Subscribes to live server logs on `com/reboot-codes/clover/hub/{instance_id}/logs`.
  pub async fn subscribe_logs(
    &self,
  ) -> Result<broadcast::Receiver<CloverLogRecord>, CarbonSteelError> {
    let topic = format!("{}/logs", self.hub_prefix());
    let subscriber = self
      .session
      .declare_subscriber(&topic)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let (tx, rx) = broadcast::channel(512);
    tokio::spawn(async move {
      while let Ok(sample) = subscriber.recv_async().await {
        if let Ok(text) = sample.payload().try_to_string() {
          if let Ok(rec) = serde_json::from_str::<CloverLogRecord>(&text) {
            if tx.send(rec).is_err() && tx.receiver_count() == 0 {
              break;
            }
          }
        }
      }
    });
    Ok(rx)
  }

  /// Subscribes to gesture status transitions on `.../modman/gestures/status`.
  pub async fn subscribe_gesture_status(
    &self,
  ) -> Result<broadcast::Receiver<GestureStatusEvent>, CarbonSteelError> {
    let topic = format!("{}/gestures/status", self.modman_prefix());
    let subscriber = self
      .session
      .declare_subscriber(&topic)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let (tx, rx) = broadcast::channel(128);
    tokio::spawn(async move {
      while let Ok(sample) = subscriber.recv_async().await {
        if let Ok(text) = sample.payload().try_to_string() {
          if let Ok(evt) = serde_json::from_str::<GestureStatusEvent>(&text) {
            if tx.send(evt).is_err() && tx.receiver_count() == 0 {
              break;
            }
          }
        }
      }
    });
    Ok(rx)
  }

  /// Subscribes to component alerts on `.../modman/components/by-id/*/alerts`.
  pub async fn subscribe_alerts(
    &self,
  ) -> Result<broadcast::Receiver<ComponentAlertEvent>, CarbonSteelError> {
    let topic = format!("{}/components/by-id/*/alerts", self.modman_prefix());
    let subscriber = self
      .session
      .declare_subscriber(&topic)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let (tx, rx) = broadcast::channel(256);
    tokio::spawn(async move {
      while let Ok(sample) = subscriber.recv_async().await {
        let key_expr = sample.key_expr().as_str().to_string();
        if let Ok(text) = sample.payload().try_to_string() {
          let evt = ComponentAlertEvent {
            key_expr,
            payload_json: text.to_string(),
          };
          if tx.send(evt).is_err() && tx.receiver_count() == 0 {
            break;
          }
        }
      }
    });
    Ok(rx)
  }

  /// Subscribes to live SystemUI focus updates on `.../renderer/system-ui/focus`.
  pub async fn subscribe_system_ui_focus(
    &self,
  ) -> Result<broadcast::Receiver<SystemUiFocusEvent>, CarbonSteelError> {
    let topic = format!(
      "com/reboot-codes/clover/hub/{}/renderer/system-ui/focus",
      self.instance_id
    );
    let subscriber = self
      .session
      .declare_subscriber(&topic)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let (tx, rx) = broadcast::channel(16);
    tokio::spawn(async move {
      while let Ok(sample) = subscriber.recv_async().await {
        if let Ok(text) = sample.payload().try_to_string() {
          if let Ok(evt) = serde_json::from_str::<SystemUiFocusEvent>(&text) {
            if tx.send(evt).is_err() && tx.receiver_count() == 0 {
              break;
            }
          }
        }
      }
    });
    Ok(rx)
  }

  /// Subscribes to wildcard Zenoh lifecycle/status topics (`modman/modules/**`,
  /// `modman/busses/**`, `appdaemon/**`, `*/status`) so dashboards stay live-updated.
  pub async fn subscribe_dashboard_updates(
    &self,
  ) -> Result<broadcast::Receiver<DashboardChangeEvent>, CarbonSteelError> {
    let prefix = format!("com/reboot-codes/clover/hub/{}", self.instance_id);
    let mod_sub = self
      .session
      .declare_subscriber(format!("{prefix}/modman/modules/**"))
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let bus_sub = self
      .session
      .declare_subscriber(format!("{prefix}/modman/busses/**"))
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let app_sub = self
      .session
      .declare_subscriber(format!("{prefix}/appdaemon/**"))
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let svc_status_sub = self
      .session
      .declare_subscriber(format!("{prefix}/*/status"))
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let inst_status_sub = self
      .session
      .declare_subscriber(format!("{prefix}/status"))
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let (tx, rx) = broadcast::channel(128);
    tokio::spawn(async move {
      loop {
        let evt = tokio::select! {
          res = mod_sub.recv_async() => match res {
            Ok(s) => DashboardChangeEvent {
              kind: DashboardChangeKind::Modules,
              key_expr: s.key_expr().as_str().to_string(),
              payload: s.payload().try_to_string().map(|c| c.to_string()).unwrap_or_default(),
            },
            Err(_) => break,
          },
          res = bus_sub.recv_async() => match res {
            Ok(s) => DashboardChangeEvent {
              kind: DashboardChangeKind::Ports,
              key_expr: s.key_expr().as_str().to_string(),
              payload: s.payload().try_to_string().map(|c| c.to_string()).unwrap_or_default(),
            },
            Err(_) => break,
          },
          res = app_sub.recv_async() => match res {
            Ok(s) => DashboardChangeEvent {
              kind: DashboardChangeKind::Apps,
              key_expr: s.key_expr().as_str().to_string(),
              payload: s.payload().try_to_string().map(|c| c.to_string()).unwrap_or_default(),
            },
            Err(_) => break,
          },
          res = svc_status_sub.recv_async() => match res {
            Ok(s) => DashboardChangeEvent {
              kind: DashboardChangeKind::Status,
              key_expr: s.key_expr().as_str().to_string(),
              payload: s.payload().try_to_string().map(|c| c.to_string()).unwrap_or_default(),
            },
            Err(_) => break,
          },
          res = inst_status_sub.recv_async() => match res {
            Ok(s) => DashboardChangeEvent {
              kind: DashboardChangeKind::Status,
              key_expr: s.key_expr().as_str().to_string(),
              payload: s.payload().try_to_string().map(|c| c.to_string()).unwrap_or_default(),
            },
            Err(_) => break,
          },
        };
        if tx.send(evt).is_err() && tx.receiver_count() == 0 {
          break;
        }
      }
    });
    Ok(rx)
  }

  /// Queries compiled effective Warehouse configuration JSON.
  pub async fn get_warehouse_config(&self) -> Result<serde_json::Value, CarbonSteelError> {
    let key = format!("{}/warehouse/config", self.hub_prefix());
    let replies = self
      .query_all_json_strings(&key)
      .await?;
    let raw = replies
      .into_iter()
      .next()
      .ok_or_else(|| CarbonSteelError::InvalidResponse("No response from warehouse/config".to_string()))?;
    serde_json::from_str(&raw).map_err(|e| CarbonSteelError::Serialization(e.to_string()))
  }

  async fn query_warehouse_json<T: serde::de::DeserializeOwned>(
    &self,
    suffix: &str,
    mut payload: serde_json::Value,
  ) -> Result<T, CarbonSteelError> {
    #[derive(serde::Deserialize)]
    struct Envelope<D> {
      ok: bool,
      data: Option<D>,
      error: Option<String>,
    }

    if let Some(obj) = payload.as_object_mut() {
      let missing_key = obj
        .get("api_key")
        .map(|v| v.is_null())
        .unwrap_or(true);
      if missing_key {
        if let Some(key) = &self.api_key {
          obj.insert("api_key".to_string(), serde_json::Value::String(key.clone()));
        }
      }
    }

    let key = format!("{}/warehouse/{suffix}", self.hub_prefix());
    let body = serde_json::to_string(&payload)
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    let mut req = self.session.get(&key).payload(body);
    if let Some(api_key) = &self.api_key {
      req = req.attachment(api_key.as_str());
    }
    let replies = req
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    let reply = tokio::time::timeout(self.timeout, replies.recv_async())
      .await
      .map_err(|_| CarbonSteelError::Zenoh(format!("Timed out querying {key}")))?
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let sample = reply
      .result()
      .map_err(|e| CarbonSteelError::Zenoh(format!("{e:?}")))?;
    let raw = sample
      .payload()
      .try_to_string()
      .map_err(|e| CarbonSteelError::InvalidResponse(e.to_string()))?;
    let env: Envelope<T> =
      serde_json::from_str(&raw).map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    if !env.ok {
      return Err(CarbonSteelError::InvalidResponse(
        env.error.unwrap_or_else(|| "Warehouse error".to_string()),
      ));
    }
    env
      .data
      .ok_or_else(|| CarbonSteelError::InvalidResponse("Missing `data` in Warehouse response".to_string()))
  }

  /// Lists configured repositories from Warehouse.
  pub async fn list_repos(
    &self,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, carbon_composition::config::RepoSpec>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/repos",
        serde_json::json!({ "action": "list", "api_key": api_key }),
      )
      .await
  }

  /// Adds or updates a repository in `./config.d/patch-repos.json`.
  pub async fn upsert_repo(
    &self,
    id: &str,
    repo: carbon_composition::config::RepoSpec,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, carbon_composition::config::RepoSpec>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/repos",
        serde_json::json!({ "action": "upsert", "id": id, "repo": repo, "api_key": api_key }),
      )
      .await
  }

  /// Removes a repository (triggers dual SystemUI + Configurator confirmation).
  pub async fn remove_repo(
    &self,
    id: &str,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, carbon_composition::config::RepoSpec>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/repos",
        serde_json::json!({ "action": "remove", "id": id, "api_key": api_key }),
      )
      .await
  }

  /// Lists registered host nodes from Warehouse.
  pub async fn list_nodes(
    &self,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, crate::models::NodeRecord>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/nodes",
        serde_json::json!({ "action": "list", "api_key": api_key }),
      )
      .await
  }

  /// Registers or updates a host node in `./config.d/patch-nodes.json`.
  pub async fn upsert_node(
    &self,
    node: crate::models::NodeRecord,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, crate::models::NodeRecord>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/nodes",
        serde_json::json!({ "action": "upsert", "node": node, "api_key": api_key }),
      )
      .await
  }

  /// Removes a host node (triggers dual confirmation).
  pub async fn remove_node(
    &self,
    node_id: &str,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, crate::models::NodeRecord>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/nodes",
        serde_json::json!({ "action": "remove", "node_id": node_id, "api_key": api_key }),
      )
      .await
  }

  /// Issues a scoped API key via Warehouse and updates Zenoh auth/ACL state.
  pub async fn issue_api_key(
    &self,
    subject_type: crate::models::AuthSubjectType,
    scopes: Vec<String>,
    id: Option<&str>,
    node_id: Option<&str>,
    app_id: Option<&str>,
    api_key: Option<&str>,
  ) -> Result<crate::models::ApiKeyRecord, CarbonSteelError> {
    self
      .query_warehouse_json(
        "auth/keys/issue",
        serde_json::json!({
          "api_key": api_key,
          "id": id,
          "subject_type": subject_type,
          "scopes": scopes,
          "node_id": node_id,
          "app_id": app_id,
        }),
      )
      .await
  }

  /// Revokes a previously issued API key.
  pub async fn revoke_api_key(
    &self,
    id: &str,
    api_key: Option<&str>,
  ) -> Result<bool, CarbonSteelError> {
    self
      .query_warehouse_json(
        "auth/keys/revoke",
        serde_json::json!({ "api_key": api_key, "id": id }),
      )
      .await
  }

  /// Pairs this client/configurator with the CloverHub instance using `primary_api_key`.
  pub async fn pair_with_instance(
    &self,
    primary_api_key: &str,
    subject_type: crate::models::AuthSubjectType,
    id: Option<&str>,
    scopes: Vec<String>,
  ) -> Result<crate::models::ApiKeyRecord, CarbonSteelError> {
    self
      .query_warehouse_json(
        "auth/pair",
        serde_json::json!({
          "primary_api_key": primary_api_key,
          "subject_type": subject_type,
          "id": id,
          "scopes": scopes,
        }),
      )
      .await
  }

  /// Subscribes to destructive-action confirmation requests from Warehouse.
  pub async fn subscribe_confirmation_requests(
    &self,
  ) -> Result<broadcast::Receiver<crate::models::ConfirmationRequest>, CarbonSteelError> {
    let key = format!("{}/warehouse/confirmations/request", self.hub_prefix());
    let sub = self
      .session
      .declare_subscriber(&key)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let (tx, rx) = broadcast::channel(32);
    tokio::spawn(async move {
      loop {
        match sub.recv_async().await {
          Ok(sample) => {
            if let Ok(raw) = sample.payload().try_to_string() {
              if let Ok(req) = serde_json::from_str::<crate::models::ConfirmationRequest>(&raw) {
                if tx.send(req).is_err() && tx.receiver_count() == 0 {
                  break;
                }
              }
            }
          }
          Err(_) => break,
        }
      }
    });
    Ok(rx)
  }

  /// Subscribes to unhandled `open-url` events emitted by AppDaemon when no app handler matches.
  pub async fn subscribe_unhandled_urls(
    &self,
  ) -> Result<broadcast::Receiver<crate::models::UnhandledUrlEvent>, CarbonSteelError> {
    let key = format!("{}/open-url/unhandled", self.appd_prefix());
    let sub = self
      .session
      .declare_subscriber(&key)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let (tx, rx) = broadcast::channel(32);
    tokio::spawn(async move {
      loop {
        match sub.recv_async().await {
          Ok(sample) => {
            if let Ok(raw) = sample.payload().try_to_string() {
              if let Ok(evt) = serde_json::from_str::<crate::models::UnhandledUrlEvent>(&raw) {
                if tx.send(evt).is_err() && tx.receiver_count() == 0 {
                  break;
                }
              }
            }
          }
          Err(_) => break,
        }
      }
    });
    Ok(rx)
  }

  /// Responds to a pending Warehouse confirmation request.
  pub async fn respond_to_confirmation(
    &self,
    resp: crate::models::ConfirmationResponse,
  ) -> Result<bool, CarbonSteelError> {
    let val =
      serde_json::to_value(resp).map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    self.query_warehouse_json("confirmations/respond", val).await
  }

  /// Requests a service restart on `{instance_id}/{service}/restart`.
  pub async fn restart_service(&self, service: &str) -> Result<(), CarbonSteelError> {
    let key = format!("{}/{service}/restart", self.hub_prefix());
    let replies = self
      .session
      .get(&key)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let _ = tokio::time::timeout(self.timeout, replies.recv_async())
      .await
      .map_err(|_| CarbonSteelError::Zenoh(format!("Timed out restarting {service}")))?;
    Ok(())
  }

  /// Lists known applications indexed from synced Warehouse repositories.
  pub async fn list_app_catalog(
    &self,
    api_key: Option<&str>,
  ) -> Result<Vec<crate::models::RepoAppCatalogEntry>, CarbonSteelError> {
    self
      .query_warehouse_json("config/apps/catalog", serde_json::json!({ "api_key": api_key }))
      .await
  }

  /// Installs a known application from the Warehouse repo catalog into `patch-apps.json`.
  pub async fn install_app(
    &self,
    app_id: &str,
    repo_id: Option<&str>,
    load_on_startup: bool,
    api_key: Option<&str>,
  ) -> Result<crate::models::RepoAppCatalogEntry, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/apps/install",
        serde_json::json!({
          "app_id": app_id,
          "repo_id": repo_id,
          "load_on_startup": load_on_startup,
          "api_key": api_key,
        }),
      )
      .await
  }

  /// Compiles and persists an application's permission stack and `load_on_startup` setting.
  pub async fn set_app_permissions(
    &self,
    app_id: &str,
    granted_scopes: Option<Vec<String>>,
    denied_scopes: Vec<String>,
    load_on_startup: Option<bool>,
    api_key: Option<&str>,
  ) -> Result<crate::models::CompiledPermissionStack, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/apps/permissions",
        serde_json::json!({
          "app_id": app_id,
          "granted_scopes": granted_scopes,
          "denied_scopes": denied_scopes,
          "load_on_startup": load_on_startup,
          "api_key": api_key,
        }),
      )
      .await
  }

  /// Requests a CloverHub host/service restart for `node_id` (e.g. `@master`).
  pub async fn restart_node(
    &self,
    node_id: &str,
    api_key: Option<&str>,
  ) -> Result<bool, CarbonSteelError> {
    self
      .query_warehouse_json(
        &format!("config/node/{node_id}/restart"),
        serde_json::json!({ "api_key": api_key }),
      )
      .await
  }

  /// Sets a custom pretty name on an adopted module in `patch-modules.json`.
  pub async fn rename_module(
    &self,
    module_id: &str,
    custom_name: &str,
    api_key: Option<&str>,
  ) -> Result<(), CarbonSteelError> {
    let _: serde_json::Value = self
      .query_warehouse_json(
        "config/modules",
        serde_json::json!({
          "action": "upsert",
          "id": module_id,
          "value": { "custom_name": custom_name },
          "api_key": api_key,
        }),
      )
      .await?;
    Ok(())
  }

  /// Removes an adopted module from `patch-modules.json` (triggers dual confirmation).
  pub async fn remove_module(
    &self,
    module_id: &str,
    api_key: Option<&str>,
  ) -> Result<(), CarbonSteelError> {
    let _: serde_json::Value = self
      .query_warehouse_json(
        "config/modules",
        serde_json::json!({
          "action": "remove",
          "id": module_id,
          "api_key": api_key,
        }),
      )
      .await?;
    Ok(())
  }

  /// Lists SensorFusion response entries from `patch-sensor_fusion.json`.
  pub async fn list_sensor_fusion_responses(
    &self,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, serde_json::Value>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/sensor_fusion/responses",
        serde_json::json!({ "action": "list", "api_key": api_key }),
      )
      .await
  }

  /// Upserts a SensorFusion response entry in `patch-sensor_fusion.json`.
  pub async fn upsert_sensor_fusion_response(
    &self,
    id: &str,
    value: serde_json::Value,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, serde_json::Value>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/sensor_fusion/responses",
        serde_json::json!({
          "action": "upsert",
          "id": id,
          "value": value,
          "api_key": api_key,
        }),
      )
      .await
  }

  /// Removes a SensorFusion response entry from `patch-sensor_fusion.json`.
  pub async fn remove_sensor_fusion_response(
    &self,
    id: &str,
    api_key: Option<&str>,
  ) -> Result<HashMap<String, serde_json::Value>, CarbonSteelError> {
    self
      .query_warehouse_json(
        "config/sensor_fusion/responses",
        serde_json::json!({
          "action": "remove",
          "id": id,
          "api_key": api_key,
        }),
      )
      .await
  }

  /// Lists live SensorFusion domain states from `.../sensor_fusion/domains/list`.
  pub async fn get_sensor_fusion_domains(&self) -> Result<serde_json::Value, CarbonSteelError> {
    let key = format!(
      "com/reboot-codes/clover/hub/{}/sensor_fusion/domains/list",
      self.instance_id
    );
    let replies = self
      .session
      .get(&key)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let reply = tokio::time::timeout(std::time::Duration::from_secs(3), replies.recv_async())
      .await
      .map_err(|_| CarbonSteelError::Zenoh("sensor_fusion/domains/list timed out".into()))?
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let sample = reply
      .into_result()
      .map_err(|e| CarbonSteelError::Zenoh(format!("{e:?}")))?;
    let text = sample
      .payload()
      .try_to_string()
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| CarbonSteelError::Serialization(e.to_string()))
  }

  /// Enables or disables a live SensorFusion domain via `.../sensor_fusion/domains/toggle`.
  pub async fn set_sensor_fusion_domain_enabled(
    &self,
    domain_id: &str,
    enabled: bool,
  ) -> Result<serde_json::Value, CarbonSteelError> {
    let key = format!(
      "com/reboot-codes/clover/hub/{}/sensor_fusion/domains/toggle",
      self.instance_id
    );
    let body = serde_json::json!({ "domain_id": domain_id, "enabled": enabled }).to_string();
    let replies = self
      .session
      .get(&key)
      .payload(body)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let reply = tokio::time::timeout(std::time::Duration::from_secs(3), replies.recv_async())
      .await
      .map_err(|_| CarbonSteelError::Zenoh("sensor_fusion/domains/toggle timed out".into()))?
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let sample = reply
      .into_result()
      .map_err(|e| CarbonSteelError::Zenoh(format!("{e:?}")))?;
    let text = sample
      .payload()
      .try_to_string()
      .map_err(|e| CarbonSteelError::Serialization(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| CarbonSteelError::Serialization(e.to_string()))
  }

  /// Lists theme presets from `.../warehouse/config/themes`.
  pub async fn list_themes(&self) -> Result<Vec<crate::models::SystemThemePreset>, CarbonSteelError> {
    self
      .query_warehouse_json("config/themes", serde_json::json!({}))
      .await
  }

  /// Closes the underlying Zenoh session.
  pub async fn close(&self) -> Result<(), CarbonSteelError> {
    self
      .session
      .close()
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))
  }
}
