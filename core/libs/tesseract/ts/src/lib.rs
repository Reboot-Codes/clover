use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use tesseract::polaris::PolarisWidget;
use tesseract::{AppCredentials, TesseractClient, TesseractStorage};
use tokio::sync::Mutex;
use zenoh::handlers::FifoChannelHandler;
use zenoh::pubsub::Subscriber;
use zenoh::sample::Sample;

type ZenohSub = Subscriber<FifoChannelHandler<Sample>>;

#[napi(object)]
#[derive(Clone, Serialize)]
pub struct StoragePathsDto {
  pub data_dir: String,
  pub config_dir: String,
  pub cache_dir: String,
  pub credentials_file: String,
}

#[napi(object)]
#[derive(Clone, Serialize)]
pub struct ZenohSampleDto {
  pub key_expr: String,
  pub payload: String,
}

fn to_napi_err(e: impl std::fmt::Display) -> napi::Error {
  napi::Error::from_reason(e.to_string())
}

#[napi]
pub fn storage_from_env() -> StoragePathsDto {
  let s = TesseractStorage::from_env();
  StoragePathsDto {
    data_dir: s.data_dir.to_string_lossy().to_string(),
    config_dir: s.config_dir.to_string_lossy().to_string(),
    cache_dir: s.cache_dir.to_string_lossy().to_string(),
    credentials_file: s.credentials_file.to_string_lossy().to_string(),
  }
}

#[napi]
pub fn load_credentials_json(path: String) -> Result<String> {
  let creds = AppCredentials::from_file(&path).map_err(to_napi_err)?;
  serde_json::to_string(&creds).map_err(to_napi_err)
}

#[napi]
pub fn has_entitlement(entitlements: Vec<String>, scope: String) -> bool {
  let creds = AppCredentials {
    instance_id: String::new(),
    app_id: String::new(),
    auth_id: String::new(),
    api_key: String::new(),
    zenoh_endpoint: String::new(),
    entitlements,
  };
  creds.has_entitlement(&scope)
}

#[napi]
pub async fn connect(credentials_json: Option<String>) -> Result<NativeAppHandle> {
  let client = match credentials_json {
    Some(raw) => {
      let creds: AppCredentials = serde_json::from_str(&raw).map_err(to_napi_err)?;
      let storage = TesseractStorage::from_env();
      TesseractClient::connect(creds, storage)
        .await
        .map_err(to_napi_err)?
    }
    None => TesseractClient::connect_from_env()
      .await
      .map_err(to_napi_err)?,
  };

  Ok(NativeAppHandle {
    client: Arc::new(client),
    polaris_sub: Arc::new(Mutex::new(None)),
    subscriptions: Arc::new(Mutex::new(HashMap::new())),
    next_sub_id: Arc::new(AtomicU32::new(1)),
  })
}

#[napi]
pub struct NativeAppHandle {
  client: Arc<TesseractClient>,
  polaris_sub: Arc<Mutex<Option<ZenohSub>>>,
  subscriptions: Arc<Mutex<HashMap<u32, Arc<Mutex<ZenohSub>>>>>,
  next_sub_id: Arc<AtomicU32>,
}

impl NativeAppHandle {
  fn instance_id(&self) -> &str {
    &self.client.credentials.instance_id
  }

  fn hub_prefix(&self) -> String {
    format!("com/reboot-codes/clover/hub/{}", self.instance_id())
  }

  async fn query_first_json(&self, key_expr: &str, payload: Option<String>) -> Result<String> {
    let mut builder = self.client.session.get(key_expr);
    if let Some(p) = payload {
      builder = builder.payload(p);
    }
    let replies = builder.await.map_err(to_napi_err)?;
    let reply = tokio::time::timeout(Duration::from_secs(5), replies.recv_async())
      .await
      .map_err(|_| napi::Error::from_reason(format!("Query timed out on {key_expr}")))?
      .map_err(|e| napi::Error::from_reason(format!("No reply on {key_expr}: {e}")))?;
    match reply.result() {
      Ok(sample) => Ok(
        sample
          .payload()
          .try_to_string()
          .map_err(to_napi_err)?
          .to_string(),
      ),
      Err(err) => Err(napi::Error::from_reason(
        err.payload()
          .try_to_string()
          .map(|s| s.to_string())
          .unwrap_or_else(|_| "Zenoh query error".to_string()),
      )),
    }
  }
}

#[napi]
impl NativeAppHandle {
  #[napi]
  pub fn credentials_json(&self) -> Result<String> {
    serde_json::to_string(&self.client.credentials).map_err(to_napi_err)
  }

  #[napi]
  pub fn storage_paths(&self) -> StoragePathsDto {
    StoragePathsDto {
      data_dir: self.client.storage.data_dir.to_string_lossy().to_string(),
      config_dir: self.client.storage.config_dir.to_string_lossy().to_string(),
      cache_dir: self.client.storage.cache_dir.to_string_lossy().to_string(),
      credentials_file: self.client.storage.credentials_file.to_string_lossy().to_string(),
    }
  }

  #[napi]
  pub async fn publish_polaris_tree_json(&self, widget_json: String) -> Result<()> {
    let root: PolarisWidget = serde_json::from_str(&widget_json).map_err(to_napi_err)?;
    self
      .client
      .publish_polaris_tree(root)
      .await
      .map_err(to_napi_err)
  }

  #[napi]
  pub async fn next_polaris_event_json(&self) -> Result<Option<String>> {
    let mut guard = self.polaris_sub.lock().await;
    if guard.is_none() {
      let sub = self
        .client
        .subscribe_polaris_events()
        .await
        .map_err(to_napi_err)?;
      *guard = Some(sub);
    }
    let Some(sub) = guard.as_ref() else {
      return Ok(None);
    };
    match sub.recv_async().await {
      Ok(sample) => {
        let evt = TesseractClient::decode_polaris_event(&sample).map_err(to_napi_err)?;
        let json = serde_json::to_string(&evt).map_err(to_napi_err)?;
        Ok(Some(json))
      }
      Err(_) => Ok(None),
    }
  }

  #[napi]
  pub async fn zenoh_put(&self, key_expr: String, payload: String) -> Result<()> {
    self
      .client
      .session
      .put(&key_expr, payload)
      .await
      .map_err(to_napi_err)
  }

  #[napi]
  pub async fn zenoh_query(
    &self,
    key_expr: String,
    payload: Option<String>,
    timeout_ms: Option<u32>,
  ) -> Result<Vec<ZenohSampleDto>> {
    let mut builder = self.client.session.get(&key_expr);
    if let Some(p) = payload {
      builder = builder.payload(p);
    }
    let replies = builder.await.map_err(to_napi_err)?;
    let timeout = Duration::from_millis(timeout_ms.unwrap_or(3000) as u64);
    let mut out = Vec::new();
    while let Ok(Ok(reply)) = tokio::time::timeout(timeout, replies.recv_async()).await {
      if let Ok(sample) = reply.result() {
        let payload = sample
          .payload()
          .try_to_string()
          .map(|s| s.to_string())
          .unwrap_or_default();
        out.push(ZenohSampleDto {
          key_expr: sample.key_expr().as_str().to_string(),
          payload,
        });
      }
    }
    Ok(out)
  }

  #[napi]
  pub async fn open_zenoh_subscription(&self, key_expr: String) -> Result<u32> {
    let sub = self
      .client
      .session
      .declare_subscriber(&key_expr)
      .await
      .map_err(to_napi_err)?;
    let id = self.next_sub_id.fetch_add(1, Ordering::Relaxed);
    self
      .subscriptions
      .lock()
      .await
      .insert(id, Arc::new(Mutex::new(sub)));
    Ok(id)
  }

  #[napi]
  pub async fn next_zenoh_sample(&self, sub_id: u32) -> Result<Option<ZenohSampleDto>> {
    let sub = {
      let map = self.subscriptions.lock().await;
      map.get(&sub_id).cloned()
    };
    let Some(sub) = sub else {
      return Ok(None);
    };
    let guard = sub.lock().await;
    match guard.recv_async().await {
      Ok(sample) => Ok(Some(ZenohSampleDto {
        key_expr: sample.key_expr().as_str().to_string(),
        payload: sample
          .payload()
          .try_to_string()
          .map(|s| s.to_string())
          .unwrap_or_default(),
      })),
      Err(_) => Ok(None),
    }
  }

  #[napi]
  pub async fn close_zenoh_subscription(&self, sub_id: u32) -> Result<()> {
    self.subscriptions.lock().await.remove(&sub_id);
    Ok(())
  }

  #[napi]
  pub async fn open_url(&self, url: String) -> Result<()> {
    self.client.open_url(&url).await.map_err(to_napi_err)
  }

  #[napi]
  pub async fn register_url_handlers(&self, patterns: Vec<String>) -> Result<()> {
    let key = format!("{}/appdaemon/open-url/register", self.hub_prefix());
    let payload = serde_json::json!({
      "app_id": self.client.credentials.app_id,
      "patterns": patterns,
    })
    .to_string();
    self
      .client
      .session
      .put(&key, payload)
      .await
      .map_err(to_napi_err)
  }

  #[napi]
  pub async fn list_modules_json(&self) -> Result<String> {
    let key = format!("{}/modman/modules/all", self.hub_prefix());
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn get_module_json(&self, module_id: String) -> Result<String> {
    let key = format!("{}/modman/modules/by-id/{module_id}", self.hub_prefix());
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn sense_component_json(&self, module_id: String, component_id: String) -> Result<String> {
    let key = format!(
      "{}/modman/components/by-id/{module_id}/{component_id}/sense",
      self.hub_prefix()
    );
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn command_component_json(
    &self,
    module_id: String,
    component_id: String,
    target_json: String,
  ) -> Result<()> {
    let key = format!(
      "{}/modman/components/by-id/{module_id}/{component_id}/command",
      self.hub_prefix()
    );
    self
      .client
      .session
      .put(&key, target_json)
      .await
      .map_err(to_napi_err)
  }

  #[napi]
  pub async fn list_gestures_json(&self) -> Result<String> {
    let key = format!("{}/modman/gestures/all", self.hub_prefix());
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn active_gestures_json(&self) -> Result<String> {
    let key = format!("{}/modman/gestures/active", self.hub_prefix());
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn send_gesture_update_json(&self, cmd_json: String) -> Result<String> {
    let key = format!("{}/modman/gestures/update", self.hub_prefix());
    self.query_first_json(&key, Some(cmd_json)).await
  }

  #[napi]
  pub async fn list_apps_json(&self) -> Result<String> {
    let key = format!("{}/appdaemon/apps/all", self.hub_prefix());
    self.query_first_json(&key, None).await
  }

  #[napi]
  pub async fn control_app(&self, app_id: String, action: String, activity: Option<String>) -> Result<()> {
    let key = format!("{}/appdaemon/apps/{app_id}/launch", self.hub_prefix());
    let payload = serde_json::json!({
      "action": action,
      "activity": activity,
    })
    .to_string();
    self
      .client
      .session
      .put(&key, payload)
      .await
      .map_err(to_napi_err)
  }

  #[napi]
  pub async fn list_nodes_json(&self) -> Result<String> {
    let key = format!("{}/warehouse/config/nodes", self.hub_prefix());
    let payload = serde_json::json!({
      "action": "list",
      "api_key": self.client.credentials.api_key,
    })
    .to_string();
    self.query_first_json(&key, Some(payload)).await
  }

  #[napi]
  pub async fn restart_node_json(&self, node_id: String) -> Result<String> {
    let key = format!("{}/warehouse/config/node/{node_id}/restart", self.hub_prefix());
    let payload = serde_json::json!({
      "api_key": self.client.credentials.api_key,
    })
    .to_string();
    self.query_first_json(&key, Some(payload)).await
  }

  #[napi]
  pub async fn list_themes_json(&self) -> Result<String> {
    let key = format!("{}/warehouse/config/themes", self.hub_prefix());
    self.query_first_json(&key, Some("{}".to_string())).await
  }
}
