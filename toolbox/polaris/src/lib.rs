//! # Polaris
//!
//! Declarative widget and Taffy layout composition engine for Clover SystemUI.
//!
//! Provides an extensible [`PolarisNode`] trait for compiled-in `SystemPlugin`s,
//! a serializable built-in widget enum ([`PolarisWidget`]) for `appdaemon` Zenoh
//! trees, OLED-friendly default theming ([`PolarisTheme`]), Taffy flexbox layout
//! resolution, and D-Pad focus traversal ([`PolarisSurface`]).

use std::any::Any;
use std::collections::HashMap;
use std::fmt::Debug;

use serde::{
  Deserialize,
  Serialize,
};
use taffy::prelude::*;

/// RGBA color tuple `[r, g, b, a]` in `0..=255`.
pub type PolarisColor = [u8; 4];

/// Resolved visual theme for a [`PolarisSurface`].
///
/// Defaults to an OLED-friendly high-contrast palette anchored on ReCorp Mint (`#7CCF9E`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PolarisTheme {
  pub background: PolarisColor,
  pub surface: PolarisColor,
  pub primary: PolarisColor,
  pub text: PolarisColor,
  pub muted_text: PolarisColor,
  pub focus_border: PolarisColor,
  pub danger: PolarisColor,
  pub spacing: f32,
  pub font_size: f32,
}

impl Default for PolarisTheme {
  fn default() -> Self {
    Self {
      background: [0, 0, 0, 255],
      surface: [16, 24, 32, 255],
      primary: [124, 207, 158, 255],
      text: [242, 246, 250, 255],
      muted_text: [158, 170, 184, 255],
      focus_border: [124, 207, 158, 255],
      danger: [255, 90, 95, 255],
      spacing: 4.0,
      font_size: 11.0,
    }
  }
}

/// Visual tone for [`PolarisWidget::StatusBadge`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BadgeTone {
  #[default]
  Neutral,
  Success,
  Warning,
  Danger,
}

/// Extensible UI node trait implemented by built-in [`PolarisWidget`]s and
/// custom `SystemPlugin` components.
pub trait PolarisNode: Send + Sync + Debug {
  /// Returns this node's stable identifier.
  fn id(&self) -> &str;

  /// Returns `true` if this node participates in D-Pad focus traversal.
  fn is_focusable(&self) -> bool {
    false
  }

  /// Returns direct child nodes in visual order.
  fn children(&self) -> Vec<&dyn PolarisNode> {
    Vec::new()
  }

  /// Returns mutable references to direct child nodes.
  fn children_mut(&mut self) -> Vec<&mut dyn PolarisNode> {
    Vec::new()
  }

  /// Returns the underlying built-in [`PolarisWidget`] if this node is one.
  fn as_widget(&self) -> Option<&PolarisWidget> {
    None
  }

  /// Returns a mutable reference to the underlying [`PolarisWidget`] if this node is one.
  fn as_widget_mut(&mut self) -> Option<&mut PolarisWidget> {
    None
  }

  /// Handles a D-Pad navigation/activation event when this node has focus.
  fn handle_nav(&mut self, _action: PolarisNavAction, _app_id: &str) -> Option<PolarisUiEvent> {
    None
  }

  /// Returns the Taffy flexbox [`Style`] used for layout resolution.
  fn taffy_style(&self) -> Style {
    Style {
      size: Size {
        width: percent(1.0),
        height: length(18.0),
      },
      ..Default::default()
    }
  }

  /// Lowers a custom [`PolarisNode`] into a built-in [`PolarisWidget`] tree for
  /// default rendering inside `view_manager`.
  fn to_widget(&self) -> PolarisWidget;

  /// Clones this boxed node.
  fn clone_box(&self) -> Box<dyn PolarisNode>;

  /// Exposes [`Any`] for optional custom Bevy-side renderers.
  fn as_any(&self) -> &dyn Any;
}

impl Clone for Box<dyn PolarisNode> {
  fn clone(&self) -> Self {
    self.clone_box()
  }
}

/// Serializable built-in declarative UI widget enum for `appdaemon` apps and `SystemPlugin`s.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolarisWidget {
  // --- Layout ---
  Column {
    id: String,
    #[serde(default)]
    gap: f32,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    children: Vec<PolarisWidget>,
  },
  Row {
    id: String,
    #[serde(default)]
    gap: f32,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    children: Vec<PolarisWidget>,
  },
  Stack {
    id: String,
    #[serde(default)]
    children: Vec<PolarisWidget>,
  },
  Padding {
    id: String,
    #[serde(default)]
    all: f32,
    child: Box<PolarisWidget>,
  },
  ScrollView {
    id: String,
    child: Box<PolarisWidget>,
  },
  Spacer {
    id: String,
    #[serde(default = "default_flex")]
    flex: f32,
  },

  // --- Display ---
  Text {
    id: String,
    text: String,
    #[serde(default)]
    size: Option<f32>,
    #[serde(default)]
    color: Option<PolarisColor>,
  },
  Icon {
    id: String,
    name: String,
    #[serde(default)]
    size: Option<f32>,
  },
  StatusBadge {
    id: String,
    label: String,
    #[serde(default)]
    tone: BadgeTone,
  },
  ProgressBar {
    id: String,
    value: f32,
    #[serde(default = "default_max")]
    max: f32,
  },
  ImageRef {
    id: String,
    uri: String,
  },

  // --- Interactive (D-Pad focusable) ---
  Button {
    id: String,
    label: String,
    #[serde(default = "default_true")]
    enabled: bool,
  },
  Toggle {
    id: String,
    label: String,
    #[serde(default)]
    value: bool,
  },
  Slider {
    id: String,
    label: String,
    value: f32,
    #[serde(default)]
    min: f32,
    #[serde(default = "default_max")]
    max: f32,
    #[serde(default = "default_step")]
    step: f32,
  },
  ListItem {
    id: String,
    title: String,
    #[serde(default)]
    subtitle: Option<String>,
    #[serde(default)]
    selected: bool,
  },

  // --- Escape hatches ---
  CanvasView {
    id: String,
  },
  StreamView {
    id: String,
    stream_id: String,
  },
}

fn default_flex() -> f32 {
  1.0
}
fn default_max() -> f32 {
  1.0
}
fn default_step() -> f32 {
  0.1
}
fn default_true() -> bool {
  true
}

/// Computed 2D layout rectangle returned by [`compute_taffy_layout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
}

impl PolarisNode for PolarisWidget {
  fn id(&self) -> &str {
    match self {
      Self::Column { id, .. }
      | Self::Row { id, .. }
      | Self::Stack { id, .. }
      | Self::Padding { id, .. }
      | Self::ScrollView { id, .. }
      | Self::Spacer { id, .. }
      | Self::Text { id, .. }
      | Self::Icon { id, .. }
      | Self::StatusBadge { id, .. }
      | Self::ProgressBar { id, .. }
      | Self::ImageRef { id, .. }
      | Self::Button { id, .. }
      | Self::Toggle { id, .. }
      | Self::Slider { id, .. }
      | Self::ListItem { id, .. }
      | Self::CanvasView { id, .. }
      | Self::StreamView { id, .. } => id,
    }
  }

  fn is_focusable(&self) -> bool {
    match self {
      Self::Button { enabled, .. } => *enabled,
      Self::Toggle { .. } | Self::Slider { .. } | Self::ListItem { .. } => true,
      _ => false,
    }
  }

  fn children(&self) -> Vec<&dyn PolarisNode> {
    match self {
      Self::Column { children, .. }
      | Self::Row { children, .. }
      | Self::Stack { children, .. } => children.iter().map(|c| c as &dyn PolarisNode).collect(),
      Self::Padding { child, .. } | Self::ScrollView { child, .. } => {
        vec![child.as_ref() as &dyn PolarisNode]
      }
      _ => Vec::new(),
    }
  }

  fn children_mut(&mut self) -> Vec<&mut dyn PolarisNode> {
    match self {
      Self::Column { children, .. }
      | Self::Row { children, .. }
      | Self::Stack { children, .. } => {
        children.iter_mut().map(|c| c as &mut dyn PolarisNode).collect()
      }
      Self::Padding { child, .. } | Self::ScrollView { child, .. } => {
        vec![child.as_mut() as &mut dyn PolarisNode]
      }
      _ => Vec::new(),
    }
  }

  fn as_widget(&self) -> Option<&PolarisWidget> {
    Some(self)
  }

  fn as_widget_mut(&mut self) -> Option<&mut PolarisWidget> {
    Some(self)
  }

  fn handle_nav(&mut self, action: PolarisNavAction, app_id: &str) -> Option<PolarisUiEvent> {
    let id = self.id().to_string();
    match (action, self) {
      (PolarisNavAction::Left, Self::Slider { value, min, step, .. }) => {
        *value = (*value - *step).max(*min);
        Some(PolarisUiEvent {
          app_id: app_id.to_string(),
          node_id: id,
          kind: PolarisUiEventKind::Value(*value),
        })
      }
      (PolarisNavAction::Right, Self::Slider { value, max, step, .. }) => {
        *value = (*value + *step).min(*max);
        Some(PolarisUiEvent {
          app_id: app_id.to_string(),
          node_id: id,
          kind: PolarisUiEventKind::Value(*value),
        })
      }
      (PolarisNavAction::Primary, Self::Button { .. } | Self::ListItem { .. }) => {
        Some(PolarisUiEvent {
          app_id: app_id.to_string(),
          node_id: id,
          kind: PolarisUiEventKind::Click,
        })
      }
      (PolarisNavAction::Primary, Self::Toggle { value, .. }) => {
        *value = !*value;
        Some(PolarisUiEvent {
          app_id: app_id.to_string(),
          node_id: id,
          kind: PolarisUiEventKind::Toggle(*value),
        })
      }
      (PolarisNavAction::Primary, Self::Slider { value, .. }) => Some(PolarisUiEvent {
        app_id: app_id.to_string(),
        node_id: id,
        kind: PolarisUiEventKind::Value(*value),
      }),
      _ => None,
    }
  }

  fn taffy_style(&self) -> Style {
    match self {
      Self::Column { gap, padding, .. } => Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        gap: Size {
          width: length(*gap),
          height: length(*gap),
        },
        padding: Rect {
          left: length(*padding),
          right: length(*padding),
          top: length(*padding),
          bottom: length(*padding),
        },
        size: Size {
          width: percent(1.0),
          height: auto(),
        },
        ..Default::default()
      },
      Self::Row { gap, padding, .. } => Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        gap: Size {
          width: length(*gap),
          height: length(*gap),
        },
        padding: Rect {
          left: length(*padding),
          right: length(*padding),
          top: length(*padding),
          bottom: length(*padding),
        },
        size: Size {
          width: percent(1.0),
          height: auto(),
        },
        ..Default::default()
      },
      Self::Stack { .. } => Style {
        display: Display::Flex,
        size: Size {
          width: percent(1.0),
          height: percent(1.0),
        },
        ..Default::default()
      },
      Self::Padding { all, .. } => Style {
        padding: Rect {
          left: length(*all),
          right: length(*all),
          top: length(*all),
          bottom: length(*all),
        },
        ..Default::default()
      },
      Self::ScrollView { .. } => Style {
        flex_grow: 1.0,
        size: Size {
          width: percent(1.0),
          height: percent(1.0),
        },
        ..Default::default()
      },
      Self::Spacer { flex, .. } => Style {
        flex_grow: *flex,
        ..Default::default()
      },
      _ => Style {
        size: Size {
          width: percent(1.0),
          height: length(18.0),
        },
        ..Default::default()
      },
    }
  }

  fn to_widget(&self) -> PolarisWidget {
    self.clone()
  }

  fn clone_box(&self) -> Box<dyn PolarisNode> {
    Box::new(self.clone())
  }

  fn as_any(&self) -> &dyn Any {
    self
  }
}

impl PolarisWidget {
  /// Collects all focusable node IDs in depth-first visual order.
  pub fn focusable_ids(&self) -> Vec<String> {
    collect_focusable_ids(self)
  }

  /// Solves CSS-like flexbox layout for this widget tree inside `(width, height)` using Taffy.
  pub fn compute_taffy_layout(&self, width: f32, height: f32) -> HashMap<String, LayoutRect> {
    compute_taffy_layout(self, width, height)
  }
}

/// Collects all focusable node IDs in depth-first visual order for any [`PolarisNode`] tree.
pub fn collect_focusable_ids(root: &dyn PolarisNode) -> Vec<String> {
  fn walk(node: &dyn PolarisNode, out: &mut Vec<String>) {
    if node.is_focusable() {
      out.push(node.id().to_string());
    }
    for child in node.children() {
      walk(child, out);
    }
  }
  let mut out = Vec::new();
  walk(root, &mut out);
  out
}

/// Finds a mutable reference to the node with `target_id` in any [`PolarisNode`] tree.
pub fn find_node_mut<'a>(
  root: &'a mut dyn PolarisNode,
  target_id: &str,
) -> Option<&'a mut dyn PolarisNode> {
  if root.id() == target_id {
    return Some(root);
  }
  for child in root.children_mut() {
    if let Some(found) = find_node_mut(child, target_id) {
      return Some(found);
    }
  }
  None
}

/// Solves CSS-like flexbox layout for any [`PolarisNode`] tree inside `(width, height)` using Taffy.
pub fn compute_taffy_layout(
  root: &dyn PolarisNode,
  width: f32,
  height: f32,
) -> HashMap<String, LayoutRect> {
  let mut tree: TaffyTree<()> = TaffyTree::new();
  let mut node_ids: Vec<(String, NodeId)> = Vec::new();

  fn build(
    node: &dyn PolarisNode,
    tree: &mut TaffyTree<()>,
    out: &mut Vec<(String, NodeId)>,
  ) -> NodeId {
    let children = node.children();
    let tid = if children.is_empty() {
      tree.new_leaf(node.taffy_style()).expect("taffy leaf")
    } else {
      let child_ids: Vec<NodeId> = children.iter().map(|c| build(*c, tree, out)).collect();
      tree
        .new_with_children(node.taffy_style(), &child_ids)
        .expect("taffy container")
    };
    out.push((node.id().to_string(), tid));
    tid
  }

  let root_id = build(root, &mut tree, &mut node_ids);
  let _ = tree.compute_layout(
    root_id,
    Size {
      width: AvailableSpace::Definite(width),
      height: AvailableSpace::Definite(height),
    },
  );

  let mut rects = HashMap::new();
  for (id, tid) in node_ids {
    if let Ok(layout) = tree.layout(tid) {
      rects.insert(
        id,
        LayoutRect {
          x: layout.location.x,
          y: layout.location.y,
          width: layout.size.width,
          height: layout.size.height,
        },
      );
    }
  }
  rects
}

/// Tree mutation published by an `appdaemon` app on
/// `com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/{app_id}/tree`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PolarisTreeUpdate {
  Replace {
    #[serde(default)]
    app_id: String,
    root: PolarisWidget,
  },
  PatchText {
    #[serde(default)]
    app_id: String,
    node_id: String,
    text: String,
  },
  PatchToggle {
    #[serde(default)]
    app_id: String,
    node_id: String,
    value: bool,
  },
  PatchSlider {
    #[serde(default)]
    app_id: String,
    node_id: String,
    value: f32,
  },
  Clear {
    #[serde(default)]
    app_id: String,
  },
}

impl PolarisTreeUpdate {
  pub fn app_id(&self) -> &str {
    match self {
      Self::Replace { app_id, .. }
      | Self::PatchText { app_id, .. }
      | Self::PatchToggle { app_id, .. }
      | Self::PatchSlider { app_id, .. }
      | Self::Clear { app_id } => app_id,
    }
  }

  pub fn set_app_id_if_empty(&mut self, id: &str) {
    let slot = match self {
      Self::Replace { app_id, .. }
      | Self::PatchText { app_id, .. }
      | Self::PatchToggle { app_id, .. }
      | Self::PatchSlider { app_id, .. }
      | Self::Clear { app_id } => app_id,
    };
    if slot.trim().is_empty() {
      *slot = id.to_string();
    }
  }
}

/// Semantic D-Pad navigation input forwarded to a [`PolarisSurface`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolarisNavAction {
  Up,
  Down,
  Left,
  Right,
  Primary,
  Back,
}

/// Event kind emitted by `view_manager` to `.../appdaemon/apps/{app_id}/polaris/ui/event`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PolarisUiEventKind {
  Click,
  Toggle(bool),
  Value(f32),
  Back,
}

/// Interaction event emitted when the user activates or adjusts a focused [`PolarisNode`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PolarisUiEvent {
  pub app_id: String,
  pub node_id: String,
  pub kind: PolarisUiEventKind,
}

/// Retained widget tree and D-Pad focus cursor bound to a `ContentViewport`.
#[derive(Debug, Clone)]
pub struct PolarisSurface {
  pub app_id: String,
  pub root: Box<dyn PolarisNode>,
  pub focused_node_id: Option<String>,
  pub theme: PolarisTheme,
}

impl PolarisSurface {
  /// Creates a new [`PolarisSurface`] from any [`PolarisNode`] root.
  pub fn new(app_id: impl Into<String>, root: impl PolarisNode + 'static) -> Self {
    Self::from_boxed(app_id, Box::new(root))
  }

  /// Creates a new [`PolarisSurface`] from a pre-boxed [`PolarisNode`] root.
  pub fn from_boxed(app_id: impl Into<String>, root: Box<dyn PolarisNode>) -> Self {
    let focused_node_id = collect_focusable_ids(root.as_ref()).into_iter().next();
    Self {
      app_id: app_id.into(),
      root,
      focused_node_id,
      theme: PolarisTheme::default(),
    }
  }

  /// Replaces the retained root [`PolarisNode`] and reconciles focus.
  pub fn replace_root(&mut self, root: impl PolarisNode + 'static) {
    self.root = Box::new(root);
    self.reconcile_focus();
  }

  fn reconcile_focus(&mut self) {
    let focusable = collect_focusable_ids(self.root.as_ref());
    if let Some(curr) = &self.focused_node_id {
      if !focusable.contains(curr) {
        self.focused_node_id = focusable.into_iter().next();
      }
    } else {
      self.focused_node_id = focusable.into_iter().next();
    }
  }

  /// Applies a [`PolarisTreeUpdate`] and reconciles the D-Pad focus cursor.
  pub fn apply_update(&mut self, update: PolarisTreeUpdate) {
    match update {
      PolarisTreeUpdate::Replace { root, .. } => {
        self.root = Box::new(root);
      }
      PolarisTreeUpdate::PatchText { node_id, text, .. } => {
        if let Some(node) = find_node_mut(self.root.as_mut(), &node_id) {
          if let Some(PolarisWidget::Text { text: slot, .. }) = node.as_widget_mut() {
            *slot = text;
          }
        }
      }
      PolarisTreeUpdate::PatchToggle { node_id, value, .. } => {
        if let Some(node) = find_node_mut(self.root.as_mut(), &node_id) {
          if let Some(PolarisWidget::Toggle { value: slot, .. }) = node.as_widget_mut() {
            *slot = value;
          }
        }
      }
      PolarisTreeUpdate::PatchSlider { node_id, value, .. } => {
        if let Some(node) = find_node_mut(self.root.as_mut(), &node_id) {
          if let Some(PolarisWidget::Slider {
            value: slot,
            min,
            max,
            ..
          }) = node.as_widget_mut()
          {
            *slot = value.clamp(*min, *max);
          }
        }
      }
      PolarisTreeUpdate::Clear { .. } => {
        self.root = Box::new(PolarisWidget::Column {
          id: "empty".to_string(),
          gap: 0.0,
          padding: 0.0,
          children: Vec::new(),
        });
      }
    }

    self.reconcile_focus();
  }

  /// Processes a D-Pad navigation event, updating focus or widget state and returning
  /// any resulting [`PolarisUiEvent`] to publish back to `appdaemon`.
  pub fn handle_navigation(&mut self, action: PolarisNavAction) -> Option<PolarisUiEvent> {
    if action == PolarisNavAction::Back {
      return Some(PolarisUiEvent {
        app_id: self.app_id.clone(),
        node_id: self.focused_node_id.clone().unwrap_or_default(),
        kind: PolarisUiEventKind::Back,
      });
    }

    let focusable = collect_focusable_ids(self.root.as_ref());
    if focusable.is_empty() {
      self.focused_node_id = None;
      return None;
    }

    let curr_idx = self
      .focused_node_id
      .as_ref()
      .and_then(|id| focusable.iter().position(|f| f == id))
      .unwrap_or(0);
    let curr_id = focusable[curr_idx].clone();

    match action {
      PolarisNavAction::Up => {
        let next = if curr_idx == 0 {
          focusable.len() - 1
        } else {
          curr_idx - 1
        };
        self.focused_node_id = Some(focusable[next].clone());
        None
      }
      PolarisNavAction::Down => {
        let next = (curr_idx + 1) % focusable.len();
        self.focused_node_id = Some(focusable[next].clone());
        None
      }
      PolarisNavAction::Left => {
        if let Some(node) = find_node_mut(self.root.as_mut(), &curr_id) {
          if let Some(evt) = node.handle_nav(PolarisNavAction::Left, &self.app_id) {
            return Some(evt);
          }
        }
        let next = if curr_idx == 0 {
          focusable.len() - 1
        } else {
          curr_idx - 1
        };
        self.focused_node_id = Some(focusable[next].clone());
        None
      }
      PolarisNavAction::Right => {
        if let Some(node) = find_node_mut(self.root.as_mut(), &curr_id) {
          if let Some(evt) = node.handle_nav(PolarisNavAction::Right, &self.app_id) {
            return Some(evt);
          }
        }
        let next = (curr_idx + 1) % focusable.len();
        self.focused_node_id = Some(focusable[next].clone());
        None
      }
      PolarisNavAction::Primary => find_node_mut(self.root.as_mut(), &curr_id)
        .and_then(|node| node.handle_nav(PolarisNavAction::Primary, &self.app_id)),
      PolarisNavAction::Back => unreachable!(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[derive(Debug, Clone)]
  struct CustomPulseBadge {
    id: String,
    active: bool,
  }

  impl PolarisNode for CustomPulseBadge {
    fn id(&self) -> &str {
      &self.id
    }

    fn is_focusable(&self) -> bool {
      true
    }

    fn handle_nav(&mut self, action: PolarisNavAction, app_id: &str) -> Option<PolarisUiEvent> {
      if action == PolarisNavAction::Primary {
        self.active = !self.active;
        return Some(PolarisUiEvent {
          app_id: app_id.to_string(),
          node_id: self.id.clone(),
          kind: PolarisUiEventKind::Toggle(self.active),
        });
      }
      None
    }

    fn to_widget(&self) -> PolarisWidget {
      PolarisWidget::Toggle {
        id: self.id.clone(),
        label: "Custom Pulse".to_string(),
        value: self.active,
      }
    }

    fn clone_box(&self) -> Box<dyn PolarisNode> {
      Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
      self
    }
  }

  #[test]
  fn test_polaris_dpad_focus_and_events() {
    let root = PolarisWidget::Column {
      id: "root".to_string(),
      gap: 4.0,
      padding: 4.0,
      children: vec![
        PolarisWidget::Text {
          id: "title".to_string(),
          text: "Settings".to_string(),
          size: None,
          color: None,
        },
        PolarisWidget::Button {
          id: "btn_ok".to_string(),
          label: "OK".to_string(),
          enabled: true,
        },
        PolarisWidget::Toggle {
          id: "tgl_mute".to_string(),
          label: "Mute".to_string(),
          value: false,
        },
        PolarisWidget::Slider {
          id: "sld_vol".to_string(),
          label: "Volume".to_string(),
          value: 0.5,
          min: 0.0,
          max: 1.0,
          step: 0.1,
        },
      ],
    };

    let rects = root.compute_taffy_layout(128.0, 48.0);
    assert!(rects.contains_key("root"));
    assert!(rects.contains_key("btn_ok"));

    let mut surface = PolarisSurface::new("com.example.app", root);
    assert_eq!(surface.focused_node_id.as_deref(), Some("btn_ok"));

    let click = surface.handle_navigation(PolarisNavAction::Primary).unwrap();
    assert_eq!(click.node_id, "btn_ok");
    assert_eq!(click.kind, PolarisUiEventKind::Click);

    surface.handle_navigation(PolarisNavAction::Down);
    assert_eq!(surface.focused_node_id.as_deref(), Some("tgl_mute"));
    let toggle = surface.handle_navigation(PolarisNavAction::Primary).unwrap();
    assert_eq!(toggle.kind, PolarisUiEventKind::Toggle(true));

    surface.handle_navigation(PolarisNavAction::Down);
    assert_eq!(surface.focused_node_id.as_deref(), Some("sld_vol"));
    let slide = surface.handle_navigation(PolarisNavAction::Right).unwrap();
    assert!(matches!(slide.kind, PolarisUiEventKind::Value(v) if (v - 0.6).abs() < 1e-4));
  }

  #[test]
  fn test_custom_polaris_node_trait_component() {
    let custom = CustomPulseBadge {
      id: "sf_pulse".to_string(),
      active: false,
    };
    let mut surface = PolarisSurface::new("com.reboot-codes.clover.core.sensor-fusion", custom);
    assert_eq!(surface.focused_node_id.as_deref(), Some("sf_pulse"));

    let evt = surface.handle_navigation(PolarisNavAction::Primary).unwrap();
    assert_eq!(evt.node_id, "sf_pulse");
    assert_eq!(evt.kind, PolarisUiEventKind::Toggle(true));
  }

  #[test]
  fn test_polaris_row_navigation_and_disabled_skip() {
    let root = PolarisWidget::Row {
      id: "row".to_string(),
      gap: 4.0,
      padding: 2.0,
      children: vec![
        PolarisWidget::Button {
          id: "btn_a".to_string(),
          label: "A".to_string(),
          enabled: true,
        },
        PolarisWidget::Button {
          id: "btn_disabled".to_string(),
          label: "Disabled".to_string(),
          enabled: false,
        },
        PolarisWidget::Button {
          id: "btn_b".to_string(),
          label: "B".to_string(),
          enabled: true,
        },
      ],
    };

    let mut surface = PolarisSurface::new("com.example.row", root);
    assert_eq!(surface.focused_node_id.as_deref(), Some("btn_a"));

    surface.handle_navigation(PolarisNavAction::Right);
    assert_eq!(surface.focused_node_id.as_deref(), Some("btn_b"));

    let back = surface.handle_navigation(PolarisNavAction::Back).unwrap();
    assert_eq!(back.kind, PolarisUiEventKind::Back);
  }
}
