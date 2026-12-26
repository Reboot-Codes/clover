//! Container lifecycle, per-app storage bind-mounting, and credential injection for AppDaemon.

use crate::server::appd::models::{
  resolve_network_policy,
  AppCredentialsFile,
  AppStorageLayout,
  Application,
  ContainerConfig,
  NetworkIsolationMode,
  NetworkPolicy,
};
use crate::server::warehouse::{
  auth::{
    ApiKeyRecord,
    AuthSubjectType,
    ConfirmationRequest,
  },
  ipc::{
    ApiResponse,
    IssueApiKeyRequest,
  },
};
use crate::utils::ZenohQueryExt;
use bollard::{
  image::BuildImageOptions,
  models::HostConfig,
  Docker,
};
use futures::TryStreamExt;
use log::{
  debug,
  error,
  info,
  warn,
};
use std::{
  path::PathBuf,
  sync::Arc,
};

/// Errors returned by AppDaemon container operations.
#[derive(Debug, Clone)]
pub enum Error {
  ContainerBuildFailed { container_id: String },
  ContainerCreationFailed { container_id: String },
  ContainerStartFailed { container_id: String },
  ContainerStopFailed { container_id: String },
  StoragePreparationFailed { app_id: String, reason: String },
  NetworkPermissionDenied { app_id: String, ports: Vec<u16> },
}

/// Extracts exposed TCP/UDP port numbers from a container's `exposed_ports` & `port_bindings`.
pub fn collect_container_ports(container_config: &ContainerConfig) -> Vec<u16> {
  let mut ports = Vec::new();
  if let Some(exposed) = &container_config.config.exposed_ports {
    for key in exposed.keys() {
      if let Some(num_str) = key.split('/').next() {
        if let Ok(port) = num_str.parse::<u16>() {
          if !ports.contains(&port) {
            ports.push(port);
          }
        }
      }
    }
  }
  if let Some(bindings) = container_config
    .config
    .host_config
    .as_ref()
    .and_then(|hc| hc.port_bindings.as_ref())
  {
    for key in bindings.keys() {
      if let Some(num_str) = key.split('/').next() {
        if let Ok(port) = num_str.parse::<u16>() {
          if !ports.contains(&port) {
            ports.push(port);
          }
        }
      }
    }
  }
  ports
}

/// Applies Podman network isolation (`Use Internet` / `Use LAN`) to a container's `HostConfig`
/// and injects `CLOVER_NET_POLICY` for runtime inspection.
pub fn apply_network_policy(container_config: &mut ContainerConfig, policy: &NetworkPolicy) {
  let host_config = container_config
    .config
    .host_config
    .get_or_insert_with(HostConfig::default);

  let (mode_str, policy_label) = match policy.mode {
    NetworkIsolationMode::IsolatedNone => ("none", "none"),
    NetworkIsolationMode::LanOnly => ("clover-lan", "lan_only"),
    NetworkIsolationMode::InternetOnly => ("pasta:--no-map-gw", "internet_only"),
    NetworkIsolationMode::Full => ("bridge", "full"),
  };
  host_config.network_mode = Some(mode_str.to_string());

  let env = container_config.config.env.get_or_insert_with(Vec::new);
  env.retain(|entry| !entry.starts_with("CLOVER_NET_POLICY="));
  env.push(format!("CLOVER_NET_POLICY={policy_label}"));
}

/// Prompts Warehouse (`.../warehouse/confirmations/prompt`) when a container requests
/// privileged LAN ports (`SSH`, `RDP`, `SQL`, etc.).
async fn confirm_privileged_lan_ports(
  ctx: &AppContainerContext,
  app_id: &str,
  ports: &[u16],
) -> bool {
  let port_list = ports
    .iter()
    .map(|p| p.to_string())
    .collect::<Vec<_>>()
    .join(", ");
  let req = ConfirmationRequest {
    id: uuid::Uuid::new_v4().to_string(),
    action: "privileged_lan_ports".to_string(),
    target: app_id.to_string(),
    summary: format!(
      "Allow application '{app_id}' to access privileged LAN port(s): {port_list}"
    ),
    requester: Some(app_id.to_string()),
  };
  let key = format!(
    "com/reboot-codes/clover/hub/{}/warehouse/confirmations/prompt",
    ctx.instance_id
  );
  match ctx
    .session
    .query_json::<_, ApiResponse<bool>>(&key, Some(&req))
    .await
  {
    Ok(resp) => resp.ok && resp.data.unwrap_or(false),
    Err(e) => {
      warn!("Failed to confirm privileged LAN ports for {app_id}: {e}");
      false
    }
  }
}

/// Runtime context passed when initializing or starting an application's containers.
#[derive(Clone)]
pub struct AppContainerContext {
  pub data_dir: PathBuf,
  pub instance_id: String,
  pub zenoh_port: u16,
  pub primary_api_key: String,
  pub session: Arc<zenoh::Session>,
}

/// Requests a scoped application API key from Warehouse (`.../warehouse/auth/keys/issue`)
/// using [`IssueApiKeyRequest`] / [`ApiResponse<ApiKeyRecord>`](crate::server::warehouse::ipc::ApiResponse),
/// falling back to an unkeyed/placeholder record if Warehouse cannot be reached.
async fn issue_app_credentials(
  ctx: &AppContainerContext,
  app_spec: &Application,
) -> AppCredentialsFile {
  let zenoh_endpoint = format!("tcp/127.0.0.1:{}", ctx.zenoh_port);
  let issue_key = format!(
    "com/reboot-codes/clover/hub/{}/warehouse/auth/keys/issue",
    ctx.instance_id
  );
  let req = IssueApiKeyRequest {
    api_key: Some(ctx.primary_api_key.clone()),
    id: Some(format!("app-{}", app_spec.id)),
    subject_type: AuthSubjectType::Application,
    scopes: app_spec.requested_permissions.clone(),
    node_id: None,
    app_id: Some(app_spec.id.clone()),
  };

  match ctx
    .session
    .query_api::<_, ApiKeyRecord>(&issue_key, Some(&req))
    .await
  {
    Ok(rec) => AppCredentialsFile {
      instance_id: ctx.instance_id.clone(),
      app_id: app_spec.id.clone(),
      auth_id: rec.id,
      api_key: rec.key,
      zenoh_endpoint,
      entitlements: rec.scopes,
    },
    Err(e) => {
      warn!(
        "Could not issue scoped Warehouse key for {} ({e}); writing manifest entitlements without issued token.",
        app_spec.id
      );
      AppCredentialsFile {
        instance_id: ctx.instance_id.clone(),
        app_id: app_spec.id.clone(),
        auth_id: format!("app-{}", app_spec.id),
        api_key: String::new(),
        zenoh_endpoint,
        entitlements: app_spec.requested_permissions.clone(),
      }
    }
  }
}

/// Ensures host storage directories exist, writes `runtime/credentials.json` (`RO`),
/// and injects `/clover/{data,config,cache,credentials.json}` binds and `CLOVER_*` env vars
/// into `container_config`.
pub async fn prepare_container_storage(
  ctx: &AppContainerContext,
  app_spec: &Application,
  container_config: &mut ContainerConfig,
) -> Result<AppStorageLayout, Error> {
  let layout = AppStorageLayout::for_app(&ctx.data_dir, &app_spec.id);
  layout.ensure_dirs().map_err(|e| Error::StoragePreparationFailed {
    app_id: app_spec.id.clone(),
    reason: e.to_string(),
  })?;

  let creds = issue_app_credentials(ctx, app_spec).await;
  layout
    .write_credentials(&creds)
    .map_err(|e| Error::StoragePreparationFailed {
      app_id: app_spec.id.clone(),
      reason: e.to_string(),
    })?;

  let mut host_config = container_config
    .config
    .host_config
    .take()
    .unwrap_or_else(HostConfig::default);
  let mut binds = host_config.binds.take().unwrap_or_default();
  for bind in layout.container_binds() {
    if !binds.contains(&bind) {
      binds.push(bind);
    }
  }
  host_config.binds = Some(binds);
  container_config.config.host_config = Some(host_config);

  let mut env = container_config.config.env.take().unwrap_or_default();
  for var in layout.container_env(&ctx.instance_id, &creds.zenoh_endpoint) {
    let key_prefix = var.split('=').next().unwrap_or("");
    if !env.iter().any(|existing| existing.starts_with(key_prefix)) {
      env.push(var);
    }
  }
  container_config.config.env = Some(env);

  Ok(layout)
}

/// Initializes, builds (if configured), creates, and starts an application's containers.
pub async fn init_app(
  docker: Arc<Docker>,
  app_id: &String,
  app_spec: &mut Application,
  ctx: Option<&AppContainerContext>,
) -> Result<(), Error> {
  let app_str = format!("{} ({})", app_spec.name.clone(), app_id.clone());

  info!("Initializing {}...", app_str.clone());

  let mut app_init_errored = None;

  for (container_id, mut container_config) in app_spec.containers.clone() {
    let container_str = format!("{}, Container: {}", app_str.clone(), container_id.clone());
    let mut build_errored = None;

    if let Some(launch_ctx) = ctx {
      prepare_container_storage(launch_ctx, app_spec, &mut container_config).await?;
    }

    let container_ports = collect_container_ports(&container_config);
    let net_policy = resolve_network_policy(&app_spec.requested_permissions, &container_ports);
    if !net_policy.privileged_lan_ports.is_empty() {
      if let Some(launch_ctx) = ctx {
        let approved = confirm_privileged_lan_ports(
          launch_ctx,
          app_id,
          &net_policy.privileged_lan_ports,
        )
        .await;
        if !approved {
          app_init_errored = Some(Error::NetworkPermissionDenied {
            app_id: app_id.clone(),
            ports: net_policy.privileged_lan_ports.clone(),
          });
          break;
        }
      }
    }
    apply_network_policy(&mut container_config, &net_policy);

    if let Some(build_config) = container_config.build.clone() {
      let image_tag = format!(
        "{}/{}:{}",
        app_id.clone(),
        container_id.clone(),
        app_spec.version.clone()
      );
      info!(
        "{}, Building image: {}...",
        container_str.clone(),
        image_tag.clone()
      );

      let mut build_progress = docker.build_image(
        BuildImageOptions {
          dockerfile: build_config.url.0.clone(),
          t: image_tag.clone(),
          ..Default::default()
        },
        None,
        None,
      );

      while let Ok(Some(response)) = build_progress.try_next().await {
        debug!("{}: {:?}", image_tag.clone(), response.clone());

        if let Some(e) = response.error {
          error!(
            "{}, Building: {}, Build failed! Stopping because of:\n{}",
            container_str.clone(),
            image_tag.clone(),
            e
          );
          build_errored = Some(Error::ContainerBuildFailed {
            container_id: container_config.options.name.clone(),
          });
        } else if let Some(progress) = response.progress_detail {
          info!(
            "{}, Building: {}, {:?}/{:?}",
            container_str.clone(),
            image_tag.clone(),
            progress.current,
            progress.total
          );
        }
      }

      if build_errored.is_none() {
        info!(
          "{}: Finished building: {}!",
          container_str.clone(),
          image_tag.clone()
        );
      }
    }

    if let Some(e) = build_errored {
      app_init_errored = Some(e);
      break;
    }

    debug!("{}, Creating...", container_str.clone());
    match docker
      .create_container(
        Some(container_config.options.clone()),
        container_config.config.clone(),
      )
      .await
    {
      Ok(_) => {
        info!("{}, Starting...", container_str.clone());
        match docker
          .start_container::<String>(&container_config.options.name.clone(), None)
          .await
        {
          Ok(_) => {
            info!("{}, Started!", container_str.clone());
          }
          Err(e) => {
            error!(
              "{}, Failed to start container!\n{:?}",
              container_str.clone(),
              e
            );
            app_init_errored = Some(Error::ContainerStartFailed {
              container_id: container_id.clone(),
            });
            break;
          }
        }
      }
      Err(e) => {
        error!(
          "{}, Failed to create container!\n{:?}",
          container_str.clone(),
          e
        );
        app_init_errored = Some(Error::ContainerCreationFailed {
          container_id: container_id.clone(),
        });
        break;
      }
    }
  }

  match app_init_errored {
    None => {
      app_spec.initialized = true;
      app_spec.running = true;
      Ok(())
    }
    Some(e) => Err(e),
  }
}

/// Starts all containers of an already-created application.
pub async fn start_app(docker: Arc<Docker>, app_spec: &mut Application) -> Result<(), Error> {
  for (container_id, container_config) in &app_spec.containers {
    docker
      .start_container::<String>(&container_config.options.name, None)
      .await
      .map_err(|e| {
        error!("Failed to start container {}: {:?}", container_id, e);
        Error::ContainerStartFailed {
          container_id: container_id.clone(),
        }
      })?;
  }
  app_spec.running = true;
  Ok(())
}

/// Restarts all containers of an application.
pub async fn restart_app(docker: Arc<Docker>, app_spec: &mut Application) -> Result<(), Error> {
  for (container_id, container_config) in &app_spec.containers {
    docker
      .restart_container(&container_config.options.name, None)
      .await
      .map_err(|e| {
        error!("Failed to restart container {}: {:?}", container_id, e);
        Error::ContainerStartFailed {
          container_id: container_id.clone(),
        }
      })?;
  }
  app_spec.running = true;
  Ok(())
}

/// Stops all containers of an application.
pub async fn remove_app(
  docker: Arc<Docker>,
  app_id: &String,
  app_spec: &mut Application,
) -> Result<(), Error> {
  let app_str = format!("{} ({})", app_spec.name.clone(), app_id.clone());

  info!("Stopping {}...", app_str.clone());

  let mut app_removal_errored = None;

  for (container_id, container_config) in app_spec.containers.clone() {
    let container_str = format!("{}, Container: {}", app_str.clone(), container_id.clone());

    info!("{}, Stopping...", container_str.clone());
    match docker
      .stop_container(&container_config.options.name.clone(), None)
      .await
    {
      Ok(_) => {
        info!("{}, Stopped!", container_str.clone());
      }
      Err(e) => {
        error!(
          "{}, Failed to stop container!\n{:?}",
          container_str.clone(),
          e
        );
        app_removal_errored = Some(Error::ContainerStopFailed {
          container_id: container_id.clone(),
        });
        break;
      }
    }
  }

  match app_removal_errored {
    None => {
      app_spec.running = false;
      Ok(())
    }
    Some(e) => Err(e),
  }
}

/// Deletes `<data_dir>/apps/<app_rfqdn>` on uninstall after confirmation.
pub fn purge_app_storage(base_data_dir: &std::path::Path, app_rfqdn: &str) -> std::io::Result<()> {
  let layout = AppStorageLayout::for_app(base_data_dir, app_rfqdn);
  if layout.host_root.exists() {
    std::fs::remove_dir_all(&layout.host_root)?;
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use bollard::container::Config;

  fn dummy_container() -> ContainerConfig {
    ContainerConfig {
      options: bollard::container::CreateContainerOptions {
        name: "test-ctr".to_string(),
        platform: None,
      },
      config: Config::default(),
      build: None,
    }
  }

  #[test]
  fn test_apply_network_policy_modes() {
    let mut ctr = dummy_container();
    let none = resolve_network_policy(&[], &[]);
    apply_network_policy(&mut ctr, &none);
    assert_eq!(
      ctr.config.host_config.as_ref().unwrap().network_mode.as_deref(),
      Some("none")
    );
    assert!(ctr
      .config
      .env
      .as_ref()
      .unwrap()
      .contains(&"CLOVER_NET_POLICY=none".to_string()));

    let inet = resolve_network_policy(&["Use Internet".into()], &[]);
    apply_network_policy(&mut ctr, &inet);
    assert_eq!(
      ctr.config.host_config.as_ref().unwrap().network_mode.as_deref(),
      Some("pasta:--no-map-gw")
    );
    assert!(ctr
      .config
      .env
      .as_ref()
      .unwrap()
      .contains(&"CLOVER_NET_POLICY=internet_only".to_string()));

    let lan = resolve_network_policy(&["Use LAN".into()], &[]);
    apply_network_policy(&mut ctr, &lan);
    assert_eq!(
      ctr.config.host_config.as_ref().unwrap().network_mode.as_deref(),
      Some("clover-lan")
    );
  }
}
