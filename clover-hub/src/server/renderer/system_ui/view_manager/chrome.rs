//! Internal (`internal: true`) Status Bar and Launcher/Overlay chrome rendering.

use bevy::prelude::*;
use bevy::ui::UiTargetCamera;

use crate::server::renderer::system_ui::systems::displays::DisplayCamera;

use super::models::{
  status_bar_height_for_display,
  ContentViewport,
  FocusState,
  PluginRegistry,
  SystemUiFonts,
};

#[derive(Component)]
pub struct InternalDisplayChrome {
  pub display_id: String,
}

#[derive(Component)]
pub struct StatusBarText;

#[derive(Component)]
pub struct LauncherOverlayPanel;

#[derive(Component)]
pub struct LauncherListText;

/// Spawns and updates Status Bar + Launcher/Overlay chrome exclusively on `internal: true` displays.
pub fn sync_internal_display_chrome(
  mut commands: Commands,
  focus: Res<FocusState>,
  registry: Res<PluginRegistry>,
  fonts: Option<Res<SystemUiFonts>>,
  cameras: Query<(Entity, &DisplayCamera, &ContentViewport), Without<InternalDisplayChrome>>,
  existing_chrome: Query<&InternalDisplayChrome>,
  mut status_texts: Query<&mut Text, (With<StatusBarText>, Without<LauncherListText>)>,
  mut launcher_panels: Query<&mut Node, With<LauncherOverlayPanel>>,
  mut launcher_texts: Query<&mut Text, (With<LauncherListText>, Without<StatusBarText>)>,
) {
  let spawned_ids: Vec<String> = existing_chrome
    .iter()
    .map(|c| c.display_id.clone())
    .collect();

  for (cam_entity, display_cam, viewport) in &cameras {
    if !viewport.internal || spawned_ids.contains(&display_cam.id) {
      continue;
    }

    let is_compact = viewport.width <= 320.0 || viewport.height <= 240.0;
    let bar_height = status_bar_height_for_display(viewport.width, viewport.height);
    let (font_handle, font_smoothing) = fonts
      .as_ref()
      .map(|f| f.text_style_for_viewport(viewport))
      .unwrap_or((Handle::default(), bevy::text::FontSmoothing::None));
    let status_font_size = if is_compact { 8.0 } else { 15.0 };
    let launcher_font_size = if is_compact { 8.0 } else { 18.0 };

    commands
      .spawn((
        Node {
          width: Val::Percent(100.0),
          height: Val::Percent(100.0),
          flex_direction: FlexDirection::Column,
          justify_content: JustifyContent::SpaceBetween,
          ..default()
        },
        UiTargetCamera(cam_entity),
        InternalDisplayChrome {
          display_id: display_cam.id.clone(),
        },
      ))
      .with_children(|root| {
        // Top Status Bar
        root
          .spawn((
            Node {
              width: Val::Percent(100.0),
              height: Val::Px(bar_height),
              padding: UiRect::horizontal(Val::Px(if is_compact { 4.0 } else { 10.0 })),
              align_items: AlignItems::Center,
              ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.08, 0.12, 0.92)),
          ))
          .with_children(|bar| {
            bar.spawn((
              Text::new("CLOVER | IDLE"),
              TextFont {
                font: font_handle.clone(),
                font_size: status_font_size,
                font_smoothing,
                ..default()
              },
              TextColor(Color::srgb(0.49, 0.81, 0.62)),
              StatusBarText,
            ));
          });

        // Launcher / Overlay area
        root
          .spawn((
            Node {
              width: Val::Percent(100.0),
              flex_grow: 1.0,
              padding: UiRect::all(Val::Px(if is_compact { 6.0 } else { 14.0 })),
              display: Display::None,
              ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.03, 0.05, 0.9)),
            LauncherOverlayPanel,
          ))
          .with_children(|panel| {
            panel.spawn((
              Text::new("Launcher"),
              TextFont {
                font: font_handle.clone(),
                font_size: launcher_font_size,
                font_smoothing,
                ..default()
              },
              TextColor(Color::WHITE),
              LauncherListText,
            ));
          });
      });
  }

  let focus_badge = if focus.focused { "FOCUSED" } else { "IDLE" };
  let target_name = registry.target_label(&focus.active_target);
  for mut text in &mut status_texts {
    text.0 = format!("{target_name} | {focus_badge}");
  }

  for mut node in &mut launcher_panels {
    node.display = if focus.launcher_open || focus.overlay_message.is_some() {
      Display::Flex
    } else {
      Display::None
    };
  }

  if focus.launcher_open || focus.overlay_message.is_some() {
    let body = if let Some(msg) = &focus.overlay_message {
      msg.clone()
    } else {
      registry
        .launcher_entries()
        .iter()
        .enumerate()
        .map(|(i, e)| {
          let marker = if i == focus.launcher_cursor { ">" } else { " " };
          format!("{marker} {}", e.label())
        })
        .collect::<Vec<_>>()
        .join("\n")
    };
    for mut text in &mut launcher_texts {
      text.0 = body.clone();
    }
  }
}
