//! Data models, manifests, storage layout, and runtime state for AppDaemon (`appd`).

use crate::server::warehouse::repos::models::{
  ManifestCompilationFrom,
  RawBuildConfig,
  RawRepoCreds,
  ResolutionCtx,
};
use crate::server::warehouse::{
  config::models::Config,
  repos::models::{
    Optional,
    OptionalString,
    RequiredString,
  },
};
use bollard::container;
use clover_hub_macros::ManifestCompile;
use os_path::OsPath;
use serde::{
  Deserialize,
  Serialize,
};
use simple_error::SimpleError;
use std::{
  collections::HashMap,
  path::{
    Path,
    PathBuf,
  },
  sync::Arc,
};
use tokio::sync::Mutex;

/// Default activity ID launched by SystemUI when opening an application.
pub const DEFAULT_ACTIVITY_ID: &str = "primary";

/// Formats an activity identifier using `{reverse-fqdn}#{activity_id}`.
pub fn format_activity_fqdn(app_rfqdn: &str, activity_id: &str) -> String {
  let act = if activity_id.trim().is_empty() {
    DEFAULT_ACTIVITY_ID
  } else {
    activity_id.trim()
  };
  format!("{app_rfqdn}#{act}")
}

/// Parses an activity target `{reverse-fqdn}#{activity_id}` into `(app_rfqdn, activity_id)`.
pub fn parse_activity_fqdn(target: &str) -> (&str, &str) {
  match target.split_once('#') {
    Some((app, act)) if !act.is_empty() => (app, act),
    Some((app, _)) => (app, DEFAULT_ACTIVITY_ID),
    None => (target, DEFAULT_ACTIVITY_ID),
  }
}

/// Activity kind exposed by an [`AppManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
  /// Primary SystemUI-launched activity (`{app_rfqdn}#primary`).
  #[default]
  Primary,
  /// Secondary/custom activity type (`{app_rfqdn}#{activity_id}`).
  Custom(String),
}

/// Launchable activity entry declared in an [`AppManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppActivitySpec {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub kind: ActivityKind,
}

impl AppActivitySpec {
  /// Returns the default `primary` activity for an application.
  pub fn primary_default() -> Self {
    Self {
      id: DEFAULT_ACTIVITY_ID.to_string(),
      name: "Primary".to_string(),
      kind: ActivityKind::Primary,
    }
  }
}

fn default_activities() -> Vec<AppActivitySpec> {
  vec![AppActivitySpec::primary_default()]
}

fn default_true() -> bool {
  true
}

/// Host and container storage layout for a single application under `<data_dir>/apps/<app_rfqdn>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppStorageLayout {
  pub app_id: String,
  pub host_root: PathBuf,
  pub data_dir: PathBuf,
  pub config_dir: PathBuf,
  pub cache_dir: PathBuf,
  pub runtime_dir: PathBuf,
  pub credentials_file: PathBuf,
}

impl AppStorageLayout {
  /// Computes the host storage layout for `app_rfqdn` inside `base_data_dir` (e.g. `/opt/clover`).
  pub fn for_app(base_data_dir: impl AsRef<Path>, app_rfqdn: &str) -> Self {
    let safe_id: String = app_rfqdn
      .chars()
      .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
      .collect();
    let host_root = base_data_dir.as_ref().join("apps").join(safe_id);
    let data_dir = host_root.join("data");
    let config_dir = host_root.join("config");
    let cache_dir = host_root.join("cache");
    let runtime_dir = host_root.join("runtime");
    let credentials_file = runtime_dir.join("credentials.json");
    Self {
      app_id: app_rfqdn.to_string(),
      host_root,
      data_dir,
      config_dir,
      cache_dir,
      runtime_dir,
      credentials_file,
    }
  }

  /// Creates the per-app `data`, `config`, `cache`, and `runtime` host directories.
  pub fn ensure_dirs(&self) -> std::io::Result<()> {
    std::fs::create_dir_all(&self.data_dir)?;
    std::fs::create_dir_all(&self.config_dir)?;
    std::fs::create_dir_all(&self.cache_dir)?;
    std::fs::create_dir_all(&self.runtime_dir)?;
    Ok(())
  }

  /// Writes `credentials.json` to the host runtime directory for read-only container mounting.
  pub fn write_credentials(&self, creds: &AppCredentialsFile) -> std::io::Result<()> {
    self.ensure_dirs()?;
    let json = serde_json::to_string_pretty(creds)
      .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&self.credentials_file, json)?;
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      let _ = std::fs::set_permissions(&self.credentials_file, std::fs::Permissions::from_mode(0o444));
    }
    Ok(())
  }

  /// Returns Podman/Docker bind-mount specifications (`host:container:mode`).
  pub fn container_binds(&self) -> Vec<String> {
    vec![
      format!("{}:/clover/data:rw", self.data_dir.display()),
      format!("{}:/clover/config:rw", self.config_dir.display()),
      format!("{}:/clover/cache:rw", self.cache_dir.display()),
      format!("{}:/clover/credentials.json:ro", self.credentials_file.display()),
    ]
  }

  /// Returns standard `CLOVER_*` environment variables injected into the app container.
  pub fn container_env(&self, instance_id: &str, zenoh_endpoint: &str) -> Vec<String> {
    vec![
      "CLOVER_DATA_DIR=/clover/data".to_string(),
      "CLOVER_CONFIG_DIR=/clover/config".to_string(),
      "CLOVER_CACHE_DIR=/clover/cache".to_string(),
      "CLOVER_CREDENTIALS_FILE=/clover/credentials.json".to_string(),
      format!("CLOVER_APP_ID={}", self.app_id),
      format!("CLOVER_INSTANCE_ID={instance_id}"),
      format!("CLOVER_ZENOH_ENDPOINT={zenoh_endpoint}"),
    ]
  }
}

/// Read-only credentials and compiled entitlements payload mounted at `/clover/credentials.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppCredentialsFile {
  pub instance_id: String,
  pub app_id: String,
  pub auth_id: String,
  pub api_key: String,
  pub zenoh_endpoint: String,
  #[serde(default)]
  pub entitlements: Vec<String>,
}

/// Application manifest schema used by AppDaemon and Warehouse repo catalogs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppManifest {
  pub id: String,
  pub name: String,
  pub version: String,
  #[serde(default)]
  pub description: Option<String>,
  #[serde(default = "default_activities")]
  pub activities: Vec<AppActivitySpec>,
  #[serde(default)]
  pub requested_permissions: Vec<String>,
  #[serde(default)]
  pub url_handlers: Vec<String>,
  #[serde(default = "default_true")]
  pub load_on_startup: bool,
  #[serde(default)]
  pub containers: HashMap<String, ContainerConfig>,
  #[serde(default)]
  pub source_repo: Option<String>,
}

/// Summary of a known/installed application returned on `.../appdaemon/apps/all`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSummary {
  pub id: String,
  pub version: String,
  pub name: String,
  pub initialized: bool,
  #[serde(default)]
  pub running: bool,
  #[serde(default = "default_true")]
  pub load_on_startup: bool,
  #[serde(default = "default_activities")]
  pub activities: Vec<AppActivitySpec>,
  #[serde(default)]
  pub requested_permissions: Vec<String>,
}

/// Catalog entry for an application discovered in a synced Warehouse repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoAppCatalogEntry {
  pub id: String,
  pub name: String,
  pub version: String,
  #[serde(default)]
  pub description: Option<String>,
  pub repo_id: String,
  pub manifest_path: String,
  #[serde(default)]
  pub requested_permissions: Vec<String>,
  #[serde(default = "default_activities")]
  pub activities: Vec<AppActivitySpec>,
}

/// Control payload sent to `.../appdaemon/apps/{app_id}/launch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppLaunchCommand {
  #[serde(default = "default_action")]
  pub action: String,
  #[serde(default)]
  pub activity: Option<String>,
}

fn default_action() -> String {
  "launch".to_string()
}

// Code taken from the bollard crate to add deserialization via derive macro.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(remote = "container::CreateContainerOptions")]
pub struct CreateContainerOptionsDef<T>
where
  T: Into<String> + Serialize,
{
  /// Assign the specified name to the container.
  pub name: T,

  /// The platform to use for the container.
  /// Added in API v1.41.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub platform: Option<T>,
}

/// Runtime application specification managed by [`AppDStore`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Application {
  /// Unique application ID (RFQDN)
  pub id: String,
  /// Unique application sem-ver for this image
  pub version: String,
  /// Pretty name for the Application.
  pub name: String,
  /// Container specs
  #[serde(default)]
  pub containers: HashMap<String, ContainerConfig>,
  /// Is this application initialized by AppDaemon yet?
  #[serde(default)]
  pub initialized: bool,
  /// Whether the application's containers are currently running.
  #[serde(default)]
  pub running: bool,
  /// Whether AppDaemon starts this app automatically at boot.
  #[serde(default = "default_true")]
  pub load_on_startup: bool,
  /// Launchable activities (`{app_id}#{activity_id}`).
  #[serde(default = "default_activities")]
  pub activities: Vec<AppActivitySpec>,
  /// Permission scopes requested by the app manifest.
  #[serde(default)]
  pub requested_permissions: Vec<String>,
  /// URI schemes or `scheme://host` prefixes handled by this app.
  #[serde(default)]
  pub url_handlers: Vec<String>,
  /// Optional source Warehouse repository ID.
  #[serde(default)]
  pub source_repo: Option<String>,
}

impl Application {
  /// Converts this runtime application into an [`AppSummary`] for IPC responses.
  pub fn to_summary(&self) -> AppSummary {
    AppSummary {
      id: self.id.clone(),
      version: self.version.clone(),
      name: self.name.clone(),
      initialized: self.initialized,
      running: self.running,
      load_on_startup: self.load_on_startup,
      activities: self.activities.clone(),
      requested_permissions: self.requested_permissions.clone(),
    }
  }
}

/// Container creation, config, and optional build definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerConfig {
  #[serde(with = "CreateContainerOptionsDef")]
  pub options: container::CreateContainerOptions<String>,
  pub config: container::Config<String>,
  pub build: Option<BuildConfig>,
}

/// Container image/repository build configuration.
#[derive(Debug, Clone, Serialize, Deserialize, ManifestCompile)]
pub struct BuildConfig {
  /// Url to either container repo, or source git repo
  pub url: RequiredString,
  /// Optional repository creds
  pub creds: Optional<RepoCreds>,
}

/// Repository authentication credentials for container builds.
#[derive(Debug, Clone, Serialize, Deserialize, ManifestCompile)]
pub struct RepoCreds {
  /// Optional username if the login scheme requires it.
  pub username: OptionalString,
  /// Either API key or password.
  pub key: RequiredString,
}

/// Shared AppDaemon state store holding registered applications and active config.
#[derive(Debug, Clone)]
pub struct AppDStore {
  pub applications: Arc<Mutex<HashMap<String, Application>>>,
  pub config: Arc<Mutex<Config>>,
  pub url_handlers: Arc<Mutex<UrlHandlerRegistry>>,
}

impl AppDStore {
  pub fn new(optional_config: Option<Arc<Mutex<Config>>>) -> Self {
    let config = match optional_config {
      Some(cfg) => cfg,
      None => Arc::new(Mutex::new(Config::default())),
    };

    AppDStore {
      applications: Arc::new(Mutex::new(HashMap::new())),
      config,
      url_handlers: Arc::new(Mutex::new(UrlHandlerRegistry::default())),
    }
  }
}

/// Privileged LAN ports that require explicit Warehouse user confirmation before
/// an application container with LAN access may expose or target them.
pub const PRIVILEGED_LAN_PORTS: &[u16] = &[
  22,    // SSH
  445,   // SMB
  1433,  // MSSQL
  3306,  // MySQL / MariaDB
  3389,  // RDP
  5432,  // PostgreSQL
  5900,  // VNC
  6379,  // Redis
  27017, // MongoDB
];

/// Container network isolation mode derived from `Use Internet` / `Use LAN` scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkIsolationMode {
  /// Neither Internet nor LAN granted -> `network_mode = "none"`.
  IsolatedNone,
  /// Only LAN granted -> internal/LAN bridge blocking WAN egress.
  LanOnly,
  /// Only Internet granted -> `pasta:--no-map-gw` / RFC1918 LAN blocked.
  InternetOnly,
  /// Both Internet and LAN granted -> standard `bridge`.
  Full,
}

/// Resolved Podman network policy and privileged LAN ports for a container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPolicy {
  pub mode: NetworkIsolationMode,
  pub allow_internet: bool,
  pub allow_lan: bool,
  pub requested_lan_ports: Vec<u16>,
  pub privileged_lan_ports: Vec<u16>,
}

/// Resolves [`NetworkPolicy`] from an application's granted/requested permission scopes
/// and any container port numbers (`exposed_ports`).
///
/// Recognizes `net:internet` / `Use Internet`, `net:lan` / `Use LAN`, and
/// port-scoped `net:lan:<port>` / `Use LAN:<port>` scopes.
pub fn resolve_network_policy(scopes: &[String], exposed_ports: &[u16]) -> NetworkPolicy {
  let mut allow_internet = false;
  let mut allow_lan = false;
  let mut requested_lan_ports = Vec::new();

  for raw in scopes {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    if lower == "*" || lower == "net:*" {
      allow_internet = true;
      allow_lan = true;
      continue;
    }
    if lower == "net:internet" || lower == "use internet" || lower == "use_internet" {
      allow_internet = true;
    } else if lower == "net:lan" || lower == "use lan" || lower == "use_lan" {
      allow_lan = true;
    } else if let Some(port_str) = lower
      .strip_prefix("net:lan:")
      .or_else(|| lower.strip_prefix("use lan:"))
      .or_else(|| lower.strip_prefix("use_lan:"))
    {
      allow_lan = true;
      if let Ok(port) = port_str.trim().parse::<u16>() {
        if !requested_lan_ports.contains(&port) {
          requested_lan_ports.push(port);
        }
      }
    }
  }

  if allow_lan {
    for &p in exposed_ports {
      if !requested_lan_ports.contains(&p) {
        requested_lan_ports.push(p);
      }
    }
  }

  let privileged_lan_ports = if allow_lan {
    requested_lan_ports
      .iter()
      .copied()
      .filter(|p| PRIVILEGED_LAN_PORTS.contains(p))
      .collect()
  } else {
    Vec::new()
  };

  let mode = match (allow_internet, allow_lan) {
    (false, false) => NetworkIsolationMode::IsolatedNone,
    (false, true) => NetworkIsolationMode::LanOnly,
    (true, false) => NetworkIsolationMode::InternetOnly,
    (true, true) => NetworkIsolationMode::Full,
  };

  NetworkPolicy {
    mode,
    allow_internet,
    allow_lan,
    requested_lan_ports,
    privileged_lan_ports,
  }
}

/// Request payload sent to `.../appdaemon/open-url` or forwarded to `.../apps/{app_id}/open-url`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenUrlRequest {
  pub url: String,
  #[serde(default)]
  pub source_app_id: Option<String>,
}

/// Dynamic URL handler registration payload sent to `.../appdaemon/open-url/register`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterUrlHandlerRequest {
  pub app_id: String,
  pub patterns: Vec<String>,
}

/// Fallback event emitted on `.../appdaemon/open-url/unhandled` when no app handler matches.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnhandledUrlEvent {
  pub url: String,
  #[serde(default)]
  pub source_app_id: Option<String>,
  pub timestamp: String,
}

/// Registry mapping URI schemes and `scheme://host` prefixes to registered application IDs.
#[derive(Debug, Default, Clone)]
pub struct UrlHandlerRegistry {
  /// `(normalized_pattern, app_id)`
  entries: Vec<(String, String)>,
}

impl UrlHandlerRegistry {
  /// Seeds handler entries from all loaded applications' `url_handlers`.
  pub fn seed_from_applications(&mut self, apps: &HashMap<String, Application>) {
    for (app_id, app) in apps {
      if !app.url_handlers.is_empty() {
        self.register(app_id, &app.url_handlers);
      }
    }
  }

  /// Registers one or more scheme/prefix patterns (e.g. `"https://docs.clover.local"` or `"clover-app"`)
  /// for `app_id`.
  pub fn register(&mut self, app_id: &str, patterns: &[String]) {
    for raw in patterns {
      let norm = raw.trim().trim_end_matches('/').to_ascii_lowercase();
      if norm.is_empty() {
        continue;
      }
      if let Some(existing) = self.entries.iter_mut().find(|(p, _)| p == &norm) {
        existing.1 = app_id.to_string();
      } else {
        self.entries.push((norm, app_id.to_string()));
      }
    }
  }

  /// Returns the `app_id` with the longest matching `scheme://host` prefix or `scheme` match.
  pub fn match_url(&self, raw_url: &str) -> Option<String> {
    let url_lower = raw_url.trim().to_ascii_lowercase();
    let scheme = url_lower.split(':').next().unwrap_or("");
    let mut best: Option<(usize, &str)> = None;

    for (pattern, app_id) in &self.entries {
      let matched_len = if pattern.contains("://") {
        if url_lower == *pattern
          || url_lower.starts_with(&format!("{pattern}/"))
          || url_lower.starts_with(&format!("{pattern}?"))
        {
          Some(pattern.len())
        } else {
          None
        }
      } else if !scheme.is_empty() && scheme == pattern {
        Some(pattern.len())
      } else {
        None
      };

      if let Some(len) = matched_len {
        if best.map(|(b_len, _)| len > b_len).unwrap_or(true) {
          best = Some((len, app_id.as_str()));
        }
      }
    }

    best.map(|(_, app)| app.to_string())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_activity_fqdn_format_and_parse() {
    assert_eq!(
      format_activity_fqdn("com.example.doom", "primary"),
      "com.example.doom#primary"
    );
    assert_eq!(
      format_activity_fqdn("com.example.doom", ""),
      "com.example.doom#primary"
    );
    assert_eq!(
      parse_activity_fqdn("com.example.doom#settings"),
      ("com.example.doom", "settings")
    );
    assert_eq!(
      parse_activity_fqdn("com.example.doom"),
      ("com.example.doom", "primary")
    );
  }

  #[test]
  fn test_app_storage_layout_paths_and_mounts() {
    let temp = std::env::temp_dir().join(format!(
      "clover-app-storage-test-{}",
      std::process::id()
    ));
    let layout = AppStorageLayout::for_app(&temp, "com.example.app");
    layout.ensure_dirs().expect("should create app dirs");

    let creds = AppCredentialsFile {
      instance_id: "inst-1".to_string(),
      app_id: "com.example.app".to_string(),
      auth_id: "app-com.example.app".to_string(),
      api_key: "secret-key".to_string(),
      zenoh_endpoint: "tcp/127.0.0.1:6699".to_string(),
      entitlements: vec!["modules:sense:*".to_string()],
    };
    layout.write_credentials(&creds).expect("should write credentials");
    assert!(layout.credentials_file.exists());

    let binds = layout.container_binds();
    assert!(binds.iter().any(|b| b.ends_with(":/clover/data:rw")));
    assert!(binds.iter().any(|b| b.ends_with(":/clover/config:rw")));
    assert!(binds.iter().any(|b| b.ends_with(":/clover/cache:rw")));
    assert!(binds.iter().any(|b| b.ends_with(":/clover/credentials.json:ro")));

    let env = layout.container_env("inst-1", "tcp/127.0.0.1:6699");
    assert!(env.contains(&"CLOVER_DATA_DIR=/clover/data".to_string()));
    assert!(env.contains(&"CLOVER_CREDENTIALS_FILE=/clover/credentials.json".to_string()));

    let _ = std::fs::remove_dir_all(&temp);
  }

  #[test]
  fn test_resolve_network_policy_and_privileged_ports() {
    let none = resolve_network_policy(&["modules:sense:*".into()], &[8080]);
    assert_eq!(none.mode, NetworkIsolationMode::IsolatedNone);
    assert!(none.privileged_lan_ports.is_empty());

    let inet_only = resolve_network_policy(&["Use Internet".into()], &[22]);
    assert_eq!(inet_only.mode, NetworkIsolationMode::InternetOnly);
    assert!(inet_only.privileged_lan_ports.is_empty());

    let lan_priv = resolve_network_policy(&["Use LAN".into(), "net:lan:22".into()], &[5432]);
    assert_eq!(lan_priv.mode, NetworkIsolationMode::LanOnly);
    assert_eq!(lan_priv.privileged_lan_ports, vec![22, 5432]);

    let full = resolve_network_policy(&["net:internet".into(), "net:lan".into()], &[]);
    assert_eq!(full.mode, NetworkIsolationMode::Full);
  }

  #[test]
  fn test_url_handler_registry_longest_prefix_matching() {
    let mut reg = UrlHandlerRegistry::default();
    reg.register("com.example.browser", &["https".into(), "http".into()]);
    reg.register("com.example.docs", &["https://docs.clover.local".into()]);
    reg.register("com.example.pair", &["clover-app".into()]);

    assert_eq!(
      reg.match_url("https://docs.clover.local/guide"),
      Some("com.example.docs".to_string())
    );
    assert_eq!(
      reg.match_url("https://example.org/hello"),
      Some("com.example.browser".to_string())
    );
    assert_eq!(
      reg.match_url("clover-app://open?id=1"),
      Some("com.example.pair".to_string())
    );
    assert_eq!(reg.match_url("mailto:user@example.com"), None);
  }
}
