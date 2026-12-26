//! # AppDaemon
//!
//! The Application Daemon (a.k.a. AppD), handles external Podman applications and utility scripts in coordination with [`super::warehouse`]. Primary thread execution starts with [`appd_main`].
//!
//! ## Zenoh Endpoints
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/status`: Emits AppDaemon initialization and readiness states.
//!   Implemented by [`appd_main`].
//!
//! ### Queryables
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/all`: Returns `Vec<`[`models::AppSummary`]`>`.
//!
//! ### Subscribers
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/launch`:
//!   Accepts [`models::AppLaunchCommand`] (`launch`, `start`, `stop`, `restart`) with `{app_id}#{activity_id}` targets.
//!   Implemented by [`ipc::handle_ipc`].


pub mod docker;
pub mod ipc;
pub mod models;

use crate::server::appd::ipc::{
  handle_ipc,
  publish_apps_catalog,
};
use self::docker::{
  init_app,
  remove_app,
  AppContainerContext,
};
use bollard::{
  Docker,
  API_DEFAULT_VERSION,
};
use models::AppDStore;
use std::{
  path::PathBuf,
  sync::Arc,
};
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
  warn,
};
use zenoh_ext::{
  AdvancedPublisherBuilderExt,
  CacheConfig,
};

// TODO: Create application manifest schema/models

pub const SERVICE_NAME: &str = "appdaemon";

/// Primary service entrypoint for AppDaemon.
///
/// Connects to Docker daemon, opens Zenoh session, and spawns application container supervisors.
///
/// ### Zenoh Publishers
/// - **Key Expression**: `com/reboot-codes/clover/hub/{instance_id}/appdaemon/status`
/// - **Payload Format**: String status tokens (`"started"`, `"stopping"`)
///
/// #### Payload Example
/// ```text
/// "started"
/// ```
#[instrument(skip(store, cancellation_tokens))]
pub async fn appd_main(

  store: AppDStore,
  cancellation_tokens: (CancellationToken, CancellationToken),
  port: u16,
) {
  info!("Starting AppDaemon...");

  let (docker_path, instance_id, primary_api_key, data_dir) = {
    let cfg = store.config.lock().await;
    (
      cfg.docker_daemon.clone(),
      cfg.instance_id.clone(),
      cfg.primary_api_key.clone(),
      PathBuf::from(cfg.data_dir.to_string()),
    )
  };
  let evt_id = crate::server::service_evt_id(&instance_id, SERVICE_NAME);
  // TODO: Move to parameterized config from store!
  match Docker::connect_with_unix(&docker_path, 120, API_DEFAULT_VERSION) {
    Ok(docker_conn) => {
      info!("Connected to docker on {}!", docker_path.clone());
      let docker = Arc::new(docker_conn);

      debug!("Connecting to Zenoh...");
      match crate::utils::open_zenoh_client(port, Some(("primary", &primary_api_key))).await {
        Ok(raw_session) => {
          let session = Arc::new(raw_session);
              debug!("Connected to Zenoh!");

              let status_publisher = session
                .declare_publisher(format!("{evt_id}/status"))
                .cache(CacheConfig::default().max_samples(1))
                .await
                .unwrap();

              let container_ctx = AppContainerContext {
                data_dir,
                instance_id: instance_id.clone(),
                zenoh_port: port,
                primary_api_key: primary_api_key.clone(),
                session: session.clone(),
              };

              let ipc_token = cancellation_tokens.0.clone();
              let ipc_session = session.clone();
              let ipc_evt_id = evt_id.clone();
              let ipc_store = store.clone();
              let ipc_docker = docker.clone();
              let ipc_ctx = container_ctx.clone();
              let ipc_handle = tokio::task::spawn(handle_ipc(
                ipc_token,
                ipc_session,
                ipc_evt_id,
                ipc_store,
                ipc_docker,
                ipc_ctx,
              ));

              let init_session = session.clone();
              let init_evt_id = evt_id.clone();
              let init_store = Arc::new(store.clone());
              let init_docker = docker.clone();
              let init_ctx = container_ctx.clone();
              cancellation_tokens
                .0
                .run_until_cancelled(async move {
                  let mut init_apps = init_store.applications.lock().await;
                  let mut apps_initialized = 0;

                  if init_apps.is_empty() {
                    info!("No pre-configured applications to initialize.");
                  } else {
                    for (id, spec) in init_apps.iter_mut() {
                      if !spec.load_on_startup {
                        info!("Skipping {} ({}) at boot (load_on_startup=false).", spec.name, id);
                        continue;
                      }
                      match init_app(init_docker.clone(), id, spec, Some(&init_ctx)).await {
                        Ok(_) => {
                          apps_initialized += 1;
                        }
                        Err(_e) => {
                          error!(
                            "Failed to initialize application {} ({})!",
                            spec.name.clone(),
                            id.clone()
                          );
                        }
                      }
                    }
                  }
                  let total_apps = init_apps.len();
                  drop(init_apps);
                  publish_apps_catalog(&init_session, &init_evt_id, &init_store).await;

                  if apps_initialized != total_apps {
                    warn!(
                      "Initialized {} apps out of {}!",
                      apps_initialized,
                      total_apps
                    );
                    status_publisher
                      .put("ready:incomplete")
                      .await
                      .unwrap_or_else(|e| error!("Failed to publish status due to:\n{e}"));
                  } else {
                    if apps_initialized != 0 {
                      info!("Initialized all {} apps!", apps_initialized);
                    }
                    status_publisher
                      .put("ready")
                      .await
                      .unwrap_or_else(|e| error!("Failed to publish status due to:\n{e}"));
                  }

                  info!("AppDaemon Ready!");
                })
                .await;

              let cleanup_store = store.clone();
              let cleanup_docker = docker.clone();
              let cleanup_token = cancellation_tokens.0.clone();
              tokio::select! {
                _ = cleanup_token.cancelled() => {
                  ipc_handle.abort();

                  info!("Cleaning up applications...");

                  let mut cleanup_apps = cleanup_store.applications.lock().await;
                  let mut apps_removed = 0;

                  if cleanup_apps.len() == 0 {
                    info!("No applications to remove.");
                  } else {
                    for (id, spec) in cleanup_apps.iter_mut() {
                      match remove_app(cleanup_docker.clone(), id, spec).await {
                        Ok(_) => { apps_removed += 1; },
                        Err(_e) => {
                          error!("Failed to remove application {} ({})!", spec.name.clone(), id.clone());
                        }
                      }
                    }
                  }

                  if apps_removed != cleanup_apps.len() {
                    warn!("Only removed {} apps out of {}!", apps_removed, cleanup_apps.len());
                  }

                  std::mem::drop(store);
                }
              }
            }
            Err(err) => {
              error!("FATAL: Failed to connect to zenoh due to:\n{err}");
            }
          }
    }
    Err(e) => {
      error!(
        "Failed to setup docker connection on {}, due to:\n{}",
        docker_path, e
      );
    }
  }

  cancellation_tokens.1.cancel();

  info!("AppD has stopped!");
}
