//! # Warehouse Authentication, API Keys, and Zenoh ACLs
//!
//! Manages API keys, scoped permissions, multi-node registration records, and
//! Zenoh `auth_usrpwd` + `access_control` (ACL) compilation/syncing via the
//! Zenoh admin space and `./config.d/patch-auth.json`.

use crate::server::warehouse::config::models::NodeRole;
use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;
use std::path::{
  Path,
  PathBuf,
};
use tracing::{
  debug,
  info,
  warn,
};

/// Category of identity bound to an issued Warehouse API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthSubjectType {
  Admin,
  Configurator,
  Service,
  Node,
  Application,
}

/// Persisted API key and permission scope record stored in `./config.d/patch-auth.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyRecord {
  pub id: String,
  /// Plaintext API key so Warehouse can re-hydrate Zenoh `auth_usrpwd` and ACLs on startup.
  pub key: String,
  pub subject_type: AuthSubjectType,
  #[serde(default)]
  pub scopes: Vec<String>,
  #[serde(default)]
  pub node_id: Option<String>,
  #[serde(default)]
  pub app_id: Option<String>,
  #[serde(default)]
  pub created_at: String,
  #[serde(default)]
  pub revoked: bool,
}

/// Root structure persisted in `./config.d/patch-auth.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthPatchState {
  #[serde(default)]
  pub keys: HashMap<String, ApiKeyRecord>,
}

/// Multi-node registration record persisted in `./config.d/patch-nodes.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRecord {
  pub node_id: String,
  #[serde(default)]
  pub name: Option<String>,
  #[serde(default)]
  pub role: NodeRole,
  #[serde(default)]
  pub address: Option<String>,
  #[serde(default)]
  pub api_key_id: Option<String>,
  #[serde(default)]
  pub approved: bool,
}

/// Root structure persisted in `./config.d/patch-nodes.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodesPatchState {
  #[serde(default)]
  pub nodes: HashMap<String, NodeRecord>,
}

/// Confirmation prompt emitted to both SystemUI Overlay and connected Configurators (e.g. Spanner)
/// before destructive Warehouse mutations are applied.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationRequest {
  pub id: String,
  pub action: String,
  pub target: String,
  pub summary: String,
  #[serde(default)]
  pub requester: Option<String>,
}

/// Response sent by either SystemUI Overlay or a Configurator for a pending confirmation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationResponse {
  pub id: String,
  pub approved: bool,
  #[serde(default)]
  pub responder: Option<String>,
}

fn config_d_dir(config_file_path: &Path) -> PathBuf {
  config_file_path
    .parent()
    .unwrap_or_else(|| Path::new("."))
    .join("config.d")
}

/// Loads `./config.d/patch-auth.json` and ensures the primary admin key is seeded.
pub fn load_auth_state(config_file_path: &Path, primary_api_key: &str) -> AuthPatchState {
  let path = config_d_dir(config_file_path).join("patch-auth.json");
  let mut state = if path.exists() {
    std::fs::read_to_string(&path)
      .ok()
      .and_then(|raw| serde_json_lenient::from_str::<AuthPatchState>(&raw).ok())
      .unwrap_or_default()
  } else {
    AuthPatchState::default()
  };

  if !primary_api_key.trim().is_empty() {
    state
      .keys
      .entry("primary".to_string())
      .and_modify(|rec| {
        rec.key = primary_api_key.to_string();
        rec.revoked = false;
      })
      .or_insert_with(|| ApiKeyRecord {
        id: "primary".to_string(),
        key: primary_api_key.to_string(),
        subject_type: AuthSubjectType::Admin,
        scopes: vec!["*".to_string()],
        node_id: None,
        app_id: None,
        created_at: "bootstrap".to_string(),
        revoked: false,
      });
  }

  state
}

/// Persists `AuthPatchState` to `./config.d/patch-auth.json`.
pub fn save_auth_state(config_file_path: &Path, state: &AuthPatchState) -> anyhow::Result<()> {
  let dir = config_d_dir(config_file_path);
  std::fs::create_dir_all(&dir)?;
  let path = dir.join("patch-auth.json");
  let serialized = serde_json::to_string_pretty(state)?;
  std::fs::write(path, serialized)?;
  Ok(())
}

/// Loads `./config.d/patch-nodes.json`.
pub fn load_nodes_state(config_file_path: &Path) -> NodesPatchState {
  let path = config_d_dir(config_file_path).join("patch-nodes.json");
  if path.exists() {
    std::fs::read_to_string(&path)
      .ok()
      .and_then(|raw| serde_json_lenient::from_str::<NodesPatchState>(&raw).ok())
      .unwrap_or_default()
  } else {
    NodesPatchState::default()
  }
}

/// Persists `NodesPatchState` to `./config.d/patch-nodes.json`.
pub fn save_nodes_state(config_file_path: &Path, state: &NodesPatchState) -> anyhow::Result<()> {
  let dir = config_d_dir(config_file_path);
  std::fs::create_dir_all(&dir)?;
  let path = dir.join("patch-nodes.json");
  let serialized = serde_json::to_string_pretty(state)?;
  std::fs::write(path, serialized)?;
  Ok(())
}

/// Checks whether a presented API key satisfies `required_scope`.
///
/// Paired [`AuthSubjectType::Configurator`] and [`AuthSubjectType::Admin`] keys
/// only require a valid, non-revoked key (bypassing granular scope checks),
/// whereas [`AuthSubjectType::Application`] and other subject types enforce
/// granular scope matching.
pub fn has_permission(
  state: &AuthPatchState,
  primary_api_key: &str,
  presented_key: Option<&str>,
  required_scope: &str,
) -> bool {
  let Some(key) = presented_key.map(str::trim).filter(|k| !k.is_empty()) else {
    // Allow local unauthenticated calls when primary_api_key is still default "CHANGE_ME"
    return primary_api_key == "CHANGE_ME";
  };

  if !primary_api_key.is_empty() && key == primary_api_key {
    return true;
  }

  state
    .keys
    .values()
    .filter(|rec| !rec.revoked && rec.key == key)
    .any(|rec| {
      matches!(
        rec.subject_type,
        AuthSubjectType::Admin | AuthSubjectType::Configurator
      ) || rec.scopes.iter().any(|s| scope_matches(s, required_scope))
    })
}

/// Output of compiling an application's requested permissions and user overrides
/// into Warehouse API scopes, Zenoh ACL key expressions, and container entitlements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledPermissionStack {
  pub effective_scopes: Vec<String>,
  pub denied_scopes: Vec<String>,
  pub zenoh_key_exprs: Vec<String>,
}

/// Compiles an application's permission stack from its manifest `requested` scopes,
/// optional user `granted_overrides`, and explicitly `denied` scopes.
pub fn compile_app_permission_stack(
  requested: &[String],
  granted_overrides: Option<&[String]>,
  denied: &[String],
  instance_id: &str,
) -> CompiledPermissionStack {
  let base = granted_overrides.unwrap_or(requested);
  let mut effective_scopes = Vec::new();
  for scope in base {
    let trimmed = scope.trim();
    if trimmed.is_empty()
      || denied.iter().any(|d| d.trim() == trimmed)
      || effective_scopes.iter().any(|e| e == trimmed)
    {
      continue;
    }
    effective_scopes.push(trimmed.to_string());
  }

  let mut zenoh_key_exprs = Vec::new();
  for scope in &effective_scopes {
    for expr in scope_to_zenoh_key_exprs(scope, instance_id) {
      if !zenoh_key_exprs.contains(&expr) {
        zenoh_key_exprs.push(expr);
      }
    }
  }

  CompiledPermissionStack {
    effective_scopes,
    denied_scopes: denied.to_vec(),
    zenoh_key_exprs,
  }
}

fn scope_matches(granted: &str, required: &str) -> bool {
  if granted == "*" || granted == required {
    return true;
  }
  if let Some(prefix) = granted.strip_suffix(":*") {
    return required == prefix || required.starts_with(&format!("{prefix}:"));
  }
  false
}

/// Maps a Clover permission scope into Zenoh key expressions for ACL compilation.
pub fn scope_to_zenoh_key_exprs(scope: &str, instance_id: &str) -> Vec<String> {
  let prefix = format!("com/reboot-codes/clover/hub/{instance_id}");
  let self_prefix = "com/reboot-codes/clover/hub/@self".to_string();

  let expand = |suffix: &str| -> Vec<String> {
    vec![
      format!("{prefix}/{suffix}"),
      format!("{self_prefix}/{suffix}"),
    ]
  };

  if scope == "*" {
    return vec![
      "com/reboot-codes/clover/hub/**".to_string(),
      "@/**".to_string(),
    ];
  }
  if scope.starts_with("management:") {
    return expand("warehouse/**");
  }
  if scope.starts_with("modules:") {
    return expand("modman/**");
  }
  if scope.starts_with("appdaemon:") {
    return expand("appdaemon/**");
  }
  if scope.starts_with("gestures:") {
    return expand("modman/gestures/**");
  }
  if scope.starts_with("sensor_fusion:") {
    return expand("sensor_fusion/**");
  }
  if scope.starts_with("renderer:") {
    return expand("renderer/**");
  }
  expand("**")
}

/// Compiles `zenoh-credentials.txt` and `zenoh-router-auth.json5` in `data_dir` and
/// attempts live admin-space synchronization if a Zenoh session is available.
pub async fn sync_zenoh_auth_and_acl(
  data_dir: &Path,
  session: Option<&zenoh::Session>,
  state: &AuthPatchState,
  instance_id: &str,
) -> anyhow::Result<()> {
  std::fs::create_dir_all(data_dir)?;

  let creds_path = data_dir.join("zenoh-credentials.txt");
  let mut creds_lines = Vec::new();
  let mut rules = Vec::new();
  let mut subjects = Vec::new();
  let mut policies = Vec::new();

  for rec in state.keys.values().filter(|r| !r.revoked) {
    creds_lines.push(format!("{}:{}", rec.id, rec.key));

    let rule_id = format!("allow-{}", rec.id);
    let subject_id = format!("subject-{}", rec.id);
    let mut key_exprs = Vec::new();
    for scope in &rec.scopes {
      for ke in scope_to_zenoh_key_exprs(scope, instance_id) {
        if !key_exprs.contains(&ke) {
          key_exprs.push(ke);
        }
      }
    }
    if key_exprs.is_empty() {
      key_exprs.push(format!("com/reboot-codes/clover/hub/{instance_id}/status"));
    }

    rules.push(serde_json::json!({
      "id": rule_id,
      "permission": "allow",
      "flows": ["ingress", "egress"],
      "messages": [
        "declare_subscriber",
        "declare_queryable",
        "put",
        "delete",
        "query",
        "reply",
        "liveliness_token",
        "declare_liveliness_subscriber",
        "liveliness_query"
      ],
      "key_exprs": key_exprs,
    }));
    subjects.push(serde_json::json!({
      "id": subject_id,
      "usernames": [rec.id],
    }));
    policies.push(serde_json::json!({
      "rules": [rule_id],
      "subjects": [subject_id],
    }));
  }

  std::fs::write(&creds_path, creds_lines.join("\n"))?;

  let acl_doc = serde_json::json!({
    "transport": {
      "auth": {
        "usrpwd": {
          "dictionary_file": creds_path.to_string_lossy(),
        }
      }
    },
    "access_control": {
      "enabled": true,
      "default_permission": "deny",
      "rules": rules,
      "subjects": subjects,
      "policies": policies,
    }
  });

  let acl_path = data_dir.join("zenoh-router-auth.json5");
  std::fs::write(&acl_path, serde_json::to_string_pretty(&acl_doc)?)?;
  info!(
    "Compiled Zenoh credentials ({}) and ACLs ({})",
    creds_path.display(),
    acl_path.display()
  );
  if session.is_some() {
    debug!("Zenoh 1.9 adminspace only permits live updates under `plugins/`; restart zenohd with {} to enforce updated ACLs.", acl_path.display());
  }

  Ok(())
}

/// Compiles a `clover-hub://pair` URI for Spanner / Configurator onboarding.
pub fn build_pairing_uri(
  instance_id: &str,
  primary_api_key: &str,
  endpoints: &[String],
  instance_name: Option<&str>,
) -> String {
  let mut parsed =
    url::Url::parse("clover-hub://pair").expect("static pairing URI base must be valid");
  {
    let mut qp = parsed.query_pairs_mut();
    qp.append_pair("v", "1");
    qp.append_pair("instance_id", instance_id);
    qp.append_pair("key", primary_api_key);
    for ep in endpoints {
      if !ep.trim().is_empty() {
        qp.append_pair("endpoint", ep.trim());
      }
    }
    if let Some(name) = instance_name.map(str::trim).filter(|n| !n.is_empty()) {
      qp.append_pair("name", name);
    }
  }
  parsed.to_string()
}

/// Renders a compact UTF-8 terminal QR code for `uri` using Unicode half-blocks.
pub fn render_pairing_qr_terminal(uri: &str) -> anyhow::Result<String> {
  let code = qrcode::QrCode::new(uri.as_bytes())?;
  Ok(
    code
      .render::<qrcode::render::unicode::Dense1x2>()
      .dark_color(qrcode::render::unicode::Dense1x2::Light)
      .light_color(qrcode::render::unicode::Dense1x2::Dark)
      .build(),
  )
}

/// Collects non-loopback IPv4 Zenoh endpoints (`tcp/<ip>:<port>`) on this host,
/// falling back to `tcp/localhost:<port>` if none are found.
pub fn detect_local_zenoh_endpoints(port: u16) -> Vec<String> {
  let mut out = Vec::new();
  if let Ok(addrs) = nix::ifaddrs::getifaddrs() {
    for ifa in addrs {
      if let Some(addr) = ifa.address {
        if let Some(sin) = addr.as_sockaddr_in() {
          let ip = sin.ip();
          if !ip.is_loopback() && !ip.is_unspecified() {
            let ep = format!("tcp/{ip}:{port}");
            if !out.contains(&ep) {
              out.push(ep);
            }
          }
        }
      }
    }
  }
  if out.is_empty() {
    out.push(format!("tcp/localhost:{port}"));
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_permission_wildcard_matching() {
    let mut state = AuthPatchState::default();
    state.keys.insert(
      "k1".to_string(),
      ApiKeyRecord {
        id: "k1".to_string(),
        key: "secret-app".to_string(),
        subject_type: AuthSubjectType::Application,
        scopes: vec!["management:read:*".to_string(), "modules:sense:blinkie".to_string()],
        node_id: None,
        app_id: Some("com.example.app".to_string()),
        created_at: "now".to_string(),
        revoked: false,
      },
    );
    state.keys.insert(
      "cfg1".to_string(),
      ApiKeyRecord {
        id: "cfg1".to_string(),
        key: "secret-spanner".to_string(),
        subject_type: AuthSubjectType::Configurator,
        scopes: vec![],
        node_id: None,
        app_id: None,
        created_at: "now".to_string(),
        revoked: false,
      },
    );

    assert!(has_permission(&state, "admin-key", Some("admin-key"), "anything:at:all"));
    assert!(has_permission(&state, "admin-key", Some("secret-spanner"), "management:write:repos"));
    assert!(has_permission(&state, "admin-key", Some("secret-app"), "management:read:repos"));
    assert!(!has_permission(&state, "admin-key", Some("secret-app"), "management:write:repos"));
    assert!(has_permission(&state, "admin-key", Some("secret-app"), "modules:sense:blinkie"));
    assert!(!has_permission(&state, "admin-key", Some("secret-app"), "modules:command:blinkie"));
  }

  #[test]
  fn test_compile_app_permission_stack() {
    let requested = vec![
      "modules:sense:*".to_string(),
      "modules:command:blinkie".to_string(),
    ];
    let denied = vec!["modules:command:blinkie".to_string()];
    let compiled = compile_app_permission_stack(&requested, None, &denied, "inst-1");
    assert_eq!(compiled.effective_scopes, vec!["modules:sense:*".to_string()]);
    assert!(compiled
      .zenoh_key_exprs
      .contains(&"com/reboot-codes/clover/hub/inst-1/modman/**".to_string()));
    assert!(compiled
      .zenoh_key_exprs
      .contains(&"com/reboot-codes/clover/hub/@self/modman/**".to_string()));
  }

  #[test]
  fn test_build_pairing_uri_and_terminal_qr() {
    let uri = build_pairing_uri(
      "inst-123",
      "secret-key",
      &["tcp/192.168.1.10:6699".to_string()],
      Some("Clover Rig"),
    );
    assert!(uri.starts_with("clover-hub://pair?"));
    assert!(uri.contains("v=1"));
    assert!(uri.contains("instance_id=inst-123"));
    assert!(uri.contains("key=secret-key"));
    assert!(uri.contains("endpoint=tcp%2F192.168.1.10%3A6699"));
    assert!(uri.contains("name=Clover+Rig"));

    let qr = render_pairing_qr_terminal(&uri).expect("QR render should succeed");
    assert!(!qr.trim().is_empty());
  }
}
