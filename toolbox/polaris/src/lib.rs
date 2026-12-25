//! # Polaris — Declarative SystemUI Widget & Composition Engine
//!
//! Replaces `system_ui::systems::view_management::compose` with a portable,
//! serializable widget tree ([`PolarisNode`]), OLED-friendly default theming
//! ([`PolarisTheme`]), Taffy layout solver, and D-Pad focus traversal
//! ([`PolarisSurface`]).

use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;
use taffy::prelude::*;

/// Semantic RGBA color `[r, g, b, a]` in `0..=255`.
pub type PolarisColor = [u8; 4];

/// Resolved theme tokens for rendering a [`PolarisSurface`].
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
  /// OLED-friendly high-contrast dark theme using ReCorp Mint (`#7CCF9E`).
  fn default() -> Self {
    Self {
      background: [0, 0, 0, 255],
      surface: [13, 20, 28, 255],
      primary: [124, 207, 158, 255],
      text: [255, 255, 255, 255],
      muted_text: [158, 170, 184, 255],
      focus_border: [124, 207, 158, 255],
      danger: [255, 90, 95, 255],
      spacing: 4.0,
      font_size: 11.0,
    }
  }
}

/// Visual tone for [`PolarisNode::StatusBadge`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BadgeTone {
  #[default]
  Neutral,
  Success,
  Warning,
  Danger,
}

/// Serializable declarative UI widget node for `appdaemon` apps and `SystemUiPlugin`s.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolarisNode {
  // --- Layout ---
  Column {
    id: String,
    #[serde(default)]
    gap: f32,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    children: Vec<PolarisNode>,
  },
  Row {
    id: String,
    #[serde(default)]
    gap: f32,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    children: Vec<PolarisNode>,
  },
  Stack {
    id: String,
    #[serde(default)]
    children: Vec<PolarisNode>,
  },
  Padding {
    id: String,
    #[serde(default)]
    all: f32,
    child: Box<PolarisNode>,
  },
  ScrollView {
    id: String,
    child: Box<PolarisNode>,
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

/// Computed 2D layout rectangle returned by [`PolarisNode::compute_taffy_layout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
}

impl PolarisNode {
  /// Returns this node's stable identifier.
  pub fn id(&self) -> &str {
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

  /// Returns `true` if this node participates in D-Pad focus traversal.
  pub fn is_focusable(&self) -> bool {
    match self {
      Self::Button { enabled, .. } => *enabled,
      Self::Toggle { .. } | Self::Slider { .. } | Self::ListItem { .. } => true,
      _ => false,
    }
  }

  /// Collects all focusable node IDs in depth-first visual order.
  pub fn focusable_ids(&self) -> Vec<String> {
    let mut out = Vec::new();
    self.collect_focusable(&mut out);
    out
  }

  fn collect_focusable(&self, out: &mut Vec<String>) {
    if self.is_focusable() {
      out.push(self.id().to_string());
    }
    match self {
      Self::Column { children, .. }
      | Self::Row { children, .. }
      | Self::Stack { children, .. } => {
        for c in children {
          c.collect_focusable(out);
        }
      }
      Self::Padding { child, .. } | Self::ScrollView { child, .. } => {
        child.collect_focusable(out);
      }
      _ => {}
    }
  }

  /// Finds a mutable reference to the node with `target_id`.
  pub fn find_node_mut(&mut self, target_id: &str) -> Option<&mut PolarisNode> {
    if self.id() == target_id {
      return Some(self);
    }
    match self {
      Self::Column { children, .. }
      | Self::Row { children, .. }
      | Self::Stack { children, .. } => {
        for c in children {
          if let Some(found) = c.find_node_mut(target_id) {
            return Some(found);
          }
        }
        None
      }
      Self::Padding { child, .. } | Self::ScrollView { child, .. } => {
        child.find_node_mut(target_id)
      }
      _ => None,
    }
  }

  /// Solves CSS-like flexbox layout for this widget tree inside `(width, height)` using Taffy.
  pub fn compute_taffy_layout(&self, width: f32, height: f32) -> HashMap<String, LayoutRect> {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let mut node_ids: Vec<(String, NodeId)> = Vec::new();

    fn build(
      node: &PolarisNode,
      tree: &mut TaffyTree<()>,
      out: &mut Vec<(String, NodeId)>,
    ) -> NodeId {
      let tid = match node {
        PolarisNode::Column {
          gap,
          padding,
          children,
          ..
        } => {
          let child_ids: Vec<NodeId> = children.iter().map(|c| build(c, tree, out)).collect();
          tree
            .new_with_children(
              Style {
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
              &child_ids,
            )
            .expect("taffy column")
        }
        PolarisNode::Row {
          gap,
          padding,
          children,
          ..
        } => {
          let child_ids: Vec<NodeId> = children.iter().map(|c| build(c, tree, out)).collect();
          tree
            .new_with_children(
              Style {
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
              &child_ids,
            )
            .expect("taffy row")
        }
        PolarisNode::Stack { children, .. } => {
          let child_ids: Vec<NodeId> = children.iter().map(|c| build(c, tree, out)).collect();
          tree
            .new_with_children(
              Style {
                display: Display::Flex,
                size: Size {
                  width: percent(1.0),
                  height: percent(1.0),
                },
                ..Default::default()
              },
              &child_ids,
            )
            .expect("taffy stack")
        }
        PolarisNode::Padding { all, child, .. } => {
          let cid = build(child, tree, out);
          tree
            .new_with_children(
              Style {
                padding: Rect {
                  left: length(*all),
                  right: length(*all),
                  top: length(*all),
                  bottom: length(*all),
                },
                ..Default::default()
              },
              &[cid],
            )
            .expect("taffy padding")
        }
        PolarisNode::ScrollView { child, .. } => {
          let cid = build(child, tree, out);
          tree
            .new_with_children(
              Style {
                flex_grow: 1.0,
                size: Size {
                  width: percent(1.0),
                  height: percent(1.0),
                },
                ..Default::default()
              },
              &[cid],
            )
            .expect("taffy scroll")
        }
        PolarisNode::Spacer { flex, .. } => tree
          .new_leaf(Style {
            flex_grow: *flex,
            ..Default::default()
          })
          .expect("taffy spacer"),
        _ => tree
          .new_leaf(Style {
            size: Size {
              width: percent(1.0),
              height: length(18.0),
            },
            ..Default::default()
          })
          .expect("taffy leaf"),
      };
      out.push((node.id().to_string(), tid));
      tid
    }

    let root_id = build(self, &mut tree, &mut node_ids);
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
}

/// Tree mutation published by an `appdaemon` app on
/// `com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/{app_id}/tree`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PolarisTreeUpdate {
  Replace {
    #[serde(default)]
    app_id: String,
    root: PolarisNode,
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
  pub root: PolarisNode,
  pub focused_node_id: Option<String>,
  pub theme: PolarisTheme,
}

impl PolarisSurface {
  pub fn new(app_id: impl Into<String>, root: PolarisNode) -> Self {
    let focused_node_id = root.focusable_ids().into_iter().next();
    Self {
      app_id: app_id.into(),
      root,
      focused_node_id,
      theme: PolarisTheme::default(),
    }
  }

  /// Applies a [`PolarisTreeUpdate`] and reconciles the D-Pad focus cursor.
  pub fn apply_update(&mut self, update: PolarisTreeUpdate) {
    match update {
      PolarisTreeUpdate::Replace { root, .. } => {
        self.root = root;
      }
      PolarisTreeUpdate::PatchText { node_id, text, .. } => {
        if let Some(PolarisNode::Text { text: slot, .. }) = self.root.find_node_mut(&node_id) {
          *slot = text;
        }
      }
      PolarisTreeUpdate::PatchToggle { node_id, value, .. } => {
        if let Some(PolarisNode::Toggle { value: slot, .. }) = self.root.find_node_mut(&node_id) {
          *slot = value;
        }
      }
      PolarisTreeUpdate::PatchSlider { node_id, value, .. } => {
        if let Some(PolarisNode::Slider {
          value: slot,
          min,
          max,
          ..
        }) = self.root.find_node_mut(&node_id)
        {
          *slot = value.clamp(*min, *max);
        }
      }
      PolarisTreeUpdate::Clear { .. } => {
        self.root = PolarisNode::Column {
          id: "empty".to_string(),
          gap: 0.0,
          padding: 0.0,
          children: Vec::new(),
        };
      }
    }

    let focusable = self.root.focusable_ids();
    if let Some(curr) = &self.focused_node_id {
      if !focusable.contains(curr) {
        self.focused_node_id = focusable.into_iter().next();
      }
    } else {
      self.focused_node_id = focusable.into_iter().next();
    }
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

    let focusable = self.root.focusable_ids();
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
        if let Some(PolarisNode::Slider {
          value, min, step, ..
        }) = self.root.find_node_mut(&curr_id)
        {
          *value = (*value - *step).max(*min);
          return Some(PolarisUiEvent {
            app_id: self.app_id.clone(),
            node_id: curr_id,
            kind: PolarisUiEventKind::Value(*value),
          });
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
        if let Some(PolarisNode::Slider {
          value, max, step, ..
        }) = self.root.find_node_mut(&curr_id)
        {
          *value = (*value + *step).min(*max);
          return Some(PolarisUiEvent {
            app_id: self.app_id.clone(),
            node_id: curr_id,
            kind: PolarisUiEventKind::Value(*value),
          });
        }
        let next = (curr_idx + 1) % focusable.len();
        self.focused_node_id = Some(focusable[next].clone());
        None
      }
      PolarisNavAction::Primary => match self.root.find_node_mut(&curr_id)? {
        PolarisNode::Button { .. } | PolarisNode::ListItem { .. } => Some(PolarisUiEvent {
          app_id: self.app_id.clone(),
          node_id: curr_id,
          kind: PolarisUiEventKind::Click,
        }),
        PolarisNode::Toggle { value, .. } => {
          *value = !*value;
          Some(PolarisUiEvent {
            app_id: self.app_id.clone(),
            node_id: curr_id,
            kind: PolarisUiEventKind::Toggle(*value),
          })
        }
        PolarisNode::Slider { value, .. } => Some(PolarisUiEvent {
          app_id: self.app_id.clone(),
          node_id: curr_id,
          kind: PolarisUiEventKind::Value(*value),
        }),
        _ => None,
      },
      PolarisNavAction::Back => unreachable!(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_polaris_dpad_focus_and_events() {
    let root = PolarisNode::Column {
      id: "root".to_string(),
      gap: 4.0,
      padding: 4.0,
      children: vec![
        PolarisNode::Text {
          id: "title".to_string(),
          text: "Settings".to_string(),
          size: None,
          color: None,
        },
        PolarisNode::Button {
          id: "btn_ok".to_string(),
          label: "OK".to_string(),
          enabled: true,
        },
        PolarisNode::Toggle {
          id: "tgl_mute".to_string(),
          label: "Mute".to_string(),
          value: false,
        },
        PolarisNode::Slider {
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
}
