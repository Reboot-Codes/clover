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

fn build_zenoh_config(endpoints: &[String]) -> Result<zenoh::Config, CarbonSteelError> {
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
  Ok(config)
}

/// Async client connected to a logical CloverHub instance (`instance_id`).
#[derive(Clone)]
pub struct CloverClient {
  session: Arc<zenoh::Session>,
  instance_id: String,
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
    let config = build_zenoh_config(&endpoints)?;
    let session = zenoh::open(config)
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;

    Ok(Self {
      session: Arc::new(session),
      instance_id: instance_id.into(),
      timeout: Duration::from_millis(1500),
    })
  }

  /// Returns the target `instance_id` for this client.
  pub fn instance_id(&self) -> &str {
    &self.instance_id
  }

  /// Discovers all reachable CloverHub instances on `endpoints` (or via scouting if empty),
  /// grouping multiple host nodes that share the same `instance_id`.
  pub async fn discover_instances(
    endpoints: Vec<String>,
    timeout_ms: u64,
  ) -> Result<Vec<DiscoveredInstance>, CarbonSteelError> {
    let config = build_zenoh_config(&endpoints)?;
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
    let key = format!("{}/apps/update", self.appd_prefix());
    let payload = serde_json::json!({
      "app_id": app_id,
      "command": cmd,
    });
    let replies = self
      .session
      .get(&key)
      .payload(payload.to_string())
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))?;
    let _ = tokio::time::timeout(self.timeout, replies.recv_async()).await;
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
  /// `modman/busses/**`, `appd/**`, `*/status`) so dashboards stay live-updated.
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
      .declare_subscriber(format!("{prefix}/appd/**"))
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

  /// Closes the underlying Zenoh session.
  pub async fn close(&self) -> Result<(), CarbonSteelError> {
    self
      .session
      .close()
      .await
      .map_err(|e| CarbonSteelError::Zenoh(e.to_string()))
  }
}
