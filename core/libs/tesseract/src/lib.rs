//! # Tesseract
//!
//! Application-side Rust SDK for C.L.O.V.E.R. apps running under AppDaemon.
//!
//! Tesseract provides:
//! - [`TesseractStorage`]: Resolves the app's `/clover/{data,config,cache}` directories and
//!   read-only `/clover/credentials.json` file (overridable via `CLOVER_*` env vars).
//! - [`AppCredentials`]: Parses the read-only credentials & compiled entitlements file
//!   mounted by AppDaemon.
//! - [`TesseractClient`]: Connects to the CloverHub Zenoh mesh using the app's scoped
//!   credentials, publishes [`polaris::PolarisTreeUpdate`]s to SystemUI, subscribes to
//!   [`polaris::PolarisUiEvent`]s, and dispatches [`OpenUrlRequest`]s.
//!
//! ## Zenoh Endpoints
//!
//! ### Publishers
//! - [`polaris_tree_key`]: Publishes [`PolarisTreeUpdate`]
//! - [`open_url_key`]: Publishes [`OpenUrlRequest`]
//!
//! ### Subscribers
//! - [`polaris_event_key`]: Receives [`PolarisUiEvent`]

use polaris::{
  PolarisTreeUpdate,
  PolarisUiEvent,
  PolarisWidget,
};
use serde::{
  de::DeserializeOwned,
  Deserialize,
  Serialize,
};
use std::path::{
  Path,
  PathBuf,
};
use thiserror::Error;
use zenoh::Config as ZenohConfig;

pub use carbon_fiber;
pub use polaris;

/// Errors returned by the Tesseract SDK.
#[derive(Debug, Error)]
pub enum TesseractError {
  #[error("I/O error: {0}")]
  Io(#[from] std::io::Error),
  #[error("JSON serialization error: {0}")]
  Json(#[from] serde_json::Error),
  #[error("Zenoh error: {0}")]
  Zenoh(String),
}

/// Read-only credentials and compiled entitlements mounted at `/clover/credentials.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppCredentials {
  pub instance_id: String,
  pub app_id: String,
  pub auth_id: String,
  pub api_key: String,
  pub zenoh_endpoint: String,
  #[serde(default)]
  pub entitlements: Vec<String>,
}

impl AppCredentials {
  /// Loads and parses credentials from a JSON file path.
  pub fn from_file(path: impl AsRef<Path>) -> Result<Self, TesseractError> {
    let raw = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
  }

  /// Checks whether the mounted entitlements grant `scope` (supports `*` and `prefix:*`).
  pub fn has_entitlement(&self, scope: &str) -> bool {
    self.entitlements.iter().any(|granted| {
      if granted == "*" || granted == scope {
        return true;
      }
      if let Some(prefix) = granted.strip_suffix(":*") {
        return scope == prefix || scope.starts_with(&format!("{prefix}:"));
      }
      false
    })
  }
}

/// Per-app storage directories resolved from `CLOVER_*` environment variables
/// or the standard container mount points under `/clover`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TesseractStorage {
  pub data_dir: PathBuf,
  pub config_dir: PathBuf,
  pub cache_dir: PathBuf,
  pub credentials_file: PathBuf,
}

impl TesseractStorage {
  /// Resolves storage paths from environment variables (`CLOVER_DATA_DIR`,
  /// `CLOVER_CONFIG_DIR`, `CLOVER_CACHE_DIR`, `CLOVER_CREDENTIALS_FILE`) with
  /// container defaults (`/clover/data`, `/clover/config`, `/clover/cache`,
  /// `/clover/credentials.json`).
  pub fn from_env() -> Self {
    Self {
      data_dir: PathBuf::from(
        std::env::var("CLOVER_DATA_DIR").unwrap_or_else(|_| "/clover/data".to_string()),
      ),
      config_dir: PathBuf::from(
        std::env::var("CLOVER_CONFIG_DIR").unwrap_or_else(|_| "/clover/config".to_string()),
      ),
      cache_dir: PathBuf::from(
        std::env::var("CLOVER_CACHE_DIR").unwrap_or_else(|_| "/clover/cache".to_string()),
      ),
      credentials_file: PathBuf::from(
        std::env::var("CLOVER_CREDENTIALS_FILE")
          .unwrap_or_else(|_| "/clover/credentials.json".to_string()),
      ),
    }
  }

  /// Loads the app's read-only [`AppCredentials`] from `credentials_file`.
  pub fn load_credentials(&self) -> Result<AppCredentials, TesseractError> {
    AppCredentials::from_file(&self.credentials_file)
  }

  /// Returns the path to a file inside `/clover/data`.
  pub fn data_path(&self, rel: impl AsRef<Path>) -> PathBuf {
    self.data_dir.join(rel)
  }

  /// Returns the path to a file inside `/clover/config`.
  pub fn config_path(&self, rel: impl AsRef<Path>) -> PathBuf {
    self.config_dir.join(rel)
  }

  /// Returns the path to a file inside `/clover/cache`.
  pub fn cache_path(&self, rel: impl AsRef<Path>) -> PathBuf {
    self.cache_dir.join(rel)
  }

  /// Reads and deserializes a JSON config file from `config_dir`.
  pub fn load_json_config<T: DeserializeOwned>(&self, filename: &str) -> Result<T, TesseractError> {
    let raw = std::fs::read_to_string(self.config_path(filename))?;
    Ok(serde_json::from_str(&raw)?)
  }

  /// Serializes and writes a JSON config file into `config_dir`.
  pub fn save_json_config<T: Serialize>(&self, filename: &str, value: &T) -> Result<(), TesseractError> {
    std::fs::create_dir_all(&self.config_dir)?;
    let raw = serde_json::to_string_pretty(value)?;
    std::fs::write(self.config_path(filename), raw)?;
    Ok(())
  }
}

/// Top-level entrypoint helpers for Tesseract.
pub struct Tesseract;

impl Tesseract {
  /// Returns [`TesseractStorage`] resolved for the current app container.
  pub fn storage() -> TesseractStorage {
    TesseractStorage::from_env()
  }
}

/// Returns the Zenoh key expression where an app publishes its Polaris widget tree.
pub fn polaris_tree_key(instance_id: &str, app_id: &str) -> String {
  format!("com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/{app_id}/tree")
}

/// Returns the Zenoh key expression where `view_manager` publishes Polaris UI events for an app.
pub fn polaris_event_key(instance_id: &str, app_id: &str) -> String {
  format!("com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/polaris/ui/event")
}

/// Request payload published to [`open_url_key`] (`.../appdaemon/open-url`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenUrlRequest {
  pub app_id: String,
  pub url: String,
}

/// Returns the Zenoh key expression for `open-url` requests.
pub fn open_url_key(instance_id: &str) -> String {
  format!("com/reboot-codes/clover/hub/{instance_id}/appdaemon/open-url")
}

/// Connected Zenoh client for a Clover application.
pub struct TesseractClient {
  pub session: zenoh::Session,
  pub credentials: AppCredentials,
  pub storage: TesseractStorage,
}

impl TesseractClient {
  /// Connects to the CloverHub Zenoh mesh using the mounted [`AppCredentials`].
  pub async fn connect_from_env() -> Result<Self, TesseractError> {
    let storage = TesseractStorage::from_env();
    let credentials = storage.load_credentials()?;
    Self::connect(credentials, storage).await
  }

  /// Connects to the CloverHub Zenoh mesh with explicit `credentials` and `storage`.
  pub async fn connect(
    credentials: AppCredentials,
    storage: TesseractStorage,
  ) -> Result<Self, TesseractError> {
    let mut cfg = ZenohConfig::default();
    cfg
      .insert_json5("mode", "\"client\"")
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;
    cfg
      .insert_json5(
        "connect/endpoints",
        &serde_json::to_string(&vec![&credentials.zenoh_endpoint])?,
      )
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;
    cfg
      .insert_json5(
        "transport/auth/usrpwd/user",
        &serde_json::to_string(&credentials.auth_id)?,
      )
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;
    cfg
      .insert_json5(
        "transport/auth/usrpwd/password",
        &serde_json::to_string(&credentials.api_key)?,
      )
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;

    let session = zenoh::open(cfg)
      .await
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;

    Ok(Self {
      session,
      credentials,
      storage,
    })
  }

  /// Publishes a full [`PolarisWidget`] tree to SystemUI for rendering in the app's viewport.
  pub async fn publish_polaris_tree(&self, root: PolarisWidget) -> Result<(), TesseractError> {
    let key = polaris_tree_key(&self.credentials.instance_id, &self.credentials.app_id);
    let update = PolarisTreeUpdate::Replace {
      app_id: self.credentials.app_id.clone(),
      root,
    };
    let payload = serde_json::to_string(&update)?;
    self
      .session
      .put(&key, payload)
      .await
      .map_err(|e| TesseractError::Zenoh(e.to_string()))
  }

  /// Subscribes to [`PolarisUiEvent`]s emitted by SystemUI for this app.
  pub async fn subscribe_polaris_events(
    &self,
  ) -> Result<
    zenoh::pubsub::Subscriber<zenoh::handlers::FifoChannelHandler<zenoh::sample::Sample>>,
    TesseractError,
  > {
    let key = polaris_event_key(&self.credentials.instance_id, &self.credentials.app_id);
    self
      .session
      .declare_subscriber(&key)
      .await
      .map_err(|e| TesseractError::Zenoh(e.to_string()))
  }

  /// Sends a URL/URI to AppDaemon's `open-url` router (with Spanner fallback).
  pub async fn open_url(&self, url: &str) -> Result<(), TesseractError> {
    let key = open_url_key(&self.credentials.instance_id);
    let req = OpenUrlRequest {
      app_id: self.credentials.app_id.clone(),
      url: url.to_string(),
    };
    let payload = serde_json::to_string(&req)?;
    self
      .session
      .put(&key, payload)
      .await
      .map_err(|e| TesseractError::Zenoh(e.to_string()))
  }

  /// Helper to deserialize a [`PolarisUiEvent`] from a received Zenoh sample.
  pub fn decode_polaris_event(sample: &zenoh::sample::Sample) -> Result<PolarisUiEvent, TesseractError> {
    let raw = sample
      .payload()
      .try_to_string()
      .map_err(|e| TesseractError::Zenoh(e.to_string()))?;
    Ok(serde_json::from_str(raw.as_ref())?)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_storage_config_and_credentials_roundtrip() {
    let root = std::env::temp_dir().join(format!("clover-tesseract-test-{}", std::process::id()));
    let storage = TesseractStorage {
      data_dir: root.join("data"),
      config_dir: root.join("config"),
      cache_dir: root.join("cache"),
      credentials_file: root.join("credentials.json"),
    };
    std::fs::create_dir_all(&root).unwrap();

    let creds = AppCredentials {
      instance_id: "inst-1".to_string(),
      app_id: "com.example.demo".to_string(),
      auth_id: "app-demo".to_string(),
      api_key: "tok-123".to_string(),
      zenoh_endpoint: "tcp/127.0.0.1:6699".to_string(),
      entitlements: vec!["modules:sense:*".to_string()],
    };
    std::fs::write(
      &storage.credentials_file,
      serde_json::to_string_pretty(&creds).unwrap(),
    )
    .unwrap();

    let loaded = storage.load_credentials().unwrap();
    assert_eq!(loaded, creds);
    assert!(loaded.has_entitlement("modules:sense:blinkie"));
    assert!(!loaded.has_entitlement("modules:command:blinkie"));

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct DemoCfg {
      gain: u32,
    }
    storage.save_json_config("settings.json", &DemoCfg { gain: 42 }).unwrap();
    let cfg: DemoCfg = storage.load_json_config("settings.json").unwrap();
    assert_eq!(cfg, DemoCfg { gain: 42 });

    assert_eq!(
      polaris_tree_key("inst-1", "com.example.demo"),
      "com/reboot-codes/clover/hub/inst-1/renderer/polaris/com.example.demo/tree"
    );
    assert_eq!(
      polaris_event_key("inst-1", "com.example.demo"),
      "com/reboot-codes/clover/hub/inst-1/appdaemon/apps/com.example.demo/polaris/ui/event"
    );

    let _ = std::fs::remove_dir_all(&root);
  }
}
