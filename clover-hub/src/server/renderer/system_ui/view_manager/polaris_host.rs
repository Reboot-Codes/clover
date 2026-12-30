//! Polaris surface retention, D-Pad event bridging, and Bevy UI reconciliation.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui::UiTargetCamera;

use crate::server::renderer::models::SystemUiAction;
use crate::server::renderer::system_ui::systems::displays::DisplayCamera;
use crate::server::renderer::system_ui::SystemUIIPC;

use super::models::{
  ActivityTarget,
  AppInputEvent,
  ContentViewport,
  FocusState,
  LaunchableApp,
  PluginInputEvent,
  PluginRegistry,
  SystemUiFonts,
};
use super::stream::{PolarisStreamRegistry, StreamView};

/// Retained [`polaris::PolarisSurface`] trees keyed by `app_id` or `plugin_id`.
#[derive(Resource, Default, Debug)]
pub struct PolarisSurfaces {
  pub surfaces: HashMap<String, polaris::PolarisSurface>,
  pub dirty: bool,
}

/// Marker on Bevy UI entities hosting a rendered [`polaris::PolarisSurface`] clipped to [`ContentViewport`].
#[derive(Component)]
pub struct PolarisViewportHost {
  pub display_id: String,
}

fn publish_polaris_ui_event(ipc: &SystemUIIPC, event: &polaris::PolarisUiEvent) {
  let key = format!(
    "com/reboot-codes/clover/hub/{}/appdaemon/apps/{}/polaris/ui/event",
    ipc.instance_id, event.app_id
  );
  if let Ok(payload) = serde_json::to_string(event) {
    let session = ipc.zenoh_session.clone();
    ipc.tokio_handle.spawn(async move {
      let _ = session.put(&key, payload).await;
    });
  }
}

/// Consumes [`AppInputEvent`]s routed to an active `appdaemon` app, drives D-Pad
/// focus traversal on its [`polaris::PolarisSurface`], and publishes any
/// resulting [`polaris::PolarisUiEvent`] back to `appdaemon`.
pub fn handle_polaris_app_input(
  ipc: Res<SystemUIIPC>,
  mut surfaces: ResMut<PolarisSurfaces>,
  mut app_events: EventReader<AppInputEvent>,
) {
  for evt in app_events.read() {
    let Some(nav_action) = to_polaris_nav(evt.input.action) else {
      continue;
    };
    if let Some(surface) = surfaces.surfaces.get_mut(&evt.app_id) {
      if let Some(ui_event) = surface.handle_navigation(nav_action) {
        publish_polaris_ui_event(&ipc, &ui_event);
      }
      surfaces.dirty = true;
    }
  }
}

/// Synchronizes `SensorFusion`'s internal `Polaris` status & tuning surface whenever [`sensor_fusion::FusionState`] changes.
#[cfg(feature = "sensor_fusion")]
pub fn sync_sensor_fusion_polaris_surface(
  fusion_state: Option<Res<crate::server::renderer::system_ui::plugins::sensor_fusion::FusionState>>,
  mut surfaces: ResMut<PolarisSurfaces>,
) {
  use crate::server::renderer::system_ui::plugins::sensor_fusion;
  let Some(state) = fusion_state else {
    return;
  };
  let plugin_id = sensor_fusion::SENSOR_FUSION_PLUGIN_ID;
  if !state.is_changed() && surfaces.surfaces.contains_key(plugin_id) {
    return;
  }
  let root = sensor_fusion::build_sensor_fusion_polaris_tree(&state);
  surfaces
    .surfaces
    .entry(plugin_id.to_string())
    .and_modify(|s| s.replace_root(root.clone()))
    .or_insert_with(|| polaris::PolarisSurface::new(plugin_id.to_string(), root));
  surfaces.dirty = true;
}

/// Routes [`PluginInputEvent`]s for `SensorFusion` into its `Polaris` tuning surface and dispatches resulting gesture/state updates.
#[cfg(feature = "sensor_fusion")]
pub fn handle_sensor_fusion_plugin_input(
  mut surfaces: ResMut<PolarisSurfaces>,
  mut plugin_events: EventReader<PluginInputEvent>,
  mut fusion_state: Option<ResMut<crate::server::renderer::system_ui::plugins::sensor_fusion::FusionState>>,
  bridge: Option<Res<crate::server::renderer::system_ui::plugins::sensor_fusion::SensorFusionZenohBridge>>,
) {
  use crate::server::renderer::system_ui::plugins::sensor_fusion;
  for evt in plugin_events.read() {
    if evt.plugin_id != sensor_fusion::SENSOR_FUSION_PLUGIN_ID {
      continue;
    }
    let Some(nav_action) = to_polaris_nav(evt.input.action) else {
      continue;
    };
    if let Some(surface) = surfaces.surfaces.get_mut(&evt.plugin_id) {
      if let Some(ui_event) = surface.handle_navigation(nav_action) {
        if let Some(ref mut state) = fusion_state {
          let trigger = sensor_fusion::apply_polaris_action(state, &ui_event);
          if let Some(ref b) = bridge {
            sensor_fusion::dispatch_fusion_outputs(b, state, trigger);
          }
        }
      }
      surfaces.dirty = true;
    }
  }
}

fn to_polaris_nav(action: SystemUiAction) -> Option<polaris::PolarisNavAction> {
  match action {
    SystemUiAction::Up => Some(polaris::PolarisNavAction::Up),
    SystemUiAction::Down => Some(polaris::PolarisNavAction::Down),
    SystemUiAction::Left => Some(polaris::PolarisNavAction::Left),
    SystemUiAction::Right => Some(polaris::PolarisNavAction::Right),
    SystemUiAction::Primary => Some(polaris::PolarisNavAction::Primary),
    SystemUiAction::Back => Some(polaris::PolarisNavAction::Back),
    _ => None,
  }
}

struct StreamSpawnCtx<'a> {
  ipc: &'a SystemUIIPC,
  streams: &'a mut PolarisStreamRegistry,
  images: &'a mut Assets<Image>,
}

fn spawn_polaris_node(
  parent: &mut ChildSpawnerCommands,
  node: &dyn polaris::PolarisNode,
  focused_id: Option<&str>,
  theme: &polaris::PolarisTheme,
  font: &Handle<Font>,
  font_smoothing: bevy::text::FontSmoothing,
  stream_ctx: &mut StreamSpawnCtx<'_>,
) {
  let is_focused = focused_id == Some(node.id());
  let make_text_font = |size: f32| TextFont {
    font: font.clone(),
    font_size: size,
    font_smoothing,
    ..default()
  };
  let to_color = |c: [u8; 4]| {
    Color::srgba(
      c[0] as f32 / 255.0,
      c[1] as f32 / 255.0,
      c[2] as f32 / 255.0,
      c[3] as f32 / 255.0,
    )
  };

  let owned_widget;
  let widget = match node.as_widget() {
    Some(w) => w,
    None => {
      owned_widget = node.to_widget();
      &owned_widget
    }
  };

  match widget {
    polaris::PolarisWidget::Column {
      gap,
      padding,
      children,
      ..
    } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          flex_direction: FlexDirection::Column,
          row_gap: Val::Px(*gap),
          padding: UiRect::all(Val::Px(*padding)),
          ..default()
        })
        .with_children(|col| {
          for child in children {
            spawn_polaris_node(col, child, focused_id, theme, font, font_smoothing, stream_ctx);
          }
        });
    }
    polaris::PolarisWidget::Row {
      gap,
      padding,
      children,
      ..
    } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          flex_direction: FlexDirection::Row,
          column_gap: Val::Px(*gap),
          padding: UiRect::all(Val::Px(*padding)),
          ..default()
        })
        .with_children(|row| {
          for child in children {
            spawn_polaris_node(row, child, focused_id, theme, font, font_smoothing, stream_ctx);
          }
        });
    }
    polaris::PolarisWidget::Padding { all, child, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          padding: UiRect::all(Val::Px(*all)),
          ..default()
        })
        .with_children(|pad| {
          spawn_polaris_node(pad, child.as_ref(), focused_id, theme, font, font_smoothing, stream_ctx);
        });
    }
    polaris::PolarisWidget::Stack { children, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          height: Val::Percent(100.0),
          ..default()
        })
        .with_children(|stack| {
          for child in children {
            spawn_polaris_node(stack, child, focused_id, theme, font, font_smoothing, stream_ctx);
          }
        });
    }
    polaris::PolarisWidget::ScrollView { child, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          flex_grow: 1.0,
          overflow: Overflow::clip(),
          ..default()
        })
        .with_children(|scroll| {
          spawn_polaris_node(scroll, child.as_ref(), focused_id, theme, font, font_smoothing, stream_ctx);
        });
    }
    polaris::PolarisWidget::Spacer { flex, .. } => {
      parent.spawn(Node {
        flex_grow: *flex,
        ..default()
      });
    }
    polaris::PolarisWidget::Text { text, size, color, .. } => {
      parent.spawn((
        Text::new(text.clone()),
        make_text_font(size.unwrap_or(theme.font_size)),
        TextColor(to_color(color.unwrap_or(theme.text))),
      ));
    }
    polaris::PolarisWidget::Button { label, .. } => {
      parent
        .spawn((
          Button,
          Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(if is_focused { 1.5 } else { 0.5 })),
            ..default()
          },
          BorderColor(to_color(if is_focused {
            theme.focus_border
          } else {
            theme.muted_text
          })),
          BackgroundColor(to_color(theme.surface)),
        ))
        .with_children(|btn| {
          btn.spawn((
            Text::new(label.clone()),
            make_text_font(theme.font_size),
            TextColor(to_color(theme.text)),
          ));
        });
    }
    polaris::PolarisWidget::Toggle { label, value, .. } => {
      let state_str = if *value { "ON" } else { "OFF" };
      parent
        .spawn((
          Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(if is_focused { 1.5 } else { 0.5 })),
            ..default()
          },
          BorderColor(to_color(if is_focused {
            theme.focus_border
          } else {
            theme.muted_text
          })),
          BackgroundColor(to_color(theme.surface)),
        ))
        .with_children(|row| {
          row.spawn((
            Text::new(format!("{label}: [{state_str}]")),
            make_text_font(theme.font_size),
            TextColor(to_color(theme.text)),
          ));
        });
    }
    polaris::PolarisWidget::Slider { label, value, .. } => {
      parent
        .spawn((
          Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(if is_focused { 1.5 } else { 0.5 })),
            ..default()
          },
          BorderColor(to_color(if is_focused {
            theme.focus_border
          } else {
            theme.muted_text
          })),
          BackgroundColor(to_color(theme.surface)),
        ))
        .with_children(|row| {
          row.spawn((
            Text::new(format!("{label}: {value:.2}")),
            make_text_font(theme.font_size),
            TextColor(to_color(theme.text)),
          ));
        });
    }
    polaris::PolarisWidget::ListItem { title, .. } => {
      let prefix = if is_focused { "> " } else { "  " };
      parent.spawn((
        Text::new(format!("{prefix}{title}")),
        make_text_font(theme.font_size),
        TextColor(to_color(if is_focused {
          theme.primary
        } else {
          theme.text
        })),
      ));
    }
    polaris::PolarisWidget::StatusBadge { label, tone, .. } => {
      let c = match tone {
        polaris::BadgeTone::Success => theme.primary,
        polaris::BadgeTone::Danger => theme.danger,
        _ => theme.muted_text,
      };
      parent.spawn((
        Text::new(format!("[{label}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(c)),
      ));
    }
    polaris::PolarisWidget::ProgressBar { value, max, .. } => {
      let pct = if *max > 0.0 {
        (*value / *max).clamp(0.0, 1.0) * 100.0
      } else {
        0.0
      };
      parent.spawn((
        Text::new(format!("Progress: {pct:.0}%")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.primary)),
      ));
    }
    polaris::PolarisWidget::Icon { name, .. } => {
      parent.spawn((
        Text::new(format!("({name})")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.primary)),
      ));
    }
    polaris::PolarisWidget::ImageRef { uri, .. } => {
      parent.spawn((
        Text::new(format!("[img:{uri}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.muted_text)),
      ));
    }
    polaris::PolarisWidget::CanvasView { id } => {
      parent.spawn((
        Text::new(format!("[canvas:{id}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.muted_text)),
      ));
    }
    polaris::PolarisWidget::StreamView { stream_id, .. } => {
      let handle = stream_ctx.streams.ensure_stream(
        stream_id,
        stream_ctx.ipc,
        stream_ctx.images,
      );
      parent.spawn((
        Node {
          width: Val::Percent(100.0),
          height: Val::Percent(100.0),
          ..default()
        },
        ImageNode::new(handle),
        StreamView {
          stream_id: stream_id.clone(),
        },
      ));
    }
  }
}

/// Drains incoming [`polaris::PolarisTreeUpdate`]s and reconciles Bevy UI nodes
/// inside each `internal: true` display's [`ContentViewport`].
pub fn reconcile_polaris_surfaces(
  mut commands: Commands,
  ipc: Res<SystemUIIPC>,
  focus: Res<FocusState>,
  fonts: Option<Res<SystemUiFonts>>,
  mut registry: ResMut<PluginRegistry>,
  mut surfaces: ResMut<PolarisSurfaces>,
  mut streams: ResMut<PolarisStreamRegistry>,
  mut images: ResMut<Assets<Image>>,
  cameras: Query<(Entity, &DisplayCamera, &ContentViewport)>,
  existing_hosts: Query<Entity, With<PolarisViewportHost>>,
) {
  while let Ok(update) = ipc.polaris_channel.0.try_recv() {
    let app_id = update.app_id().to_string();
    if app_id.is_empty() {
      continue;
    }
    if !registry.apps.iter().any(|a| a.id == app_id) {
      registry.apps.push(LaunchableApp {
        id: app_id.clone(),
        name: app_id.clone(),
        running: true,
      });
    }
    match update {
      polaris::PolarisTreeUpdate::Replace { root, .. } => {
        surfaces
          .surfaces
          .entry(app_id.clone())
          .and_modify(|s| {
            s.apply_update(polaris::PolarisTreeUpdate::Replace {
              app_id: app_id.clone(),
              root: root.clone(),
            })
          })
          .or_insert_with(|| polaris::PolarisSurface::new(app_id, root));
      }
      other => {
        if let Some(surface) = surfaces.surfaces.get_mut(&app_id) {
          surface.apply_update(other);
        }
      }
    }
    surfaces.dirty = true;
  }

  if !surfaces.dirty && !focus.is_changed() {
    return;
  }
  surfaces.dirty = false;

  for entity in &existing_hosts {
    commands.entity(entity).despawn();
  }

  let active_surface_id = match &focus.active_target {
    ActivityTarget::App(id) | ActivityTarget::Plugin(id) => id,
  };
  let Some(surface) = surfaces.surfaces.get(active_surface_id) else {
    return;
  };

  for (cam_entity, display_cam, viewport) in &cameras {
    if !viewport.internal {
      continue;
    }
    commands
      .spawn((
        Node {
          position_type: PositionType::Absolute,
          left: Val::Px(viewport.x),
          top: Val::Px(viewport.y),
          width: Val::Px(viewport.width),
          height: Val::Px(viewport.height),
          overflow: Overflow::clip(),
          ..default()
        },
        UiTargetCamera(cam_entity),
        PolarisViewportHost {
          display_id: display_cam.id.clone(),
        },
      ))
      .with_children(|host| {
        let (font_handle, font_smoothing) = fonts
          .as_ref()
          .map(|f| f.text_style_for_viewport(viewport))
          .unwrap_or((Handle::default(), bevy::text::FontSmoothing::None));
        let mut stream_ctx = StreamSpawnCtx {
          ipc: &ipc,
          streams: &mut streams,
          images: &mut images,
        };
        spawn_polaris_node(
          host,
          surface.root.as_ref(),
          surface.focused_node_id.as_deref(),
          &surface.theme,
          &font_handle,
          font_smoothing,
          &mut stream_ctx,
        );
      });
  }
}
