use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use tesseract::polaris::PolarisWidget;
use tesseract::{AppCredentials, TesseractClient, TesseractStorage};
use tokio::runtime::Runtime;
use tokio::sync::Mutex;
use zenoh::handlers::FifoChannelHandler;
use zenoh::pubsub::Subscriber;
use zenoh::sample::Sample;

type ZenohSub = Subscriber<FifoChannelHandler<Sample>>;

fn to_py_err(e: impl std::fmt::Display) -> PyErr {
  PyRuntimeError::new_err(e.to_string())
}

#[pyclass]
pub struct NativeAppHandle {
  rt: Arc<Runtime>,
  client: Arc<TesseractClient>,
  polaris_sub: Arc<Mutex<Option<ZenohSub>>>,
  subscriptions: Arc<Mutex<HashMap<u32, Arc<Mutex<ZenohSub>>>>>,
  next_sub_id: Arc<AtomicU32>,
}

impl NativeAppHandle {
  fn hub_prefix(&self) -> String {
    format!("com/reboot-codes/clover/hub/{}", self.client.credentials.instance_id)
  }

  fn query_first_json(&self, key_expr: &str, payload: Option<String>) -> PyResult<String> {
    let client = self.client.clone();
    let key = key_expr.to_string();
    self.rt.block_on(async move {
      let mut builder = client.session.get(&key);
      if let Some(p) = payload {
        builder = builder.payload(p);
      }
      let replies = builder.await.map_err(to_py_err)?;
      let reply = tokio::time::timeout(Duration::from_secs(5), replies.recv_async())
        .await
        .map_err(|_| PyRuntimeError::new_err(format!("Query timed out on {key}")))?
        .map_err(|e| PyRuntimeError::new_err(format!("No reply on {key}: {e}")))?;
      match reply.result() {
        Ok(sample) => Ok(
          sample
            .payload()
            .try_to_string()
            .map_err(to_py_err)?
            .to_string(),
        ),
        Err(err) => Err(PyRuntimeError::new_err(
          err.payload()
            .try_to_string()
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "Zenoh query error".to_string()),
        )),
      }
    })
  }
}

#[pymethods]
impl NativeAppHandle {
  fn credentials_json(&self) -> PyResult<String> {
    serde_json::to_string(&self.client.credentials).map_err(to_py_err)
  }

  fn storage_paths(&self) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert(
      "data_dir".to_string(),
      self.client.storage.data_dir.to_string_lossy().to_string(),
    );
    map.insert(
      "config_dir".to_string(),
      self.client.storage.config_dir.to_string_lossy().to_string(),
    );
    map.insert(
      "cache_dir".to_string(),
      self.client.storage.cache_dir.to_string_lossy().to_string(),
    );
    map.insert(
      "credentials_file".to_string(),
      self
        .client
        .storage
        .credentials_file
        .to_string_lossy()
        .to_string(),
    );
    map
  }

  fn publish_polaris_tree_json(&self, widget_json: String) -> PyResult<()> {
    let root: PolarisWidget = serde_json::from_str(&widget_json).map_err(to_py_err)?;
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.publish_polaris_tree(root).await })
      .map_err(to_py_err)
  }

  fn next_polaris_event_json(&self, py: Python<'_>) -> PyResult<Option<String>> {
    let rt = self.rt.clone();
    let client = self.client.clone();
    let sub_lock = self.polaris_sub.clone();
    py.allow_threads(move || {
      rt.block_on(async move {
        let mut guard = sub_lock.lock().await;
        if guard.is_none() {
          let sub = client.subscribe_polaris_events().await.map_err(to_py_err)?;
          *guard = Some(sub);
        }
        let Some(sub) = guard.as_ref() else {
          return Ok(None);
        };
        match sub.recv_async().await {
          Ok(sample) => {
            let evt = TesseractClient::decode_polaris_event(&sample).map_err(to_py_err)?;
            Ok(Some(serde_json::to_string(&evt).map_err(to_py_err)?))
          }
          Err(_) => Ok(None),
        }
      })
    })
  }

  fn zenoh_put(&self, key_expr: String, payload: String) -> PyResult<()> {
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.session.put(&key_expr, payload).await })
      .map_err(to_py_err)
  }

  #[pyo3(signature = (key_expr, payload=None, timeout_ms=3000))]
  fn zenoh_query(
    &self,
    key_expr: String,
    payload: Option<String>,
    timeout_ms: u64,
  ) -> PyResult<Vec<(String, String)>> {
    let client = self.client.clone();
    self.rt.block_on(async move {
      let mut builder = client.session.get(&key_expr);
      if let Some(p) = payload {
        builder = builder.payload(p);
      }
      let replies = builder.await.map_err(to_py_err)?;
      let timeout = Duration::from_millis(timeout_ms);
      let mut out = Vec::new();
      while let Ok(Ok(reply)) = tokio::time::timeout(timeout, replies.recv_async()).await {
        if let Ok(sample) = reply.result() {
          let payload = sample
            .payload()
            .try_to_string()
            .map(|s| s.to_string())
            .unwrap_or_default();
          out.push((sample.key_expr().as_str().to_string(), payload));
        }
      }
      Ok(out)
    })
  }

  fn open_zenoh_subscription(&self, key_expr: String) -> PyResult<u32> {
    let client = self.client.clone();
    let subs = self.subscriptions.clone();
    let id = self.next_sub_id.fetch_add(1, Ordering::Relaxed);
    self.rt.block_on(async move {
      let sub = client
        .session
        .declare_subscriber(&key_expr)
        .await
        .map_err(to_py_err)?;
      subs.lock().await.insert(id, Arc::new(Mutex::new(sub)));
      Ok(id)
    })
  }

  fn next_zenoh_sample(&self, py: Python<'_>, sub_id: u32) -> PyResult<Option<(String, String)>> {
    let rt = self.rt.clone();
    let subs = self.subscriptions.clone();
    py.allow_threads(move || {
      rt.block_on(async move {
        let sub = subs.lock().await.get(&sub_id).cloned();
        let Some(sub) = sub else {
          return Ok(None);
        };
        let guard = sub.lock().await;
        match guard.recv_async().await {
          Ok(sample) => Ok(Some((
            sample.key_expr().as_str().to_string(),
            sample
              .payload()
              .try_to_string()
              .map(|s| s.to_string())
              .unwrap_or_default(),
          ))),
          Err(_) => Ok(None),
        }
      })
    })
  }

  fn close_zenoh_subscription(&self, sub_id: u32) -> PyResult<()> {
    let subs = self.subscriptions.clone();
    self.rt.block_on(async move {
      subs.lock().await.remove(&sub_id);
    });
    Ok(())
  }

  fn open_url(&self, url: String) -> PyResult<()> {
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.open_url(&url).await })
      .map_err(to_py_err)
  }

  fn register_url_handlers(&self, patterns: Vec<String>) -> PyResult<()> {
    let key = format!("{}/appdaemon/open-url/register", self.hub_prefix());
    let payload = serde_json::json!({
      "app_id": self.client.credentials.app_id,
      "patterns": patterns,
    })
    .to_string();
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.session.put(&key, payload).await })
      .map_err(to_py_err)
  }

  fn list_modules_json(&self) -> PyResult<String> {
    let key = format!("{}/modman/modules/all", self.hub_prefix());
    self.query_first_json(&key, None)
  }

  fn get_module_json(&self, module_id: String) -> PyResult<String> {
    let key = format!("{}/modman/modules/by-id/{module_id}", self.hub_prefix());
    self.query_first_json(&key, None)
  }

  fn sense_component_json(&self, module_id: String, component_id: String) -> PyResult<String> {
    let key = format!(
      "{}/modman/components/by-id/{module_id}/{component_id}/sense",
      self.hub_prefix()
    );
    self.query_first_json(&key, None)
  }

  fn command_component_json(
    &self,
    module_id: String,
    component_id: String,
    target_json: String,
  ) -> PyResult<()> {
    let key = format!(
      "{}/modman/components/by-id/{module_id}/{component_id}/command",
      self.hub_prefix()
    );
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.session.put(&key, target_json).await })
      .map_err(to_py_err)
  }

  fn list_gestures_json(&self) -> PyResult<String> {
    let key = format!("{}/modman/gestures/all", self.hub_prefix());
    self.query_first_json(&key, None)
  }

  fn active_gestures_json(&self) -> PyResult<String> {
    let key = format!("{}/modman/gestures/active", self.hub_prefix());
    self.query_first_json(&key, None)
  }

  fn send_gesture_update_json(&self, cmd_json: String) -> PyResult<String> {
    let key = format!("{}/modman/gestures/update", self.hub_prefix());
    self.query_first_json(&key, Some(cmd_json))
  }

  fn list_apps_json(&self) -> PyResult<String> {
    let key = format!("{}/appdaemon/apps/all", self.hub_prefix());
    self.query_first_json(&key, None)
  }

  #[pyo3(signature = (app_id, action, activity=None))]
  fn control_app(&self, app_id: String, action: String, activity: Option<String>) -> PyResult<()> {
    let key = format!("{}/appdaemon/apps/{app_id}/launch", self.hub_prefix());
    let payload = serde_json::json!({
      "action": action,
      "activity": activity,
    })
    .to_string();
    let client = self.client.clone();
    self
      .rt
      .block_on(async move { client.session.put(&key, payload).await })
      .map_err(to_py_err)
  }

  fn list_nodes_json(&self) -> PyResult<String> {
    let key = format!("{}/warehouse/config/nodes", self.hub_prefix());
    let payload = serde_json::json!({
      "action": "list",
      "api_key": self.client.credentials.api_key,
    })
    .to_string();
    self.query_first_json(&key, Some(payload))
  }

  fn restart_node_json(&self, node_id: String) -> PyResult<String> {
    let key = format!("{}/warehouse/config/node/{node_id}/restart", self.hub_prefix());
    let payload = serde_json::json!({
      "api_key": self.client.credentials.api_key,
    })
    .to_string();
    self.query_first_json(&key, Some(payload))
  }

  fn list_themes_json(&self) -> PyResult<String> {
    let key = format!("{}/warehouse/config/themes", self.hub_prefix());
    self.query_first_json(&key, Some("{}".to_string()))
  }
}

#[pyfunction]
#[pyo3(signature = (credentials_json=None))]
fn connect(credentials_json: Option<String>) -> PyResult<NativeAppHandle> {
  let rt = Arc::new(Runtime::new().map_err(to_py_err)?);
  let client = rt.block_on(async move {
    match credentials_json {
      Some(raw) => {
        let creds: AppCredentials = serde_json::from_str(&raw).map_err(to_py_err)?;
        let storage = TesseractStorage::from_env();
        TesseractClient::connect(creds, storage)
          .await
          .map_err(to_py_err)
      }
      None => TesseractClient::connect_from_env()
        .await
        .map_err(to_py_err),
    }
  })?;

  Ok(NativeAppHandle {
    rt,
    client: Arc::new(client),
    polaris_sub: Arc::new(Mutex::new(None)),
    subscriptions: Arc::new(Mutex::new(HashMap::new())),
    next_sub_id: Arc::new(AtomicU32::new(1)),
  })
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
  m.add_class::<NativeAppHandle>()?;
  m.add_function(wrap_pyfunction!(connect, m)?)?;
  Ok(())
}
