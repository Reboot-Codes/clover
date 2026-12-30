//! Internal (`internal: true`) Status Bar and Launcher/Overlay chrome rendering.

use bevy::prelude::*;
use bevy::ui::UiTargetCamera;

use crate::server::renderer::system_ui::systems::displays::DisplayCamera;

use super::models::{
  status_bar_font_size_for_display_ppi,
  status_bar_height_for_display_ppi,
  ConfirmationQueueState,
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

#[derive(Component)]
pub struct ConfirmationOverlayPanel;

#[derive(Component)]
pub struct ConfirmationOverlayText;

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
    let bar_height = status_bar_height_for_display_ppi(viewport.width, viewport.height, viewport.ppi);
    let (font_handle, font_smoothing) = fonts
      .as_ref()
      .map(|f| f.text_style_for_viewport(viewport))
      .unwrap_or((Handle::default(), bevy::text::FontSmoothing::None));
    let status_font_size =
      status_bar_font_size_for_display_ppi(viewport.width, viewport.height, viewport.ppi);
    let launcher_font_size = if is_compact { 8.0 } else { 18.0 };
    let bar_pad_x = (bar_height * 0.28).clamp(3.0, 12.0);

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
              padding: UiRect::horizontal(Val::Px(bar_pad_x)),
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

        // Warehouse Confirmation Overlay (highest priority modal on internal displays)
        root
          .spawn((
            Node {
              position_type: PositionType::Absolute,
              left: Val::Px(0.0),
              top: Val::Px(0.0),
              width: Val::Percent(100.0),
              height: Val::Percent(100.0),
              padding: UiRect::all(Val::Px(if is_compact { 6.0 } else { 16.0 })),
              justify_content: JustifyContent::Center,
              align_items: AlignItems::Center,
              display: Display::None,
              ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.02, 0.03, 0.92)),
            ZIndex(20),
            ConfirmationOverlayPanel,
          ))
          .with_children(|modal| {
            modal
              .spawn((
                Node {
                  width: Val::Percent(92.0),
                  padding: UiRect::all(Val::Px(if is_compact { 6.0 } else { 14.0 })),
                  border: UiRect::all(Val::Px(if is_compact { 1.0 } else { 2.0 })),
                  ..default()
                },
                BackgroundColor(Color::srgb(0.07, 0.1, 0.14)),
                BorderColor(Color::srgb(0.95, 0.65, 0.25)),
              ))
              .with_children(|card| {
                card.spawn((
                  Text::new(""),
                  TextFont {
                    font: font_handle.clone(),
                    font_size: if is_compact { 8.0 } else { 15.0 },
                    font_smoothing,
                    ..default()
                  },
                  TextColor(Color::WHITE),
                  ConfirmationOverlayText,
                ));
              });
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

/// Updates the Warehouse confirmation modal on `internal: true` displays.
pub fn sync_confirmation_overlay(
  confirmations: Res<ConfirmationQueueState>,
  mut panels: Query<&mut Node, With<ConfirmationOverlayPanel>>,
  mut texts: Query<&mut Text, With<ConfirmationOverlayText>>,
) {
  let active = confirmations.current();
  for mut node in &mut panels {
    node.display = if active.is_some() {
      Display::Flex
    } else {
      Display::None
    };
  }
  if let Some(req) = active {
    let deny_label = if !confirmations.selected_approve {
      "> [ DENY ]"
    } else {
      "  [ DENY ]"
    };
    let approve_label = if confirmations.selected_approve {
      "> [APPROVE]"
    } else {
      "  [APPROVE]"
    };
    let body = format!(
      "CONFIRM: {}\nTarget: {}\n{}\n\n{}   {}",
      req.action, req.target, req.summary, deny_label, approve_label
    );
    for mut text in &mut texts {
      text.0 = body.clone();
    }
  }
}
