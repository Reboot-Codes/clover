//! Core types, ECS resources/components, and font setup for [`super`].

use std::collections::HashMap;

use bevy::prelude::*;

use crate::server::renderer::models::{
  SystemUiAction,
  SystemUiInputEvent,
};
use canvas::CanvasView;
use compose::ComposeView;
use stream::StreamView;

use super::{
  canvas,
  compose,
  stream,
};

/// Height in logical pixels reserved for the Status Bar on compact `internal: true` displays.
pub const STATUS_BAR_HEIGHT: f32 = 16.0;

/// Computes pixels-per-inch from pixel resolution and physical [`DisplaySize`] (in cm).
pub fn compute_display_ppi(
  width_px: u32,
  height_px: u32,
  size: &crate::server::modman::components::video::displays::models::DisplaySize,
) -> Option<f32> {
  const CM_PER_INCH: f64 = 2.54;
  let ppi_x = size
    .width
    .filter(|&w| w > 0.0)
    .map(|w_cm| width_px as f64 / (w_cm / CM_PER_INCH));
  let ppi_y = size
    .height
    .filter(|&h| h > 0.0)
    .map(|h_cm| height_px as f64 / (h_cm / CM_PER_INCH));
  match (ppi_x, ppi_y) {
    (Some(x), Some(y)) => Some(((x + y) * 0.5) as f32),
    (Some(x), None) => Some(x as f32),
    (None, Some(y)) => Some(y as f32),
    (None, None) => None,
  }
}

/// Returns the status bar height appropriate for a display's dimensions and optional PPI.
pub fn status_bar_height_for_display_ppi(width: f32, height: f32, ppi: Option<f32>) -> f32 {
  let compact = width <= 320.0 || height <= 240.0;
  if let Some(ppi_val) = ppi.filter(|&p| p > 0.0) {
    let scale = (ppi_val / 96.0).clamp(0.75, 3.0);
    if compact {
      (12.0 * scale).clamp(10.0, 22.0)
    } else {
      (20.0 * scale).clamp(18.0, 36.0)
    }
  } else {
    status_bar_height_for_display(width, height)
  }
}

/// Returns the status bar font size (kept slightly smaller than primary text) for a display's dimensions and optional PPI.
pub fn status_bar_font_size_for_display_ppi(width: f32, height: f32, ppi: Option<f32>) -> f32 {
  let compact = width <= 320.0 || height <= 240.0;
  if let Some(ppi_val) = ppi.filter(|&p| p > 0.0) {
    let scale = (ppi_val / 96.0).clamp(0.75, 3.0);
    if compact {
      (7.5 * scale).clamp(7.0, 13.0)
    } else {
      (11.0 * scale).clamp(10.0, 18.0)
    }
  } else if compact {
    8.0
  } else {
    13.0
  }
}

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
  pub ppi: Option<f32>,
}

impl ContentViewport {
  /// Computes the drawable [`ContentViewport`] for a display of `(width, height)`.
  ///
  /// Internal displays reserve the status bar at the top; external displays get full bounds.
  pub fn compute(width: u32, height: u32, internal: bool) -> Self {
    Self::compute_with_ppi(width, height, internal, None)
  }

  /// Computes the drawable [`ContentViewport`] using an explicit display `ppi` for status bar scaling.
  pub fn compute_with_ppi(width: u32, height: u32, internal: bool, ppi: Option<f32>) -> Self {
    let w = width as f32;
    let h = height as f32;
    if internal {
      let bar_h = status_bar_height_for_display_ppi(w, h, ppi);
      let top_inset = bar_h.min((h * 0.3).max(0.0));
      Self {
        x: 0.0,
        y: top_inset,
        width: w,
        height: (h - top_inset).max(0.0),
        internal: true,
        ppi,
      }
    } else {
      Self {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
        internal: false,
        ppi,
      }
    }
  }
}

/// Active foreground activity target managed by `view_manager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivityTarget {
  /// Compiled-in [`SystemPlugin`](crate::server::renderer::system_ui::plugins::SystemPlugin) by RFQDN.
  Plugin(String),
  /// External AppDaemon application by RFQDN.
  App(String),
}

impl Default for ActivityTarget {
  fn default() -> Self {
    Self::Plugin("com.reboot-codes.clover.core.sensor-fusion".to_string())
  }
}

/// Descriptor for a compiled-in `SystemPlugin` registered with `view_manager`.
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

/// Unified Launcher entry referencing either a `SystemPlugin` or an `appdaemon` app.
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

/// Registry of compiled-in `SystemPlugin`s and known `appdaemon` apps.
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
  /// Registers or updates a compiled-in `SystemPlugin` descriptor, deduplicating by `id`.
  pub fn register_descriptor(&mut self, desc: PluginDescriptor) {
    if let Some(existing) = self.plugins.iter_mut().find(|p| p.id == desc.id) {
      *existing = desc;
    } else {
      self.plugins.push(desc);
    }
  }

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

/// ECS event emitted by `view_manager` to the currently active compiled-in `SystemPlugin`.
#[derive(Event, Debug, Clone)]
pub struct PluginInputEvent {
  pub plugin_id: String,
  pub input: SystemUiInputEvent,
}

/// ECS event emitted by `view_manager` when an `appdaemon` app owns focus.
#[derive(Event, Debug, Clone)]
pub struct AppInputEvent {
  pub app_id: String,
  pub input: SystemUiInputEvent,
}

/// FIFO queue and focus-restoration state for pending Warehouse confirmation modals.
#[derive(Resource, Debug, Default)]
pub struct ConfirmationQueueState {
  pub pending: std::collections::VecDeque<crate::server::warehouse::auth::ConfirmationRequest>,
  /// Selected modal action: `false` = Deny (default), `true` = Approve.
  pub selected_approve: bool,
  /// Prior `FocusState::focused` value saved when the first confirmation arrives.
  pub saved_focus: Option<bool>,
}

impl ConfirmationQueueState {
  /// Enqueues a confirmation request (ignoring duplicate IDs) and auto-focuses SystemUI.
  pub fn push(
    &mut self,
    req: crate::server::warehouse::auth::ConfirmationRequest,
    focus: &mut FocusState,
  ) {
    if self.pending.iter().any(|existing| existing.id == req.id) {
      return;
    }
    if self.pending.is_empty() {
      self.saved_focus = Some(focus.focused);
      self.selected_approve = false;
    }
    self.pending.push_back(req);
    focus.focused = true;
  }

  /// Returns the currently displayed confirmation request, if any.
  pub fn current(&self) -> Option<&crate::server::warehouse::auth::ConfirmationRequest> {
    self.pending.front()
  }

  /// Resolves the front confirmation request and restores focus once the queue empties.
  pub fn resolve_current(
    &mut self,
    approved: bool,
    focus: &mut FocusState,
  ) -> Option<crate::server::warehouse::auth::ConfirmationResponse> {
    let req = self.pending.pop_front()?;
    self.selected_approve = false;
    if self.pending.is_empty() {
      if let Some(prev) = self.saved_focus.take() {
        focus.focused = prev;
      }
    }
    Some(crate::server::warehouse::auth::ConfirmationResponse {
      id: req.id,
      approved,
      responder: Some("system-ui".to_string()),
    })
  }
}
