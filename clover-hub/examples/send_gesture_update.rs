//! Gesture Playback Command Example
//!
//! Controls gestures over the Zenoh message bus via:
//!   `com/reboot-codes/clover/hub/{instance_id}/modman/gestures/update`
//!
//! Uses `CLOVER_INSTANCE_ID` env var if set, otherwise `*` (Zenoh wildcard).
//!
//! Commands:
//!   Begin { name, priority, repeat }
//!   Pause { name }
//!   Resume { name }
//!   End { name }
//!
//! Run with:
//!   cargo run -p clover-hub --example send_gesture_update -- begin blink 10 true
//!   cargo run -p clover-hub --example send_gesture_update -- end blink

use std::env;
use std::time::Duration;
use anyhow::anyhow;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
  let args: Vec<String> = env::args().collect();
  let action = args.get(1).map(|s| s.as_str()).unwrap_or("begin");
  let gesture_name = args.get(2).map(|s| s.as_str()).unwrap_or("blink");

  let payload_json = match action.to_lowercase().as_str() {
    "begin" => {
      let priority: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);
      let repeat: bool = args.get(4).map(|s| s == "true" || s == "1").unwrap_or(false);
      format!(
        r#"{{"Begin":{{"name":"{gesture_name}","priority":{priority},"repeat":{repeat}}}}}"#
      )
    }
    "pause" => format!(r#"{{"Pause":{{"name":"{gesture_name}"}}}}"#),
    "resume" => format!(r#"{{"Resume":{{"name":"{gesture_name}"}}}}"#),
    "end" => format!(r#"{{"End":{{"name":"{gesture_name}"}}}}"#),
    other => {
      eprintln!("Unknown action '{other}'. Supported: begin, pause, resume, end");
      std::process::exit(1);
    }
  };

  println!("Sending gesture update to Zenoh: {payload_json}");

  let session = zenoh::open(zenoh::Config::default())
    .await
    .map_err(|e| anyhow!("Failed to open Zenoh session: {e}"))?;

  let instance_id = env::var("CLOVER_INSTANCE_ID").unwrap_or_else(|_| "*".to_string());
  let key_expr = format!("com/reboot-codes/clover/hub/{instance_id}/modman/gestures/update");
  let replies = session
    .get(&key_expr)
    .payload(payload_json)
    .await
    .map_err(|e| anyhow!("Query failed: {e}"))?;

  match tokio::time::timeout(Duration::from_secs(2), replies.recv_async()).await {
    Ok(Ok(reply)) => match reply.into_result() {
      Ok(sample) => {
        let reply_text = sample.payload().try_to_string().unwrap_or_default();
        println!("Response from Gesture Engine: {reply_text}");
      }
      Err(err) => eprintln!("Error reply: {err:?}"),
    },
    Ok(Err(_)) => eprintln!("No response from gesture engine!"),
    Err(_) => eprintln!("Timed out waiting for gesture engine response!"),
  }

  session.close().await.map_err(|e| anyhow!("Close error: {e}"))?;
  Ok(())
}
