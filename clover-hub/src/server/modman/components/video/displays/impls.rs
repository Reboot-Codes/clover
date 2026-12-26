use super::models::{
  PhysicalDisplayComponent,
  VirtualDisplayComponent,
};
use crate::server::modman::{
  components::models::CloverComponentTrait,
  models::store::ModManStore,
};
use std::sync::Arc;
use std::time::Duration;
use tracing::{
  debug,
  info,
};
use crate::utils::ZenohQueryExt;

async fn wait_for_renderer(
  session: &zenoh::Session,
  renderer_evt_id: &str,
  component_id: &str,
) -> Result<(), anyhow::Error> {
  let status_topic = format!("{renderer_evt_id}/status");
  debug!("Display component {component_id} waiting for renderer on {status_topic}...");

  match session
    .wait_for_status(
      &status_topic,
      Duration::from_millis(250),
      Some(Duration::from_secs(15)),
      |status| status.starts_with("ready"),
    )
    .await
  {
    Ok(status) => {
      info!("Renderer ready ({status}) for display component {component_id}");
      Ok(())
    }
    Err(e) => Err(anyhow::anyhow!(
      "Timed out after 15s waiting for renderer to initialize for display component {component_id}: {e}"
    )),
  }
}

impl CloverComponentTrait for PhysicalDisplayComponent {
  async fn init(
    &mut self,
    store: Arc<ModManStore>,
    _module_id: &str,
    component_id: &str,
    session: Arc<zenoh::Session>,
  ) -> Result<(), anyhow::Error> {
    info!("Initializing PhysicalDisplayComponent {component_id}...");
    wait_for_renderer(&session, &store.renderer_evt_id(), component_id).await?;
    debug!("PhysicalDisplayComponent {component_id} initialized successfully.");
    Ok(())
  }

  async fn deinit(
    &mut self,
    _store: Arc<ModManStore>,
    _module_id: &str,
    component_id: &str,
    _session: Arc<zenoh::Session>,
  ) -> Result<(), anyhow::Error> {
    info!("Deinitializing PhysicalDisplayComponent {component_id}...");
    Ok(())
  }
}

impl CloverComponentTrait for VirtualDisplayComponent {
  async fn init(
    &mut self,
    store: Arc<ModManStore>,
    _module_id: &str,
    component_id: &str,
    session: Arc<zenoh::Session>,
  ) -> Result<(), anyhow::Error> {
    info!("Initializing VirtualDisplayComponent {component_id}...");
    wait_for_renderer(&session, &store.renderer_evt_id(), component_id).await?;
    debug!("VirtualDisplayComponent {component_id} initialized successfully.");
    Ok(())
  }

  async fn deinit(
    &mut self,
    _store: Arc<ModManStore>,
    _module_id: &str,
    component_id: &str,
    _session: Arc<zenoh::Session>,
  ) -> Result<(), anyhow::Error> {
    info!("Deinitializing VirtualDisplayComponent {component_id}...");
    Ok(())
  }
}
