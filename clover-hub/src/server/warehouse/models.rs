use super::{
  auth::{
    AuthPatchState,
    NodesPatchState,
  },
  config::models::Config,
  repos::models::Manifest,
  zenoh_router::ZenohRouterManager,
};
use std::{
  collections::HashMap,
  path::PathBuf,
  sync::Arc,
};
use tokio::sync::{
  oneshot,
  Mutex,
};

#[derive(Debug, Clone)]
pub struct WarehouseStore {
  pub repos: Arc<Mutex<HashMap<String, Manifest>>>,
  pub config: Arc<Mutex<Config>>,
  pub config_file_path: Arc<Mutex<Option<PathBuf>>>,
  pub auth_state: Arc<Mutex<AuthPatchState>>,
  pub nodes_state: Arc<Mutex<NodesPatchState>>,
  pub pending_confirmations: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
  pub zenoh_router: Arc<Mutex<Option<Arc<ZenohRouterManager>>>>,
}

impl WarehouseStore {
  pub fn new(optional_config: Option<Config>) -> Self {
    let config = match optional_config {
      Some(cfg) => cfg,
      None => Config::default(),
    };

    WarehouseStore {
      repos: Arc::new(Mutex::new(HashMap::new())),
      config: Arc::new(Mutex::new(config)),
      config_file_path: Arc::new(Mutex::new(None)),
      auth_state: Arc::new(Mutex::new(AuthPatchState::default())),
      nodes_state: Arc::new(Mutex::new(NodesPatchState::default())),
      pending_confirmations: Arc::new(Mutex::new(HashMap::new())),
      zenoh_router: Arc::new(Mutex::new(None)),
    }
  }
}
