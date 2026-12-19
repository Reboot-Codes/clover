//! Direct Component Control Example
//!
//! Sends a `GestureTargetCommand` directly to a module component (such as `blinkie`'s indicator)
//! via the ModMan send endpoint:
//!   `com/reboot-codes/clover/hub/{instance_id}/modman/modules/by-id/{module_id}/send`
//!
//! Uses `CLOVER_INSTANCE_ID` env var if set, otherwise `*` (Zenoh wildcard).
//!
//! Run with:
//!   cargo run -p clover-hub --example send_component_target -- blinkie 0 on
//!   cargo run -p clover-hub --example send_component_target -- blinkie 0 off

use std::env;
use std::time::Duration;
use anyhow::anyhow;
use carbon_fiber::commands::models::components::{ComponentTarget, GestureTargetCommand};
use carbon_fiber::comms::models::{BusMessage, RawContentMessage};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
  let args: Vec<String> = env::args().collect();
  let module_id = args.get(1).map(|s| s.as_str()).unwrap_or("blinkie");
  let component_id: u8 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
  let state_str = args.get(3).map(|s| s.as_str()).unwrap_or("on");
  let turn_on = matches!(state_str, "on" | "true" | "1");

  println!(
    "Connecting to Zenoh to toggle module '{module_id}' component {component_id} -> {}...",
    if turn_on { "ON" } else { "OFF" }
  );

  let session = zenoh::open(zenoh::Config::default())
    .await
    .map_err(|e| anyhow!("Failed to open Zenoh session: {e}"))?;

  let instance_id = env::var("CLOVER_INSTANCE_ID").unwrap_or_else(|_| "*".to_string());
  let key_expr = format!("com/reboot-codes/clover/hub/{instance_id}/modman/modules/by-id/{module_id}/send");

  // 1. Build the target command
  let cmd = GestureTargetCommand {
    component_id,
    transition_ms: 0,
    flags: None,
    target: ComponentTarget::IndicatorBinary(turn_on),
  };

  // 2. Wrap into binary BusMessage::Content
  let cmd_bytes = postcard::to_allocvec(&cmd)?;
  let raw = RawContentMessage {
    nonce: [0u8; 12],
    data: &cmd_bytes,
    hmac: [0u8; 32],
  };
  let bus_msg = BusMessage::Content(raw);
  let payload = postcard::to_allocvec(&bus_msg)?;

  // 3. Query the bus send endpoint
  let replies = session
    .get(&key_expr)
    .payload(payload)
    .await
    .map_err(|e| anyhow!("Failed to send query: {e}"))?;

  match tokio::time::timeout(Duration::from_secs(2), replies.recv_async()).await {
    Ok(Ok(reply)) => match reply.into_result() {
      Ok(sample) => {
        let reply_text = sample.payload().try_to_string().unwrap_or_default();
        println!("Response from ModMan: {reply_text}");
      }
      Err(err) => eprintln!("Error reply: {err:?}"),
    },
    Ok(Err(_)) => eprintln!("Channel closed with no reply from ModMan!"),
    Err(_) => eprintln!("Timed out waiting for reply from ModMan on {key_expr}!"),
  }

  session.close().await.map_err(|e| anyhow!("Close error: {e}"))?;
  Ok(())
}
