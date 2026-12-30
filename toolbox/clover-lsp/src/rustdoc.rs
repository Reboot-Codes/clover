//! Extracts `///` rustdoc comments from `carbon-composition` models and builds
//! links to the published Rustdocs (`https://clover.recorp.cc/rust/...`).

use std::collections::HashMap;

const EMBEDDED_MODELS_RS: &str = include_str!("../../carbon-composition/src/models.rs");
pub const DEFAULT_DOCS_BASE_URL: &str = "https://clover.recorp.cc/rust";

#[derive(Debug, Clone)]
pub struct RustdocEntry {
  pub json_key: String,
  pub struct_name: String,
  pub field_name: Option<String>,
  pub doc: String,
  pub docs_url: String,
}

#[derive(Debug, Default)]
pub struct RustdocIndex {
  by_key: HashMap<String, Vec<RustdocEntry>>,
}

impl RustdocIndex {
  pub fn from_embedded(docs_base_url: &str) -> Self {
    Self::from_source(EMBEDDED_MODELS_RS, docs_base_url)
  }

  pub fn from_source(src: &str, docs_base_url: &str) -> Self {
    let base = docs_base_url.trim_end_matches('/');
    let mut by_key: HashMap<String, Vec<RustdocEntry>> = HashMap::new();

    let mut pending_docs: Vec<String> = Vec::new();
    let mut pending_rename: Option<String> = None;
    let mut current_struct: Option<String> = None;

    for raw_line in src.lines() {
      let line = raw_line.trim();

      if let Some(doc_line) = line.strip_prefix("///") {
        pending_docs.push(doc_line.trim().to_string());
        continue;
      }

      if line.starts_with("#[") {
        if let Some(renamed) = extract_serde_rename(line) {
          pending_rename = Some(renamed);
        }
        continue;
      }

      if line.starts_with("pub struct ") {
        let struct_name = line
          .trim_start_matches("pub struct ")
          .split(|c: char| !c.is_alphanumeric() && c != '_')
          .next()
          .unwrap_or("")
          .to_string();

        if !struct_name.is_empty() {
          if !pending_docs.is_empty() {
            let doc = pending_docs.join(" ");
            let docs_url = format!("{base}/carbon_composition/models/struct.{struct_name}.html");
            by_key
              .entry(struct_name.clone())
              .or_default()
              .push(RustdocEntry {
                json_key: struct_name.clone(),
                struct_name: struct_name.clone(),
                field_name: None,
                doc,
                docs_url,
              });
          }
          current_struct = Some(struct_name);
        }
        pending_docs.clear();
        pending_rename = None;
        continue;
      }

      if line == "}" {
        current_struct = None;
        pending_docs.clear();
        pending_rename = None;
        continue;
      }

      if let Some(ref struct_name) = current_struct {
        if line.starts_with("pub ") && line.contains(':') {
          let field_name = line
            .trim_start_matches("pub ")
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
          if !field_name.is_empty() {
            let json_key = pending_rename.take().unwrap_or_else(|| field_name.clone());
            let doc = if pending_docs.is_empty() {
              format!("Field `{field_name}` on `{struct_name}`.")
            } else {
              pending_docs.join(" ")
            };
            let docs_url = format!(
              "{base}/carbon_composition/models/struct.{struct_name}.html#structfield.{field_name}"
            );
            by_key
              .entry(json_key.clone())
              .or_default()
              .push(RustdocEntry {
                json_key,
                struct_name: struct_name.clone(),
                field_name: Some(field_name),
                doc,
                docs_url,
              });
          }
          pending_docs.clear();
          continue;
        }
      }

      if !line.is_empty() {
        pending_docs.clear();
        pending_rename = None;
      }
    }

    // Keyframe channel & indicator fields inside `RawAnimationSpec::keyframes`
    let indicator_eval_url =
      format!("{base}/clover_hub/server/modman/gestures/evaluators/indicator/index.html");
    let anim_kf_url =
      format!("{base}/carbon_composition/models/struct.RawAnimationSpec.html#structfield.keyframes");

    for (key, struct_name, doc, url) in [
      (
        "fill_mode",
        "RawAnimationSpec",
        "NeoPixel LED strip fill direction driven by gesture intensity (`0.0..=1.0`): `\"start\"` (0 → N), `\"end\"` (N → 0), `\"both_ends\"` (edges → center), or `\"center\"` (center → edges).",
        indicator_eval_url.as_str(),
      ),
      (
        "gamut",
        "RawAnimationSpec",
        "Array of `[r, g, b]` colors to cycle across for `\"type\": \"static\"` NeoPixel animations.",
        indicator_eval_url.as_str(),
      ),
      (
        "color",
        "RawAnimationSpec",
        "Base `[r, g, b]` color (or hex `#RRGGBB`) used by strip-fill and static NeoPixel animations.",
        indicator_eval_url.as_str(),
      ),
      (
        "r",
        "RawAnimationSpec",
        "Red channel (`0..=255`) for RGB and NeoPixel keyframes.",
        anim_kf_url.as_str(),
      ),
      (
        "g",
        "RawAnimationSpec",
        "Green channel (`0..=255`) for RGB and NeoPixel keyframes.",
        anim_kf_url.as_str(),
      ),
      (
        "b",
        "RawAnimationSpec",
        "Blue channel (`0..=255`) for RGB and NeoPixel keyframes.",
        anim_kf_url.as_str(),
      ),
      (
        "brightness",
        "RawAnimationSpec",
        "Dimmer/strip brightness (`0..=255` or `0.0..=1.0` depending on component).",
        anim_kf_url.as_str(),
      ),
      (
        "state",
        "RawAnimationSpec",
        "Boolean on/off state for `IndicatorBinary` keyframes.",
        anim_kf_url.as_str(),
      ),
      (
        "frequency_hz",
        "RawAnimationSpec",
        "Tone frequency in Hertz (`Hz`) for speaker keyframes.",
        anim_kf_url.as_str(),
      ),
      (
        "volume_percent",
        "RawAnimationSpec",
        "Speaker output volume (`0..=100`).",
        anim_kf_url.as_str(),
      ),
      (
        "@initial",
        "RawAnimationSpec",
        "Special keyframe token preserving the component's position/state when the gesture started.",
        anim_kf_url.as_str(),
      ),
    ] {
      by_key.entry(key.to_string()).or_default().push(RustdocEntry {
        json_key: key.to_string(),
        struct_name: struct_name.to_string(),
        field_name: Some("keyframes".to_string()),
        doc: doc.to_string(),
        docs_url: url.to_string(),
      });
    }

    Self { by_key }
  }

  pub fn lookup(&self, json_key: &str) -> Option<&[RustdocEntry]> {
    self.by_key.get(json_key).map(|v| v.as_slice())
  }
}

fn extract_serde_rename(attr_line: &str) -> Option<String> {
  let idx = attr_line.find("rename = \"")?;
  let rest = &attr_line[idx + 10..];
  let end = rest.find('"')?;
  Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_extracts_rustdocs_and_serde_renames() {
    let idx = RustdocIndex::from_embedded(DEFAULT_DOCS_BASE_URL);
    let anim = idx
      .lookup("@animation")
      .expect("@animation should be indexed");
    assert_eq!(anim[0].struct_name, "RawAreaTargetSpec");
    assert_eq!(anim[0].field_name.as_deref(), Some("animation"));
    assert_eq!(
      anim[0].docs_url,
      "https://clover.recorp.cc/rust/carbon_composition/models/struct.RawAreaTargetSpec.html#structfield.animation"
    );

    let packs = idx
      .lookup("gesture-packs")
      .expect("gesture-packs should be indexed");
    assert_eq!(packs[0].struct_name, "RawDirectorySpec");
    assert!(!packs[0].doc.is_empty());
  }
}
