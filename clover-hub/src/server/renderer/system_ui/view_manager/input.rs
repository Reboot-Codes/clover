//! SystemUI focus state machine, Launcher switching, and input routing.

use bevy::prelude::*;

use crate::server::renderer::models::SystemUiAction;
use crate::server::renderer::system_ui::plugins::{
  PluginLifecycleEvent,
  PluginLifecycleKind,
};
use crate::server::renderer::system_ui::SystemUIIPC;

use super::models::{
  ActivityTarget,
  AppInputEvent,
  FocusState,
  PluginInputEvent,
  PluginRegistry,
};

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
  let session = ipc.zenoh_session.clone();
  ipc.tokio_handle.spawn(async move {
    let _ = session.put(&key, "{\"action\":\"launch\"}").await;
  });
}

/// Routes incoming [`SystemUiInputEvent`](crate::server::renderer::models::SystemUiInputEvent)s
/// according to `view_manager` priority:
/// 1. `FocusToggle` / explicit `focus`
/// 2. `Home` (toggles Launcher & grants focus)
/// 3. Launcher navigation (`Up`/`Down`/`Primary`/`Back`) when open
/// 4. Foreground [`ActivityTarget`] (`PluginInputEvent` or `AppInputEvent`)
pub fn route_system_ui_input(
  ipc: Res<SystemUIIPC>,
  registry: Res<PluginRegistry>,
  mut focus: ResMut<FocusState>,
  mut plugin_events: EventWriter<PluginInputEvent>,
  mut lifecycle_events: EventWriter<PluginLifecycleEvent>,
  mut app_events: EventWriter<AppInputEvent>,
) {
  let prev_focused = focus.focused;
  let now = std::time::Instant::now();

  while let Ok(event) = ipc.input_channel.0.try_recv() {
    if let Some(explicit_focus) = event.focus {
      focus.focused = explicit_focus;
      if !explicit_focus {
        focus.launcher_open = false;
      }
      focus.last_input_at = if explicit_focus { Some(now) } else { None };
      tracing::info!("view_manager explicit focus: focused={}", focus.focused);
      continue;
    }

    if !event.pressed {
      continue;
    }

    focus.last_action = Some(event.action);
    if event.action == SystemUiAction::FocusToggle {
      focus.focused = !focus.focused;
      if !focus.focused {
        focus.launcher_open = false;
      }
      focus.last_input_at = if focus.focused { Some(now) } else { None };
      tracing::info!("view_manager FocusToggle: focused={}", focus.focused);
      continue;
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
      continue;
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
                lifecycle_events.write(PluginLifecycleEvent {
                  plugin_id: prev_id.clone(),
                  kind: PluginLifecycleKind::Paused,
                });
              }
              match &target {
                ActivityTarget::Plugin(next_id) => {
                  lifecycle_events.write(PluginLifecycleEvent {
                    plugin_id: next_id.clone(),
                    kind: PluginLifecycleKind::Activated,
                  });
                }
                ActivityTarget::App(app_id) => {
                  dispatch_app_launch(&ipc, app_id);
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
      continue;
    }

    match &focus.active_target {
      ActivityTarget::Plugin(plugin_id) => {
        plugin_events.write(PluginInputEvent {
          plugin_id: plugin_id.clone(),
          input: event,
        });
      }
      ActivityTarget::App(app_id) => {
        app_events.write(AppInputEvent {
          app_id: app_id.clone(),
          input: event,
        });
      }
    }
  }

  if focus.focused {
    if let Some(last) = focus.last_input_at {
      if !ipc.focus_timeout.is_zero() && now.duration_since(last) >= ipc.focus_timeout {
        focus.focused = false;
        focus.launcher_open = false;
        focus.last_input_at = None;
        tracing::info!(
          "view_manager released focus after {:?} of inactivity",
          ipc.focus_timeout
        );
      }
    }
  }

  if focus.focused != prev_focused {
    publish_focus_state(&ipc, focus.focused);
  }
}
