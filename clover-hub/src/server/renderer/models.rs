//! # Renderer Models
//!
//! Configuration models and serialization schemas for the Clover graphics renderer
//! and SystemUI input/focus rulesets.

use serde::{
  Deserialize,
  Serialize,
};

/// Semantic navigation and interaction actions handled by Clover SystemUI.
///
/// Both remote control surfaces (e.g. Spanner) and ModMan component rulesets
/// configured via [`RendererConfig::system_ui_rules`] emit these actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemUiAction {
  /// Move focus or cursor up in the SystemUI hierarchy.
  Up,
  /// Move focus or cursor down in the SystemUI hierarchy.
  Down,
  /// Move focus or cursor left in the SystemUI hierarchy.
  Left,
  /// Move focus or cursor right in the SystemUI hierarchy.
  Right,
  /// Trigger the primary confirm / select action.
  Primary,
  /// Trigger the secondary / context action.
  Secondary,
  /// Return to the SystemUI home screen.
  Home,
  /// Navigate back one level in SystemUI.
  Back,
  /// Toggle SystemUI focus / overlay state (ModMan-only via component rulesets).
  FocusToggle,
}

/// Wire payload for `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemUiInputEvent {
  /// The SystemUI action to dispatch.
  pub action: SystemUiAction,
  /// Whether the input is pressed (`true`) or released (`false`).
  ///
  /// Defaults to `true` when omitted so simple one-shot commands work without
  /// specifying a release event.
  #[serde(default = "default_pressed")]
  pub pressed: bool,
  /// Automatically grant SystemUI focus when this event arrives (e.g. from Spanner Remote).
  #[serde(default)]
  pub auto_focus: bool,
  /// Optional explicit focus state override (`Some(true)` / `Some(false)`).
  #[serde(default)]
  pub focus: Option<bool>,
}

fn default_pressed() -> bool {
  true
}

fn default_focus_timeout_secs() -> u64 {
  15
}

/// Comparison operator for numeric component threshold rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdOp {
  /// Strictly greater than (`>`).
  Gt,
  /// Greater than or equal to (`>=`).
  Gte,
  /// Strictly less than (`<`).
  Lt,
  /// Less than or equal to (`<=`).
  Lte,
  /// Equal to (`==`, within floating-point epsilon).
  Eq,
}

impl ThresholdOp {
  /// Evaluates `reading <op> target`.
  pub fn matches(self, reading: f64, target: f64) -> bool {
    match self {
      ThresholdOp::Gt => reading > target,
      ThresholdOp::Gte => reading >= target,
      ThresholdOp::Lt => reading < target,
      ThresholdOp::Lte => reading <= target,
      ThresholdOp::Eq => (reading - target).abs() < 1e-6,
    }
  }
}

/// Condition evaluated against an incoming component alert or sensor reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ComponentValueCondition {
  /// Matches any alert or event emitted by the component.
  Any,
  /// Matches a digital/boolean active state (`true` or `false`).
  Digital {
    /// Expected boolean state (`true` for pressed/active).
    value: bool,
  },
  /// Matches a numeric reading (`reading_raw`, `magnitude`, `peak_level_db`, or numeric alert)
  /// against a configured threshold.
  Threshold {
    /// Comparison operator.
    op: ThresholdOp,
    /// Threshold value to compare against.
    value: f64,
  },
}

/// Trigger specification for a [`SystemUiInputRule`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SystemUiRuleTrigger {
  /// Fires when a single component emits an alert matching `condition`.
  Single {
    /// Target component ID (e.g. `"sim_btn_up"` or `"front_tof_sensor"`).
    component_id: String,
    /// Condition evaluated against the component's alert payload.
    condition: ComponentValueCondition,
  },
  /// Fires when all listed components are simultaneously active (e.g. a 2-button chord).
  Chord {
    /// Component IDs that must all be active at the same time.
    component_ids: Vec<String>,
  },
}

/// Declarative rule mapping ModMan component events/thresholds/chords to [`SystemUiAction`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemUiInputRule {
  /// Trigger condition on one or more ModMan components.
  pub trigger: SystemUiRuleTrigger,
  /// Semantic SystemUI action emitted when the trigger matches.
  pub action: SystemUiAction,
}

/// Returns the default ModMan component-to-[`SystemUiAction`] ruleset used when
/// `system_ui_rules` is omitted from configuration.
pub fn default_system_ui_rules() -> Vec<SystemUiInputRule> {
  let single = |id: &str, action: SystemUiAction| SystemUiInputRule {
    trigger: SystemUiRuleTrigger::Single {
      component_id: id.to_string(),
      condition: ComponentValueCondition::Digital { value: true },
    },
    action,
  };

  vec![
    single("sim_btn_up", SystemUiAction::Up),
    single("sim_btn_down", SystemUiAction::Down),
    single("sim_btn_left", SystemUiAction::Left),
    single("sim_btn_right", SystemUiAction::Right),
    single("sim_btn_1", SystemUiAction::Primary),
    single("sim_btn_2", SystemUiAction::Secondary),
    single("sim_btn_home", SystemUiAction::Home),
    single("sim_btn_back", SystemUiAction::Back),
    SystemUiInputRule {
      trigger: SystemUiRuleTrigger::Chord {
        component_ids: vec!["sim_btn_1".to_string(), "sim_btn_2".to_string()],
      },
      action: SystemUiAction::FocusToggle,
    },
  ]
}

/// Configuration options for the Bevy-based graphical renderer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RendererConfig {
  /// Whether to mirror proxied displays on dedicated desktop windows.
  #[serde(default)]
  pub mirror_displays: bool,
  /// Inactivity timeout in seconds after which SystemUI automatically unfocuses.
  #[serde(default = "default_focus_timeout_secs")]
  pub focus_timeout_secs: u64,
  /// Ruleset evaluated by ModMan mapping component alerts/thresholds/chords
  /// to semantic [`SystemUiAction`] values.
  #[serde(default = "default_system_ui_rules")]
  pub system_ui_rules: Vec<SystemUiInputRule>,
}

impl Default for RendererConfig {
  fn default() -> Self {
    Self {
      mirror_displays: false,
      focus_timeout_secs: default_focus_timeout_secs(),
      system_ui_rules: default_system_ui_rules(),
    }
  }
}
