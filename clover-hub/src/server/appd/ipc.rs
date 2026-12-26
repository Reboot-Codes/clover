//! # AppDaemon IPC
//!
//! Zenoh IPC queryables and subscribers for AppDaemon (`.../appdaemon/apps/...`).
//!
//! ## Zenoh Endpoints
//!
//! ### Queryables
//! - `com/reboot-codes/clover/hub/{instance_id | @self}/appdaemon/apps/all` -> `Vec<`[`AppSummary`]`>`
//!
//! ### Subscribers
//! - `com/reboot-codes/clover/hub/{instance_id | @self}/appdaemon/apps/{app_id}/launch`:
//!   Accepts [`AppLaunchCommand`] (`launch`, `start`, `stop`, `restart`) with `{app_id}#{activity_id}` targets.
//! - `com/reboot-codes/clover/hub/{instance_id | @self}/appdaemon/open-url`:
//!   Accepts [`OpenUrlRequest`] (`{"url": ..., "source_app_id": ...}`) and routes to the matching app handler.
//! - `com/reboot-codes/clover/hub/{instance_id | @self}/appdaemon/open-url/register`:
//!   Accepts [`RegisterUrlHandlerRequest`] to dynamically register URI/HTTP(S) handler patterns for an app.
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/all`: Emits `Vec<`[`AppSummary`]`>` after lifecycle transitions.
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/open-url`: Forwards matched [`OpenUrlRequest`]s to the target app.
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/open-url/unhandled`: Emits [`UnhandledUrlEvent`] when no app handler matches.

use crate::server::appd::{
  docker::{
    init_app,
    remove_app,
    restart_app,
    start_app,
    AppContainerContext,
  },
  models::{
    parse_activity_fqdn,
    AppDStore,
    AppLaunchCommand,
    AppSummary,
    OpenUrlRequest,
    RegisterUrlHandlerRequest,
    UnhandledUrlEvent,
  },
};
use bollard::Docker;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
};

async fn collect_summaries(store: &AppDStore) -> Vec<AppSummary> {
  let apps = store.applications.lock().await;
  let mut list: Vec<AppSummary> = apps.values().map(|a| a.to_summary()).collect();
  list.sort_by(|a, b| a.id.cmp(&b.id));
  list
}

/// Publishes the current [`AppSummary`] catalog to `.../appdaemon/apps/all`.
pub async fn publish_apps_catalog(session: &zenoh::Session, evt_id: &str, store: &AppDStore) {
  let summaries = collect_summaries(store).await;
  if let Ok(payload) = serde_json::to_string(&summaries) {
    let _ = session.put(format!("{evt_id}/apps/all"), payload).await;
  }
}

/// Handles AppDaemon Zenoh queryables (`.../apps/all`) and launch/control events
/// (`.../apps/*/launch`) on both `{instance_id}` and `@self` instance prefixes.
#[instrument(skip(ipc_token, ipc_session, store, docker, container_ctx))]
pub async fn handle_ipc(
  ipc_token: CancellationToken,
  ipc_session: Arc<zenoh::Session>,
  evt_id: String,
  store: AppDStore,
  docker: Arc<Docker>,
  container_ctx: AppContainerContext,
) {
  {
    let apps = store.applications.lock().await;
    store.url_handlers.lock().await.seed_from_applications(&apps);
  }

  let prefixes = [
    evt_id.clone(),
    "com/reboot-codes/clover/hub/@self/appdaemon".to_string(),
  ];
  let mut tasks = Vec::new();

  for prefix in prefixes {
    let apps_all_key = format!("{prefix}/apps/all");
    let launch_sub_key = format!("{prefix}/apps/*/launch");

    if let Ok(apps_queryable) = ipc_session.declare_queryable(&apps_all_key).await {
      let st = store.clone();
      let tok = ipc_token.clone();
      tasks.push(tokio::spawn(async move {
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = apps_queryable.recv_async() => {
              let summaries = collect_summaries(&st).await;
              if let Ok(json) = serde_json::to_string(&summaries) {
                let _ = query.reply(query.key_expr().as_str(), json).await;
              }
            }
          }
        }
      }));
    } else {
      error!("Failed to declare AppDaemon queryable on {apps_all_key}");
    }

    if let Ok(launch_sub) = ipc_session.declare_subscriber(&launch_sub_key).await {
      let st = store.clone();
      let tok = ipc_token.clone();
      let dkr = docker.clone();
      let ctx = container_ctx.clone();
      let sess = ipc_session.clone();
      let pub_evt_id = evt_id.clone();
      let sub_prefix = prefix.clone();
      tasks.push(tokio::spawn(async move {
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(sample) = launch_sub.recv_async() => {
              let key_str = sample.key_expr().as_str();
              let raw_payload = sample
                .payload()
                .try_to_string()
                .unwrap_or_default()
                .to_string();
              let cmd: AppLaunchCommand = serde_json::from_str(&raw_payload).unwrap_or(AppLaunchCommand {
                action: "launch".to_string(),
                activity: None,
              });

              let raw_app_segment = key_str
                .strip_prefix(&format!("{sub_prefix}/apps/"))
                .and_then(|s| s.strip_suffix("/launch"))
                .unwrap_or("");
              let (app_id, activity_id) = parse_activity_fqdn(
                cmd.activity.as_deref().unwrap_or(raw_app_segment),
              );
              let app_id_owned = app_id.to_string();
              debug!(
                ">> [AppDaemon] Command '{}' for app '{}' (activity '{}')",
                cmd.action, app_id_owned, activity_id
              );

              let mut apps = st.applications.lock().await;
              if let Some(app_spec) = apps.get_mut(&app_id_owned) {
                let res = match cmd.action.to_ascii_lowercase().as_str() {
                  "stop" => remove_app(dkr.clone(), &app_id_owned, app_spec).await,
                  "restart" => restart_app(dkr.clone(), app_spec).await,
                  "start" | "launch" => {
                    if app_spec.initialized {
                      start_app(dkr.clone(), app_spec).await
                    } else {
                      init_app(dkr.clone(), &app_id_owned, app_spec, Some(&ctx)).await
                    }
                  }
                  other => {
                    debug!("Unknown AppDaemon action '{other}' for {app_id_owned}");
                    Ok(())
                  }
                };
                if let Err(e) = res {
                  error!("AppDaemon action '{}' failed for {}: {:?}", cmd.action, app_id_owned, e);
                } else {
                  info!("AppDaemon action '{}' succeeded for {}#{}", cmd.action, app_id_owned, activity_id);
                }
              } else {
                debug!("AppDaemon received command for unregistered app '{app_id_owned}'");
              }
              drop(apps);
              publish_apps_catalog(&sess, &pub_evt_id, &st).await;
            }
          }
        }
      }));
    } else {
      error!("Failed to declare AppDaemon subscriber on {launch_sub_key}");
    }

    let open_url_key = format!("{prefix}/open-url");
    if let Ok(open_url_sub) = ipc_session.declare_subscriber(&open_url_key).await {
      let st = store.clone();
      let tok = ipc_token.clone();
      let dkr = docker.clone();
      let ctx = container_ctx.clone();
      let sess = ipc_session.clone();
      let pub_evt_id = evt_id.clone();
      tasks.push(tokio::spawn(async move {
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(sample) = open_url_sub.recv_async() => {
              let raw = sample.payload().try_to_string().unwrap_or_default().to_string();
              let req: OpenUrlRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(_) if !raw.trim().is_empty() => OpenUrlRequest {
                  url: raw.trim().to_string(),
                  source_app_id: None,
                },
                Err(_) => continue,
              };
              let matched_app = st.url_handlers.lock().await.match_url(&req.url);
              if let Some(app_id) = matched_app {
                let mut apps = st.applications.lock().await;
                if let Some(app_spec) = apps.get_mut(&app_id) {
                  if !app_spec.running {
                    let _ = if app_spec.initialized {
                      start_app(dkr.clone(), app_spec).await
                    } else {
                      init_app(dkr.clone(), &app_id, app_spec, Some(&ctx)).await
                    };
                  }
                }
                drop(apps);
                if let Ok(payload) = serde_json::to_string(&req) {
                  let _ = sess.put(format!("{pub_evt_id}/apps/{app_id}/open-url"), payload).await;
                }
                publish_apps_catalog(&sess, &pub_evt_id, &st).await;
              } else {
                let evt = UnhandledUrlEvent {
                  url: req.url,
                  source_app_id: req.source_app_id,
                  timestamp: chrono::Utc::now().to_rfc3339(),
                };
                if let Ok(payload) = serde_json::to_string(&evt) {
                  let _ = sess.put(format!("{pub_evt_id}/open-url/unhandled"), payload).await;
                }
              }
            }
          }
        }
      }));
    }

    let register_url_key = format!("{prefix}/open-url/register");
    if let Ok(reg_sub) = ipc_session.declare_subscriber(&register_url_key).await {
      let st = store.clone();
      let tok = ipc_token.clone();
      tasks.push(tokio::spawn(async move {
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(sample) = reg_sub.recv_async() => {
              let raw = sample.payload().try_to_string().unwrap_or_default().to_string();
              if let Ok(req) = serde_json::from_str::<RegisterUrlHandlerRequest>(&raw) {
                st.url_handlers.lock().await.register(&req.app_id, &req.patterns);
                info!("Registered {} URL handler(s) for {}", req.patterns.len(), req.app_id);
              }
            }
          }
        }
      }));
    }
  }

  ipc_token.cancelled().await;
  for t in tasks {
    t.abort();
  }
}
