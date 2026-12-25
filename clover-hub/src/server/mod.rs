//! # CloverHub Server
//!
//! Contains the modular, core logic to run a Clover instance. Process control is found here in [`server_main`].
//!
//! Primary server components in startup order are:
//!
//! - **[`warehouse`]:** Manages external repositories, and handles configuration parsing from them and the base configuration.
//! - **[`modman`]:** Manages communication with non-networked [Modules](modman::models::modules::Module) and their [Components](modman::models::components::CloverComponentMeta).
//! - **[`renderer`]:** Uses graphical acceleration to render and display graphics on any connected [display components](modman::components::video::displays::models::PhysicalDisplayComponent).
//! - **[`inference_engine`]:** Manages Machine Learning models and their respective accelerators.
//! - **[`appd`]:** The Application Daemon (a.k.a. AppDaemon, AppD), handles external Podman applications and utility scripts in coordination with [`warehouse`].
//!
//! Generally, threads spawned here have a similar structure with IPC recv/send sub-threads, and Startup/Shutdown functions. Following this pattern ensures maintainability and ease of use.
//!
//! ## Zenoh API Topology
//!
//! All services communicate asynchronously over an embedded Zenoh network topology scoped by `{instance_id}` (persisted in `config.json`). Multiple host nodes may share the same `instance_id`.
//!
//! | Service | Key Expression | Type | Payload / Schema |
//! |---|---|---|---|
//! | **Instance Status** | `com/reboot-codes/clover/hub/{instance_id}/status` | Queryable | JSON [`InstanceInfo`] |
//! | **Logging** | `com/reboot-codes/clover/hub/{instance_id}/logs` | Pub | JSON [`crate::logging::CloverLogRecord`] |
//! | **Warehouse** | `com/reboot-codes/clover/hub/{instance_id}/warehouse/status` | Pub | `"started"`, `"stopping"` |
//! | **ModMan** | `com/reboot-codes/clover/hub/{instance_id}/modman/status` | Pub | `"started"`, `"stopping"` |
//! | | `.../{instance_id}/modman/modules/all` | Queryable | JSON `Vec<ModuleSummary>` |
//! | | `.../{instance_id}/modman/ports/all` | Queryable | JSON `{"uart": ..., "can_2": ...}` |
//! | | `.../{instance_id}/modman/components/by-type/video/displays/all` | Queryable | JSON `Vec<(String, AnyDisplayComponent)>` |
//! | | `.../{instance_id}/modman/gestures/all` | Queryable | JSON `Vec<GestureSummary>` |
//! | | `.../{instance_id}/modman/gestures/active` | Queryable | JSON `{"foreground": ..., "background": ..., "states": ...}` |
//! | | `.../{instance_id}/modman/gestures/update` | Queryable | JSON `GestureUpdatePayload` |
//! | | `.../{instance_id}/modman/gestures/status` | Pub | JSON `{"gesture_id": ..., "status": ...}` |
//! | **Renderer** | `com/reboot-codes/clover/hub/{instance_id}/renderer/status` | Pub | `"ready:engine"`, `"started"`, `"ready:incomplete"` |
//! | | `.../{instance_id}/modman/components/by-id/{display_id}/display/frame` | Pub | JSON [`modman::components::video::displays::models::DisplayFrameEnvelope`] |
//! | **Inference Engine** | `com/reboot-codes/clover/hub/{instance_id}/inference_engine/status` | Pub | `"ready"`, `"stopping"` |
//! | **AppDaemon** | `com/reboot-codes/clover/hub/{instance_id}/appdaemon/status` | Pub | `"started"`, `"stopping"` |


pub mod appd;
pub mod inference_engine;
pub mod modman;
pub mod renderer;
pub mod warehouse;

use appd::{
  appd_main,
  models::AppDStore,
};
use inference_engine::{
  inference_engine_main,
  InferenceEngineStore,
};
use modman::{
  models::store::ModManStore,
  modman_main,
};
use renderer::{
  renderer_main,
  RendererStore,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  info_span,
  Instrument,
};
use warehouse::{
  models::WarehouseStore,
  setup_warehouse,
  warehouse_main,
};

/// Returns the Zenoh root key prefix for a CloverHub instance:
/// `com/reboot-codes/clover/hub/{instance_id}`.
pub fn hub_instance_prefix(instance_id: &str) -> String {
  format!("com/reboot-codes/clover/hub/{instance_id}")
}

/// Returns the Zenoh key prefix for a specific service on a CloverHub instance:
/// `com/reboot-codes/clover/hub/{instance_id}/{service}`.
pub fn service_evt_id(instance_id: &str, service: &str) -> String {
  format!("com/reboot-codes/clover/hub/{instance_id}/{service}")
}

/// Discovery metadata returned on `com/reboot-codes/clover/hub/{instance_id}/status`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InstanceInfo {
  pub instance_id: String,
  pub instance_name: Option<String>,
  pub host_id: String,
  pub services: Vec<String>,
  pub version: String,
}

async fn start_instance_status_queryable(
  instance_id: String,
  instance_name: Option<String>,
  primary_api_key: String,
  port: u16,
  cancellation_token: CancellationToken,
) {
  let session = match crate::utils::open_zenoh_client(port, Some(("primary", &primary_api_key))).await
  {
    Ok(s) => s,
    Err(e) => {
      tracing::warn!("Failed to open Zenoh session for instance info queryable: {e}");
      return;
    }
  };

  let host_id = session.zid().to_string();
  let key_expr = format!("{}/status", hub_instance_prefix(&instance_id));
  let self_key_expr = "com/reboot-codes/clover/hub/@self/status".to_string();
  let info_payload = InstanceInfo {
    instance_id: instance_id.clone(),
    instance_name,
    host_id,
    services: vec![
      "warehouse".to_string(),
      "modman".to_string(),
      "renderer".to_string(),
      "inference_engine".to_string(),
      "appdaemon".to_string(),
    ],
    version: env!("CARGO_PKG_VERSION").to_string(),
  };

  let Ok(queryable) = session.declare_queryable(&key_expr).await else {
    tracing::warn!("Failed to declare instance info queryable on {key_expr}");
    return;
  };
  let self_queryable = session.declare_queryable(&self_key_expr).await.ok();

  loop {
    tokio::select! {
      _ = cancellation_token.cancelled() => break,
      res = queryable.recv_async() => {
        if let Ok(query) = res {
          if let Ok(json) = serde_json::to_string(&info_payload) {
            let _ = query.reply(query.key_expr().as_str(), json).await;
          }
        }
      }
      res = async {
        match &self_queryable {
          Some(q) => q.recv_async().await,
          None => std::future::pending().await,
        }
      } => {
        if let Ok(query) = res {
          if let Ok(json) = serde_json::to_string(&info_payload) {
            let _ = query.reply(query.key_expr().as_str(), json).await;
          }
        }
      }
    }
  }
}

/// Tracks services that are run by the main clover-hub process.
pub struct InitializedService {
  /// Pretty name for the service
  pub name: &'static str,
  /// Triggers this specific service's shutdown loop
  pub shutdown_trigger: CancellationToken,
  /// Acknowledges when this service has completely stopped running
  pub shutdown_ack: CancellationToken,
}

pub fn spawn_cleanup_task(
  global_cancellation_token: CancellationToken,
  services: Vec<InitializedService>,
) -> tokio::task::JoinHandle<()> {
  let shutdown_span = info_span!("server_shutdown");

  tokio::task::spawn(
    async move {
      global_cancellation_token.cancelled().await;
      info!("Server graceful shutdown initiated. Stopping services in reverse order...");

      let services_iter = services.into_iter();

      for service in services_iter.rev() {
        info!("Shutting down {}...", service.name);
        service.shutdown_trigger.cancel();

        match tokio::time::timeout(std::time::Duration::from_secs(5), service.shutdown_ack.cancelled()).await {
          Ok(_) => info!("{} Shutdown Complete", service.name),
          Err(_) => tracing::warn!("{} shutdown timed out after 5s; proceeding with graceful shutdown", service.name),
        }
      }

      info!("Graceful shutdown successful!");
    }
    .instrument(shutdown_span),
  )
}

async fn start_service_restart_queryable(
  instance_id: String,
  primary_api_key: String,
  port: u16,
  restart_tx: tokio::sync::broadcast::Sender<String>,
  cancellation_token: CancellationToken,
) {
  let Ok(session) =
    crate::utils::open_zenoh_client(port, Some(("primary", &primary_api_key))).await
  else {
    return;
  };

  let key_expr = format!("com/reboot-codes/clover/hub/{instance_id}/*/restart");
  let self_key_expr = "com/reboot-codes/clover/hub/@self/*/restart".to_string();
  let Ok(q1) = session.declare_queryable(&key_expr).await else {
    return;
  };
  let q2 = session.declare_queryable(&self_key_expr).await.ok();

  loop {
    let query = tokio::select! {
      _ = cancellation_token.cancelled() => break,
      Ok(q) = q1.recv_async() => q,
      Ok(q) = async {
        match &q2 {
          Some(q) => q.recv_async().await,
          None => std::future::pending().await,
        }
      } => q,
    };
    let ke = query.key_expr().as_str().to_string();
    let parts: Vec<&str> = ke.split('/').collect();
    if parts.len() >= 2 {
      let service = parts[parts.len() - 2].to_string();
      let _ = restart_tx.send(service.clone());
      let _ = query
        .reply(&ke, format!("{{\"ok\":true,\"restarting\":\"{service}\"}}"))
        .await;
    }
  }
}

fn spawn_supervised_service<F, Fut>(
  service_key: &'static str,
  global_cancel: CancellationToken,
  mut restart_rx: tokio::sync::broadcast::Receiver<String>,
  initial_tokens: (CancellationToken, CancellationToken),
  mut runner: F,
) -> tokio::task::JoinHandle<()>
where
  F: FnMut((CancellationToken, CancellationToken)) -> Fut + Send + 'static,
  Fut: std::future::Future<Output = ()> + Send + 'static,
{
  tokio::task::spawn(async move {
    let mut tokens = initial_tokens;
    loop {
      let inner = tokens.clone();
      let mut svc_task = tokio::task::spawn(runner(inner));
      tokio::select! {
        _ = global_cancel.cancelled() => {
          let _ = svc_task.await;
          break;
        }
        _ = &mut svc_task => break,
        Ok(target) = restart_rx.recv() => {
          if target == service_key {
            info!("Restarting `{service_key}` via Zenoh restart request...");
            tokens.0.cancel();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), tokens.1.cancelled()).await;
            svc_task.abort();
            tokens = (CancellationToken::new(), CancellationToken::new());
          }
        }
      }
    }
  })
}

/// Fetches compiled configuration from the Dominant (`@master`) Warehouse node over Zenoh.
pub async fn fetch_master_warehouse_config(
  port: u16,
  master_endpoint: Option<&str>,
) -> Option<warehouse::config::models::Config> {
  let endpoint = master_endpoint
    .map(str::to_string)
    .unwrap_or_else(|| format!("tcp/localhost:{port}"));
  let zenoh_config = crate::utils::configure_zenoh(vec![
    ("connect/endpoints", &format!("[\"{endpoint}\"]")),
    ("mode", "\"client\""),
  ])
  .ok()?;

  let session = zenoh::open(zenoh_config).await.ok()?;
  let replies = session
    .get("com/reboot-codes/clover/hub/@master/warehouse/config")
    .await
    .ok()?;
  let res = tokio::time::timeout(std::time::Duration::from_secs(5), replies.recv_async()).await;
  let cfg = match res {
    Ok(Ok(reply)) => reply
      .result()
      .ok()
      .and_then(|s| s.payload().try_to_string().ok())
      .and_then(|raw| serde_json::from_str::<warehouse::config::models::Config>(&raw).ok()),
    _ => None,
  };
  let _ = session.close().await;
  cfg
}

/// Runs a single CloverHub service standalone (e.g. `clover-hub run modman`),
/// optionally acting as a Submissive node fetching compiled config from `@master`.
pub async fn run_standalone_service(
  service_name: &str,
  data_dir: &String,
  port: u16,
  mirror_displays: bool,
  submissive: bool,
  master_endpoint: Option<String>,
  cancellation_token: CancellationToken,
  server_token: CancellationToken,
) {
  let warehouse_store = WarehouseStore::new(None);
  let mut loaded_from_master = false;

  if service_name != "warehouse" || submissive {
    if let Some(mut cfg) = fetch_master_warehouse_config(port, master_endpoint.as_deref()).await {
      if submissive {
        cfg.node_role = warehouse::config::models::NodeRole::Submissive;
      }
      cfg.data_dir = os_path::OsPath::from(data_dir.clone());
      *warehouse_store.config.lock().await = cfg;
      loaded_from_master = true;
      info!("Standalone `{service_name}` synced configuration from @master Warehouse.");
    }
  }

  if !loaded_from_master {
    let setup_store = Arc::new(warehouse_store.clone());
    if let Err(e) = setup_warehouse(data_dir.clone(), setup_store).await {
      error!("Failed to initialize Warehouse store for standalone `{service_name}`: {e:?}");
      server_token.cancel();
      return;
    }
    if submissive {
      warehouse_store.config.lock().await.node_role =
        warehouse::config::models::NodeRole::Submissive;
    }
  }

  let tokens = (CancellationToken::new(), CancellationToken::new());
  let svc_tokens = tokens.clone();
  let handle = match service_name {
    "warehouse" => tokio::task::spawn(async move {
      warehouse_main(Arc::new(warehouse_store), svc_tokens, port).await;
    }),
    "modman" => {
      let modman_store = ModManStore::new(
        Some(warehouse_store.config.clone()),
        Some(warehouse_store.repos.clone()),
      );
      tokio::task::spawn(async move {
        modman_main(modman_store, svc_tokens, port).await;
      })
    }
    "renderer" => {
      let renderer_store =
        RendererStore::new(Some(warehouse_store.config.clone()), mirror_displays);
      tokio::task::spawn(async move {
        renderer_main(renderer_store, svc_tokens, port).await;
      })
    }
    "inference_engine" | "inference-engine" => {
      let ie_store = InferenceEngineStore::new(Some(warehouse_store.config.clone()));
      tokio::task::spawn(async move {
        inference_engine_main(ie_store, svc_tokens, port).await;
      })
    }
    "appdaemon" => {
      let appd_store = AppDStore::new(Some(warehouse_store.config.clone()));
      tokio::task::spawn(async move {
        appd_main(appd_store, svc_tokens, port).await;
      })
    }
    other => {
      error!("Unknown standalone CloverHub service `{other}`");
      server_token.cancel();
      return;
    }
  };

  cancellation_token.cancelled().await;
  tokens.0.cancel();
  let _ = tokio::time::timeout(std::time::Duration::from_secs(5), tokens.1.cancelled()).await;
  handle.abort();
  server_token.cancel();
}

pub async fn server_main(
  data_dir: &String,
  port: u16,
  mirror_displays: bool,
  cancellation_token: CancellationToken,
  server_token: CancellationToken,
) {
  info!("Starting CloverHub...");

  let warehouse_store = WarehouseStore::new(None);

  // TODO: Let each process run independantly of eachother using nexus
  let warehouse_setup_store = Arc::new(warehouse_store.clone());
  match setup_warehouse(data_dir.clone(), warehouse_setup_store).await {
    Ok(_) => {
      debug!("initializing Stores...");
      let renderer_store = RendererStore::new(
        Some(warehouse_store.config.clone()),
        mirror_displays,
      );
      let modman_store = ModManStore::new(
        Some(warehouse_store.config.clone()),
        Some(warehouse_store.repos.clone()),
      );
      let inference_engine_store =
        InferenceEngineStore::new(Some(warehouse_store.config.clone()));
      let appd_store = AppDStore::new(Some(warehouse_store.config.clone()));
      let (primary_api_key, instance_id, instance_name, node_role) = {
        let cfg = warehouse_store.config.lock().await;
        (
          cfg.primary_api_key.clone(),
          cfg.instance_id.clone(),
          cfg.instance_name.clone(),
          cfg.node_role,
        )
      };

      let managed_zenoh_router = if node_role == warehouse::config::models::NodeRole::Dominant {
        let mgr = Arc::new(warehouse::zenoh_router::ZenohRouterManager::new(
          data_dir.clone(),
          port,
        ));
        match mgr.ensure_started().await {
          Ok(true) => {
            *warehouse_store.zenoh_router.lock().await = Some(mgr.clone());
            Some(mgr)
          }
          Ok(false) => None,
          Err(e) => {
            error!("Failed to start managed zenohd router: {e}");
            None
          }
        }
      } else {
        None
      };
      debug!("Stores initialized!");

      let (restart_tx, _) = tokio::sync::broadcast::channel::<String>(16);

      let warehouse_tokens = (CancellationToken::new(), CancellationToken::new());
      let modman_tokens = (CancellationToken::new(), CancellationToken::new());
      let renderer_tokens = (CancellationToken::new(), CancellationToken::new());
      let inference_engine_tokens = (CancellationToken::new(), CancellationToken::new());
      let appd_tokens = (CancellationToken::new(), CancellationToken::new());

      let services = vec![
        InitializedService {
          name: "Warehouse",
          shutdown_trigger: warehouse_tokens.0.clone(),
          shutdown_ack: warehouse_tokens.1.clone(),
        },
        InitializedService {
          name: "ModMan",
          shutdown_trigger: modman_tokens.0.clone(),
          shutdown_ack: modman_tokens.1.clone(),
        },
        InitializedService {
          name: "Renderer",
          shutdown_trigger: renderer_tokens.0.clone(),
          shutdown_ack: renderer_tokens.1.clone(),
        },
        InitializedService {
          name: "Inference Engine",
          shutdown_trigger: inference_engine_tokens.0.clone(),
          shutdown_ack: inference_engine_tokens.1.clone(),
        },
        InitializedService {
          name: "AppDaemon",
          shutdown_trigger: appd_tokens.0.clone(),
          shutdown_ack: appd_tokens.1.clone(),
        },
      ];

      let warehouse_store_clone = Arc::new(warehouse_store.clone());
      let warehouse_handle = spawn_supervised_service(
        "warehouse",
        cancellation_token.clone(),
        restart_tx.subscribe(),
        warehouse_tokens,
        move |toks| {
          let s = warehouse_store_clone.clone();
          async move { warehouse_main(s, toks, port).await }
        },
      );

      let modman_handle = spawn_supervised_service(
        "modman",
        cancellation_token.clone(),
        restart_tx.subscribe(),
        modman_tokens,
        move |toks| {
          let s = modman_store.clone();
          async move { modman_main(s, toks, port).await }
        },
      );

      let renderer_handle = spawn_supervised_service(
        "renderer",
        cancellation_token.clone(),
        restart_tx.subscribe(),
        renderer_tokens,
        move |toks| {
          let s = renderer_store.clone();
          async move { renderer_main(s, toks, port).await }
        },
      );

      let inference_engine_handle = spawn_supervised_service(
        "inference_engine",
        cancellation_token.clone(),
        restart_tx.subscribe(),
        inference_engine_tokens,
        move |toks| {
          let s = inference_engine_store.clone();
          async move { inference_engine_main(s, toks, port).await }
        },
      );

      let appd_handle = spawn_supervised_service(
        "appdaemon",
        cancellation_token.clone(),
        restart_tx.subscribe(),
        appd_tokens,
        move |toks| {
          let s = appd_store.clone();
          async move { appd_main(s, toks, port).await }
        },
      );

      // Start Zenoh Log Publisher concurrent to the server services
      let log_token = CancellationToken::new();
      let log_token_clone = log_token.clone();
      let log_handle = tokio::task::spawn(crate::logging::start_zenoh_log_publisher_for_port(
        port,
        instance_id.clone(),
        log_token_clone,
      ));

      // Start Instance Discovery Status Queryable
      let status_token = CancellationToken::new();
      let status_handle = tokio::task::spawn(start_instance_status_queryable(
        instance_id.clone(),
        instance_name.clone(),
        primary_api_key.clone(),
        port,
        status_token.clone(),
      ));

      // Start Service Restart Queryable
      let restart_token = CancellationToken::new();
      let restart_handle = tokio::task::spawn(start_service_restart_queryable(
        instance_id.clone(),
        primary_api_key.clone(),
        port,
        restart_tx.clone(),
        restart_token.clone(),
      ));

      let cleanup_handle = spawn_cleanup_task(cancellation_token, services);

      // Wait for cleanup task to finish orchestrating the shutdown of all services
      let _ = cleanup_handle.await;

      info!("All service cleanups finished. Cleaning up background tasks...");
      warehouse_handle.abort();
      renderer_handle.abort();
      modman_handle.abort();
      inference_engine_handle.abort();
      appd_handle.abort();

      info!("CloverHub Server has exited.");
      log_token.cancel();
      status_token.cancel();
      restart_token.cancel();
      let _ = tokio::time::timeout(std::time::Duration::from_secs(1), log_handle).await;
      let _ = tokio::time::timeout(std::time::Duration::from_secs(1), status_handle).await;
      let _ = tokio::time::timeout(std::time::Duration::from_secs(1), restart_handle).await;
      if let Some(router) = managed_zenoh_router {
        router.stop().await;
      }
      server_token.cancel();
    }
    Err(e) => {
      match e {
        warehouse::Error::FailedToCreateDataDir { error } => {
          error!(
            "Failed to create data directory! Please create `{}` and set the proper permissions manually, then re-run the server. Failed due to:\n{}",
            data_dir.clone(),
            error
          );
        }
        warehouse::Error::FailedToCreateConfigFile { error } => {
          error!(
            "Failed to create the configuration file, due to:\n{}",
            error
          );
        }
        warehouse::Error::FailedToOpenConfigFile { error } => {
          error!("Failed to open config file, due to:\n{}", error);
        }
        warehouse::Error::FailedToParseConfigFile { error } => {
          error!("Failed to parse configuration file, due to:\n{}", error);
        }
        warehouse::Error::FailedToReadConfigFile { error } => {
          error!("Failed to read configuration file, due to:\n{}", error);
        }
        warehouse::Error::FailedToWriteToConfigFile { error } => {
          error!(
            "Failed to write to the configuration file, due to:\n{}",
            error
          );
        }
        warehouse::Error::FailedToCreateReposDir { error } => {
          error!(
            "Failed to create the repository storage dir, due to:\n{}",
            error
          );
        }
        warehouse::Error::FailedToDownloadAndRegisterRepos { error } => {
          error!(
            "Failed to download and/or register all repositories, due to:\n{}",
            error
          );
        }
        warehouse::Error::FailedToUpdateRepoDirectoryStructure { error } => {
          error!(
            "Failed to update the repo directory structure, due to:\n{}",
            error
          );
        }
      }

      server_token.cancel();
    }
  };
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::atomic::{AtomicBool, Ordering};

  #[tokio::test]
  async fn test_spawn_cleanup_task_service_sequencing() {
    let global_token = CancellationToken::new();

    let trigger_a = CancellationToken::new();
    let ack_a = CancellationToken::new();
    let trigger_b = CancellationToken::new();
    let ack_b = CancellationToken::new();

    let service_a_cleaned = Arc::new(AtomicBool::new(false));
    let service_b_cleaned = Arc::new(AtomicBool::new(false));

    let a_cleaned_clone = service_a_cleaned.clone();
    let t_a = trigger_a.clone();
    let a_a = ack_a.clone();
    tokio::task::spawn(async move {
      t_a.cancelled().await;
      a_cleaned_clone.store(true, Ordering::SeqCst);
      a_a.cancel();
    });

    let b_cleaned_clone = service_b_cleaned.clone();
    let t_b = trigger_b.clone();
    let a_b = ack_b.clone();
    tokio::task::spawn(async move {
      t_b.cancelled().await;
      b_cleaned_clone.store(true, Ordering::SeqCst);
      a_b.cancel();
    });

    let services = vec![
      InitializedService {
        name: "ServiceA",
        shutdown_trigger: trigger_a,
        shutdown_ack: ack_a,
      },
      InitializedService {
        name: "ServiceB",
        shutdown_trigger: trigger_b,
        shutdown_ack: ack_b,
      },
    ];

    let cleanup_handle = spawn_cleanup_task(global_token.clone(), services);

    // Assert services have not yet shut down before token cancellation
    assert!(!service_a_cleaned.load(Ordering::SeqCst));
    assert!(!service_b_cleaned.load(Ordering::SeqCst));

    // Cancel global token
    global_token.cancel();

    // Await cleanup task completion
    let res = tokio::time::timeout(std::time::Duration::from_secs(3), cleanup_handle).await;
    assert!(res.is_ok());

    // Both services should be acknowledged as cleaned up
    assert!(service_a_cleaned.load(Ordering::SeqCst));
    assert!(service_b_cleaned.load(Ordering::SeqCst));
  }

  #[tokio::test]
  async fn test_cleanup_task_handles_unresponsive_service_without_hanging() {
    let global_token = CancellationToken::new();

    let trigger_unresponsive = CancellationToken::new();
    let ack_never_called = CancellationToken::new();

    let services = vec![
      InitializedService {
        name: "UnresponsiveService",
        shutdown_trigger: trigger_unresponsive.clone(),
        shutdown_ack: ack_never_called,
      },
    ];

    let cleanup_handle = spawn_cleanup_task(global_token.clone(), services);

    // Cancel global token
    global_token.cancel();

    // Await cleanup task completion - should finish within ~5.5s due to timeout
    let res = tokio::time::timeout(std::time::Duration::from_secs(6), cleanup_handle).await;
    assert!(res.is_ok());
    assert!(trigger_unresponsive.is_cancelled());
  }
}

