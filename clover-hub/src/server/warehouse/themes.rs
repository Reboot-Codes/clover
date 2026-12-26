//! SystemUI & Spanner theme preset loading from `core/themes/` and Warehouse `themes/`.

use std::collections::BTreeMap;
use std::path::Path;

use polaris::PolarisTheme;
use serde::{
  Deserialize,
  Serialize,
};

/// Theme preset shared between SystemUI (`PolarisTheme`) and Spanner (Material UI).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemThemePreset {
  pub id: String,
  pub name: String,
  /// `"dark"` or `"light"`
  pub brightness: String,
  pub polaris: PolarisTheme,
}

const BUNDLED_THEMES: &[&str] = &[
  include_str!("../../../../core/themes/recorp-mint.json"),
  include_str!("../../../../core/themes/amber-oled.json"),
  include_str!("../../../../core/themes/cobalt-hud.json"),
  include_str!("../../../../core/themes/light-lab.json"),
];

/// Loads all bundled `core/themes/*.json` presets and merges any overrides from
/// `{data_dir}/themes/*.json` or `core/themes/*.json` on disk.
pub fn load_theme_presets(data_dir: &Path) -> Vec<SystemThemePreset> {
  let mut map: BTreeMap<String, SystemThemePreset> = BTreeMap::new();

  for raw in BUNDLED_THEMES {
    if let Ok(preset) = serde_json::from_str::<SystemThemePreset>(raw) {
      map.insert(preset.id.clone(), preset);
    }
  }

  for dir in [Path::new("core/themes"), &data_dir.join("themes")] {
    let Ok(entries) = std::fs::read_dir(dir) else {
      continue;
    };
    for entry in entries.flatten() {
      let path = entry.path();
      if path.extension().and_then(|e| e.to_str()) != Some("json") {
        continue;
      }
      if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(preset) = serde_json::from_str::<SystemThemePreset>(&raw) {
          map.insert(preset.id.clone(), preset);
        }
      }
    }
  }

  map.into_values().collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_bundled_core_themes_parse() {
    let temp = std::env::temp_dir().join("clover-themes-nonexistent");
    let presets = load_theme_presets(&temp);
    assert!(presets.len() >= 4);
    assert!(presets.iter().any(|p| p.id == "recorp-mint" && p.brightness == "dark"));
    assert!(presets.iter().any(|p| p.id == "light-lab" && p.brightness == "light"));
  }
}
