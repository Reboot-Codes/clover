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

use std::sync::Arc;
use std::sync::mpsc::Sender;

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

/// Runs the renderer IPC loop, forwarding SystemUI input commands to the Bevy
/// ECS thread via `input_tx`.
#[instrument(skip(ipc_token, ipc_session, input_tx))]
pub async fn handle_ipc(
  ipc_token: CancellationToken,
  ipc_session: Arc<zenoh::Session>,
  instance_id: String,
  input_tx: Sender<SystemUiInputEvent>,
) {
  let renderer_evt_id = service_evt_id(&instance_id, "renderer");
  let input_key = format!("{renderer_evt_id}/system-ui/input");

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

  info!("Renderer IPC listening for SystemUI inputs on {input_key}");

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
    }
  }
}
