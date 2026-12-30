//! # SensorFusion Multi-Domain Models & Vector Compilation
//!
//! Defines [`FusionDomain`], baseline centroid calibration, and continuous
//! `(target_id, pretty_name, intensity)` output vector compilation across
//! heterogeneous Alerting Components (including 2D `DepthMap` ToF sensors).

use std::collections::HashMap;

use serde::{
  Deserialize,
  Serialize,
};

/// Target output subsystem driven by a [`FusionDomain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FusionTargetKind {
  /// Dispatches gesture intensities to `.../modman/gestures/update`.
  #[default]
  Gestures,
  /// Dispatches indicator/LED intensities to ModMan indicator components.
  Indicators,
}

/// Maps a calibrated domain state label (e.g. `"HAPPY"`, `"LOUD"`) to an output target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionOutputBinding {
  pub state_label: String,
  pub target_id: String,
  pub pretty_name: String,
  #[serde(default = "default_one")]
  pub base_speed: f32,
  #[serde(default)]
  pub background: bool,
}

/// Per-component tuning within a [`FusionDomain`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionComponentTuning {
  #[serde(default = "default_true")]
  pub enabled: bool,
  #[serde(default = "default_one")]
  pub weight: f32,
  #[serde(default = "default_one")]
  pub sensitivity: f32,
  #[serde(default)]
  pub deadzone: f32,
}

impl Default for FusionComponentTuning {
  fn default() -> Self {
    Self {
      enabled: true,
      weight: 1.0,
      sensitivity: 1.0,
      deadzone: 0.0,
    }
  }
}

/// Recorded baseline feature vector per component for a single primary state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionBaselineCentroid {
  pub state_label: String,
  pub component_features: HashMap<String, Vec<f32>>,
}

/// Compiled output target and smoothed intensity (`0.0..=1.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionOutputVectorItem {
  pub target_id: String,
  pub pretty_name: String,
  pub intensity: f32,
}

/// Independent sensor-to-output pipeline (e.g. Emotions->Gestures or Audio->LEDs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusionDomain {
  pub id: String,
  pub name: String,
  #[serde(default = "default_true")]
  pub enabled: bool,
  #[serde(default)]
  pub target_kind: FusionTargetKind,
  #[serde(default)]
  pub component_tunings: HashMap<String, FusionComponentTuning>,
  #[serde(default)]
  pub bindings: Vec<FusionOutputBinding>,
  #[serde(default)]
  pub centroids: HashMap<String, FusionBaselineCentroid>,
  #[serde(default = "default_one")]
  pub sensitivity: f32,
  #[serde(default)]
  pub deadzone: f32,
  #[serde(default = "default_smoothing")]
  pub smoothing: f32,
  #[serde(skip)]
  pub latest_features: HashMap<String, Vec<f32>>,
  #[serde(skip)]
  pub primary_state: String,
  #[serde(skip)]
  pub confidence: f32,
  #[serde(skip)]
  pub active_outputs: Vec<FusionOutputVectorItem>,
}

fn default_one() -> f32 {
  1.0
}

fn default_true() -> bool {
  true
}

fn default_smoothing() -> f32 {
  0.35
}

impl Default for FusionDomain {
  fn default() -> Self {
    Self {
      id: "emotions".to_string(),
      name: "Emotions".to_string(),
      enabled: true,
      target_kind: FusionTargetKind::Gestures,
      component_tunings: HashMap::new(),
      bindings: vec![
        FusionOutputBinding {
          state_label: "NEUTRAL".to_string(),
          target_id: "idle_neutral".to_string(),
          pretty_name: "Idle Neutral".to_string(),
          base_speed: 1.0,
          background: false,
        },
        FusionOutputBinding {
          state_label: "HAPPY".to_string(),
          target_id: "happy_eyes".to_string(),
          pretty_name: "Happy Eyes".to_string(),
          base_speed: 1.0,
          background: false,
        },
        FusionOutputBinding {
          state_label: "CURIOUS".to_string(),
          target_id: "curious_tilt".to_string(),
          pretty_name: "Curious Tilt".to_string(),
          base_speed: 1.0,
          background: false,
        },
        FusionOutputBinding {
          state_label: "ALERT".to_string(),
          target_id: "alert_perk".to_string(),
          pretty_name: "Alert Perk".to_string(),
          base_speed: 1.0,
          background: false,
        },
        FusionOutputBinding {
          state_label: "SLEEPY".to_string(),
          target_id: "sleepy_blink".to_string(),
          pretty_name: "Sleepy Blink".to_string(),
          base_speed: 1.0,
          background: false,
        },
      ],
      centroids: HashMap::new(),
      sensitivity: 1.0,
      deadzone: 0.05,
      smoothing: 0.35,
      latest_features: HashMap::new(),
      primary_state: "NEUTRAL".to_string(),
      confidence: 0.0,
      active_outputs: Vec::new(),
    }
  }
}

impl FusionDomain {
  /// Records the current `latest_features` of all enabled components as the baseline
  /// centroid for `state_label`. Returns `false` if no enabled component has a sample yet.
  pub fn record_baseline(&mut self, state_label: &str) -> bool {
    let mut captured = HashMap::new();
    for (comp_id, feat) in &self.latest_features {
      let enabled = self
        .component_tunings
        .get(comp_id)
        .is_none_or(|t| t.enabled);
      if enabled && !feat.is_empty() {
        captured.insert(comp_id.clone(), feat.clone());
      }
    }
    if captured.is_empty() {
      return false;
    }
    let key = state_label.to_ascii_uppercase();
    self.centroids.insert(
      key.clone(),
      FusionBaselineCentroid {
        state_label: key,
        component_features: captured,
      },
    );
    true
  }

  /// Evaluates `latest_features` against recorded [`FusionBaselineCentroid`]s,
  /// updating `primary_state`, `confidence`, and smoothed `active_outputs`.
  pub fn compile_vector(&mut self) -> &[FusionOutputVectorItem] {
    if !self.enabled {
      self.active_outputs.clear();
      self.confidence = 0.0;
      self.primary_state = "DISABLED".to_string();
      return &self.active_outputs;
    }
    if self.centroids.is_empty() || self.latest_features.is_empty() {
      return &self.active_outputs;
    }

    let domain_sens = self.sensitivity.clamp(0.1, 4.0);
    let mut state_scores: Vec<(String, f32)> = Vec::with_capacity(self.centroids.len());
    let mut total_score = 0.0_f32;

    for (state_label, centroid) in &self.centroids {
      let mut weighted_sq_dist = 0.0_f32;
      let mut total_weight = 0.0_f32;

      for (comp_id, base_vec) in &centroid.component_features {
        let tuning = self.component_tunings.get(comp_id);
        if tuning.is_some_and(|t| !t.enabled) {
          continue;
        }
        let Some(live_vec) = self.latest_features.get(comp_id) else {
          continue;
        };
        let len = base_vec.len().min(live_vec.len());
        if len == 0 {
          continue;
        }

        let w = tuning.map_or(1.0, |t| t.weight.max(0.0));
        let comp_sens = tuning.map_or(1.0, |t| t.sensitivity.clamp(0.1, 4.0));
        let comp_deadzone = tuning.map_or(0.0, |t| t.deadzone.max(0.0));

        let mut comp_sq = 0.0_f32;
        for i in 0..len {
          let raw_diff = (live_vec[i] - base_vec[i]).abs();
          let eff_diff = (raw_diff - comp_deadzone).max(0.0) * comp_sens * domain_sens;
          comp_sq += eff_diff * eff_diff;
        }
        let mean_sq = comp_sq / (len as f32);
        weighted_sq_dist += w * mean_sq;
        total_weight += w;
      }

      if total_weight > 0.0 {
        let rms = (weighted_sq_dist / total_weight).sqrt();
        // Gaussian-like similarity score in (0.0, 1.0]
        let score = (-rms * 4.0).exp();
        total_score += score;
        state_scores.push((state_label.clone(), score));
      }
    }

    if state_scores.is_empty() || total_score <= f32::EPSILON {
      return &self.active_outputs;
    }

    state_scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    self.primary_state = state_scores[0].0.clone();
    self.confidence = (state_scores[0].1 / total_score).clamp(0.0, 1.0);

    let alpha = self.smoothing.clamp(0.05, 1.0);
    let prev_map: HashMap<&str, f32> = self
      .active_outputs
      .iter()
      .map(|o| (o.target_id.as_str(), o.intensity))
      .collect();

    let mut next_outputs: Vec<FusionOutputVectorItem> = Vec::new();
    for binding in &self.bindings {
      let raw_weight = state_scores
        .iter()
        .find(|(lbl, _)| lbl.eq_ignore_ascii_case(&binding.state_label))
        .map(|(_, s)| (*s / total_score).clamp(0.0, 1.0))
        .unwrap_or(0.0);

      let prev = prev_map.get(binding.target_id.as_str()).copied().unwrap_or(0.0);
      let smoothed = prev * (1.0 - alpha) + raw_weight * alpha;
      if smoothed >= self.deadzone.max(0.01) {
        next_outputs.push(FusionOutputVectorItem {
          target_id: binding.target_id.clone(),
          pretty_name: binding.pretty_name.clone(),
          intensity: smoothed,
        });
      }
    }

    next_outputs.sort_by(|a, b| b.intensity.total_cmp(&a.intensity));
    self.active_outputs = next_outputs;
    &self.active_outputs
  }
}
