//! # ModMan SystemUI Input Rules Evaluator
//!
//! Subscribes to component-level alerts emitted by ModMan and evaluates the
//! declarative [`crate::server::renderer::models::SystemUiInputRule`] list
//! configured on [`crate::server::renderer::models::RendererConfig::system_ui_rules`].
//!
//! This keeps `FocusToggle` and physical/sensor-to-SystemUI mapping strictly
//! inside ModMan while supporting both discrete buttons and non-button components
//! (e.g. analog/spatial/acoustic threshold crossings and multi-component chords).
//!
//! ## Zenoh Endpoints
//!
//! ### Subscribers
//! - `com/reboot-codes/clover/hub/{instance_id}/modman/components/by-id/*/alerts`:
//!   Receives component alerts (both `carbon_fiber::alerts::models::components::AlertMessage`
//!   and emulator JSON payloads).
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/input`:
//!   Publishes [`SystemUiInputEvent`] payloads whenever a configured rule triggers.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;
use tokio_util::sync::CancellationToken;
use tracing::{
  debug,
  error,
  info,
  instrument,
  warn,
};

use crate::server::modman::models::store::ModManStore;
use crate::server::renderer::models::{
  ComponentValueCondition,
  SystemUiAction,
  SystemUiInputEvent,
  SystemUiInputRule,
  SystemUiRuleTrigger,
};
use crate::server::service_evt_id;

/// Parsed digital and numeric representation extracted from a component alert payload.
#[derive(Debug, Clone, Copy, Default)]
pub struct ParsedAlertSample {
  /// Discrete active/inactive state, if present (e.g. `DigitalContact { active }`).
  pub digital: Option<bool>,
  /// Numeric reading, if present (e.g. `ThresholdCrossed { reading_raw }`, `SpatialTrigger { magnitude }`, `AcousticPeak { peak_level_db }`).
  pub numeric: Option<f64>,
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

/// Parses either a `carbon_fiber` `AlertMessage` JSON or an emulator alert JSON
/// into a normalized [`ParsedAlertSample`].
pub fn parse_alert_sample(val: &Value) -> ParsedAlertSample {
  let mut out = ParsedAlertSample::default();

  // Standard AlertMessage: { "payload": { "DigitalContact": { "active": true, ... } } }
  if let Some(payload) = val.get("payload") {
    if let Some(dc) = payload.get("DigitalContact") {
      out.digital = dc.get("active").and_then(|v| v.as_bool());
      if let Some(b) = out.digital {
        out.numeric = Some(if b { 1.0 } else { 0.0 });
      }
      return out;
    }
    if let Some(tc) = payload.get("ThresholdCrossed") {
      out.numeric = tc.get("reading_raw").and_then(|v| v.as_f64());
      return out;
    }
    if let Some(st) = payload.get("SpatialTrigger") {
      out.numeric = st.get("magnitude").and_then(|v| v.as_f64());
      return out;
    }
    if let Some(ap) = payload.get("AcousticPeak") {
      out.numeric = ap.get("peak_level_db").and_then(|v| v.as_f64());
      return out;
    }
  }

  // Emulator / lightweight alert format: { "alert": { "Digital": true } } or { "alert": { "Analog": 42.5 } }
  if let Some(alert) = val.get("alert") {
    if let Some(b) = alert.get("Digital").and_then(|v| v.as_bool()) {
      out.digital = Some(b);
      out.numeric = Some(if b { 1.0 } else { 0.0 });
      return out;
    }
    if let Some(n) = alert
      .get("Analog")
      .or_else(|| alert.get("Value"))
      .or_else(|| alert.get("Reading"))
      .and_then(|v| v.as_f64())
    {
      out.numeric = Some(n);
      out.digital = Some(n != 0.0);
      return out;
    }
    if let Some(n) = alert.as_f64() {
      out.numeric = Some(n);
      out.digital = Some(n != 0.0);
      return out;
    }
    if let Some(b) = alert.as_bool() {
      out.digital = Some(b);
      out.numeric = Some(if b { 1.0 } else { 0.0 });
      return out;
    }
  }

  out
}

/// Evaluates `rules` for an incoming `sample` on `component_id`, updating
/// `active_states` for multi-component chords and returning emitted actions.
pub fn evaluate_rules(
  rules: &[SystemUiInputRule],
  active_states: &mut HashMap<String, bool>,
  component_id: &str,
  sample: ParsedAlertSample,
) -> Vec<SystemUiAction> {
  let prev_active = active_states.get(component_id).copied().unwrap_or(false);
  if let Some(d) = sample.digital {
    active_states.insert(component_id.to_string(), d);
  }

  let mut emitted = Vec::new();
  for rule in rules {
    match &rule.trigger {
      SystemUiRuleTrigger::Single {
        component_id: target_id,
        condition,
      } => {
        if target_id != component_id {
          continue;
        }
        let matched = match condition {
          ComponentValueCondition::Any => true,
          ComponentValueCondition::Digital { value } => sample.digital == Some(*value),
          ComponentValueCondition::Threshold { op, value } => {
            sample.numeric.is_some_and(|n| op.matches(n, *value))
          }
        };
        if matched {
          emitted.push(rule.action);
        }
      }
      SystemUiRuleTrigger::Chord { component_ids } => {
        if component_ids.is_empty() || !component_ids.iter().any(|id| id == component_id) {
          continue;
        }
        let now_active = active_states.get(component_id).copied().unwrap_or(false);
        // Only fire chord on a rising edge for one of its members when all are active.
        if !prev_active
          && now_active
          && component_ids
            .iter()
            .all(|id| active_states.get(id).copied().unwrap_or(false))
        {
          emitted.push(rule.action);
        }
      }
    }
  }

  emitted
}

/// Runs the ModMan SystemUI ruleset evaluator task until `ipc_token` is cancelled.
#[instrument(skip(store, ipc_session, ipc_token))]
pub async fn system_ui_rules_task(
  store: ModManStore,
  ipc_session: Arc<zenoh::Session>,
  ipc_token: CancellationToken,
) {
  let (instance_id, rules) = {
    let cfg = store.config.lock().await;
    (cfg.instance_id.clone(), cfg.renderer.system_ui_rules.clone())
  };

  let modman_evt_id = service_evt_id(&instance_id, "modman");
  let renderer_evt_id = service_evt_id(&instance_id, "renderer");
  let alerts_key = format!("{modman_evt_id}/components/by-id/*/alerts");
  let input_key = format!("{renderer_evt_id}/system-ui/input");

  let subscriber = match ipc_session.declare_subscriber(&alerts_key).await {
    Ok(sub) => sub,
    Err(e) => {
      error!("Failed to declare ModMan SystemUI rules alert subscriber on {alerts_key}: {e}");
      return;
    }
  };

  info!(
    "ModMan SystemUI rules evaluator active ({} rule(s)) on {alerts_key} -> {input_key}",
    rules.len()
  );

  let mut active_states: HashMap<String, bool> = HashMap::new();

  loop {
    tokio::select! {
      _ = ipc_token.cancelled() => {
        debug!("ModMan SystemUI rules evaluator shutting down");
        break;
      }
      sample_res = subscriber.recv_async() => {
        match sample_res {
          Ok(sample) => {
            let Some(component_id) = component_id_from_alert_key(sample.key_expr().as_str()) else {
              continue;
            };
            let Ok(val) = serde_json::from_slice::<Value>(&sample.payload().to_bytes()) else {
              continue;
            };
            let parsed = parse_alert_sample(&val);
            let actions = evaluate_rules(&rules, &mut active_states, component_id, parsed);
            for action in actions {
              let event = SystemUiInputEvent {
                action,
                pressed: true,
                auto_focus: false,
                focus: None,
              };
              if let Ok(payload) = serde_json::to_string(&event) {
                if let Err(e) = ipc_session.put(&input_key, payload).await {
                  warn!("Failed to publish SystemUI rule action {:?} to {input_key}: {e}", action);
                }
              }
            }
          }
          Err(e) => {
            error!("Error receiving alert sample in SystemUI rules evaluator: {e}");
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::server::renderer::models::{
    default_system_ui_rules,
    ThresholdOp,
  };

  #[test]
  fn test_threshold_and_chord_rules() {
    let mut rules = default_system_ui_rules();
    rules.push(SystemUiInputRule {
      trigger: SystemUiRuleTrigger::Single {
        component_id: "tof_front".to_string(),
        condition: ComponentValueCondition::Threshold {
          op: ThresholdOp::Lt,
          value: 150.0,
        },
      },
      action: SystemUiAction::Primary,
    });

    let mut active = HashMap::new();

    // Non-button threshold trigger
    let actions = evaluate_rules(
      &rules,
      &mut active,
      "tof_front",
      ParsedAlertSample {
        digital: None,
        numeric: Some(120.0),
      },
    );
    assert_eq!(actions, vec![SystemUiAction::Primary]);

    // Chord trigger for FocusToggle when sim_btn_1 + sim_btn_2 are both active
    let a1 = evaluate_rules(
      &rules,
      &mut active,
      "sim_btn_1",
      ParsedAlertSample {
        digital: Some(true),
        numeric: Some(1.0),
      },
    );
    assert_eq!(a1, vec![SystemUiAction::Primary]);

    let a2 = evaluate_rules(
      &rules,
      &mut active,
      "sim_btn_2",
      ParsedAlertSample {
        digital: Some(true),
        numeric: Some(1.0),
      },
    );
    assert_eq!(
      a2,
      vec![SystemUiAction::Secondary, SystemUiAction::FocusToggle]
    );
  }
}
