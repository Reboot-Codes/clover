//! # SensorFusion
//!
//! Automatically turns ModMan sensor telemetry into `FusionState` emotion/expression
//! weights and ModMan gesture triggers, while rendering default external eye visuals
//! (`CanvasView`) and an internal `Polaris` status/tuning page.
//!
//! `SensorFusion` is the default primary activity for external and internal displays
//! and the reference `SystemPlugin` compiled into `clover-hub`.
//!
//! ## Zenoh Endpoints
//!
//! ### Subscribers
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/components/by-id/*/alerts`:
//!   Ingests ModMan sensor alerts (`DigitalContact`, `ThresholdCrossed`, `SpatialTrigger`,
//!   `AcousticPeak`, or lightweight emulator `Digital`/`Analog` alerts).
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/sensor_fusion/state`:
//!   Emits serialized [`FusionStateSnapshot`] updates whenever emotion or tuning changes.
//!
//! ### Queries
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/gestures/update`:
//!   Dispatches `Begin` gesture commands to ModMan when sensor fusion triggers an expression.

pub mod domain;
pub mod persistence;

use std::sync::{
  Arc,
  Mutex,
};

use bevy::prelude::*;
use bevy::render::view::RenderLayers;
use polaris::{
  BadgeTone,
  PolarisUiEvent,
  PolarisUiEventKind,
  PolarisWidget,
};
use serde::{
  Deserialize,
  Serialize,
};

/// Canonical RFQDN identifier for the built-in SensorFusion system plugin.
pub const SENSOR_FUSION_PLUGIN_ID: &str = "com.reboot-codes.clover.core.sensor-fusion";

/// High-level emotional/expression state derived from fused sensor inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FusionEmotion {
  #[default]
  Neutral,
  Happy,
  Curious,
  Alert,
  Sleepy,
}

impl FusionEmotion {
  /// Returns a concise human-readable label for status badges and logs.
  pub fn label(self) -> &'static str {
    match self {
      Self::Neutral => "NEUTRAL",
      Self::Happy => "HAPPY",
      Self::Curious => "CURIOUS",
      Self::Alert => "ALERT",
      Self::Sleepy => "SLEEPY",
    }
  }

  /// Returns the default ModMan gesture name associated with this emotion.
  pub fn default_gesture(self) -> &'static str {
    match self {
      Self::Neutral => "idle_neutral",
      Self::Happy => "happy_eyes",
      Self::Curious => "curious_tilt",
      Self::Alert => "alert_perk",
      Self::Sleepy => "sleepy_blink",
    }
  }
}

/// Live SensorFusion ECS state shared across telemetry processing, external `CanvasView`
/// eye rendering, and internal `Polaris` status/tuning UI.
#[derive(Resource, Debug, Clone, Serialize, Deserialize)]
pub struct FusionState {
  pub emotion: FusionEmotion,
  pub arousal: f32,
  pub valence: f32,
  pub sensitivity: f32,
  pub auto_gestures_enabled: bool,
  pub last_sensor_id: Option<String>,
  pub last_gesture_triggered: Option<String>,
  pub event_count: u64,
  pub blink_timer_secs: f32,
  pub blinking: bool,
  #[serde(default = "default_domains")]
  pub domains: Vec<domain::FusionDomain>,
  #[serde(skip)]
  pub active_domain_targets: std::collections::HashMap<String, Vec<String>>,
  #[serde(skip)]
  pub imu_filters: std::collections::HashMap<String, ImuOrientationFilter>,
  #[serde(skip)]
  pub last_dispatched_intensities: std::collections::HashMap<String, f32>,
  #[serde(skip)]
  pub config_path: Option<std::path::PathBuf>,
}

/// Complementary filter fusing separate `Accel3Axis` and `Gyro3Axis` alerts into `[pitch_deg, roll_deg]`.
#[derive(Debug, Clone)]
pub struct ImuOrientationFilter {
  pub pitch_deg: f32,
  pub roll_deg: f32,
  pub alpha: f32,
  pub initialized: bool,
}

impl Default for ImuOrientationFilter {
  fn default() -> Self {
    Self {
      pitch_deg: 0.0,
      roll_deg: 0.0,
      alpha: 0.98,
      initialized: false,
    }
  }
}

impl ImuOrientationFilter {
  /// Updates orientation using an accelerometer sample in g (`[x_g, y_g, z_g]`).
  pub fn update_accel(&mut self, x_g: f32, y_g: f32, z_g: f32) {
    let denom = (y_g * y_g + z_g * z_g).sqrt().max(1e-4);
    let accel_pitch = (-x_g).atan2(denom).to_degrees();
    let accel_roll = y_g.atan2(z_g).to_degrees();
    if !self.initialized {
      self.pitch_deg = accel_pitch;
      self.roll_deg = accel_roll;
      self.initialized = true;
    } else {
      self.pitch_deg = self.alpha * self.pitch_deg + (1.0 - self.alpha) * accel_pitch;
      self.roll_deg = self.alpha * self.roll_deg + (1.0 - self.alpha) * accel_roll;
    }
  }

  /// Integrates gyroscope angular rates (`[x_dps, y_dps, z_dps]`) over `dt_secs`.
  pub fn update_gyro(&mut self, x_dps: f32, y_dps: f32, _z_dps: f32, dt_secs: f32) {
    let dt = dt_secs.clamp(0.0, 0.2);
    self.roll_deg = (self.roll_deg + x_dps * dt).clamp(-180.0, 180.0);
    self.pitch_deg = (self.pitch_deg + y_dps * dt).clamp(-180.0, 180.0);
    self.initialized = true;
  }

  /// Returns `[pitch_norm, roll_norm]` normalized to `[-1.0, 1.0]` over `±90°`.
  pub fn normalized_pose(&self) -> Vec<f32> {
    vec![
      (self.pitch_deg / 90.0).clamp(-1.0, 1.0),
      (self.roll_deg / 90.0).clamp(-1.0, 1.0),
    ]
  }
}

fn default_domains() -> Vec<domain::FusionDomain> {
  vec![domain::FusionDomain::default()]
}

impl Default for FusionState {
  fn default() -> Self {
    Self {
      emotion: FusionEmotion::Neutral,
      arousal: 0.25,
      valence: 0.5,
      sensitivity: 1.0,
      auto_gestures_enabled: true,
      last_sensor_id: None,
      last_gesture_triggered: None,
      event_count: 0,
      blink_timer_secs: 0.0,
      blinking: false,
      domains: default_domains(),
      active_domain_targets: std::collections::HashMap::new(),
      imu_filters: std::collections::HashMap::new(),
      last_dispatched_intensities: std::collections::HashMap::new(),
      config_path: None,
    }
  }
}

/// Summary of a [`domain::FusionDomain`] included in [`FusionStateSnapshot`] and IPC responses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FusionDomainSummary {
  pub id: String,
  pub name: String,
  pub enabled: bool,
  pub primary_state: String,
  pub confidence: f32,
}

/// Serializable snapshot published over `.../sensor_fusion/state`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FusionStateSnapshot {
  pub emotion: FusionEmotion,
  pub arousal: f32,
  pub valence: f32,
  pub sensitivity: f32,
  pub auto_gestures_enabled: bool,
  pub last_sensor_id: Option<String>,
  pub last_gesture_triggered: Option<String>,
  pub event_count: u64,
  #[serde(default)]
  pub domains: Vec<FusionDomainSummary>,
}

impl From<&FusionState> for FusionStateSnapshot {
  fn from(s: &FusionState) -> Self {
    Self {
      emotion: s.emotion,
      arousal: s.arousal,
      valence: s.valence,
      sensitivity: s.sensitivity,
      auto_gestures_enabled: s.auto_gestures_enabled,
      last_sensor_id: s.last_sensor_id.clone(),
      last_gesture_triggered: s.last_gesture_triggered.clone(),
      event_count: s.event_count,
      domains: s
        .domains
        .iter()
        .map(|d| FusionDomainSummary {
          id: d.id.clone(),
          name: d.name.clone(),
          enabled: d.enabled,
          primary_state: d.primary_state.clone(),
          confidence: d.confidence,
        })
        .collect(),
    }
  }
}

/// Normalized sensor sample parsed from a ModMan component alert payload.
#[derive(Debug, Clone, PartialEq)]
pub struct SensorTelemetrySample {
  pub component_id: String,
  pub kind: String,
  pub digital: Option<bool>,
  pub numeric: Option<f64>,
  pub vector: Option<Vec<f32>>,
}

/// Gesture playback command generated by SensorFusion for ModMan.
#[derive(Debug, Clone, PartialEq)]
pub struct FusionGestureTrigger {
  pub gesture_name: String,
  pub speed: f32,
  pub intensity: f32,
  pub background: bool,
  pub stop: bool,
}

impl FusionGestureTrigger {
  /// Serializes this trigger into the JSON payload expected by `.../modman/gestures/update`.
  pub fn to_modman_json(&self) -> serde_json::Value {
    serde_json::json!({
      "name": self.gesture_name,
      "command": if self.stop {
        serde_json::json!("End")
      } else {
        serde_json::json!({
          "Begin": {
            "speed": self.speed,
            "intensity": self.intensity,
            "background": self.background,
          }
        })
      },
      "auto_switch": null,
      "is_from_system": false
    })
  }
}

/// Optional Zenoh bridge configuration inserted by `clover-hub` when running inside SystemUI.
#[derive(Resource, Clone)]
pub struct SensorFusionZenohBridge {
  pub instance_id: String,
  pub session: Arc<zenoh::Session>,
  pub tokio_handle: tokio::runtime::Handle,
}

/// Marker component placed on `internal: false` display cameras so SensorFusion renders
/// its procedural `CanvasView` eye/expression output onto external displays.
#[derive(Component, Debug, Clone)]
pub struct SensorFusionExternalCamera {
  pub display_id: String,
  pub layer: usize,
  pub width: u16,
  pub height: u16,
}

#[derive(Component)]
struct SensorFusionCanvasInitialized;

#[derive(Component)]
struct SensorFusionEyePupil {
  base_offset_x: f32,
  max_travel: f32,
}

#[derive(Component)]
struct SensorFusionEyeSclera;

#[derive(Resource)]
struct TelemetryChannel {
  rx: Mutex<tokio::sync::mpsc::Receiver<SensorTelemetrySample>>,
  tx: tokio::sync::mpsc::Sender<SensorTelemetrySample>,
  started: bool,
}

impl Default for TelemetryChannel {
  fn default() -> Self {
    let (tx, rx) = tokio::sync::mpsc::channel(128);
    Self {
      rx: Mutex::new(rx),
      tx,
      started: false,
    }
  }
}

/// Extracts `{component_id}` from `.../modman/components/by-id/{component_id}/alerts`.
pub fn component_id_from_alert_key(key_expr: &str) -> Option<&str> {
  let parts: Vec<&str> = key_expr.split('/').collect();
  let len = parts.len();
  if len >= 3 && parts[len - 1] == "alerts" && parts[len - 3] == "by-id" {
    Some(parts[len - 2])
  } else {
    None
  }
}

/// Parses either a `carbon_fiber` `AlertMessage` JSON or a lightweight emulator alert JSON
/// into a normalized [`SensorTelemetrySample`].
pub fn parse_modman_alert(
  component_id: &str,
  val: &serde_json::Value,
) -> Option<SensorTelemetrySample> {
  if let Some(payload) = val.get("payload") {
    if let Some(dc) = payload.get("DigitalContact") {
      let active = dc.get("active").and_then(|v| v.as_bool())?;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "DigitalContact".to_string(),
        digital: Some(active),
        numeric: Some(if active { 1.0 } else { 0.0 }),
        vector: None,
      });
    }
    if let Some(tc) = payload.get("ThresholdCrossed") {
      let reading = tc.get("reading_raw").and_then(|v| v.as_f64())?;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "ThresholdCrossed".to_string(),
        digital: None,
        numeric: Some(reading),
        vector: None,
      });
    }
    if let Some(st) = payload.get("SpatialTrigger") {
      let mag = st.get("magnitude").and_then(|v| v.as_f64())?;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "SpatialTrigger".to_string(),
        digital: None,
        numeric: Some(mag),
        vector: None,
      });
    }
    if let Some(ap) = payload.get("AcousticPeak") {
      let db = ap.get("peak_level_db").and_then(|v| v.as_f64())?;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "AcousticPeak".to_string(),
        digital: None,
        numeric: Some(db),
        vector: None,
      });
    }
    if let Some(acc) = payload.get("Accel3Axis") {
      let x = acc.get("x_mg").and_then(|v| v.as_f64())? as f32 / 1000.0;
      let y = acc.get("y_mg").and_then(|v| v.as_f64())? as f32 / 1000.0;
      let z = acc.get("z_mg").and_then(|v| v.as_f64())? as f32 / 1000.0;
      let mag = ((x * x + y * y + z * z).sqrt()) as f64;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "Accel3Axis".to_string(),
        digital: None,
        numeric: Some(mag),
        vector: Some(vec![x, y, z]),
      });
    }
    if let Some(gyr) = payload.get("Gyro3Axis") {
      let x = gyr.get("x_tdps").and_then(|v| v.as_f64())? as f32 / 10.0;
      let y = gyr.get("y_tdps").and_then(|v| v.as_f64())? as f32 / 10.0;
      let z = gyr.get("z_tdps").and_then(|v| v.as_f64())? as f32 / 10.0;
      let mag = ((x * x + y * y + z * z).sqrt()) as f64;
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "Gyro3Axis".to_string(),
        digital: None,
        numeric: Some(mag),
        vector: Some(vec![x, y, z]),
      });
    }
  }

  if let Some(alert) = val.get("alert") {
    if let Some(b) = alert.get("Digital").and_then(|v| v.as_bool()) {
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "Digital".to_string(),
        digital: Some(b),
        numeric: Some(if b { 1.0 } else { 0.0 }),
        vector: None,
      });
    }
    if let Some(n) = alert.get("Analog").and_then(|v| v.as_f64()) {
      return Some(SensorTelemetrySample {
        component_id: component_id.to_string(),
        kind: "Analog".to_string(),
        digital: None,
        numeric: Some(n),
        vector: None,
      });
    }
  }

  None
}

/// Derives the IMU group key from a component ID (stripping trailing `_accel`/`_gyro` suffixes).
pub fn imu_group_for_component(component_id: &str) -> String {
  for suffix in ["_accel", "-accel", ".accel", "_gyro", "-gyro", ".gyro"] {
    if let Some(prefix) = component_id.strip_suffix(suffix) {
      return prefix.to_string();
    }
  }
  "default_imu".to_string()
}

/// Evaluates one [`SensorTelemetrySample`] across all enabled [`domain::FusionDomain`]s,
/// updating any paired IMU complementary filter and emitting hysteresis-filtered
/// [`FusionGestureTrigger`]s. Falls back to [`evaluate_fusion_step`] if no domain has centroids.
pub fn evaluate_domains_step(
  state: &mut FusionState,
  sample: &SensorTelemetrySample,
  dt_secs: f32,
) -> Vec<FusionGestureTrigger> {
  state.event_count = state.event_count.saturating_add(1);
  state.last_sensor_id = Some(sample.component_id.clone());

  let feature_vec: Vec<f32> = match (&sample.kind[..], &sample.vector) {
    ("Accel3Axis", Some(v)) if v.len() >= 3 => {
      let group = imu_group_for_component(&sample.component_id);
      let filter = state.imu_filters.entry(group).or_default();
      filter.update_accel(v[0], v[1], v[2]);
      filter.normalized_pose()
    }
    ("Gyro3Axis", Some(v)) if v.len() >= 3 => {
      let group = imu_group_for_component(&sample.component_id);
      let filter = state.imu_filters.entry(group).or_default();
      filter.update_gyro(v[0], v[1], v[2], dt_secs);
      filter.normalized_pose()
    }
    (_, Some(v)) => v.clone(),
    (_, None) => vec![sample.numeric.unwrap_or(0.0) as f32],
  };

  let has_any_centroids = state.domains.iter().any(|d| d.enabled && !d.centroids.is_empty());
  if !has_any_centroids {
    return evaluate_fusion_step(state, sample).into_iter().collect();
  }

  if !state.auto_gestures_enabled {
    return Vec::new();
  }

  let mut triggers = Vec::new();
  for dom in &mut state.domains {
    if !dom.enabled || dom.centroids.is_empty() {
      continue;
    }
    dom
      .latest_features
      .insert(sample.component_id.clone(), feature_vec.clone());
    let outputs: Vec<domain::FusionOutputVectorItem> = dom.compile_vector().to_vec();
    let mut active_ids = Vec::with_capacity(outputs.len());
    for out in outputs {
      active_ids.push(out.target_id.clone());
      let prev = state
        .last_dispatched_intensities
        .get(&out.target_id)
        .copied()
        .unwrap_or(-1.0);
      if (out.intensity - prev).abs() >= 0.05 {
        state
          .last_dispatched_intensities
          .insert(out.target_id.clone(), out.intensity);
        let binding = dom.bindings.iter().find(|b| b.target_id == out.target_id);
        let speed = binding.map_or(1.0, |b| b.base_speed);
        let background = binding.is_some_and(|b| b.background);
        state.last_gesture_triggered = Some(out.target_id.clone());
        triggers.push(FusionGestureTrigger {
          gesture_name: out.target_id,
          speed,
          intensity: out.intensity,
          background,
          stop: false,
        });
      }
    }
    state.active_domain_targets.insert(dom.id.clone(), active_ids);
  }

  triggers
}

/// Evaluates one [`SensorTelemetrySample`] against [`FusionState`], updating emotion weights
/// and returning a [`FusionGestureTrigger`] when an expression transition occurs.
pub fn evaluate_fusion_step(
  state: &mut FusionState,
  sample: &SensorTelemetrySample,
) -> Option<FusionGestureTrigger> {
  state.event_count = state.event_count.saturating_add(1);
  state.last_sensor_id = Some(sample.component_id.clone());

  let prev_emotion = state.emotion;
  let id_lower = sample.component_id.to_ascii_lowercase();
  let sens = state.sensitivity.clamp(0.1, 2.0) as f64;

  let next_emotion = match sample.kind.as_str() {
    "DigitalContact" | "Digital" => {
      if sample.digital == Some(true) {
        if id_lower.contains("pat") || id_lower.contains("touch") || id_lower.contains("head") {
          state.valence = (state.valence + 0.25).min(1.0);
          state.arousal = (state.arousal + 0.15).min(1.0);
          FusionEmotion::Happy
        } else {
          state.arousal = (state.arousal + 0.2).min(1.0);
          FusionEmotion::Curious
        }
      } else {
        FusionEmotion::Neutral
      }
    }
    "AcousticPeak" => {
      let db = sample.numeric.unwrap_or(0.0) * sens;
      if db >= 75.0 {
        state.arousal = 0.9;
        FusionEmotion::Alert
      } else if db >= 50.0 {
        state.arousal = 0.6;
        FusionEmotion::Curious
      } else {
        FusionEmotion::Neutral
      }
    }
    "SpatialTrigger" => {
      let mag = sample.numeric.unwrap_or(0.0) * sens;
      if mag >= 1.5 {
        state.arousal = 0.8;
        FusionEmotion::Alert
      } else if mag >= 0.4 {
        state.arousal = 0.55;
        FusionEmotion::Curious
      } else {
        FusionEmotion::Neutral
      }
    }
    "ThresholdCrossed" | "Analog" => {
      let val = sample.numeric.unwrap_or(0.0) * sens;
      if val >= 0.75 {
        state.valence = 0.85;
        FusionEmotion::Happy
      } else if val >= 0.35 {
        FusionEmotion::Curious
      } else {
        FusionEmotion::Neutral
      }
    }
    _ => prev_emotion,
  };

  state.emotion = next_emotion;
  if !state.auto_gestures_enabled || next_emotion == prev_emotion {
    return None;
  }

  let gesture_name = next_emotion.default_gesture().to_string();
  state.last_gesture_triggered = Some(gesture_name.clone());
  Some(FusionGestureTrigger {
    gesture_name,
    speed: 1.0,
    intensity: state.arousal.clamp(0.3, 1.0),
    background: false,
    stop: false,
  })
}

/// Builds the declarative `Polaris` status & tuning UI tree for internal displays.
pub fn build_sensor_fusion_polaris_tree(state: &FusionState) -> PolarisWidget {
  let tone = match state.emotion {
    FusionEmotion::Happy => BadgeTone::Success,
    FusionEmotion::Alert => BadgeTone::Danger,
    _ => BadgeTone::Neutral,
  };
  let sensor_label = state
    .last_sensor_id
    .as_deref()
    .unwrap_or("none");
  let gesture_label = state
    .last_gesture_triggered
    .as_deref()
    .unwrap_or("none");

  let mut children = vec![
    PolarisWidget::Row {
      id: "sf_header".to_string(),
      gap: 6.0,
      padding: 0.0,
      children: vec![
        PolarisWidget::Text {
          id: "sf_title".to_string(),
          text: "SensorFusion".to_string(),
          size: None,
          color: None,
        },
        PolarisWidget::StatusBadge {
          id: "sf_emotion_badge".to_string(),
          label: state.emotion.label().to_string(),
          tone,
        },
      ],
    },
    PolarisWidget::Text {
      id: "sf_telemetry".to_string(),
      text: format!("Events: {} | Last: {sensor_label}", state.event_count),
      size: None,
      color: None,
    },
    PolarisWidget::Text {
      id: "sf_gesture".to_string(),
      text: format!("Gesture: {gesture_label}"),
      size: None,
      color: None,
    },
    PolarisWidget::Toggle {
      id: "sf_auto_gestures".to_string(),
      label: "Auto Gestures".to_string(),
      value: state.auto_gestures_enabled,
    },
  ];

  for dom in &state.domains {
    children.push(PolarisWidget::Toggle {
      id: format!("sf_domain_{}", dom.id),
      label: format!("Domain: {}", dom.name),
      value: dom.enabled,
    });
  }

  children.push(PolarisWidget::Slider {
    id: "sf_sensitivity".to_string(),
    label: "Sensitivity".to_string(),
    value: state.sensitivity,
    min: 0.1,
    max: 2.0,
    step: 0.1,
  });
  children.push(PolarisWidget::Row {
    id: "sf_actions".to_string(),
    gap: 6.0,
    padding: 0.0,
    children: vec![
      PolarisWidget::Button {
        id: "sf_test_happy".to_string(),
        label: "Happy".to_string(),
        enabled: true,
      },
      PolarisWidget::Button {
        id: "sf_test_neutral".to_string(),
        label: "Neutral".to_string(),
        enabled: true,
      },
    ],
  });

  PolarisWidget::Column {
    id: "sf_root".to_string(),
    gap: 4.0,
    padding: 6.0,
    children,
  }
}

/// Applies an interactive `PolarisUiEvent` from the internal display to [`FusionState`].
pub fn apply_polaris_action(
  state: &mut FusionState,
  event: &PolarisUiEvent,
) -> Option<FusionGestureTrigger> {
  if let (Some(domain_id), PolarisUiEventKind::Toggle(v)) =
    (event.node_id.strip_prefix("sf_domain_"), &event.kind)
  {
    let triggers = set_domain_enabled(state, domain_id, *v);
    return triggers.into_iter().next();
  }

  match (&event.node_id[..], &event.kind) {
    ("sf_auto_gestures", PolarisUiEventKind::Toggle(v)) => {
      state.auto_gestures_enabled = *v;
      None
    }
    ("sf_sensitivity", PolarisUiEventKind::Value(v)) => {
      state.sensitivity = v.clamp(0.1, 2.0);
      None
    }
    ("sf_test_happy", PolarisUiEventKind::Click) => {
      state.emotion = FusionEmotion::Happy;
      state.valence = 1.0;
      state.arousal = 0.7;
      let g = FusionEmotion::Happy.default_gesture().to_string();
      state.last_gesture_triggered = Some(g.clone());
      Some(FusionGestureTrigger {
        gesture_name: g,
        speed: 1.0,
        intensity: 0.85,
        background: false,
        stop: false,
      })
    }
    ("sf_test_neutral", PolarisUiEventKind::Click) => {
      state.emotion = FusionEmotion::Neutral;
      state.valence = 0.5;
      state.arousal = 0.25;
      let g = FusionEmotion::Neutral.default_gesture().to_string();
      state.last_gesture_triggered = Some(g.clone());
      Some(FusionGestureTrigger {
        gesture_name: g,
        speed: 1.0,
        intensity: 0.5,
        background: false,
        stop: false,
      })
    }
    _ => None,
  }
}

/// Toggles a [`domain::FusionDomain`]'s `enabled` state by ID.
///
/// When disabled (`enabled = false`), clears `active_outputs`, stops/releases all
/// active gesture targets driven by that domain (`stop = true`), and persists the
/// updated domain list if `state.config_path` is set.
pub fn set_domain_enabled(
  state: &mut FusionState,
  domain_id: &str,
  enabled: bool,
) -> Vec<FusionGestureTrigger> {
  let mut release_triggers = Vec::new();
  let Some(domain) = state.domains.iter_mut().find(|d| d.id == domain_id) else {
    return release_triggers;
  };
  domain.enabled = enabled;
  if !enabled {
    domain.active_outputs.clear();
    domain.confidence = 0.0;
    domain.primary_state = "DISABLED".to_string();

    let mut targets_to_stop = state
      .active_domain_targets
      .remove(domain_id)
      .unwrap_or_default();
    for b in &domain.bindings {
      if !targets_to_stop.contains(&b.target_id) {
        targets_to_stop.push(b.target_id.clone());
      }
    }
    for target_id in targets_to_stop {
      release_triggers.push(FusionGestureTrigger {
        gesture_name: target_id,
        speed: 1.0,
        intensity: 0.0,
        background: false,
        stop: true,
      });
    }
  }

  if let Some(ref cfg_path) = state.config_path {
    let persisted = persistence::FusionPersistedConfig {
      domains: state.domains.clone(),
      sensitivity: state.sensitivity,
      auto_gestures_enabled: state.auto_gestures_enabled,
    };
    let _ = persistence::save_persisted_config(cfg_path, &persisted);
  }

  release_triggers
}

/// Dispatches a batch of [`FusionGestureTrigger`]s and [`FusionStateSnapshot`] over Zenoh.
pub fn dispatch_gesture_triggers(
  bridge: &SensorFusionZenohBridge,
  state: &FusionState,
  triggers: Vec<FusionGestureTrigger>,
) {
  let session = bridge.session.clone();
  let instance_id = bridge.instance_id.clone();
  let snapshot = FusionStateSnapshot::from(state);
  bridge.tokio_handle.spawn(async move {
    let state_topic = format!("com/reboot-codes/clover/hub/{instance_id}/sensor_fusion/state");
    if let Ok(payload) = serde_json::to_string(&snapshot) {
      let _ = session.put(&state_topic, payload).await;
    }
    let update_topic =
      format!("com/reboot-codes/clover/hub/{instance_id}/modman/gestures/update");
    for trig in triggers {
      let body = trig.to_modman_json().to_string();
      let _ = session.get(&update_topic).payload(body).await;
    }
  });
}

/// Dispatches a [`FusionGestureTrigger`] and [`FusionStateSnapshot`] over Zenoh.
pub fn dispatch_fusion_outputs(
  bridge: &SensorFusionZenohBridge,
  state: &FusionState,
  trigger: Option<FusionGestureTrigger>,
) {
  dispatch_gesture_triggers(bridge, state, trigger.into_iter().collect());
}

enum DomainControlRequest {
  List(zenoh::query::Query),
  SetEnabled {
    domain_id: String,
    enabled: bool,
    query: zenoh::query::Query,
  },
}

#[derive(Resource)]
struct DomainControlChannel {
  tx: tokio::sync::mpsc::Sender<DomainControlRequest>,
  rx: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<DomainControlRequest>>,
  started: bool,
}

impl Default for DomainControlChannel {
  fn default() -> Self {
    let (tx, rx) = tokio::sync::mpsc::channel(32);
    Self {
      tx,
      rx: tokio::sync::Mutex::new(rx),
      started: false,
    }
  }
}

fn start_telemetry_subscriber(
  bridge: Option<Res<SensorFusionZenohBridge>>,
  mut channel: ResMut<TelemetryChannel>,
  mut domain_channel: ResMut<DomainControlChannel>,
) {
  let Some(bridge) = bridge else {
    return;
  };
  if !channel.started {
    channel.started = true;
    let tx = channel.tx.clone();
    let session = bridge.session.clone();
    let alerts_topic = format!(
      "com/reboot-codes/clover/hub/{}/modman/components/by-id/*/alerts",
      bridge.instance_id
    );
    bridge.tokio_handle.spawn(async move {
      let Ok(sub) = session.declare_subscriber(&alerts_topic).await else {
        return;
      };
      while let Ok(sample) = sub.recv_async().await {
        let key_str = sample.key_expr().as_str();
        let Some(comp_id) = component_id_from_alert_key(key_str) else {
          continue;
        };
        if let Ok(text) = sample.payload().try_to_string() {
          if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(parsed) = parse_modman_alert(comp_id, &json) {
              if tx.send(parsed).await.is_err() {
                break;
              }
            }
          }
        }
      }
    });
  }

  if !domain_channel.started {
    domain_channel.started = true;
    let dtx = domain_channel.tx.clone();
    let session = bridge.session.clone();
    let domains_key = format!(
      "com/reboot-codes/clover/hub/{}/sensor_fusion/domains/**",
      bridge.instance_id
    );
    bridge.tokio_handle.spawn(async move {
      let Ok(qable) = session.declare_queryable(&domains_key).await else {
        return;
      };
      while let Ok(query) = qable.recv_async().await {
        let key_str = query.key_expr().as_str().to_string();
        if key_str.ends_with("/list") {
          let _ = dtx.send(DomainControlRequest::List(query)).await;
        } else if key_str.ends_with("/toggle") {
          if let Some(payload) = query.payload() {
            if let Ok(text) = payload.try_to_string() {
              if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let (Some(domain_id), Some(enabled)) = (
                  v.get("domain_id").and_then(|s| s.as_str()),
                  v.get("enabled").and_then(|b| b.as_bool()),
                ) {
                  let _ = dtx
                    .send(DomainControlRequest::SetEnabled {
                      domain_id: domain_id.to_string(),
                      enabled,
                      query,
                    })
                    .await;
                }
              }
            }
          }
        }
      }
    });
  }
}

fn process_sensor_fusion_telemetry(
  time: Res<Time>,
  channel: Res<TelemetryChannel>,
  domain_channel: Res<DomainControlChannel>,
  mut state: ResMut<FusionState>,
  bridge: Option<Res<SensorFusionZenohBridge>>,
) {
  if let Ok(mut drx) = domain_channel.rx.try_lock() {
    while let Ok(req) = drx.try_recv() {
      match req {
        DomainControlRequest::List(query) => {
          let snap = FusionStateSnapshot::from(&*state);
          if let (Ok(body), Some(b)) = (serde_json::to_string(&snap.domains), &bridge) {
            let key = query.key_expr().clone();
            b.tokio_handle.spawn(async move {
              let _ = query.reply(key, body).await;
            });
          }
        }
        DomainControlRequest::SetEnabled {
          domain_id,
          enabled,
          query,
        } => {
          let triggers = set_domain_enabled(&mut state, &domain_id, enabled);
          let snap = FusionStateSnapshot::from(&*state);
          if let Some(ref b) = bridge {
            dispatch_gesture_triggers(b, &state, triggers);
            if let Ok(body) = serde_json::to_string(&snap.domains) {
              let key = query.key_expr().clone();
              b.tokio_handle.spawn(async move {
                let _ = query.reply(key, body).await;
              });
            }
          }
        }
      }
    }
  }

  let Ok(mut rx) = channel.rx.try_lock() else {
    return;
  };
  let dt_secs = time.delta_secs();
  let mut pending_triggers: Vec<FusionGestureTrigger> = Vec::new();
  let mut changed = false;
  while let Ok(sample) = rx.try_recv() {
    changed = true;
    pending_triggers.extend(evaluate_domains_step(&mut state, &sample, dt_secs));
  }
  if changed {
    if let Some(ref b) = bridge {
      dispatch_gesture_triggers(b, &state, pending_triggers);
    }
  }
}

fn setup_external_eye_canvas(
  mut commands: Commands,
  cameras: Query<(Entity, &SensorFusionExternalCamera), Without<SensorFusionCanvasInitialized>>,
) {
  for (cam_entity, ext) in &cameras {
    commands
      .entity(cam_entity)
      .insert(SensorFusionCanvasInitialized);

    let layer = RenderLayers::layer(ext.layer);
    // Camera3d sits at z=10.0 with default 45 deg FOV (~8.28 world units visible height).
    let eye_w = 3.2_f32;
    let eye_h = 4.2_f32;
    let pupil_sz = 1.4_f32;
    let max_travel = 0.8_f32;

    commands.spawn((
      Sprite {
        color: Color::srgb(0.49, 0.81, 0.62),
        custom_size: Some(Vec2::new(eye_w, eye_h)),
        ..default()
      },
      Transform::from_xyz(0.0, 0.0, 1.0),
      layer.clone(),
      SensorFusionEyeSclera,
    ));

    commands.spawn((
      Sprite {
        color: Color::srgb(0.04, 0.07, 0.1),
        custom_size: Some(Vec2::new(pupil_sz, pupil_sz)),
        ..default()
      },
      Transform::from_xyz(0.0, 0.0, 2.0),
      layer,
      SensorFusionEyePupil {
        base_offset_x: 0.0,
        max_travel,
      },
    ));
  }
}

fn animate_external_eye_canvas(
  time: Res<Time>,
  mut state: ResMut<FusionState>,
  mut scleras: Query<(&mut Sprite, &mut Transform), (With<SensorFusionEyeSclera>, Without<SensorFusionEyePupil>)>,
  mut pupils: Query<(&SensorFusionEyePupil, &mut Transform), Without<SensorFusionEyeSclera>>,
) {
  let dt = time.delta_secs();
  state.blink_timer_secs += dt;
  let cycle = state.blink_timer_secs % 4.0;
  state.blinking = cycle > 3.85;

  let eye_color = match state.emotion {
    FusionEmotion::Neutral => Color::srgb(0.49, 0.81, 0.62),
    FusionEmotion::Happy => Color::srgb(0.55, 0.94, 0.68),
    FusionEmotion::Curious => Color::srgb(0.45, 0.78, 0.95),
    FusionEmotion::Alert => Color::srgb(0.96, 0.42, 0.36),
    FusionEmotion::Sleepy => Color::srgb(0.36, 0.56, 0.66),
  };

  let y_scale = if state.blinking {
    0.12
  } else if state.emotion == FusionEmotion::Sleepy {
    0.55
  } else {
    1.0
  };

  for (mut sprite, mut tf) in &mut scleras {
    sprite.color = eye_color;
    tf.scale.y = y_scale;
  }

  let gaze_x = (time.elapsed_secs() * (0.6 + state.arousal)).sin();
  for (pupil, mut tf) in &mut pupils {
    tf.translation.x = pupil.base_offset_x + gaze_x * pupil.max_travel;
    tf.scale.y = y_scale;
  }
}

/// Bevy plugin implementing Clover's SensorFusion core system plugin.
pub struct SensorFusion;

impl Plugin for SensorFusion {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<FusionState>()
      .init_resource::<TelemetryChannel>()
      .init_resource::<DomainControlChannel>()
      .add_systems(
        Update,
        (
          start_telemetry_subscriber,
          process_sensor_fusion_telemetry,
          setup_external_eye_canvas,
          animate_external_eye_canvas,
        ),
      );
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use polaris::PolarisNode;

  #[test]
  fn test_parse_and_evaluate_sensor_fusion_gesture_trigger() {
    let alert = serde_json::json!({
      "payload": {
        "DigitalContact": {
          "active": true
        }
      }
    });
    let sample = parse_modman_alert("head_pat_sensor", &alert).expect("should parse DigitalContact");
    assert_eq!(sample.digital, Some(true));

    let mut state = FusionState::default();
    let trigger = evaluate_fusion_step(&mut state, &sample).expect("should trigger Happy gesture");
    assert_eq!(state.emotion, FusionEmotion::Happy);
    assert_eq!(trigger.gesture_name, "happy_eyes");
    assert_eq!(state.event_count, 1);

    let json = trigger.to_modman_json();
    assert_eq!(json["name"], "happy_eyes");
    assert!(json["command"]["Begin"].is_object());
  }

  #[test]
  fn test_polaris_tuning_and_tree() {
    let mut state = FusionState::default();
    let tree = build_sensor_fusion_polaris_tree(&state);
    assert_eq!(tree.id(), "sf_root");

    let evt = PolarisUiEvent {
      app_id: SENSOR_FUSION_PLUGIN_ID.to_string(),
      node_id: "sf_auto_gestures".to_string(),
      kind: PolarisUiEventKind::Toggle(false),
    };
    assert!(apply_polaris_action(&mut state, &evt).is_none());
    assert!(!state.auto_gestures_enabled);
  }

  #[test]
  fn test_sensor_fusion_auto_gestures_disabled_and_acoustic_alert() {
    let alert = serde_json::json!({
      "payload": {
        "AcousticPeak": {
          "peak_level_db": 82.0
        }
      }
    });
    let sample = parse_modman_alert("mic_front", &alert).expect("should parse AcousticPeak");
    assert_eq!(sample.kind, "AcousticPeak");

    let mut disabled_state = FusionState {
      auto_gestures_enabled: false,
      ..Default::default()
    };
    assert!(evaluate_fusion_step(&mut disabled_state, &sample).is_none());
    assert_eq!(disabled_state.emotion, FusionEmotion::Alert);

    let mut enabled_state = FusionState::default();
    let trigger = evaluate_fusion_step(&mut enabled_state, &sample).expect("should trigger Alert");
    assert_eq!(enabled_state.emotion, FusionEmotion::Alert);
    assert_eq!(trigger.gesture_name, "alert_perk");
  }

  #[test]
  fn test_set_domain_enabled_releases_active_targets() {
    let mut state = FusionState::default();
    state.domains.push(domain::FusionDomain {
      id: "rave".to_string(),
      name: "Rave Mode".to_string(),
      enabled: true,
      bindings: vec![domain::FusionOutputBinding {
        state_label: "LOUD".to_string(),
        target_id: "com.reboot-codes.f1tz.rave".to_string(),
        pretty_name: "Rave".to_string(),
        base_speed: 1.0,
        background: false,
      }],
      ..Default::default()
    });
    state
      .active_domain_targets
      .insert("rave".to_string(), vec!["com.reboot-codes.f1tz.rave".to_string()]);

    let release = set_domain_enabled(&mut state, "rave", false);
    assert_eq!(release.len(), 1);
    assert_eq!(release[0].gesture_name, "com.reboot-codes.f1tz.rave");
    assert!(release[0].stop);
    assert_eq!(release[0].to_modman_json()["command"], serde_json::json!("End"));

    let rave_dom = state.domains.iter().find(|d| d.id == "rave").unwrap();
    assert!(!rave_dom.enabled);
    assert_eq!(rave_dom.primary_state, "DISABLED");
    assert!(rave_dom.active_outputs.is_empty());
  }

  #[test]
  fn test_parse_accel_and_gyro_alerts_and_imu_domain_bow_tilt() {
    let accel_json = serde_json::json!({
      "payload": {
        "Accel3Axis": { "x_mg": -707, "y_mg": 0, "z_mg": 707 }
      }
    });
    let accel_sample = parse_modman_alert("head_accel", &accel_json).expect("should parse Accel3Axis");
    assert_eq!(accel_sample.kind, "Accel3Axis");
    assert_eq!(accel_sample.vector.as_ref().unwrap().len(), 3);

    let gyro_json = serde_json::json!({
      "payload": {
        "Gyro3Axis": { "x_tdps": 0, "y_tdps": 450, "z_tdps": 0 }
      }
    });
    let gyro_sample = parse_modman_alert("head_gyro", &gyro_json).expect("should parse Gyro3Axis");
    assert_eq!(gyro_sample.kind, "Gyro3Axis");

    let mut state = FusionState::default();
    let dom = &mut state.domains[0];
    dom.smoothing = 1.0;
    dom.bindings = vec![
      domain::FusionOutputBinding {
        state_label: "NEUTRAL".to_string(),
        target_id: "neutral_idle".to_string(),
        pretty_name: "Neutral".to_string(),
        base_speed: 1.0,
        background: true,
      },
      domain::FusionOutputBinding {
        state_label: "BOW".to_string(),
        target_id: "headpat_bow".to_string(),
        pretty_name: "Headpat Bow".to_string(),
        base_speed: 1.0,
        background: false,
      },
    ];
    let mut neutral_feats = std::collections::HashMap::new();
    neutral_feats.insert("head_accel".to_string(), vec![0.0, 0.0]);
    dom.centroids.insert(
      "NEUTRAL".to_string(),
      domain::FusionBaselineCentroid {
        state_label: "NEUTRAL".to_string(),
        component_features: neutral_feats,
      },
    );
    let mut bow_feats = std::collections::HashMap::new();
    bow_feats.insert("head_accel".to_string(), vec![0.5, 0.0]); // ~45 deg pitch forward
    dom.centroids.insert(
      "BOW".to_string(),
      domain::FusionBaselineCentroid {
        state_label: "BOW".to_string(),
        component_features: bow_feats,
      },
    );

    let triggers = evaluate_domains_step(&mut state, &accel_sample, 0.02);
    assert_eq!(state.domains[0].primary_state, "BOW");
    assert!(triggers.iter().any(|t| t.gesture_name == "headpat_bow" && t.intensity > 0.5));
  }
}
