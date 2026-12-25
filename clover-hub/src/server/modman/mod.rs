//! # ModMan (Module Manager)
//!
//! ModMan manages hardware [Modules](modules) and their individual [Components](components),
//! abstracts physical buses via [Proxies](busses), coordinates real-time [Gestures](gestures),
//! and exposes a unified [Zenoh](https://zenoh.io/) message bus interface for local and remote control.
//!
//! Primary execution starts at [`modman_main`].
//!
//! ---
//!
//! ## Zenoh Message Bus Architecture
//!
//! All ModMan endpoints are rooted at `com/reboot-codes/clover/hub/{instance_id}/modman` (via [`ModManStore::evt_id`](models::store::ModManStore::evt_id)).
//!
//! ### Key Expressions Catalog
//!
//! | Endpoint Key Expression | Role | Payload Format | Description |
//! | :--- | :--- | :--- | :--- |
//! | `.../modules/by-id/{module_id}/send` | **Queryable** | Binary Postcard or JSON `BusMessage` | Sends commands to adopted hardware module via bus proxy (e.g. CAN 2.0 ISO-TP, UART). |
//! | `.../modules/by-id/{module_id}/recv` | **Publisher** | JSON `BusMessage` / `ModuleToComms` | Stream of inbound bus frames and status updates from the module. |
//! | `.../components/by-id/{comp_id}/alerts` | **Publisher** | JSON `AlertMessage` | Stream of component-level alert events (e.g. sensor readings, trips). |
//! | `.../modules/all` | **Queryable** | JSON array of `ModuleSummary` | Queries all registered hardware modules and component trees. |
//! | `.../ports/all` | **Queryable** | JSON object (`PortsSummary`) | Queries live binding status of hardware interfaces (`can0`, serial ports). |
//! | `.../gestures/update` | **Queryable** | JSON `GestureCommand` (`Begin`/`Pause`/`Resume`/`End`) | Commands gesture animation playback and priority layering. |
//! | `.../gestures/active` | **Queryable** | JSON array of active gesture names | Queries currently running gesture layers and stack orders. |
//! | `.../gestures/status` | **Publisher** | JSON `GestureStatus` | Broadcasts gesture lifecycle status transitions. |
//! | `.../status` | **Publisher** | String (`"started"`, `"stopping"`) | Emits ModMan system readiness states. |
//!
//! ---
//!
//! ## Module & Component Command Protocol
//!
//! Modules on physical buses (like CAN 2.0 with ISO-TP or Serial) communicate using [`carbon_fiber`] message types:
//!
//! 1. Build a component target command (e.g., [`carbon_fiber::commands::models::components::GestureTargetCommand`]).
//! 2. Serialize into binary with [`postcard`].
//! 3. Wrap into a [`carbon_fiber::comms::models::RawContentMessage`] with nonce/hmac.
//! 4. Encapsulate inside [`carbon_fiber::comms::models::BusMessage::Content`].
//! 5. Query `.../modules/by-id/{module_id}/send` with the Postcard-serialized payload.
//!
//! ### Example: Direct Component Control
//!
//! ```no_run
//! use carbon_fiber::commands::models::components::{ComponentTarget, GestureTargetCommand};
//! use carbon_fiber::comms::models::{BusMessage, RawContentMessage};
//!
//! # async fn doc_example() -> Result<(), Box<dyn std::error::Error>> {
//! let session = zenoh::open(zenoh::Config::default()).await?;
//!
//! // Build component target: toggle indicator LED on module 'blinkie' (component 0)
//! let cmd = GestureTargetCommand {
//!   component_id: 0,
//!   transition_ms: 0,
//!   flags: None,
//!   target: ComponentTarget::IndicatorBinary(true),
//! };
//!
//! let cmd_bytes = postcard::to_allocvec(&cmd)?;
//! let raw = RawContentMessage {
//!   nonce: [0u8; 12],
//!   data: &cmd_bytes,
//!   hmac: [0u8; 32],
//! };
//! let bus_msg = BusMessage::Content(raw);
//! let payload = postcard::to_allocvec(&bus_msg)?;
//!
//! let replies = session
//!   .get("com/reboot-codes/clover/hub/modman/modules/by-id/blinkie/send")
//!   .payload(payload)
//!   .await?;
//! # Ok(())
//! # }
//! ```
//!
//! ---
//!
//! ## Runnable CLI Examples
//!
//! Check the `clover-hub/examples/` directory for full runnable command-line utilities:
//!
//! * **`send_component_target`**:
//!   Toggle or set targets on physical hardware components:
//!   ```bash
//!   cargo run -p clover-hub --example send_component_target -- blinkie 0 on
//!   cargo run -p clover-hub --example send_component_target -- blinkie 0 off
//!   ```
//!
//! * **`query_bus_status`**:
//!   Query registered modules, hardware ports, and gesture stacks:
//!   ```bash
//!   cargo run -p clover-hub --example query_bus_status
//!   ```
//!
//! * **`send_gesture_update`**:
//!   Command playback of gestures:
//!   ```bash
//!   cargo run -p clover-hub --example send_gesture_update -- begin blink 10 true
//!   cargo run -p clover-hub --example send_gesture_update -- pause blink
//!   cargo run -p clover-hub --example send_gesture_update -- resume blink
//!   cargo run -p clover-hub --example send_gesture_update -- end blink
//!   ```


pub mod busses;
pub mod components;
pub mod connections;
pub mod gestures;
pub mod ipc;
pub mod models;
pub mod modules;

use busses::start_busses;
use models::store::ModManStore;
use modules::{
  deinit_module,
  init_module,
};
use std::{
  collections::HashMap,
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

use crate::{
  server::modman::{
    ipc::handle_ipc,
    models::modules::Module,
  },
  utils::configure_zenoh,
};

pub const SERVICE_NAME: &str = "modman";

/// Begin the ModMan threads and sub-processes to ensure module/component communications.
///
/// ### Zenoh Publishers
/// - **Key Expression**: `com/reboot-codes/clover/hub/{instance_id}/modman/status`
/// - **Payload Format**: String status tokens (`"started"`, `"stopping"`)
///
/// #### Payload Example
/// ```text
/// "started"
/// ```
#[instrument(skip(store, cancellation_tokens))]
pub async fn modman_main(

  store: ModManStore,
  cancellation_tokens: (CancellationToken, CancellationToken),
  port: u16,
) {
  info!("Starting ModMan...");
  let evt_id = store.evt_id();
  let primary_api_key = store.config.lock().await.primary_api_key.clone();

  debug!("Connecting to Zenoh...");
  match crate::utils::open_zenoh_client(port, Some(("primary", &primary_api_key))).await {
    Ok(raw_session) => {
      let session = Arc::new(raw_session);
          debug!("Connected to Zenoh!");

          let status_publisher = session
            .declare_publisher(format!("{evt_id}/status"))
            .await
            .unwrap();
          let current_status = Arc::new(tokio::sync::RwLock::new("starting".to_string()));
          let status_query_state = current_status.clone();
          let status_query_topic = format!("{evt_id}/status");
          let status_query_session = session.clone();
          let status_query_token = cancellation_tokens.0.clone();
          let _status_query_handle = tokio::task::spawn(async move {
            if let Ok(queryable) = status_query_session
              .declare_queryable(&status_query_topic)
              .await
            {
              status_query_token
                .run_until_cancelled(async move {
                  while let Ok(query) = queryable.recv_async().await {
                    let status = status_query_state.read().await.clone();
                    let _ = query.reply(&status_query_topic, status).await;
                  }
                })
                .await;
            }
          });

          let ipc_token = cancellation_tokens.0.clone();
          let ipc_session = session.clone();
          let ipc_store = store.clone();
          let ipc_handle = tokio::task::spawn(handle_ipc(ipc_store, ipc_token, ipc_session));

          let bus_store = Arc::new(store.clone());
          let bus_token = cancellation_tokens.0.clone();
          let bus_session = session.clone();
          let bus_handle = tokio::task::spawn(async move {
            start_busses(bus_store, bus_session, bus_token).await.await;
          });

          let gesture_store = Arc::new(store.clone());
          let gesture_token = cancellation_tokens.0.clone();
          let gesture_session = session.clone();
          let gesture_handle = tokio::task::spawn(gestures::gesture_command_generator_manager(
            gesture_store,
            gesture_session,
            gesture_token,
          ));

          let init_session = session.clone();
          let init_store = Arc::new(store.clone());
          let init_results = cancellation_tokens
            .0
            .run_until_cancelled(async move {
              let config = init_store.config.lock().await;
              let node_role = config.node_role;
              let self_node_id = config.node_id.clone();
              let static_modules = &config.modman.static_modules;
              let static_components = &config.modman.static_components;
              let mut modules_to_init: HashMap<String, Module> = {
                let mut hashmap = HashMap::new();
                let modules = init_store.modules.lock().await;

                for (module_id, module_config) in modules.iter() {
                  let belongs_to_self = match node_role {
                    crate::server::warehouse::config::models::NodeRole::Dominant => {
                      module_config.node_id.is_none()
                        || (self_node_id.is_some() && module_config.node_id == self_node_id)
                    }
                    crate::server::warehouse::config::models::NodeRole::Submissive => {
                      self_node_id.is_some() && module_config.node_id == self_node_id
                    }
                  };
                  if belongs_to_self {
                    hashmap.insert(module_id.clone(), module_config.clone());
                  }
                }

                hashmap
              };
              let mut modules_initialized: usize = 0;

              debug!("Checking for statically defined modules to init...");
              if static_modules.len() > 0 {
                debug!(
                  "Adding {} statically defined module(s) to init queue...",
                  static_modules.len()
                );
                for (module_id, module) in static_modules {
                  let belongs_to_self = match node_role {
                    crate::server::warehouse::config::models::NodeRole::Dominant => {
                      module.node_id.is_none()
                        || (self_node_id.is_some() && module.node_id == self_node_id)
                    }
                    crate::server::warehouse::config::models::NodeRole::Submissive => {
                      self_node_id.is_some() && module.node_id == self_node_id
                    }
                  };
                  if belongs_to_self {
                    modules_to_init.insert(module_id.clone(), module.clone());
                  }
                }
              } else {
                debug!("No statically defined modules to put into store, skipping!");
              }

              debug!("Checking for statically defined components to init...");
              if static_components.len() > 0 {
                debug!(
                  "Adding {} statically defined components(s) to init queue...",
                  static_components.len()
                );
                let mut components = init_store.components.lock().await;

                for (component_id, component) in static_components {
                  components.insert(
                    component_id.clone(),
                    Arc::new((component.0.clone(), component.1.clone())),
                  );
                }
              } else {
                debug!("No statically defined components to put into store, skipping!");
              }

              let total_modules = modules_to_init.len();

              drop(config);

              info!("initializing modules...");
              if total_modules > 0 {
                // Initialize modules that were registered already via configuration and persistence.
                for (id, module) in modules_to_init.iter() {
                  let (initialized, _components_initialized) = init_module(
                    &init_store,
                    id.clone(),
                    module.clone(),
                    init_session.clone(),
                  )
                  .await;

                  if initialized {
                    modules_initialized += 1;
                  }
                }
              } else {
                info!("No static modules to initialize.");
              }

              (modules_initialized, total_modules)
            })
            .await;

          if let Some((modules_initialized, total_modules)) = init_results {
            if modules_initialized != total_modules {
              warn!("initialized {modules_initialized} out of {total_modules} module(s)!");
              *current_status.write().await = "ready:incomplete".to_string();
              status_publisher
                .put("ready:incomplete")
                .await
                .unwrap_or_else(|e| error!("Failed to publish status due to:\n{e}"));
            } else {
              if modules_initialized != 0 {
                info!("initialized all {modules_initialized} module(s)");
              }
              *current_status.write().await = "ready".to_string();
              status_publisher
                .put("ready")
                .await
                .unwrap_or_else(|e| error!("Failed to publish status due to:\n{e}"));
            }

            info!("ModMan Ready!");
          }

          let mod_clean_token = cancellation_tokens.0.clone();
          tokio::select! {
            _ = mod_clean_token.cancelled() => {
              bus_handle.abort();
              ipc_handle.abort();
              gesture_handle.abort();
              drop(status_publisher);

              info!("Cleaning up modules...");

              // TODO: Add override cancellation token to force stop!

              let modules_snapshot: Vec<(String, Module)> = {
                let modules = store.modules.lock().await;
                debug!("done waiting for lock");
                modules
                  .iter()
                  .filter(|(_, m)| m.initialized)
                  .map(|(id, m)| (id.clone(), m.clone()))
                  .collect()
                // lock drops here
              };

              let total = modules_snapshot.len();
              let mut modules_deinitialized: usize = 0;

              if total > 0 {
                for (id, module) in modules_snapshot {
                  let (de_initialized, _) = deinit_module(&store, id, module, session.clone()).await;
                  if de_initialized { modules_deinitialized += 1; }
                }

                if modules_deinitialized != total {
                  warn!("Deinitialized {} out of {} module(s)!", modules_deinitialized, total);
                } else {
                  info!("Deinitialized all {} module(s)", modules_deinitialized);
                }
              } else {
                debug!("No modules to deinit.");
              }

              std::mem::drop(store);
            }
          }
        }
        Err(err) => {
          error!("FATAL: Failed to connect to zenoh due to:\n{err}");
        }
  }

  cancellation_tokens.1.cancel();

  info!("ModMan has stopped!");
}
