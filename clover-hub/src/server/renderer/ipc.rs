//! # Renderer IPC
//!
//! Handles Zenoh subscriptions and queryables for the Renderer service,
//! forwarding [`SystemUiInputEvent`] commands to the Bevy ECS loop.
//!
//! ## Zenoh Endpoints
//!
//! ### Subscribers / Queryables
//! - `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`:
//!   Accepts JSON-encoded [`SystemUiInputEvent`] payloads from remote clients
//!   (such as Spanner) and from ModMan's [`crate::server::modman::ipc::system_ui_rules`]
//!   evaluator.
//! - `com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/*/tree`:
//!   Accepts JSON-encoded [`polaris::PolarisTreeUpdate`] payloads from `appdaemon` apps.
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/polaris/ui/event`:
//!   Emits [`polaris::PolarisUiEvent`] interactions from [`crate::server::renderer::system_ui::view_manager`].

use std::sync::mpsc::Sender;
use std::sync::Arc;

use polaris::PolarisTreeUpdate;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
  warn,
};

use crate::server::renderer::models::SystemUiInputEvent;
use crate::server::service_evt_id;
use crate::server::warehouse::auth::ConfirmationRequest;

fn extract_polaris_app_id(key_expr: &str) -> Option<&str> {
  let parts: Vec<&str> = key_expr.split('/').collect();
  if parts.len() >= 3 && parts[parts.len() - 1] == "tree" && parts[parts.len() - 3] == "polaris" {
    Some(parts[parts.len() - 2])
  } else {
    None
  }
}

/// Runs the renderer IPC loop, forwarding SystemUI input commands and Polaris tree
/// updates to the Bevy ECS thread.
#[instrument(skip(ipc_token, ipc_session, input_tx, polaris_tx, confirmation_tx))]
pub async fn handle_ipc(
  ipc_token: CancellationToken,
  ipc_session: Arc<zenoh::Session>,
  instance_id: String,
  input_tx: Sender<SystemUiInputEvent>,
  polaris_tx: Sender<PolarisTreeUpdate>,
  confirmation_tx: Sender<ConfirmationRequest>,
) {
  let renderer_evt_id = service_evt_id(&instance_id, "renderer");
  let warehouse_evt_id = service_evt_id(&instance_id, "warehouse");
  let input_key = format!("{renderer_evt_id}/system-ui/input");
  let polaris_key = format!("{renderer_evt_id}/polaris/*/tree");
  let confirm_key = format!("{warehouse_evt_id}/confirmations/request");

  let input_subscriber = match ipc_session.declare_subscriber(&input_key).await {
    Ok(sub) => sub,
    Err(e) => {
      error!("Failed to declare SystemUI input subscriber on {input_key}: {e}");
      return;
    }
  };

  let input_queryable = match ipc_session.declare_queryable(&input_key).await {
    Ok(q) => q,
    Err(e) => {
      error!("Failed to declare SystemUI input queryable on {input_key}: {e}");
      return;
    }
  };

  let polaris_subscriber = ipc_session.declare_subscriber(&polaris_key).await.ok();
  let confirm_subscriber = ipc_session.declare_subscriber(&confirm_key).await.ok();

  info!("Renderer IPC listening on {input_key}, {polaris_key}, and {confirm_key}");

  loop {
    tokio::select! {
      _ = ipc_token.cancelled() => {
        debug!("Renderer IPC shutting down");
        break;
      }
      sample_res = input_subscriber.recv_async() => {
        match sample_res {
          Ok(sample) => {
            let bytes = sample.payload().to_bytes();
            match serde_json::from_slice::<SystemUiInputEvent>(&bytes) {
              Ok(event) => {
                debug!("Received SystemUI input event: {:?}", event);
                if let Err(e) = input_tx.send(event) {
                  warn!("Failed to forward SystemUI input event to Bevy: {e}");
                }
              }
              Err(e) => {
                warn!("Invalid SystemUI input payload on {input_key}: {e}");
              }
            }
          }
          Err(e) => {
            error!("Error receiving SystemUI input sample: {e}");
          }
        }
      }
      query_res = input_queryable.recv_async() => {
        match query_res {
          Ok(query) => {
            let reply_key = query.key_expr().clone();
            if let Some(payload) = query.payload() {
              let bytes = payload.to_bytes();
              match serde_json::from_slice::<SystemUiInputEvent>(&bytes) {
                Ok(event) => {
                  debug!("Received SystemUI input query: {:?}", event);

                  // TODO: SystemUI Input

                  if let Err(e) = input_tx.send(event) {
                    warn!("Failed to forward SystemUI input query to Bevy: {e}");
                  }
                  let _ = query.reply(reply_key, "ok").await;
                }
                Err(e) => {
                  warn!("Invalid SystemUI input query payload: {e}");
                  let _ = query.reply_err(format!("invalid payload: {e}")).await;
                }
              }
            } else {
              let _ = query.reply_err("missing SystemUiInputEvent payload").await;
            }
          }
          Err(e) => {
            error!("Error receiving SystemUI input query: {e}");
          }
        }
      }
      polaris_res = async {
        match &polaris_subscriber {
          Some(sub) => sub.recv_async().await,
          None => std::future::pending().await,
        }
      } => {
        if let Ok(sample) = polaris_res {
          let bytes = sample.payload().to_bytes();
          match serde_json::from_slice::<PolarisTreeUpdate>(&bytes) {
            Ok(mut update) => {
              if let Some(app_id) = extract_polaris_app_id(sample.key_expr().as_str()) {
                update.set_app_id_if_empty(app_id);
              }
              if let Err(e) = polaris_tx.send(update) {
                warn!("Failed to forward Polaris tree update to Bevy: {e}");
              }
            }
            Err(e) => {
              warn!("Invalid PolarisTreeUpdate payload on {}: {e}", sample.key_expr());
            }
          }
        }
      }
      confirm_res = async {
        match &confirm_subscriber {
          Some(sub) => sub.recv_async().await,
          None => std::future::pending().await,
        }
      } => {
        if let Ok(sample) = confirm_res {
          let bytes = sample.payload().to_bytes();
          match serde_json::from_slice::<ConfirmationRequest>(&bytes) {
            Ok(req) => {
              if let Err(e) = confirmation_tx.send(req) {
                warn!("Failed to forward ConfirmationRequest to Bevy: {e}");
              }
            }
            Err(e) => {
              warn!("Invalid ConfirmationRequest payload on {confirm_key}: {e}");
            }
          }
        }
      }
    }
  }
}
