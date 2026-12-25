//! # Managed Zenoh Router (`zenohd`) Lifecycle
//!
//! Spawns, monitors, restarts, and stops the local `zenohd` router process for
//! a Dominant CloverHub node so `zenoh-router-auth.json5` (`auth_usrpwd` and
//! `access_control` ACLs) can be enforced and reloaded whenever keys change.

use std::path::PathBuf;
use std::process::{
  Child,
  Command,
};
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tracing::{
  info,
  warn,
};

/// Manages an owned `zenohd` child process bound to `port` for a CloverHub instance.
#[derive(Debug)]
pub struct ZenohRouterManager {
  data_dir: PathBuf,
  port: u16,
  child: Arc<Mutex<Option<Child>>>,
}

impl ZenohRouterManager {
  /// Creates a new manager targeting `{data_dir}/zenoh-router-auth.json5` on `port`.
  pub fn new(data_dir: impl Into<PathBuf>, port: u16) -> Self {
    Self {
      data_dir: data_dir.into(),
      port,
      child: Arc::new(Mutex::new(None)),
    }
  }

  async fn is_port_listening(&self) -> bool {
    TcpStream::connect(("127.0.0.1", self.port)).await.is_ok()
  }

  async fn spawn_process(&self) -> anyhow::Result<Child> {
    let bin = std::env::var("CLOVER_ZENOHD_BIN").unwrap_or_else(|_| "zenohd".to_string());
    let listen = format!("tcp/0.0.0.0:{}", self.port);
    let auth_cfg = self.data_dir.join("zenoh-router-auth.json5");

    let mut cmd = Command::new(&bin);
    if auth_cfg.exists() {
      cmd.arg("-c").arg(&auth_cfg);
    }
    cmd
      .arg("-l")
      .arg(&listen)
      .arg("--adminspace-permissions")
      .arg("rw")
      .arg("--cfg=adminspace/enabled:true")
      .arg("--cfg=adminspace/permissions/read:true")
      .arg("--cfg=adminspace/permissions/write:true");

    let child = cmd.spawn()?;
    for _ in 0..30 {
      if self.is_port_listening().await {
        // Give zenohd routing/broker threads a brief moment to settle after binding TCP.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        return Ok(child);
      }
      tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    warn!("Spawned `{bin}` on {listen}, but port readiness check timed out after 3s");
    Ok(child)
  }

  /// Ensures a `zenohd` router is listening on `self.port`.
  ///
  /// Returns `Ok(true)` if CloverHub spawned and owns `zenohd`, or `Ok(false)` if
  /// an external `zenohd` was already listening on that port.
  pub async fn ensure_started(&self) -> anyhow::Result<bool> {
    let mut guard = self.child.lock().await;
    if guard.is_some() {
      return Ok(true);
    }
    if self.is_port_listening().await {
      info!(
        "External zenohd already listening on port {}; skipping managed spawn.",
        self.port
      );
      return Ok(false);
    }

    info!("Starting managed zenohd router on port {}...", self.port);
    let child = self.spawn_process().await?;
    *guard = Some(child);
    info!("Managed zenohd router ready on port {}.", self.port);
    Ok(true)
  }

  /// Restarts the managed `zenohd` process so updated `zenoh-router-auth.json5`
  /// credentials and ACLs take effect. No-op if using an external `zenohd`.
  pub async fn restart(&self) -> anyhow::Result<()> {
    let mut guard = self.child.lock().await;
    let Some(mut old) = guard.take() else {
      return Ok(());
    };
    info!("Restarting managed zenohd router to reload auth/ACLs...");
    let _ = old.kill();
    let _ = old.wait();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let new_child = self.spawn_process().await?;
    *guard = Some(new_child);
    info!("Managed zenohd router restarted.");
    Ok(())
  }

  /// Terminates the managed `zenohd` process on CloverHub shutdown.
  pub async fn stop(&self) {
    let mut guard = self.child.lock().await;
    if let Some(mut child) = guard.take() {
      info!("Stopping managed zenohd router...");
      let _ = child.kill();
      let _ = child.wait();
    }
  }
}
