//! Query Bus Status Example
//!
//! Queries all registered modules, hardware ports, and gesture systems over Zenoh:
//! - `com/reboot-codes/clover/hub/{instance_id}/status`
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/modules/all`
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/ports/all`
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/gestures/active`
//!
//! Uses `CLOVER_INSTANCE_ID` env var if set, otherwise `*` (Zenoh wildcard).
//!
//! Run with:
//!   cargo run -p clover-hub --example query_bus_status

use std::env;
use std::time::Duration;
use anyhow::anyhow;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
  let instance_id = env::var("CLOVER_INSTANCE_ID").unwrap_or_else(|_| "*".to_string());
  let session = zenoh::open(zenoh::Config::default())
    .await
    .map_err(|e| anyhow!("Failed to open Zenoh session: {e}"))?;

  let endpoints = [
    ("Instance Status", format!("com/reboot-codes/clover/hub/{instance_id}/status")),
    ("Registered Modules", format!("com/reboot-codes/clover/hub/{instance_id}/modman/modules/all")),
    ("Bus Hardware Ports", format!("com/reboot-codes/clover/hub/{instance_id}/modman/ports/all")),
    ("Active Gestures", format!("com/reboot-codes/clover/hub/{instance_id}/modman/gestures/active")),
  ];

  for (label, key) in &endpoints {
    println!("\n=== {label} ({key}) ===");
    let replies = session.get(key).await.map_err(|e| anyhow!("Query error: {e}"))?;

    let mut got_reply = false;
    while let Ok(Ok(reply)) = tokio::time::timeout(Duration::from_millis(500), replies.recv_async()).await {
      match reply.into_result() {
        Ok(sample) => {
          let text = sample.payload().try_to_string().unwrap_or_default();
          println!("{text}");
          got_reply = true;
        }
        Err(e) => eprintln!("Error sample: {e:?}"),
      }
    }
    if !got_reply {
      println!("(No responses received within 500ms)");
    }
  }

  session.close().await.map_err(|e| anyhow!("Close error: {e}"))?;
  Ok(())
}
