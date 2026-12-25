//! # SystemUI View Manager
//!
//! Primary system event coordinator, focus/activity stack manager, and chrome/viewport
//! allocator for CloverHub's SystemUI.
//!
//! - **Internal / Trusted Displays (`internal: true`):** Reserves Status Bar and Overlay
//!   chrome bounds and computes the remaining [`ContentViewport`] rect.
//! - **External / Untrusted Displays (`internal: false`):** Skips chrome/overlays and assigns
//!   the full display bounds to the active foreground activity.
//!
//! ## Zenoh Endpoints
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/focus`: Emits `{"focused": bool}` on focus transitions.
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/launch`: Requests AppDaemon to start/foreground a selected app.

pub mod canvas;
pub mod compose;
pub mod stream;

use std::collections::HashMap;

use crate::server::renderer::models::{
  SystemUiAction,
  SystemUiInputEvent,
};
use crate::server::renderer::system_ui::systems::displays::DisplayCamera;
use crate::server::renderer::system_ui::SystemUIIPC;
use bevy::prelude::*;
use bevy::ui::UiTargetCamera;
use canvas::CanvasView;
use compose::ComposeView;
use stream::StreamView;

/// Height in logical pixels reserved for the Status Bar on compact `internal: true` displays.
pub const STATUS_BAR_HEIGHT: f32 = 16.0;

/// Returns the status bar height appropriate for a display's dimensions.
pub fn status_bar_height_for_display(width: f32, height: f32) -> f32 {
  if width <= 320.0 || height <= 240.0 {
    STATUS_BAR_HEIGHT
  } else {
    32.0
  }
}

/// Embedded fonts for SystemUI displays: pixel-grid font for compact displays
/// and crisp monospace font for high-resolution displays.
#[derive(Resource, Debug, Clone)]
pub struct SystemUiFonts {
  /// Pixel-grid UI font (`Silkscreen-Regular.ttf`) paired with `FontSmoothing::None`.
  pub pixel_font: Handle<Font>,
  /// High-resolution monospace UI font (`JetBrainsMono-Regular.ttf`).
  pub regular_font: Handle<Font>,
}

impl SystemUiFonts {
  /// Returns `(font_handle, font_smoothing)` appropriate for a display viewport.
  ///
  /// Compact displays (`width <= 320 || height <= 240`) use the pixel-grid
  /// font with `FontSmoothing::None` to avoid blurry anti-aliasing; larger
  /// displays use `regular_font` with `FontSmoothing::AntiAliased`.
  pub fn text_style_for_viewport(
    &self,
    viewport: &ContentViewport,
  ) -> (Handle<Font>, bevy::text::FontSmoothing) {
    if viewport.width <= 320.0 || viewport.height <= 240.0 {
      (self.pixel_font.clone(), bevy::text::FontSmoothing::None)
    } else {
      (
        self.regular_font.clone(),
        bevy::text::FontSmoothing::AntiAliased,
      )
    }
  }
}

/// Initializes [`SystemUiFonts`] from embedded font assets at startup.
pub fn init_system_ui_fonts(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
  let pixel_bytes =
    include_bytes!("../../../../../assets/fonts/Silkscreen-Regular.ttf").to_vec();
  let regular_bytes =
    include_bytes!("../../../../../assets/fonts/JetBrainsMono-Regular.ttf").to_vec();

  let pixel_font = Font::try_from_bytes(pixel_bytes)
    .map(|f| fonts.add(f))
    .unwrap_or_default();
  let regular_font = Font::try_from_bytes(regular_bytes)
    .map(|f| fonts.add(f))
    .unwrap_or_default();

  commands.insert_resource(SystemUiFonts {
    pixel_font,
    regular_font,
  });
}

/// A view is an area of the system UI that needs to have its components rendered in a display's composition.
pub trait ViewTrait {
  fn new<'a>(commands: &mut Commands<'a, 'a>) -> EntityCommands<'a>;
}

pub enum View {
  Canvas(CanvasView),
  Compose(ComposeView),
  Stream(StreamView),
}

#[derive(Component)]
pub struct ViewPosition {
  pub x: f64,
  pub y: f64,
  pub z: f64,
}

#[derive(Component)]
pub struct ViewDimensions {
  pub x: i64,
  pub y: i64,
  /// A 0 here will be determined as a 2D view.
  pub z: i64,
}

#[derive(Component)]
pub struct ViewMixingProps {
  pub visible: bool,
}

/// Each (virtual) display must have a composition attached to it to have frames ready to send.
#[derive(Component, Debug, Clone)]
pub struct Composition {
  /// Holds all Entity Ids for the Views within this Composition.
  pub views: HashMap<String, Entity>,
  /// Should this composition be trusted with user-focused content (Status Bar, Launcher, Overlays)?
  pub internal: bool,
}

impl Composition {
  pub fn new(internal: bool) -> Self {
    Self {
      views: HashMap::new(),
      internal,
    }
  }
}

/// Themes are set for each composition.
#[derive(Component, Default)]
pub struct Theme {}

/// Free drawable rectangle remaining after subtracting SystemUI chrome on a display.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ContentViewport {
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
  pub internal: bool,
}

impl ContentViewport {
  /// Computes the drawable [`ContentViewport`] for a display of `(width, height)`.
  ///
  /// Internal displays reserve [`STATUS_BAR_HEIGHT`] at the top; external displays get full bounds.
  pub fn compute(width: u32, height: u32, internal: bool) -> Self {
    let w = width as f32;
    let h = height as f32;
    if internal {
      let bar_h = status_bar_height_for_display(w, h);
      let top_inset = bar_h.min((h * 0.3).max(0.0));
      Self {
        x: 0.0,
        y: top_inset,
        width: w,
        height: (h - top_inset).max(0.0),
        internal: true,
      }
    } else {
      Self {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
        internal: false,
      }
    }
  }
}

/// Active foreground activity target managed by `view_manager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityTarget {
  /// Compiled-in [`SystemUiPlugin`](crate::server::renderer::system_ui::plugins) by RFQDN.
  Plugin(String),
  /// External AppDaemon application by RFQDN.
  App(String),
}

impl Default for ActivityTarget {
  fn default() -> Self {
    Self::Plugin("com.reboot-codes.clover.core.sensor-fusion".to_string())
  }
}

/// Descriptor for a compiled-in `SystemUiPlugin` registered with `view_manager`.
#[derive(Debug, Clone)]
pub struct PluginDescriptor {
  pub id: String,
  pub name: String,
  pub supports_external_displays: bool,
  pub supports_internal_displays: bool,
}

/// Descriptor for a launchable `appdaemon` application surfaced in the Launcher.
#[derive(Debug, Clone)]
pub struct LaunchableApp {
  pub id: String,
  pub name: String,
  pub running: bool,
}

/// Unified Launcher entry referencing either a `SystemUiPlugin` or an `appdaemon` app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherEntry {
  Plugin { id: String, name: String },
  App { id: String, name: String, running: bool },
}

impl LauncherEntry {
  pub fn label(&self) -> &str {
    match self {
      Self::Plugin { name, .. } | Self::App { name, .. } => name,
    }
  }

  pub fn target(&self) -> ActivityTarget {
    match self {
      Self::Plugin { id, .. } => ActivityTarget::Plugin(id.clone()),
      Self::App { id, .. } => ActivityTarget::App(id.clone()),
    }
  }
}

/// Registry of compiled-in `SystemUiPlugin`s and known `appdaemon` apps.
#[derive(Resource, Debug, Clone)]
pub struct PluginRegistry {
  pub plugins: Vec<PluginDescriptor>,
  pub apps: Vec<LaunchableApp>,
}

impl Default for PluginRegistry {
  fn default() -> Self {
    Self {
      plugins: vec![PluginDescriptor {
        id: "com.reboot-codes.clover.core.sensor-fusion".to_string(),
        name: "SensorFusion".to_string(),
        supports_external_displays: true,
        supports_internal_displays: true,
      }],
      apps: Vec::new(),
    }
  }
}

impl PluginRegistry {
  /// Returns all registered plugins followed by all known `appdaemon` apps.
  pub fn launcher_entries(&self) -> Vec<LauncherEntry> {
    let mut entries: Vec<LauncherEntry> = self
      .plugins
      .iter()
      .map(|p| LauncherEntry::Plugin {
        id: p.id.clone(),
        name: p.name.clone(),
      })
      .collect();
    for app in &self.apps {
      entries.push(LauncherEntry::App {
        id: app.id.clone(),
        name: app.name.clone(),
        running: app.running,
      });
    }
    entries
  }

  /// Resolves a human-readable label for an [`ActivityTarget`].
  pub fn target_label<'a>(&'a self, target: &'a ActivityTarget) -> &'a str {
    match target {
      ActivityTarget::Plugin(id) => self
        .plugins
        .iter()
        .find(|p| &p.id == id)
        .map(|p| p.name.as_str())
        .unwrap_or(id.as_str()),
      ActivityTarget::App(id) => self
        .apps
        .iter()
        .find(|a| &a.id == id)
        .map(|a| a.name.as_str())
        .unwrap_or(id.as_str()),
    }
  }
}

/// Global SystemUI focus, launcher, overlay, and foreground-activity state.
#[derive(Resource, Debug)]
pub struct FocusState {
  pub focused: bool,
  pub launcher_open: bool,
  pub launcher_cursor: usize,
  pub active_target: ActivityTarget,
  pub last_action: Option<SystemUiAction>,
  pub last_input_at: Option<std::time::Instant>,
  pub overlay_message: Option<String>,
}

impl Default for FocusState {
  fn default() -> Self {
    Self {
      focused: false,
      launcher_open: false,
      launcher_cursor: 0,
      active_target: ActivityTarget::default(),
      last_action: None,
      last_input_at: None,
      overlay_message: None,
    }
  }
}

/// Bevy event emitted when `view_manager` routes an input event to the active `SystemUiPlugin`.
#[derive(Event, Debug, Clone)]
pub struct PluginInputEvent {
  pub plugin_id: String,
  pub input: SystemUiInputEvent,
}

/// Bevy event emitted when `view_manager` routes an input event to the active `appdaemon` app.
#[derive(Event, Debug, Clone)]
pub struct AppInputEvent {
  pub app_id: String,
  pub input: SystemUiInputEvent,
}

/// Marker on the Bevy UI root entity spawned for an `internal: true` display camera.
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

/// Routes incoming [`SystemUiInputEvent`]s according to `view_manager` priority:
/// 1. `FocusToggle` / explicit `focus`
/// 2. `Home` (toggles Launcher & grants focus)
/// 3. Launcher navigation (`Up`/`Down`/`Primary`/`Back`) when open
/// 4. Foreground [`ActivityTarget`] (`PluginInputEvent` or `AppInputEvent`)
pub fn route_system_ui_input(
  ipc: Res<SystemUIIPC>,
  registry: Res<PluginRegistry>,
  mut focus: ResMut<FocusState>,
  mut plugin_events: EventWriter<PluginInputEvent>,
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
            if let ActivityTarget::App(ref app_id) = target {
              dispatch_app_launch(&ipc, app_id);
            }
            tracing::info!("view_manager switched ActivityTarget to {:?}", target);
            focus.active_target = target;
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
      let entries = registry.launcher_entries();
      entries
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

/// Retained [`polaris::PolarisSurface`] trees keyed by `app_id`.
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
    let nav = match evt.input.action {
      SystemUiAction::Up => Some(polaris::PolarisNavAction::Up),
      SystemUiAction::Down => Some(polaris::PolarisNavAction::Down),
      SystemUiAction::Left => Some(polaris::PolarisNavAction::Left),
      SystemUiAction::Right => Some(polaris::PolarisNavAction::Right),
      SystemUiAction::Primary => Some(polaris::PolarisNavAction::Primary),
      SystemUiAction::Back => Some(polaris::PolarisNavAction::Back),
      _ => None,
    };
    let Some(nav_action) = nav else { continue };
    if let Some(surface) = surfaces.surfaces.get_mut(&evt.app_id) {
      if let Some(ui_event) = surface.handle_navigation(nav_action) {
        publish_polaris_ui_event(&ipc, &ui_event);
      }
      surfaces.dirty = true;
    }
  }
}

fn spawn_polaris_node(
  parent: &mut ChildSpawnerCommands,
  node: &polaris::PolarisNode,
  focused_id: Option<&str>,
  theme: &polaris::PolarisTheme,
  font: &Handle<Font>,
  font_smoothing: bevy::text::FontSmoothing,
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

  match node {
    polaris::PolarisNode::Column {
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
            spawn_polaris_node(col, child, focused_id, theme, font, font_smoothing);
          }
        });
    }
    polaris::PolarisNode::Row {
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
            spawn_polaris_node(row, child, focused_id, theme, font, font_smoothing);
          }
        });
    }
    polaris::PolarisNode::Padding { all, child, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          padding: UiRect::all(Val::Px(*all)),
          ..default()
        })
        .with_children(|pad| {
          spawn_polaris_node(pad, child, focused_id, theme, font, font_smoothing);
        });
    }
    polaris::PolarisNode::Stack { children, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          height: Val::Percent(100.0),
          ..default()
        })
        .with_children(|stack| {
          for child in children {
            spawn_polaris_node(stack, child, focused_id, theme, font, font_smoothing);
          }
        });
    }
    polaris::PolarisNode::ScrollView { child, .. } => {
      parent
        .spawn(Node {
          width: Val::Percent(100.0),
          flex_grow: 1.0,
          overflow: Overflow::clip(),
          ..default()
        })
        .with_children(|scroll| {
          spawn_polaris_node(scroll, child, focused_id, theme, font, font_smoothing);
        });
    }
    polaris::PolarisNode::Spacer { flex, .. } => {
      parent.spawn(Node {
        flex_grow: *flex,
        ..default()
      });
    }
    polaris::PolarisNode::Text { text, size, color, .. } => {
      parent.spawn((
        Text::new(text.clone()),
        make_text_font(size.unwrap_or(theme.font_size)),
        TextColor(to_color(color.unwrap_or(theme.text))),
      ));
    }
    polaris::PolarisNode::Button { label, .. } => {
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
    polaris::PolarisNode::Toggle { label, value, .. } => {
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
    polaris::PolarisNode::Slider { label, value, .. } => {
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
    polaris::PolarisNode::ListItem { title, .. } => {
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
    polaris::PolarisNode::StatusBadge { label, tone, .. } => {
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
    polaris::PolarisNode::ProgressBar { value, max, .. } => {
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
    polaris::PolarisNode::Icon { name, .. } => {
      parent.spawn((
        Text::new(format!("({name})")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.primary)),
      ));
    }
    polaris::PolarisNode::ImageRef { uri, .. } => {
      parent.spawn((
        Text::new(format!("[img:{uri}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.muted_text)),
      ));
    }
    polaris::PolarisNode::CanvasView { id } => {
      parent.spawn((
        Text::new(format!("[canvas:{id}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.muted_text)),
      ));
    }
    polaris::PolarisNode::StreamView { stream_id, .. } => {
      parent.spawn((
        Text::new(format!("[stream:{stream_id}]")),
        make_text_font(theme.font_size),
        TextColor(to_color(theme.muted_text)),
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

  let ActivityTarget::App(ref active_app_id) = focus.active_target else {
    return;
  };
  let Some(surface) = surfaces.surfaces.get(active_app_id) else {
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
        spawn_polaris_node(
          host,
          &surface.root,
          surface.focused_node_id.as_deref(),
          &surface.theme,
          &font_handle,
          font_smoothing,
        );
      });
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_content_viewport_internal_vs_external() {
    let internal = ContentViewport::compute(128, 64, true);
    assert_eq!(internal.x, 0.0);
    assert_eq!(internal.y, STATUS_BAR_HEIGHT);
    assert_eq!(internal.width, 128.0);
    assert_eq!(internal.height, 64.0 - STATUS_BAR_HEIGHT);

    let external = ContentViewport::compute(16, 16, false);
    assert_eq!(external.x, 0.0);
    assert_eq!(external.y, 0.0);
    assert_eq!(external.width, 16.0);
    assert_eq!(external.height, 16.0);
  }

  #[test]
  fn test_plugin_registry_launcher_entries() {
    let mut reg = PluginRegistry::default();
    reg.apps.push(LaunchableApp {
      id: "com.example.doom".to_string(),
      name: "Doom".to_string(),
      running: true,
    });
    let entries = reg.launcher_entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].label(), "SensorFusion");
    assert_eq!(entries[1].label(), "Doom");
  }
}
