//! # Warehouse
//!
//! Manages external repositories, and handles configuration parsing from them and the [base configuration](config).
//!
//! Before starting its sibling components, CHServer will first call [`setup_warehouse`] to get the Clover warehouse/primary storage directory (by default: `/opt/clover`) ready for use.
//!
//! Later, after an initial connection to Zenoh is initialized, Warehouse will then monitor for [events](ipc) using its primary service defined in [`warehouse_main`].
//!
//! ## Zenoh Endpoints
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/warehouse/status`: Emits Warehouse readiness and database connection states.
//!   Implemented by [`warehouse_main`].
//!
//! ### Subscribers
//! - `com/reboot-codes/clover/hub/warehouse/**`: Ingests configuration updates and repository sync events.
//!   Implemented by [`ipc::handle_ipc`].
//!
//! ### Storage & Queryables
//! - `com/reboot-codes/clover/hub/warehouse/db/**`: SQLite-backed persistent key-value storage for hub state, app configurations, and module pairing metadata.
//!   Implemented by [`storage::ZenohStorageService`].


pub mod config;
pub mod ipc;
pub mod models;
pub mod repos;
pub mod storage;

use config::models::Config;
use models::WarehouseStore;
use os_path::OsPath;
use repos::{
  download_repo_updates,
  update_repo_dir_structure,
};
use simple_error::SimpleError;
use std::sync::Arc;
use tokio::fs;
use tokio::io::{
  AsyncReadExt,
  AsyncWriteExt,
};
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
};
use zenoh_ext::{
  AdvancedPublisherBuilderExt,
  CacheConfig,
};

use crate::server::warehouse::ipc::handle_ipc;
use crate::utils::configure_zenoh;

/// The primary startup Error enum.
/// Warehouse will return this enum in [`setup_warehouse`].
// TODO: Move to snafu crate.
#[derive(Debug, Clone)]
pub enum Error {
  FailedToCreateDataDir { error: SimpleError },
  FailedToOpenConfigFile { error: SimpleError },
  FailedToCreateConfigFile { error: SimpleError },
  FailedToWriteToConfigFile { error: SimpleError },
  FailedToParseConfigFile { error: SimpleError },
  FailedToReadConfigFile { error: SimpleError },
  FailedToCreateReposDir { error: SimpleError },
  FailedToDownloadAndRegisterRepos { error: SimpleError },
  FailedToUpdateRepoDirectoryStructure { error: SimpleError },
}

/// Warehouse's data directory preparation function.
///
/// 1. Ensures that the data directory exists,
/// 2. Loads the core [configuration file](config) (paired management devices, permanently attached hardware, core Modules to initialize, etc),
/// 3. and preps [Repository storage](repos).
#[instrument(skip(store))]
pub async fn setup_warehouse(data_dir: String, store: Arc<WarehouseStore>) -> Result<(), Error> {
  let mut err = None;
  let mut data_dir_path = OsPath::new().join(data_dir.clone());
  data_dir_path.resolve();

  debug!("Setting up Warehouse in {}...", data_dir.clone());

  // Ensure that the data dir is valid.
  if !data_dir_path.exists() {
    match fs::create_dir_all(data_dir.clone()).await {
      Ok(_) => {
        if !data_dir_path.exists() {
          err = Some(Error::FailedToCreateDataDir {
            error: SimpleError::new("Check failed after creation!"),
          });
        }
      }
      Err(e) => {
        err = Some(Error::FailedToCreateDataDir {
          error: SimpleError::from(e),
        });
      }
    }
  }

  let warehouse_path = OsPath::from(data_dir.clone());

  // Read configuration and load defaults otherwise
  let config_file_path = warehouse_path.join("/config.json");
  match err {
    Some(_) => {}
    None => {
      if !config_file_path.exists() {
        match fs::File::create(config_file_path.clone()).await {
          Ok(mut file) => {
          match file
            .write_all(
              carbon_composition::config::serialize_config::<Config>(&Default::default(), true)
                .unwrap()
                .as_bytes(),
            )
            .await
            {
              Ok(_) => {
                info!("Wrote default config!");
              }
              Err(e) => {
                err = Some(Error::FailedToWriteToConfigFile {
                  error: SimpleError::from(e),
                })
              }
            }
          }
          Err(e) => {
            err = Some(Error::FailedToCreateConfigFile {
              error: SimpleError::from(e),
            })
          }
        }
      }
    }
  }

  match err {
    Some(_) => {}
    None => {
      match fs::File::open(config_file_path.clone()).await {
        Ok(mut config_file) => {
          let mut contents = String::new();

          // TODO: Add repair option to fix broken config files.
          match config_file.read_to_string(&mut contents).await {
            Ok(_) => match carbon_composition::config::parse_config::<Config>(&contents) {
              Ok(mut config_values) => {
                if config_values.instance_id.trim().is_empty() {
                  config_values.instance_id = uuid::Uuid::new_v4().to_string();
                  info!(
                    "Generated new instance_id `{}` and persisting to config.json...",
                    config_values.instance_id
                  );
                  if let Ok(serialized) =
                    carbon_composition::config::serialize_config(&config_values, true)
                  {
                    let _ = fs::write(&config_file_path, serialized.as_bytes()).await;
                  }
                }
                *store.config.lock().await = config_values;
                debug!("Loaded config!");
              }
              Err(e) => {
                err = Some(Error::FailedToParseConfigFile {
                  error: SimpleError::from(e),
                })
              }
            },
            Err(e) => {
              err = Some(Error::FailedToReadConfigFile {
                error: SimpleError::from(e),
              })
            }
          }

          std::mem::drop(config_file);
        }
        Err(e) => {
          err = Some(Error::FailedToOpenConfigFile {
            error: SimpleError::from(e),
          })
        }
      }
    }
  }

  debug!("Running repo dir bootstrap...");

  // Read repo data and load into applicable areas in the store.
  let repo_dir_path = warehouse_path.join("/repos/");
  match err {
    Some(_) => {}
    None => {
      if !repo_dir_path.exists() {
        match fs::create_dir(repo_dir_path.clone()).await {
          Ok(_) => {
            debug!("Created repo directory!");
          }
          Err(e) => {
            err = Some(Error::FailedToCreateReposDir {
              error: SimpleError::from(e),
            });
          }
        }
      }
    }
  }

  debug!("Updating repo dir structure...");

  match err {
    Some(_) => {}
    None => match update_repo_dir_structure(repo_dir_path.clone(), store.clone()).await {
      Ok(_) => {
        debug!("Updated repo dir structure, downloading repo updates...");

        match download_repo_updates(store.clone(), repo_dir_path.clone()).await {
          Ok(_) => {
            info!("Loaded {} repo(s)!", store.repos.lock().await.len());
          }
          Err(error) => {
            err = Some(Error::FailedToDownloadAndRegisterRepos { error: error.0 });
          }
        }
      }
      Err(error) => {
        err = Some(Error::FailedToUpdateRepoDirectoryStructure { error: error.0 });
      }
    },
  }

  store.clone().config.lock().await.data_dir = OsPath::new().join(data_dir.clone());

  drop(store);

  // Return any errors if they occurred
  match err {
    Some(e) => Err(e),
    None => Ok(()),
  }
}

pub const SERVICE_NAME: &str = "warehouse";

/// Main service function for Warehouse. Maintains an ongoing connection to Zenoh, and will manage filesystem operations as needed.
///
/// ### Zenoh Publishers
/// - **Key Expression**: `com/reboot-codes/clover/hub/{instance_id}/warehouse/status`
/// - **Payload Format**: String status tokens (`"started"`, `"stopping"`)
///
/// #### Payload Example
/// ```text
/// "started"
/// ```
#[instrument(skip(store, cancellation_tokens))]
pub async fn warehouse_main(

  store: Arc<WarehouseStore>,
  cancellation_tokens: (CancellationToken, CancellationToken),
  port: u16,
) {
  info!("Starting Warehouse...");

  let instance_id = store.config.lock().await.instance_id.clone();
  let evt_id = crate::server::service_evt_id(&instance_id, SERVICE_NAME);

  let endpoint = format!("[\"tcp/localhost:{port}\"]");
  let config_ret = configure_zenoh(vec![
    ("connect/endpoints", &endpoint),
    (
      "timestamping/enabled",
      r#"{ router: true, peer: true, client: true }"#,
    ),
    ("mode", "\"client\""),
  ]);

  match config_ret {
    Ok(zenoh_config) => {
      debug!("Connecting to Zenoh...");

      match zenoh::open(zenoh_config).await {
        Ok(raw_session) => {
          let session = Arc::new(raw_session);
          debug!("Connected to Zenoh!");

          let status_publisher = session
            .declare_publisher(format!("{evt_id}/status"))
            .cache(CacheConfig::default().max_samples(1))
            .await
            .unwrap();

          let ipc_token = cancellation_tokens.0.clone();
          let ipc_session = session.clone();
          let ipc_evt_id = evt_id.clone();
          let ipc_handle = tokio::task::spawn(handle_ipc(ipc_token, ipc_session, ipc_evt_id));

          let db_path = store.config.lock().await.data_dir.join("/db.sqlite").to_string();
          let storage_token = cancellation_tokens.0.clone();
          let storage_session = session.clone();
          let storage_handle = match storage::ZenohStorageService::init(&db_path, storage_session).await {
            Ok(service) => Some(tokio::task::spawn(service.run(evt_id.clone(), storage_token))),
            Err(e) => {
              error!("Failed to initialize Warehouse Zenoh storage: {e}");
              None
            }
          };

          cancellation_tokens
            .0
            .run_until_cancelled(async {
              status_publisher
                .put("ready")
                .await
                .unwrap_or_else(|e| error!("Failed to publish status due to:\n{e}"));

              info!("Warehouse Ready!");
            })
            .await;

          let cleanup_token = cancellation_tokens.0.clone();
          tokio::select! {
            _ = cleanup_token.cancelled() => {
              ipc_handle.abort();
              if let Some(h) = storage_handle {
                h.abort();
              }

              info!("Buttoning up storage...");
              // TODO: Lock db and clean up when done.
              debug!("Writing Config File...");
              let config = store.config.lock().await;
              match fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .create(true)
                .open(config.data_dir.join("/config.json"))
                .await
              {
                Ok(mut config_file) => {
                  debug!("Config file opened!");

                  match config_file
                    .write_all(
                      serde_json_lenient::to_string_pretty::<Config>(&config.clone() as &Config)
                        .unwrap()
                        .as_bytes(),
                    )
                    .await
                  {
                    Ok(_) => {
                      debug!("Wrote config from store state!");
                    }
                    Err(e) => {
                      error!("Failed to write config file: {e}");
                      // TODO!
                    }
                  }

                  std::mem::drop(config_file);
                }
                Err(e) => {
                  error!("Unable to open config file");
                  // TODO!
                }
              }

              std::mem::drop(config);
              std::mem::drop(store);
            }
          }
        }
        Err(err) => {
          error!("FATAL: Failed to connect to zenoh due to:\n{err}");
        }
      }
    }
    Err(err) => {
      error!("FATAL: Failed to write configuration for zenoh connection due to:\n{err}")
    }
  }

  cancellation_tokens.1.cancel();

  info!("Warehouse has stopped!");
}
