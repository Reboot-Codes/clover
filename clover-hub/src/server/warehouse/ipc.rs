//! # Warehouse Zenoh IPC
//!
//! Exposes Warehouse configuration, repository, module, node, sensor-fusion,
//! authentication/ACL, and confirmation endpoints over Zenoh with server-side
//! `@self` instance-alias resolution.
//!
//! ## Zenoh Endpoints
//!
//! ### Queryables
//! - `com/reboot-codes/clover/hub/{instance_id | @self}/warehouse/config` -> [`ApiResponse<Config>`]
//! - `.../warehouse/config/repos` -> [`ApiResponse<Vec<RepoSpec>>`]
//! - `.../warehouse/config/modules` -> [`ApiResponse<HashMap<String, serde_json::Value>>`]
//! - `.../warehouse/config/apps` -> [`ApiResponse<HashMap<String, serde_json::Value>>`]
//! - `.../warehouse/config/apps/catalog`: Request [`CatalogQueryRequest`] -> [`ApiResponse<Vec<RepoAppCatalogEntry>>`]
//! - `.../warehouse/config/apps/install`: Request [`InstallAppRequest`] -> [`ApiResponse<RepoAppCatalogEntry>`]
//! - `.../warehouse/config/apps/permissions`: Request [`AppPermissionsRequest`] -> [`ApiResponse<CompiledPermissionStack>`]
//! - `.../warehouse/config/nodes` -> [`ApiResponse<HashMap<String, NodeRecord>>`]
//! - `.../warehouse/config/node/{node_id | @master | @self}/restart` -> [`ApiResponse<bool>`]
//! - `.../warehouse/config/themes` -> [`ApiResponse<Vec<crate::server::warehouse::themes::SystemThemePreset>>`]
//! - `.../warehouse/config/sensor_fusion/responses` -> [`ApiResponse<HashMap<String, serde_json::Value>>`]
//! - `.../warehouse/auth/keys/list` -> [`ApiResponse<Vec<ApiKeyRecord>>`]
//! - `.../warehouse/auth/keys/issue`: Request [`IssueApiKeyRequest`] -> [`ApiResponse<ApiKeyRecord>`]
//! - `.../warehouse/auth/keys/revoke`: Request [`RevokeApiKeyRequest`] -> [`ApiResponse<bool>`]
//! - `.../warehouse/auth/pair` -> [`ApiResponse<ApiKeyRecord>`]
//! - `.../warehouse/confirmations/respond`: Request [`ConfirmationResponse`] -> [`ApiResponse<bool>`]
//!
//! ### Publishers
//! - `.../warehouse/confirmations/request`: Emits [`ConfirmationRequest`]

use crate::server::appd::models::{
  AppActivitySpec,
  AppManifest,
  RepoAppCatalogEntry,
};
use crate::server::warehouse::auth::{
  compile_app_permission_stack,
  has_permission,
  save_auth_state,
  save_nodes_state,
  sync_zenoh_auth_and_acl,
  ApiKeyRecord,
  AuthSubjectType,
  ConfirmationRequest,
  ConfirmationResponse,
  NodeRecord,
};
use crate::server::warehouse::config::models::{
  Config,
  NodeRole,
  RepoSpec,
};
use crate::server::warehouse::models::WarehouseStore;
use crate::server::warehouse::repos::models::RawApplicationSpec;
use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigAction {
  List,
  Upsert,
  Remove,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RepoConfigRequest {
  #[serde(default = "default_list_action")]
  pub action: ConfigAction,
  #[serde(default)]
  pub api_key: Option<String>,
  #[serde(default)]
  pub id: Option<String>,
  #[serde(default)]
  pub repo: Option<RepoSpec>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GenericScopedConfigRequest {
  #[serde(default = "default_list_action")]
  pub action: ConfigAction,
  #[serde(default)]
  pub api_key: Option<String>,
  #[serde(default)]
  pub id: Option<String>,
  #[serde(default)]
  pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeConfigRequest {
  #[serde(default = "default_list_action")]
  pub action: ConfigAction,
  #[serde(default)]
  pub api_key: Option<String>,
  #[serde(default)]
  pub node: Option<NodeRecord>,
  #[serde(default)]
  pub node_id: Option<String>,
}

/// Request payload for `.../warehouse/config/apps/catalog`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogQueryRequest {
  #[serde(default)]
  pub api_key: Option<String>,
}

/// Request payload for `.../warehouse/config/apps/install`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallAppRequest {
  #[serde(default)]
  pub api_key: Option<String>,
  pub app_id: String,
  #[serde(default)]
  pub repo_id: Option<String>,
  #[serde(default = "default_true_bool")]
  pub load_on_startup: bool,
}

fn default_true_bool() -> bool {
  true
}

/// Request payload for `.../warehouse/config/apps/permissions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPermissionsRequest {
  #[serde(default)]
  pub api_key: Option<String>,
  pub app_id: String,
  #[serde(default)]
  pub granted_scopes: Option<Vec<String>>,
  #[serde(default)]
  pub denied_scopes: Vec<String>,
  #[serde(default)]
  pub load_on_startup: Option<bool>,
}

/// Request payload for `.../warehouse/auth/keys/issue`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueApiKeyRequest {
  #[serde(default)]
  pub api_key: Option<String>,
  #[serde(default)]
  pub id: Option<String>,
  pub subject_type: AuthSubjectType,
  #[serde(default)]
  pub scopes: Vec<String>,
  #[serde(default)]
  pub node_id: Option<String>,
  #[serde(default)]
  pub app_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RevokeApiKeyRequest {
  #[serde(default)]
  pub api_key: Option<String>,
  pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairRequest {
  pub primary_api_key: String,
  pub subject_type: AuthSubjectType,
  #[serde(default)]
  pub id: Option<String>,
  #[serde(default)]
  pub scopes: Vec<String>,
  #[serde(default)]
  pub node: Option<NodeRecord>,
}

/// Standard JSON response envelope returned by Warehouse queryables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
  pub ok: bool,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub data: Option<T>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
}

impl<T: Serialize> ApiResponse<T> {
  fn ok(data: T) -> String {
    serde_json::to_string(&Self {
      ok: true,
      data: Some(data),
      error: None,
    })
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"serialization error\"}".to_string())
  }
}

fn err_response(msg: impl Into<String>) -> String {
  serde_json::to_string(&ApiResponse::<serde_json::Value> {
    ok: false,
    data: None,
    error: Some(msg.into()),
  })
  .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"error\"}".to_string())
}

fn default_list_action() -> ConfigAction {
  ConfigAction::List
}

fn payload_str(query: &zenoh::query::Query) -> String {
  query
    .payload()
    .and_then(|p| p.try_to_string().ok())
    .map(|s| s.into_owned())
    .unwrap_or_default()
}

fn attachment_api_key(query: &zenoh::query::Query) -> Option<String> {
  query
    .attachment()
    .and_then(|a| a.try_to_string().ok())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

async fn check_perm(
  store: &WarehouseStore,
  presented_key: Option<&str>,
  required_scope: &str,
) -> bool {
  let primary = store.config.lock().await.primary_api_key.clone();
  let auth = store.auth_state.lock().await;
  has_permission(&auth, &primary, presented_key, required_scope)
}

async fn apply_patch_and_reload(
  store: &WarehouseStore,
  scope: &str,
  patch: &serde_json::Value,
) -> Result<Config, String> {
  let config_path = store
    .config_file_path
    .lock()
    .await
    .clone()
    .ok_or_else(|| "config_file_path not initialized".to_string())?;
  let data_dir = PathBuf::from(store.config.lock().await.data_dir.to_string());

  let (_, effective) =
    carbon_composition::config::apply_scoped_patch(&config_path, &data_dir, scope, patch)
      .map_err(|e| format!("Failed to apply `{scope}` patch: {e}"))?;

  let updated: Config = serde_json::from_value(effective)
    .map_err(|e| format!("Failed to deserialize updated config: {e}"))?;
  *store.config.lock().await = updated.clone();
  Ok(updated)
}

async fn request_dual_confirmation(
  session: &zenoh::Session,
  store: &WarehouseStore,
  instance_id: &str,
  action: &str,
  target: &str,
  summary: &str,
) -> bool {
  let id = uuid::Uuid::new_v4().to_string();
  let (tx, rx) = oneshot::channel();
  store.pending_confirmations.lock().await.insert(id.clone(), tx);

  let req = ConfirmationRequest {
    id: id.clone(),
    action: action.to_string(),
    target: target.to_string(),
    summary: summary.to_string(),
    requester: None,
  };

  let req_key = format!("com/reboot-codes/clover/hub/{instance_id}/warehouse/confirmations/request");
  if let Ok(json) = serde_json::to_string(&req) {
    let _ = session.put(&req_key, json).await;
  }

  let approved = match tokio::time::timeout(std::time::Duration::from_secs(30), rx).await {
    Ok(Ok(val)) => val,
    _ => false,
  };

  store.pending_confirmations.lock().await.remove(&id);
  approved
}

fn build_prefixes(instance_id: &str, _is_dominant: bool) -> Vec<String> {
  vec![
    format!("com/reboot-codes/clover/hub/{instance_id}/warehouse"),
    "com/reboot-codes/clover/hub/@self/warehouse".to_string(),
  ]
}

/// Spawns all Warehouse Zenoh queryables and keeps the wildcard subscriber active.
#[instrument(skip(ipc_token, ipc_session, store))]
pub async fn handle_ipc(
  ipc_token: CancellationToken,
  ipc_session: Arc<zenoh::Session>,
  evt_id: String,
  store: WarehouseStore,
) {
  let (instance_id, is_dominant) = {
    let cfg = store.config.lock().await;
    (cfg.instance_id.clone(), cfg.node_role == NodeRole::Dominant)
  };
  let prefixes = build_prefixes(&instance_id, is_dominant);

  let mut tasks = Vec::new();

  for prefix in prefixes {
    // 1. Compiled effective config queryable
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/config");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let cfg = st.config.lock().await.clone();
              if let Ok(json) = serde_json::to_string(&cfg) {
                let _ = query.reply(query.key_expr().as_str(), json).await;
              }
            }
          }
        }
      }));
    }

    // 2. Scoped repos endpoint
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/config/repos");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: RepoConfigRequest = if raw.trim().is_empty() {
                RepoConfigRequest { action: ConfigAction::List, api_key: None, id: None, repo: None }
              } else {
                match serde_json::from_str(&raw) {
                  Ok(r) => r,
                  Err(e) => {
                    let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                    continue;
                  }
                }
              };
              let att_key = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              let reply = match req.action {
                ConfigAction::List => {
                  if !check_perm(&st, key_ref, "management:read:repos").await {
                    err_response("Permission denied: management:read:repos")
                  } else {
                    ApiResponse::ok(st.config.lock().await.repos.clone())
                  }
                }
                ConfigAction::Upsert => {
                  if !check_perm(&st, key_ref, "management:write:repos").await {
                    err_response("Permission denied: management:write:repos")
                  } else if let (Some(id), Some(repo)) = (req.id, req.repo) {
                    let patch = serde_json::json!({ "repos": { id: repo } });
                    match apply_patch_and_reload(&st, "repos", &patch).await {
                      Ok(cfg) => ApiResponse::ok(cfg.repos),
                      Err(e) => err_response(e),
                    }
                  } else {
                    err_response("Missing `id` or `repo`")
                  }
                }
                ConfigAction::Remove => {
                  if !check_perm(&st, key_ref, "management:remove:repos").await {
                    err_response("Permission denied: management:remove:repos")
                  } else if let Some(id) = req.id {
                    let ok = request_dual_confirmation(
                      &s,
                      &st,
                      &iid,
                      "remove_repo",
                      &id,
                      &format!("Remove repository `{id}`?"),
                    ).await;
                    if !ok {
                      err_response("Confirmation denied or timed out")
                    } else {
                      let patch = serde_json::json!({ "repos": { id: serde_json::Value::Null } });
                      match apply_patch_and_reload(&st, "repos", &patch).await {
                        Ok(cfg) => ApiResponse::ok(cfg.repos),
                        Err(e) => err_response(e),
                      }
                    }
                  } else {
                    err_response("Missing `id`")
                  }
                }
              };
              let _ = query.reply(query.key_expr().as_str(), reply).await;
            }
          }
        }
      }));
    }

    // 3. Scoped modules endpoint
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/config/modules");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: GenericScopedConfigRequest = if raw.trim().is_empty() {
                GenericScopedConfigRequest { action: ConfigAction::List, api_key: None, id: None, value: None }
              } else {
                match serde_json::from_str(&raw) {
                  Ok(r) => r,
                  Err(e) => {
                    let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                    continue;
                  }
                }
              };
              let att_key = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              let reply = match req.action {
                ConfigAction::List => {
                  if !check_perm(&st, key_ref, "management:read:modules").await {
                    err_response("Permission denied: management:read:modules")
                  } else {
                    ApiResponse::ok(st.config.lock().await.modman.static_modules.clone())
                  }
                }
                ConfigAction::Upsert => {
                  if !check_perm(&st, key_ref, "management:write:modules").await {
                    err_response("Permission denied: management:write:modules")
                  } else if let (Some(id), Some(val)) = (req.id, req.value) {
                    let patch = serde_json::json!({ "modman": { "static_modules": { id: val } } });
                    match apply_patch_and_reload(&st, "modules", &patch).await {
                      Ok(cfg) => ApiResponse::ok(cfg.modman.static_modules),
                      Err(e) => err_response(e),
                    }
                  } else {
                    err_response("Missing `id` or `value`")
                  }
                }
                ConfigAction::Remove => {
                  if !check_perm(&st, key_ref, "management:remove:modules").await {
                    err_response("Permission denied: management:remove:modules")
                  } else if let Some(id) = req.id {
                    let ok = request_dual_confirmation(
                      &s,
                      &st,
                      &iid,
                      "remove_module",
                      &id,
                      &format!("Delete adopted module `{id}`?"),
                    ).await;
                    if !ok {
                      err_response("Confirmation denied or timed out")
                    } else {
                      let patch = serde_json::json!({ "modman": { "static_modules": { id: serde_json::Value::Null } } });
                      match apply_patch_and_reload(&st, "modules", &patch).await {
                        Ok(cfg) => ApiResponse::ok(cfg.modman.static_modules),
                        Err(e) => err_response(e),
                      }
                    }
                  } else {
                    err_response("Missing `id`")
                  }
                }
              };
              let _ = query.reply(query.key_expr().as_str(), reply).await;
            }
          }
        }
      }));
    }

    // 4. Scoped apps & sensor_fusion/responses endpoints (patch-apps.json / patch-sensor_fusion.json)
    for (suffix, scope_name, perm_noun) in [
      ("config/apps", "apps", "apps"),
      ("config/sensor_fusion/responses", "sensor_fusion", "sensor_fusion"),
    ] {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/{suffix}");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: GenericScopedConfigRequest = if raw.trim().is_empty() {
                GenericScopedConfigRequest { action: ConfigAction::List, api_key: None, id: None, value: None }
              } else {
                match serde_json::from_str(&raw) {
                  Ok(r) => r,
                  Err(e) => {
                    let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                    continue;
                  }
                }
              };
              let att_key = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());

              let config_dir = st
                .config_file_path
                .lock()
                .await
                .as_ref()
                .and_then(|p| p.parent().map(|d| d.join("config.d")));

              let Some(config_d) = config_dir else {
                let _ = query.reply(query.key_expr().as_str(), err_response("Warehouse config directory unavailable")).await;
                continue;
              };
              let patch_file = config_d.join(format!("patch-{scope_name}.json"));
              let mut entries: HashMap<String, serde_json::Value> = if patch_file.exists() {
                std::fs::read_to_string(&patch_file)
                  .ok()
                  .and_then(|c| serde_json_lenient::from_str(&c).ok())
                  .unwrap_or_default()
              } else {
                HashMap::new()
              };

              let reply = match req.action {
                ConfigAction::List => {
                  if !check_perm(&st, key_ref, &format!("management:read:{perm_noun}")).await {
                    err_response(format!("Permission denied: management:read:{perm_noun}"))
                  } else {
                    ApiResponse::ok(entries)
                  }
                }
                ConfigAction::Upsert => {
                  if !check_perm(&st, key_ref, &format!("management:write:{perm_noun}")).await {
                    err_response(format!("Permission denied: management:write:{perm_noun}"))
                  } else if let (Some(id), Some(val)) = (req.id, req.value) {
                    if scope_name == "apps" {
                      let _ = serde_json::from_value::<RawApplicationSpec>(val.clone());
                    }
                    entries.insert(id, val);
                    let _ = std::fs::create_dir_all(&config_d);
                    match serde_json::to_string_pretty(&entries).and_then(|s| Ok(std::fs::write(&patch_file, s))) {
                      Ok(Ok(_)) => ApiResponse::ok(entries),
                      _ => err_response("Failed to persist scoped patch"),
                    }
                  } else {
                    err_response("Missing `id` or `value`")
                  }
                }
                ConfigAction::Remove => {
                  if !check_perm(&st, key_ref, &format!("management:remove:{perm_noun}")).await {
                    err_response(format!("Permission denied: management:remove:{perm_noun}"))
                  } else if let Some(id) = req.id {
                    entries.remove(&id);
                    let _ = std::fs::create_dir_all(&config_d);
                    match serde_json::to_string_pretty(&entries).and_then(|s| Ok(std::fs::write(&patch_file, s))) {
                      Ok(Ok(_)) => ApiResponse::ok(entries),
                      _ => err_response("Failed to persist scoped patch"),
                    }
                  } else {
                    err_response("Missing `id`")
                  }
                }
              };
              let _ = query.reply(query.key_expr().as_str(), reply).await;
            }
          }
        }
      }));
    }

    // 4b. Warehouse Known Apps Catalog (`.../warehouse/config/apps/catalog`)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/config/apps/catalog");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let att_key = attachment_api_key(&query);
              let raw = payload_str(&query);
              let req = if raw.trim().is_empty() {
                CatalogQueryRequest::default()
              } else {
                serde_json::from_str::<CatalogQueryRequest>(&raw).unwrap_or_default()
              };
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              if !check_perm(&st, key_ref, "management:read:apps").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:read:apps")).await;
                continue;
              }
              let data_dir = st.config.lock().await.data_dir.to_string();
              let catalog = scan_repo_apps_catalog(std::path::Path::new(&data_dir));
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(catalog)).await;
            }
          }
        }
      }));
    }

    // 4c. Warehouse Install App from Catalog (`.../warehouse/config/apps/install`)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/config/apps/install");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let att_key = attachment_api_key(&query);
              let raw = payload_str(&query);
              let req: InstallAppRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                  let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                  continue;
                }
              };
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              if !check_perm(&st, key_ref, "management:write:apps").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:write:apps")).await;
                continue;
              }
              let data_dir = st.config.lock().await.data_dir.to_string();
              let catalog = scan_repo_apps_catalog(std::path::Path::new(&data_dir));
              let found = catalog.into_iter().find(|entry| {
                entry.id == req.app_id
                  && req.repo_id.as_ref().is_none_or(|r| &entry.repo_id == r)
              });
              let Some(entry) = found else {
                let _ = query.reply(query.key_expr().as_str(), err_response(format!("App '{}' not found in repo catalog", req.app_id))).await;
                continue;
              };
              let Some(config_d) = st.config_file_path.lock().await.as_ref().and_then(|p| p.parent().map(|d| d.join("config.d"))) else {
                let _ = query.reply(query.key_expr().as_str(), err_response("Warehouse config directory unavailable")).await;
                continue;
              };
              let patch_file = config_d.join("patch-apps.json");
              let mut entries: HashMap<String, serde_json::Value> = if patch_file.exists() {
                std::fs::read_to_string(&patch_file)
                  .ok()
                  .and_then(|c| serde_json_lenient::from_str(&c).ok())
                  .unwrap_or_default()
              } else {
                HashMap::new()
              };
              entries.insert(
                entry.id.clone(),
                serde_json::json!({
                  "id": entry.id,
                  "name": entry.name,
                  "version": entry.version,
                  "source_repo": entry.repo_id,
                  "manifest_path": entry.manifest_path,
                  "load_on_startup": req.load_on_startup,
                  "requested_permissions": entry.requested_permissions,
                  "activities": entry.activities,
                }),
              );
              let _ = std::fs::create_dir_all(&config_d);
              let reply = match serde_json::to_string_pretty(&entries).and_then(|s| Ok(std::fs::write(&patch_file, s))) {
                Ok(Ok(_)) => ApiResponse::ok(entry),
                _ => err_response("Failed to persist patch-apps.json"),
              };
              let _ = query.reply(query.key_expr().as_str(), reply).await;
            }
          }
        }
      }));
    }

    // 4d. Warehouse App Permissions & Startup Compiler (`.../warehouse/config/apps/permissions`)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/config/apps/permissions");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let att_key = attachment_api_key(&query);
              let raw = payload_str(&query);
              let req: AppPermissionsRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                  let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                  continue;
                }
              };
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              if !check_perm(&st, key_ref, "management:write:apps").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:write:apps")).await;
                continue;
              }
              let Some(config_d) = st.config_file_path.lock().await.as_ref().and_then(|p| p.parent().map(|d| d.join("config.d"))) else {
                let _ = query.reply(query.key_expr().as_str(), err_response("Warehouse config directory unavailable")).await;
                continue;
              };
              let patch_file = config_d.join("patch-apps.json");
              let mut entries: HashMap<String, serde_json::Value> = if patch_file.exists() {
                std::fs::read_to_string(&patch_file)
                  .ok()
                  .and_then(|c| serde_json_lenient::from_str(&c).ok())
                  .unwrap_or_default()
              } else {
                HashMap::new()
              };
              let mut app_obj = entries
                .get(&req.app_id)
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
              let requested: Vec<String> = app_obj
                .get("requested_permissions")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
              let compiled = compile_app_permission_stack(
                &requested,
                req.granted_scopes.as_deref(),
                &req.denied_scopes,
                &iid,
              );
              app_obj.insert(
                "granted_scopes".to_string(),
                serde_json::to_value(&compiled.effective_scopes).unwrap_or_default(),
              );
              app_obj.insert(
                "denied_scopes".to_string(),
                serde_json::to_value(&compiled.denied_scopes).unwrap_or_default(),
              );
              if let Some(startup) = req.load_on_startup {
                app_obj.insert("load_on_startup".to_string(), serde_json::Value::Bool(startup));
              }
              entries.insert(req.app_id.clone(), serde_json::Value::Object(app_obj));
              let _ = std::fs::create_dir_all(&config_d);
              let _ = serde_json::to_string_pretty(&entries).map(|s| std::fs::write(&patch_file, s));

              let snapshot = {
                let mut auth = st.auth_state.lock().await;
                let key_id = format!("app-{}", req.app_id);
                if let Some(rec) = auth.keys.get_mut(&key_id) {
                  rec.scopes = compiled.effective_scopes.clone();
                }
                if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                  let _ = save_auth_state(cfg_path, &auth);
                }
                auth.clone()
              };
              let data_dir_path = PathBuf::from(st.config.lock().await.data_dir.to_string());
              let _ = sync_zenoh_auth_and_acl(&data_dir_path, Some(&s), &snapshot, &iid).await;
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(compiled)).await;
            }
          }
        }
      }));
    }

    // 4e. Node/CloverHub Host Restart (`.../warehouse/config/node/*/restart`)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/config/node/*/restart");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let att_key = attachment_api_key(&query);
              let raw = payload_str(&query);
              let req_key = serde_json::from_str::<CatalogQueryRequest>(&raw)
                .ok()
                .and_then(|r| r.api_key);
              let key_ref = req_key.as_deref().or(att_key.as_deref());
              if !check_perm(&st, key_ref, "management:write:nodes").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:write:nodes")).await;
                continue;
              }
              info!("Node restart requested on {}", query.key_expr().as_str());
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(true)).await;
              tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = std::process::Command::new("systemctl")
                  .args(["restart", "clover-hub"])
                  .status();
              });
            }
          }
        }
      }));
    }

    // 4f. System & Spanner Themes (`.../warehouse/config/themes`)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/config/themes");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let data_dir = st
                .config_file_path
                .lock()
                .await
                .as_ref()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_else(|| std::path::PathBuf::from("/opt/clover"));
              let presets = crate::server::warehouse::themes::load_theme_presets(&data_dir);
              let reply = ApiResponse::ok(presets);
              let _ = query.reply(query.key_expr().as_str(), serde_json::to_string(&reply).unwrap_or_default()).await;
            }
          }
        }
      }));
    }

    // 5. Scoped nodes endpoint
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/config/nodes");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: NodeConfigRequest = if raw.trim().is_empty() {
                NodeConfigRequest { action: ConfigAction::List, api_key: None, node: None, node_id: None }
              } else {
                match serde_json::from_str(&raw) {
                  Ok(r) => r,
                  Err(e) => {
                    let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                    continue;
                  }
                }
              };
              let att_key = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att_key.as_deref());
              let reply = match req.action {
                ConfigAction::List => {
                  if !check_perm(&st, key_ref, "management:read:nodes").await {
                    err_response("Permission denied: management:read:nodes")
                  } else {
                    ApiResponse::ok(st.nodes_state.lock().await.nodes.clone())
                  }
                }
                ConfigAction::Upsert => {
                  if !check_perm(&st, key_ref, "management:write:nodes").await {
                    err_response("Permission denied: management:write:nodes")
                  } else if let Some(node) = req.node {
                    let mut guard = st.nodes_state.lock().await;
                    guard.nodes.insert(node.node_id.clone(), node);
                    if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                      let _ = save_nodes_state(cfg_path, &guard);
                    }
                    ApiResponse::ok(guard.nodes.clone())
                  } else {
                    err_response("Missing `node`")
                  }
                }
                ConfigAction::Remove => {
                  if !check_perm(&st, key_ref, "management:remove:nodes").await {
                    err_response("Permission denied: management:remove:nodes")
                  } else if let Some(node_id) = req.node_id {
                    let ok = request_dual_confirmation(
                      &s,
                      &st,
                      &iid,
                      "remove_node",
                      &node_id,
                      &format!("Remove node `{node_id}` from instance?"),
                    ).await;
                    if !ok {
                      err_response("Confirmation denied or timed out")
                    } else {
                      let mut guard = st.nodes_state.lock().await;
                      guard.nodes.remove(&node_id);
                      if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                        let _ = save_nodes_state(cfg_path, &guard);
                      }
                      ApiResponse::ok(guard.nodes.clone())
                    }
                  } else {
                    err_response("Missing `node_id`")
                  }
                }
              };
              let _ = query.reply(query.key_expr().as_str(), reply).await;
            }
          }
        }
      }));
    }

    // 6. Auth endpoints: keys/list, keys/issue, keys/revoke, pair
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/auth/keys/list");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let att = attachment_api_key(&query);
              if !check_perm(&st, att.as_deref(), "management:read:auth").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:read:auth")).await;
                continue;
              }
              let auth = st.auth_state.lock().await;
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(&*auth)).await;
            }
          }
        }
      }));
    }

    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/auth/keys/issue");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: IssueApiKeyRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                  let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                  continue;
                }
              };
              let att = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att.as_deref());
              if !check_perm(&st, key_ref, "management:write:auth").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:write:auth")).await;
                continue;
              }

              let id = req.id.unwrap_or_else(|| format!("key-{}", uuid::Uuid::new_v4()));
              let record = ApiKeyRecord {
                id: id.clone(),
                key: format!("clv_{}", uuid::Uuid::new_v4().simple()),
                subject_type: req.subject_type,
                scopes: req.scopes,
                node_id: req.node_id,
                app_id: req.app_id,
                created_at: format!("{:?}", std::time::SystemTime::now()),
                revoked: false,
              };

              let snapshot = {
                let mut auth = st.auth_state.lock().await;
                auth.keys.insert(id, record.clone());
                if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                  let _ = save_auth_state(cfg_path, &auth);
                }
                auth.clone()
              };
              let data_dir_path = PathBuf::from(st.config.lock().await.data_dir.to_string());
              let _ = sync_zenoh_auth_and_acl(&data_dir_path, Some(&s), &snapshot, &iid).await;
              info!("Issued scoped API key `{}`", record.id);
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(record)).await;
              if let Some(router) = st.zenoh_router.lock().await.clone() {
                tokio::spawn(async move {
                  tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                  let _ = router.restart().await;
                });
              }
            }
          }
        }
      }));
    }

    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/auth/keys/revoke");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: RevokeApiKeyRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                  let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                  continue;
                }
              };
              let att = attachment_api_key(&query);
              let key_ref = req.api_key.as_deref().or(att.as_deref());
              if !check_perm(&st, key_ref, "management:write:auth").await {
                let _ = query.reply(query.key_expr().as_str(), err_response("Permission denied: management:write:auth")).await;
                continue;
              }

              let snapshot = {
                let mut auth = st.auth_state.lock().await;
                if let Some(rec) = auth.keys.get_mut(&req.id) {
                  rec.revoked = true;
                }
                if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                  let _ = save_auth_state(cfg_path, &auth);
                }
                auth.clone()
              };
              let data_dir_path = PathBuf::from(st.config.lock().await.data_dir.to_string());
              let _ = sync_zenoh_auth_and_acl(&data_dir_path, Some(&s), &snapshot, &iid).await;
              info!("Revoked API key `{}`", req.id);
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(true)).await;
              if let Some(router) = st.zenoh_router.lock().await.clone() {
                tokio::spawn(async move {
                  tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                  let _ = router.restart().await;
                });
              }
            }
          }
        }
      }));
    }

    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/auth/pair");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              let req: PairRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                  let _ = query.reply(query.key_expr().as_str(), err_response(format!("Invalid payload: {e}"))).await;
                  continue;
                }
              };
              let primary = st.config.lock().await.primary_api_key.clone();
              if req.primary_api_key != primary {
                let _ = query.reply(query.key_expr().as_str(), err_response("Invalid primary_api_key for pairing")).await;
                continue;
              }
              if let Some(existing_id) = req.id.as_ref() {
                if let Some(existing) = st.auth_state.lock().await.keys.get(existing_id).cloned() {
                  if !existing.revoked {
                    let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(existing)).await;
                    continue;
                  }
                }
              }
              let id = req.id.unwrap_or_else(|| format!("paired-{}", uuid::Uuid::new_v4()));
              let record = ApiKeyRecord {
                id: id.clone(),
                key: format!("clv_{}", uuid::Uuid::new_v4().simple()),
                subject_type: req.subject_type,
                scopes: if req.scopes.is_empty() { vec!["*".to_string()] } else { req.scopes },
                node_id: req.node.as_ref().map(|n| n.node_id.clone()),
                app_id: None,
                created_at: format!("{:?}", std::time::SystemTime::now()),
                revoked: false,
              };
              if let Some(mut node) = req.node {
                node.api_key_id = Some(id.clone());
                node.approved = true;
                let mut nodes = st.nodes_state.lock().await;
                nodes.nodes.insert(node.node_id.clone(), node);
                if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                  let _ = save_nodes_state(cfg_path, &nodes);
                }
              }
              let snapshot = {
                let mut auth = st.auth_state.lock().await;
                auth.keys.insert(id, record.clone());
                if let Some(cfg_path) = st.config_file_path.lock().await.as_ref() {
                  let _ = save_auth_state(cfg_path, &auth);
                }
                auth.clone()
              };
              let data_dir_path = PathBuf::from(st.config.lock().await.data_dir.to_string());
              let _ = sync_zenoh_auth_and_acl(&data_dir_path, Some(&s), &snapshot, &iid).await;
              let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(record)).await;
              if let Some(router) = st.zenoh_router.lock().await.clone() {
                tokio::spawn(async move {
                  tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                  let _ = router.restart().await;
                });
              }
            }
          }
        }
      }));
    }

    // 6b. Confirmation prompt bridge (used by AppDaemon/services to prompt SystemUI/Spanner)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let iid = instance_id.clone();
      let key = format!("{prefix}/confirmations/prompt");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              if let Ok(req) = serde_json::from_str::<ConfirmationRequest>(&raw) {
                let approved = request_dual_confirmation(&s, &st, &iid, &req.action, &req.target, &req.summary).await;
                let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(approved)).await;
              } else {
                let _ = query.reply(query.key_expr().as_str(), err_response("Invalid ConfirmationRequest payload")).await;
              }
            }
          }
        }
      }));
    }

    // 7. Confirmation responder (SystemUI Overlay or Spanner)
    {
      let s = ipc_session.clone();
      let st = store.clone();
      let tok = ipc_token.clone();
      let key = format!("{prefix}/confirmations/respond");
      tasks.push(tokio::spawn(async move {
        let Ok(q) = s.declare_queryable(&key).await else { return };
        loop {
          tokio::select! {
            _ = tok.cancelled() => break,
            Ok(query) = q.recv_async() => {
              let raw = payload_str(&query);
              if let Ok(resp) = serde_json::from_str::<ConfirmationResponse>(&raw) {
                if let Some(tx) = st.pending_confirmations.lock().await.remove(&resp.id) {
                  let _ = tx.send(resp.approved);
                  let _ = query.reply(query.key_expr().as_str(), ApiResponse::ok(true)).await;
                } else {
                  let _ = query.reply(query.key_expr().as_str(), err_response("Confirmation ID not found or expired")).await;
                }
              } else {
                let _ = query.reply(query.key_expr().as_str(), err_response("Invalid ConfirmationResponse payload")).await;
              }
            }
          }
        }
      }));
    }
  }

  let subscriber = ipc_session
    .declare_subscriber(&format!("{evt_id}/**"))
    .await
    .unwrap();

  loop {
    tokio::select! {
      _ = ipc_token.cancelled() => break,
      res = subscriber.recv_async() => {
        match res {
          Ok(sample) => {
            let payload = sample
              .payload()
              .try_to_string()
              .unwrap_or_else(|e| e.to_string().into());
            debug!(
              ">> [Warehouse] Received {} ('{}': '{}')",
              sample.kind(),
              sample.key_expr().as_str(),
              payload
            );
          }
          Err(msg) => {
            error!("{}", msg);
          }
        }
      }
    }
  }

  for t in tasks {
    t.abort();
  }
}

/// Scans `<data_dir>/repos/` for `app.json` / `clover-app.json` manifests to build
/// the known-apps catalog returned by `.../warehouse/config/apps/catalog`.
fn scan_repo_apps_catalog(data_dir: &std::path::Path) -> Vec<RepoAppCatalogEntry> {
  let repos_root = data_dir.join("repos");
  if !repos_root.exists() {
    return Vec::new();
  }
  let mut entries = Vec::new();
  let mut stack = vec![(repos_root.clone(), 0usize)];
  while let Some((dir, depth)) = stack.pop() {
    if depth > 4 {
      continue;
    }
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
      continue;
    };
    for entry in read_dir.flatten() {
      let path = entry.path();
      if path.is_dir() {
        stack.push((path, depth + 1));
        continue;
      }
      let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
      if file_name != "app.json" && file_name != "clover-app.json" {
        continue;
      }
      let Ok(raw) = std::fs::read_to_string(&path) else {
        continue;
      };
      if let Ok(manifest) = serde_json_lenient::from_str::<AppManifest>(&raw) {
        let rel = path
          .strip_prefix(&repos_root)
          .unwrap_or(&path)
          .to_string_lossy()
          .to_string();
        let repo_id = rel
          .split(std::path::MAIN_SEPARATOR)
          .next()
          .unwrap_or("unknown")
          .to_string();
        entries.push(RepoAppCatalogEntry {
          id: manifest.id,
          name: manifest.name,
          version: manifest.version,
          description: manifest.description,
          repo_id: manifest.source_repo.unwrap_or(repo_id),
          manifest_path: rel,
          requested_permissions: manifest.requested_permissions,
          activities: if manifest.activities.is_empty() {
            vec![AppActivitySpec::primary_default()]
          } else {
            manifest.activities
          },
        });
      }
    }
  }
  entries.sort_by(|a, b| a.id.cmp(&b.id));
  entries
}
