//! SystemUI focus state machine, Launcher switching, and input routing.

use bevy::prelude::*;

use crate::server::appd::models::{
  format_activity_fqdn,
  AppLaunchCommand,
  DEFAULT_ACTIVITY_ID,
};
use crate::server::renderer::models::{
  SystemUiAction,
  SystemUiInputEvent,
};
use crate::server::renderer::system_ui::plugins::{
  PluginLifecycleEvent,
  PluginLifecycleKind,
};
use crate::server::renderer::system_ui::SystemUIIPC;

use super::models::{
  ActivityTarget,
  AppInputEvent,
  ConfirmationQueueState,
  FocusState,
  PluginInputEvent,
  PluginRegistry,
};
use crate::server::warehouse::auth::ConfirmationResponse;

fn publish_focus_state(ipc: &SystemUIIPC, focused: bool) {
  let key = format!(
    "com/reboot-codes/clover/hub/{}/renderer/system-ui/focus",
    ipc.instance_id
  );
  let payload = serde_json::json!({ "focused": focused }).to_string();
  let session = ipc.zenoh_session.clone();
  ipc.tokio_handle.spawn(async move {
    let _ = session.put(&key, payload).await;
  });
}

fn dispatch_app_launch(ipc: &SystemUIIPC, app_id: &str) {
  let key = format!(
    "com/reboot-codes/clover/hub/{}/appdaemon/apps/{app_id}/launch",
    ipc.instance_id
  );
  let cmd = AppLaunchCommand {
    action: "launch".to_string(),
    activity: Some(format_activity_fqdn(app_id, DEFAULT_ACTIVITY_ID)),
  };
  if let Ok(payload) = serde_json::to_string(&cmd) {
    let session = ipc.zenoh_session.clone();
    ipc.tokio_handle.spawn(async move {
      let _ = session.put(&key, payload).await;
    });
  }
}

fn dispatch_confirmation_response(ipc: &SystemUIIPC, resp: ConfirmationResponse) {
  let key = format!(
    "com/reboot-codes/clover/hub/{}/warehouse/confirmations/respond",
    ipc.instance_id
  );
  if let Ok(payload) = serde_json::to_string(&resp) {
    let session = ipc.zenoh_session.clone();
    ipc.tokio_handle.spawn(async move {
      if let Ok(replies) = session.get(&key).payload(payload).await {
        let _ = replies.recv_async().await;
      }
    });
  }
}

/// Outcome of routing a single [`SystemUiInputEvent`] through `view_manager`.
#[derive(Debug, Default)]
struct RoutedInputOutcome {
  plugin_inputs: Vec<PluginInputEvent>,
  app_inputs: Vec<AppInputEvent>,
  lifecycle_events: Vec<PluginLifecycleEvent>,
  launch_app_id: Option<String>,
  confirmation_responses: Vec<ConfirmationResponse>,
}

/// Pure input-routing step for [`route_system_ui_input`], testable without Zenoh.
fn apply_input_event(
  event: SystemUiInputEvent,
  now: std::time::Instant,
  registry: &PluginRegistry,
  focus: &mut FocusState,
  confirmations: &mut ConfirmationQueueState,
) -> RoutedInputOutcome {
  let mut out = RoutedInputOutcome::default();

  if confirmations.current().is_some() && event.pressed && event.focus.is_none() {
    focus.focused = true;
    focus.last_input_at = Some(now);
    match event.action {
      SystemUiAction::Left
      | SystemUiAction::Right
      | SystemUiAction::Up
      | SystemUiAction::Down => {
        confirmations.selected_approve = !confirmations.selected_approve;
      }
      SystemUiAction::Primary => {
        if let Some(resp) = confirmations.resolve_current(confirmations.selected_approve, focus) {
          out.confirmation_responses.push(resp);
        }
      }
      SystemUiAction::Back | SystemUiAction::Secondary => {
        if let Some(resp) = confirmations.resolve_current(false, focus) {
          out.confirmation_responses.push(resp);
        }
      }
      SystemUiAction::Home | SystemUiAction::FocusToggle => {}
    }
    return out;
  }

  if let Some(explicit_focus) = event.focus {
    focus.focused = explicit_focus;
    if !explicit_focus {
      focus.launcher_open = false;
    }
    focus.last_input_at = if explicit_focus { Some(now) } else { None };
    tracing::info!("view_manager explicit focus: focused={}", focus.focused);
    return out;
  }

  if !event.pressed {
    return out;
  }

  focus.last_action = Some(event.action);
  if event.action == SystemUiAction::FocusToggle {
    focus.focused = !focus.focused;
    if !focus.focused {
      focus.launcher_open = false;
    }
    focus.last_input_at = if focus.focused { Some(now) } else { None };
    tracing::info!("view_manager FocusToggle: focused={}", focus.focused);
    return out;
  }

  if event.auto_focus && !focus.focused {
    focus.focused = true;
  }
  if focus.focused {
    focus.last_input_at = Some(now);
  }

  if event.action == SystemUiAction::Home {
    focus.launcher_open = !focus.launcher_open;
    focus.focused = true;
    focus.last_input_at = Some(now);
    tracing::info!("view_manager Launcher toggled: open={}", focus.launcher_open);
    return out;
  }

  if focus.launcher_open {
    let entries = registry.launcher_entries();
    let len = entries.len();
    match event.action {
      SystemUiAction::Up if len > 0 => {
        focus.launcher_cursor = if focus.launcher_cursor == 0 {
          len - 1
        } else {
          focus.launcher_cursor - 1
        };
      }
      SystemUiAction::Down if len > 0 => {
        focus.launcher_cursor = (focus.launcher_cursor + 1) % len;
      }
      SystemUiAction::Primary if len > 0 => {
        if let Some(selected) = entries.get(focus.launcher_cursor) {
          let target = selected.target();
          if target != focus.active_target {
            if let ActivityTarget::Plugin(ref prev_id) = focus.active_target {
              out.lifecycle_events.push(PluginLifecycleEvent {
                plugin_id: prev_id.clone(),
                kind: PluginLifecycleKind::Paused,
              });
            }
            match &target {
              ActivityTarget::Plugin(next_id) => {
                out.lifecycle_events.push(PluginLifecycleEvent {
                  plugin_id: next_id.clone(),
                  kind: PluginLifecycleKind::Activated,
                });
              }
              ActivityTarget::App(app_id) => {
                out.launch_app_id = Some(app_id.clone());
              }
            }
            tracing::info!("view_manager switched ActivityTarget to {:?}", target);
            focus.active_target = target;
          }
          focus.launcher_open = false;
        }
      }
      SystemUiAction::Back => {
        focus.launcher_open = false;
      }
      _ => {}
    }
    return out;
  }

  match &focus.active_target {
    ActivityTarget::Plugin(plugin_id) => {
      out.plugin_inputs.push(PluginInputEvent {
        plugin_id: plugin_id.clone(),
        input: event,
      });
    }
    ActivityTarget::App(app_id) => {
      out.app_inputs.push(AppInputEvent {
        app_id: app_id.clone(),
        input: event,
      });
    }
  }
  out
}

/// Releases focus if `focus_timeout` has elapsed since `last_input_at`.
fn release_focus_if_timed_out(
  focus: &mut FocusState,
  now: std::time::Instant,
  focus_timeout: std::time::Duration,
) {
  if focus.focused {
    if let Some(last) = focus.last_input_at {
      if !focus_timeout.is_zero() && now.duration_since(last) >= focus_timeout {
        focus.focused = false;
        focus.launcher_open = false;
        focus.last_input_at = None;
        tracing::info!(
          "view_manager released focus after {:?} of inactivity",
          focus_timeout
        );
      }
    }
  }
}

/// Routes incoming [`SystemUiInputEvent`]s
/// according to `view_manager` priority:
/// 1. `FocusToggle` / explicit `focus`
/// 2. `Home` (toggles Launcher & grants focus)
/// 3. Launcher navigation (`Up`/`Down`/`Primary`/`Back`) when open
/// 4. Foreground [`ActivityTarget`] (`PluginInputEvent` or `AppInputEvent`)
pub fn route_system_ui_input(
  ipc: Res<SystemUIIPC>,
  registry: Res<PluginRegistry>,
  mut focus: ResMut<FocusState>,
  mut confirmations: ResMut<ConfirmationQueueState>,
  mut plugin_events: EventWriter<PluginInputEvent>,
  mut lifecycle_events: EventWriter<PluginLifecycleEvent>,
  mut app_events: EventWriter<AppInputEvent>,
) {
  let prev_focused = focus.focused;
  let now = std::time::Instant::now();

  while let Ok(req) = ipc.confirmation_channel.0.try_recv() {
    confirmations.push(req, &mut focus);
  }

  while let Ok(event) = ipc.input_channel.0.try_recv() {
    let out = apply_input_event(event, now, &registry, &mut focus, &mut confirmations);
    for resp in out.confirmation_responses {
      dispatch_confirmation_response(&ipc, resp);
    }
    for ev in out.lifecycle_events {
      lifecycle_events.write(ev);
    }
    if let Some(app_id) = out.launch_app_id {
      dispatch_app_launch(&ipc, &app_id);
    }
    for ev in out.plugin_inputs {
      plugin_events.write(ev);
    }
    for ev in out.app_inputs {
      app_events.write(ev);
    }
  }

  if confirmations.current().is_none() {
    release_focus_if_timed_out(&mut focus, now, ipc.focus_timeout);
  }

  if focus.focused != prev_focused {
    publish_focus_state(&ipc, focus.focused);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::server::renderer::system_ui::view_manager::models::LaunchableApp;
  use std::time::{
    Duration,
    Instant,
  };

  fn input(action: SystemUiAction) -> SystemUiInputEvent {
    SystemUiInputEvent {
      action,
      pressed: true,
      auto_focus: false,
      focus: None,
    }
  }

  #[test]
  fn test_focus_toggle_explicit_and_timeout() {
    let reg = PluginRegistry::default();
    let mut focus = FocusState::default();
    let mut confirms = ConfirmationQueueState::default();
    let t0 = Instant::now();

    apply_input_event(input(SystemUiAction::FocusToggle), t0, &reg, &mut focus, &mut confirms);
    assert!(focus.focused);
    assert_eq!(focus.last_input_at, Some(t0));

    release_focus_if_timed_out(&mut focus, t0 + Duration::from_secs(5), Duration::from_secs(10));
    assert!(focus.focused);

    release_focus_if_timed_out(&mut focus, t0 + Duration::from_secs(10), Duration::from_secs(10));
    assert!(!focus.focused);
    assert!(!focus.launcher_open);

    let mut explicit = input(SystemUiAction::Home);
    explicit.focus = Some(true);
    apply_input_event(explicit, t0, &reg, &mut focus, &mut confirms);
    assert!(focus.focused);
  }

  #[test]
  fn test_launcher_navigation_and_target_switching() {
    let mut reg = PluginRegistry::default();
    reg.apps.push(LaunchableApp {
      id: "com.example.doom".to_string(),
      name: "Doom".to_string(),
      running: true,
    });
    let mut focus = FocusState::default();
    let mut confirms = ConfirmationQueueState::default();
    let t0 = Instant::now();

    // Home opens launcher and grants focus
    apply_input_event(input(SystemUiAction::Home), t0, &reg, &mut focus, &mut confirms);
    assert!(focus.focused);
    assert!(focus.launcher_open);
    assert_eq!(focus.launcher_cursor, 0);

    // Move cursor to Doom and select it
    apply_input_event(input(SystemUiAction::Down), t0, &reg, &mut focus, &mut confirms);
    assert_eq!(focus.launcher_cursor, 1);

    let out = apply_input_event(input(SystemUiAction::Primary), t0, &reg, &mut focus, &mut confirms);
    assert!(!focus.launcher_open);
    assert_eq!(focus.active_target, ActivityTarget::App("com.example.doom".to_string()));
    assert_eq!(out.launch_app_id.as_deref(), Some("com.example.doom"));
    assert_eq!(out.lifecycle_events.len(), 1);
    assert_eq!(out.lifecycle_events[0].kind, PluginLifecycleKind::Paused);

    // Subsequent input routes to AppInputEvent
    let routed = apply_input_event(input(SystemUiAction::Up), t0, &reg, &mut focus, &mut confirms);
    assert_eq!(routed.app_inputs.len(), 1);
    assert_eq!(routed.app_inputs[0].app_id, "com.example.doom");
    assert!(routed.plugin_inputs.is_empty());
  }

  #[test]
  fn test_confirmation_overlay_fifo_toggle_and_focus_restoration() {
    use crate::server::warehouse::auth::ConfirmationRequest;

    let reg = PluginRegistry::default();
    let mut focus = FocusState::default();
    let mut confirms = ConfirmationQueueState::default();
    let t0 = Instant::now();

    assert!(!focus.focused);
    confirms.push(
      ConfirmationRequest {
        id: "req-1".to_string(),
        action: "remove_module".to_string(),
        target: "mod-a".to_string(),
        summary: "Delete module A".to_string(),
        requester: Some("primary".to_string()),
      },
      &mut focus,
    );
    confirms.push(
      ConfirmationRequest {
        id: "req-2".to_string(),
        action: "lan_port".to_string(),
        target: "22".to_string(),
        summary: "Allow SSH".to_string(),
        requester: None,
      },
      &mut focus,
    );

    assert!(focus.focused);
    assert!(!confirms.selected_approve);
    assert_eq!(confirms.current().map(|r| r.id.as_str()), Some("req-1"));

    // Toggle to Approve and submit Primary
    apply_input_event(input(SystemUiAction::Right), t0, &reg, &mut focus, &mut confirms);
    assert!(confirms.selected_approve);
    let out1 = apply_input_event(input(SystemUiAction::Primary), t0, &reg, &mut focus, &mut confirms);
    assert_eq!(out1.confirmation_responses.len(), 1);
    assert_eq!(out1.confirmation_responses[0].id, "req-1");
    assert!(out1.confirmation_responses[0].approved);

    // Second request is now front, default Deny, still focused
    assert!(focus.focused);
    assert!(!confirms.selected_approve);
    assert_eq!(confirms.current().map(|r| r.id.as_str()), Some("req-2"));

    // Back denies and restores prior focus (false)
    let out2 = apply_input_event(input(SystemUiAction::Back), t0, &reg, &mut focus, &mut confirms);
    assert_eq!(out2.confirmation_responses.len(), 1);
    assert_eq!(out2.confirmation_responses[0].id, "req-2");
    assert!(!out2.confirmation_responses[0].approved);
    assert!(confirms.current().is_none());
    assert!(!focus.focused);
  }
}
