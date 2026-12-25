//! # ModMan Module & Port IPC Queryables
//!
//! Exposes Zenoh queryables for querying registered hardware modules and physical port states.
//!
//! ## Zenoh Endpoints
//!
//! ### Queryables Provided
//! - `com/reboot-codes/clover/hub/modman/modules/all`: Queries all registered hardware modules.
//!   Implemented by [`modules_queryable`].
//! - `com/reboot-codes/clover/hub/modman/ports/all`: Queries live status of ModMan hardware ports (UART, CAN_2).
//!   Implemented by [`modules_queryable`].
//! - `com/reboot-codes/clover/hub/modman/modules/by-id/{module_id}/pin`: Resolves pairing PIN for a module from static config or Warehouse Zenoh storage.
//!   Implemented by [`modules_queryable`].

use serde::{
  Deserialize,
  Serialize,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  instrument,
  warn,
};

use crate::server::modman::models::{
  components::CloverComponent,
  store::ModManStore,
};

/// Introspection summary for an individual component owned by a module.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ComponentSummary {
  pub id: String,
  pub name: String,
  pub location: String,
  pub critical: bool,
  pub internal: bool,
  pub component_kind: String,
  pub details_json: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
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

/// Zenoh queryable responder that serves registered modules and port statuses.
///
/// ### Zenoh Queryables
///
/// #### 1. Modules List
/// - **Key Expression**: `com/reboot-codes/clover/hub/modman/modules/all`
/// - **Query Payload**: Empty or query parameters
/// - **Reply Format**: Serialized JSON array of [`ModuleSummary`]
///
/// ##### Example Reply
/// ```json
/// [
///   {
///     "id": "module-can2-01",
///     "module_type": "tail",
///     "module_name": "Clover Tail Controller",
///     "custom_name": "Primary Tail",
///     "initialized": true,
///     "registered_by": "can_2",
///     "connection_type": "Can(Can2)",
///     "components": [
///       ["servo_yaw", true],
///       ["servo_pitch", true]
///     ]
///   }
/// ]
/// ```
///
/// #### 2. Port Statuses
/// - **Key Expression**: `com/reboot-codes/clover/hub/modman/ports/all`
/// - **Query Payload**: Empty
/// - **Reply Format**: Serialized JSON object containing `uart` and `can_2` statuses
///
/// ##### Example Reply
/// ```json
/// {
///   "uart": {
///     "is_connected": true,
///     "baud_rate": 115200
///   },
///   "can_2": {
///     "is_connected": true,
///     "bitrate": 1000000
///   }
/// }
/// ```
#[instrument(skip(store, session, cancellation_token))]
pub async fn modules_queryable(
  store: ModManStore,
  session: Arc<zenoh::Session>,
  cancellation_token: CancellationToken,
) {
  let evt_id = store.evt_id();
  let warehouse_evt_id = store.warehouse_evt_id();
  let modules_key_expr = format!("{evt_id}/modules/all");
  let ports_key_expr = format!("{evt_id}/ports/all");
  let pin_key_expr = format!("{evt_id}/modules/by-id/*/pin");

  let is_submissive = store.config.lock().await.node_role
    == crate::server::warehouse::config::models::NodeRole::Submissive;

  let modules_queryable = if is_submissive {
    None
  } else {
    match session.declare_queryable(&modules_key_expr).await {
      Ok(q) => Some(q),
      Err(e) => {
        error!("Failed to declare modules queryable on {modules_key_expr}: {e}");
        return;
      }
    }
  };

  let ports_queryable = if is_submissive {
    None
  } else {
    match session.declare_queryable(&ports_key_expr).await {
      Ok(q) => Some(q),
      Err(e) => {
        error!("Failed to declare ports queryable on {ports_key_expr}: {e}");
        return;
      }
    }
  };

  let pin_queryable = match session.declare_queryable(&pin_key_expr).await {
    Ok(q) => q,
    Err(e) => {
      error!("Failed to declare pin queryable on {pin_key_expr}: {e}");
      return;
    }
  };

  debug!(
    "Listening for module queries (submissive={is_submissive}) on {modules_key_expr}, {ports_key_expr}, and {pin_key_expr}!"
  );

  while !cancellation_token.is_cancelled() {
    tokio::select! {
      _ = cancellation_token.cancelled() => {
        debug!("Shutting down modules queryables...");
        break;
      }
      recv_result = async {
        match &modules_queryable {
          Some(q) => q.recv_async().await,
          None => std::future::pending().await,
        }
      } => {
        match recv_result {
          Ok(query) => {
            let modules = store.modules.lock().await;
            let components_map = store.components.lock().await;
            let list: Vec<ModuleSummary> = modules
              .iter()
              .map(|(id, m)| {
                let component_details = m
                  .components
                  .iter()
                  .map(|(comp_id, ready)| {
                    if let Some(arc_comp) = components_map.get(comp_id) {
                      let (meta, comp) = &**arc_comp;
                      let component_kind = match comp {
                        CloverComponent::AudioInputComponent(_) => "AudioInputComponent",
                        CloverComponent::AudioOutputComponent(_) => "AudioOutputComponent",
                        CloverComponent::MovementComponent(_) => "MovementComponent",
                        CloverComponent::SensorComponent(_) => "SensorComponent",
                        CloverComponent::IndicatorComponent(_) => "IndicatorComponent",
                        CloverComponent::CameraComponent(_) => "CameraComponent",
                        CloverComponent::PhysicalDisplayComponent(_) => "PhysicalDisplayComponent",
                        CloverComponent::VirtualDisplayComponent(_) => "VirtualDisplayComponent",
                      }
                      .to_string();
                      let details_json = serde_json::to_string(comp).unwrap_or_default();
                      ComponentSummary {
                        id: comp_id.clone(),
                        name: meta.name.clone(),
                        location: meta.location.clone(),
                        critical: *ready,
                        internal: meta.internal,
                        component_kind,
                        details_json,
                      }
                    } else {
                      ComponentSummary {
                        id: comp_id.clone(),
                        name: comp_id.clone(),
                        location: String::new(),
                        critical: *ready,
                        internal: false,
                        component_kind: "Unknown".to_string(),
                        details_json: String::new(),
                      }
                    }
                  })
                  .collect();

                ModuleSummary {
                  id: id.clone(),
                  module_type: m.module_type.clone(),
                  module_name: m.module_name.clone(),
                  custom_name: m.custom_name.clone(),
                  initialized: m.initialized,
                  registered_by: m.registered_by.clone(),
                  connection_type: format!("{:?}", m.connection),
                  components: m.components.clone(),
                  component_details,
                }
              })
              .collect();

            if let Ok(json) = serde_json::to_string(&list) {
              let _ = query.reply(&modules_key_expr, json).await;
            }
          }
          Err(err) => {
            warn!("Error receiving from modules queryable: {err}");
          }
        }
      }
      recv_result = async {
        match &ports_queryable {
          Some(q) => q.recv_async().await,
          None => std::future::pending().await,
        }
      } => {
        match recv_result {
          Ok(query) => {
            let uart = store.port_statuses.uart.lock().await.clone();
            let can_2 = store.port_statuses.can_2.lock().await.clone();
            let payload = serde_json::json!({
              "uart": uart,
              "can_2": can_2,
            });

            if let Ok(json) = serde_json::to_string(&payload) {
              let _ = query.reply(&ports_key_expr, json).await;
            }
          }
          Err(err) => {
            warn!("Error receiving from ports queryable: {err}");
          }
        }
      }
      recv_result = pin_queryable.recv_async() => {
        match recv_result {
          Ok(query) => {
            let key_str: String = query.key_expr().as_str().to_string();
            let prefix = format!("{evt_id}/modules/by-id/");
            let suffix = "/pin";
            if let Some(module_id) = key_str
              .strip_prefix(&prefix)
              .and_then(|s| s.strip_suffix(suffix))
            {
              // 1. Check ModMan static modules for static PIN
              let static_pin = {
                let cfg = store.config.lock().await;
                cfg.modman.static_modules.get(module_id).and_then(|m| m.pin.clone())
              };

              if let Some(pin) = static_pin {
                let _ = query.reply(&key_str, pin).await;
              } else {
                // 2. Fall back to querying Warehouse Zenoh SQLite storage
                let warehouse_key = format!(
                  "{warehouse_evt_id}/db/modman/modules/by-id/{module_id}/pin"
                );
                if let Ok(replies) = session.get(&warehouse_key).await {
                  if let Ok(reply) = replies.recv_async().await {
                    if let Ok(sample) = reply.result() {
                      let _ = query.reply(&key_str, sample.payload().to_bytes().to_vec()).await;
                    }
                  }
                }
              }
            }
          }
          Err(err) => {
            warn!("Error receiving from pin queryable: {err}");
          }
        }
      }
    }
  }
}
