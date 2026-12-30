//! Manifest, `@import`, gesture, and archetype indexer for `clover-lsp`.

use std::{
  collections::{
    HashMap,
    HashSet,
  },
  path::{
    Path,
    PathBuf,
  },
};

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspSettings {
  /// Optional explicit path to the workspace's root `manifest.clover.json`.
  pub root_manifest: Option<String>,
  /// Optional path to Clover's repos root (defaults to `CLOVER_REPOS_DIR` or `/opt/clover/repos`).
  pub repos_dir: Option<String>,
  /// Optional CloverHub Zenoh endpoint (e.g. `tcp/127.0.0.1:7447`) for live component discovery.
  pub hub_endpoint: Option<String>,
  /// Optional base URL for published Rustdocs (defaults to `https://clover.recorp.cc/rust`).
  pub docs_base_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct IndexedGesture {
  pub fqdn: String,
  pub short_id: String,
  pub name: Option<String>,
  pub extends: Option<String>,
  pub source_file: PathBuf,
  pub line: u32,
  pub archetypes: Vec<String>,
  pub areas: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct IndexedArchetype {
  pub id: String,
  pub source_file: PathBuf,
  pub line: u32,
  pub areas: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DiagnosticIssue {
  pub line: u32,
  pub col: u32,
  pub message: String,
  pub is_warning: bool,
}

#[derive(Debug, Default)]
pub struct WorkspaceIndex {
  pub gestures: HashMap<String, IndexedGesture>,
  pub archetypes: HashMap<String, IndexedArchetype>,
  pub base_by_file: HashMap<PathBuf, String>,
  pub live_components: Vec<(String, String)>,
}

impl WorkspaceIndex {
  pub fn rebuild(&mut self, workspace_roots: &[PathBuf], settings: &LspSettings) {
    self.gestures.clear();
    self.archetypes.clear();
    self.base_by_file.clear();

    // Seed canonical humanoid areas so completions work out-of-the-box.
    self.archetypes.insert(
      "com.reboot-codes.clover.CORE.humanoid".to_string(),
      IndexedArchetype {
        id: "com.reboot-codes.clover.CORE.humanoid".to_string(),
        source_file: PathBuf::new(),
        line: 0,
        areas: default_humanoid_areas(),
      },
    );

    let mut visited_files = HashSet::new();
    let mut import_cache = HashMap::new();

    if let Some(ref explicit_root) = settings.root_manifest {
      let p = PathBuf::from(explicit_root);
      if p.exists() {
        self.index_manifest_file(&p, &mut visited_files, &mut import_cache);
      }
    }

    for root in workspace_roots {
      let candidate = root.join("manifest.clover.json");
      if candidate.exists() {
        self.index_manifest_file(&candidate, &mut visited_files, &mut import_cache);
      }
    }

    let repos_dir = settings
      .repos_dir
      .as_ref()
      .map(PathBuf::from)
      .or_else(|| std::env::var_os("CLOVER_REPOS_DIR").map(PathBuf::from))
      .unwrap_or_else(|| PathBuf::from("/opt/clover/repos"));

    if repos_dir.exists() {
      let mut repo_manifests = Vec::new();
      collect_repo_manifests(&repos_dir, 0, &mut repo_manifests);
      for m in repo_manifests {
        self.index_manifest_file(&m, &mut visited_files, &mut import_cache);
      }
    }
  }

  fn index_manifest_file(
    &mut self,
    manifest_path: &Path,
    visited: &mut HashSet<PathBuf>,
    import_cache: &mut HashMap<PathBuf, Value>,
  ) {
    let canonical = manifest_path
      .canonicalize()
      .unwrap_or_else(|_| manifest_path.to_path_buf());
    if !visited.insert(canonical.clone()) {
      return;
    }

    let Ok(raw) = std::fs::read_to_string(&canonical) else {
      return;
    };
    let Ok(val) = serde_json_lenient::from_str::<Value>(&raw) else {
      return;
    };

    let base = val
      .get("base")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .to_string();

    if !base.is_empty() {
      self.base_by_file.insert(canonical.clone(), base.clone());
    }

    let mut in_stack = HashSet::new();
    in_stack.insert(canonical.clone());
    let resolved =
      resolve_imports_for_index(&val, &canonical, &base, self, &mut in_stack, import_cache);

    if let Some(dir) = resolved.get("directory").and_then(|v| v.as_object()) {
      if let Some(packs) = dir
        .get("gesture-packs")
        .or_else(|| dir.get("gesture_packs"))
        .and_then(|v| v.as_object())
      {
        for (_pack_id, pack_val) in packs {
          if let Some(gestures) = pack_val.get("gestures").and_then(|v| v.as_object()) {
            for (gid, gval) in gestures {
              let fqdn = expand_base(gid, &base);
              let short_id = gid.strip_prefix("@base.").unwrap_or(gid).to_string();
              let name = gval
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
              let extends = gval
                .get("extends")
                .and_then(|v| v.as_str())
                .map(|s| expand_ref(s, &base));

              let mut archetypes = Vec::new();
              let mut areas = Vec::new();
              if let Some(configs) = gval.get("configs").and_then(|v| v.as_object()) {
                for (arch_key, arch_val) in configs {
                  archetypes.push(expand_ref(arch_key, &base));
                  if let Some(targets) = arch_val.get("targets").and_then(|v| v.as_object()) {
                    for area_key in targets.keys() {
                      areas.push(area_key.clone());
                    }
                  }
                }
              }

              let (source_file, line) = find_symbol_location(&canonical, gid, &raw)
                .unwrap_or_else(|| (canonical.clone(), 0));

              self.gestures.insert(
                fqdn.clone(),
                IndexedGesture {
                  fqdn,
                  short_id,
                  name,
                  extends,
                  source_file,
                  line,
                  archetypes,
                  areas,
                },
              );
            }
          }
        }
      }

      if let Some(archetypes) = dir.get("archetypes").and_then(|v| v.as_object()) {
        for (aid, aval) in archetypes {
          let fqdn = expand_base(aid, &base);
          let mut flat_areas = Vec::new();
          if let Some(areas_obj) = aval.get("areas").and_then(|v| v.as_object()) {
            flatten_area_tree("", areas_obj, &mut flat_areas);
          }
          self.archetypes.insert(
            fqdn.clone(),
            IndexedArchetype {
              id: fqdn,
              source_file: canonical.clone(),
              line: find_line_for_key(&raw, aid).unwrap_or(0),
              areas: flat_areas,
            },
          );
        }
      }
    }
  }

  /// Resolves a gesture reference (`@core.neutral`, `@base.neutral`, or RFQDN) to an indexed gesture.
  pub fn resolve_gesture_ref(&self, reference: &str, file_path: &Path) -> Option<&IndexedGesture> {
    let base = self.base_for_file(file_path).unwrap_or_default();
    let expanded = expand_ref(reference, &base);
    self.gestures.get(&expanded).or_else(|| {
      self
        .gestures
        .values()
        .find(|g| g.fqdn.eq_ignore_ascii_case(&expanded) || g.short_id == reference)
    })
  }

  pub fn base_for_file(&self, file_path: &Path) -> Option<String> {
    let canonical = file_path
      .canonicalize()
      .unwrap_or_else(|_| file_path.to_path_buf());
    if let Some(b) = self.base_by_file.get(&canonical) {
      return Some(b.clone());
    }
    let mut cur = canonical.parent();
    while let Some(dir) = cur {
      let m = dir.join("manifest.clover.json");
      if let Some(b) = self.base_by_file.get(&m) {
        return Some(b.clone());
      }
      if m.exists() {
        if let Ok(raw) = std::fs::read_to_string(&m) {
          if let Ok(val) = serde_json_lenient::from_str::<Value>(&raw) {
            if let Some(b) = val.get("base").and_then(|v| v.as_str()) {
              return Some(b.to_string());
            }
          }
        }
      }
      cur = dir.parent();
    }
    None
  }

  pub fn all_known_areas(&self) -> Vec<String> {
    let mut out = HashSet::new();
    for arch in self.archetypes.values() {
      for a in &arch.areas {
        out.insert(a.clone());
      }
    }
    let mut list: Vec<String> = out.into_iter().collect();
    list.sort();
    list
  }
}

pub fn validate_document(
  uri_path: &Path,
  text: &str,
  index: &WorkspaceIndex,
) -> Vec<DiagnosticIssue> {
  let mut issues = Vec::new();

  if let Err(err) = serde_json_lenient::from_str::<Value>(text) {
    let line = err.line().saturating_sub(1) as u32;
    let col = err.column().saturating_sub(1) as u32;
    issues.push(DiagnosticIssue {
      line,
      col,
      message: format!("Invalid Clover JSON: {err}"),
      is_warning: false,
    });
    return issues;
  }

  let parent_dir = uri_path.parent().unwrap_or_else(|| Path::new("."));

  for (idx, line_str) in text.lines().enumerate() {
    let line_num = idx as u32;

    if let Some(rel) = extract_import_path(line_str) {
      let target = parent_dir.join(&rel);
      if !target.exists() {
        let col = line_str.find("@import").unwrap_or(0) as u32;
        issues.push(DiagnosticIssue {
          line: line_num,
          col,
          message: format!("Imported file not found: {rel}"),
          is_warning: false,
        });
      }
    }

    if let Some(ext_ref) = extract_json_string_value(line_str, "\"extends\"") {
      if index.resolve_gesture_ref(&ext_ref, uri_path).is_none() {
        let col = line_str.find(&ext_ref).unwrap_or(0) as u32;
        issues.push(DiagnosticIssue {
          line: line_num,
          col,
          message: format!("Unresolved `extends` gesture reference: `{ext_ref}`"),
          is_warning: true,
        });
      } else if has_extends_cycle(&ext_ref, uri_path, index) {
        let col = line_str.find(&ext_ref).unwrap_or(0) as u32;
        issues.push(DiagnosticIssue {
          line: line_num,
          col,
          message: format!("Cyclic `extends` inheritance detected involving `{ext_ref}`"),
          is_warning: false,
        });
      }
    }
  }

  issues
}

fn has_extends_cycle(start_ref: &str, file_path: &Path, index: &WorkspaceIndex) -> bool {
  let mut visited = HashSet::new();
  let mut cur = index.resolve_gesture_ref(start_ref, file_path);
  let mut depth = 0;
  while let Some(g) = cur {
    if depth >= 16 || !visited.insert(g.fqdn.clone()) {
      return true;
    }
    depth += 1;
    cur = g
      .extends
      .as_deref()
      .and_then(|next| index.resolve_gesture_ref(next, &g.source_file));
  }
  false
}

fn resolve_imports_for_index(
  val: &Value,
  current_file: &Path,
  base: &str,
  index: &mut WorkspaceIndex,
  in_stack: &mut HashSet<PathBuf>,
  import_cache: &mut HashMap<PathBuf, Value>,
) -> Value {
  match val {
    Value::String(s) => {
      if let Some(rel) = extract_import_path(s) {
        let target = current_file
          .parent()
          .unwrap_or_else(|| Path::new("."))
          .join(rel);
        let canonical = target.canonicalize().unwrap_or(target);
        if !base.is_empty() {
          index
            .base_by_file
            .entry(canonical.clone())
            .or_insert_with(|| base.to_string());
        }
        if let Some(cached) = import_cache.get(&canonical) {
          return cached.clone();
        }
        if in_stack.insert(canonical.clone()) {
          if let Ok(raw) = std::fs::read_to_string(&canonical) {
            if let Ok(sub_val) = serde_json_lenient::from_str::<Value>(&raw) {
              let resolved = resolve_imports_for_index(
                &sub_val,
                &canonical,
                base,
                index,
                in_stack,
                import_cache,
              );
              in_stack.remove(&canonical);
              import_cache.insert(canonical, resolved.clone());
              return resolved;
            }
          }
          in_stack.remove(&canonical);
        }
      }
      val.clone()
    }
    Value::Object(map) => {
      let mut out = serde_json::Map::new();
      for (k, v) in map {
        out.insert(
          k.clone(),
          resolve_imports_for_index(v, current_file, base, index, in_stack, import_cache),
        );
      }
      Value::Object(out)
    }
    Value::Array(arr) => Value::Array(
      arr
        .iter()
        .map(|v| resolve_imports_for_index(v, current_file, base, index, in_stack, import_cache))
        .collect(),
    ),
    _ => val.clone(),
  }
}

fn collect_repo_manifests(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
  if depth > 8 {
    return;
  }
  let Ok(entries) = std::fs::read_dir(dir) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      let name = entry.file_name();
      if name == "@repo" {
        let m = path.join("manifest.clover.json");
        if m.exists() {
          out.push(m);
        }
      } else if name != ".git" && name != "target" && name != "node_modules" {
        collect_repo_manifests(&path, depth + 1, out);
      }
    }
  }
}

fn flatten_area_tree(prefix: &str, obj: &serde_json::Map<String, Value>, out: &mut Vec<String>) {
  for (key, val) in obj {
    let full = if prefix.is_empty() {
      key.clone()
    } else {
      format!("{prefix}.{key}")
    };
    out.push(full.clone());
    if let Some(child_obj) = val.as_object() {
      if !child_obj.is_empty() {
        flatten_area_tree(&full, child_obj, out);
      }
    }
  }
}

pub fn expand_base(id: &str, base: &str) -> String {
  if let Some(rest) = id.strip_prefix("@base.") {
    if !base.is_empty() {
      return format!("{base}.{rest}");
    }
  }
  id.to_string()
}

pub fn expand_ref(reference: &str, base: &str) -> String {
  if let Some(rest) = reference.strip_prefix("@core.") {
    format!("com.reboot-codes.clover.CORE.{rest}")
  } else {
    expand_base(reference, base)
  }
}

pub fn extract_import_path(text: &str) -> Option<String> {
  let idx = text.find("@import(")?;
  let after = &text[idx + 8..];
  let quote = after.chars().next()?;
  if quote != '\'' && quote != '"' {
    return None;
  }
  let rest = &after[1..];
  let end = rest.find(quote)?;
  Some(rest[..end].to_string())
}

fn extract_json_string_value(line: &str, key: &str) -> Option<String> {
  let key_idx = line.find(key)?;
  let after_key = &line[key_idx + key.len()..];
  let colon = after_key.find(':')?;
  let after_colon = after_key[colon + 1..].trim_start();
  let rest = after_colon.strip_prefix('"')?;
  let end = rest.find('"')?;
  Some(rest[..end].to_string())
}

fn find_line_for_key(raw: &str, key: &str) -> Option<u32> {
  let needle = format!("\"{key}\"");
  raw
    .lines()
    .enumerate()
    .find(|(_, line)| line.contains(&needle))
    .map(|(i, _)| i as u32)
}

fn find_symbol_location(
  root_manifest: &Path,
  key: &str,
  root_raw: &str,
) -> Option<(PathBuf, u32)> {
  if let Some(line) = find_line_for_key(root_raw, key) {
    return Some((root_manifest.to_path_buf(), line));
  }
  // Scan sibling/child .clover.json files under root_manifest's directory
  if let Some(dir) = root_manifest.parent() {
    let mut stack = vec![dir.to_path_buf()];
    let needle = format!("\"{key}\"");
    while let Some(d) = stack.pop() {
      let Ok(entries) = std::fs::read_dir(&d) else {
        continue;
      };
      for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
          let name = entry.file_name();
          if name != ".git" && name != "target" {
            stack.push(p);
          }
        } else if p.extension().and_then(|e| e.to_str()) == Some("json")
          && p.to_string_lossy().ends_with(".clover.json")
        {
          if let Ok(content) = std::fs::read_to_string(&p) {
            if let Some((i, _)) = content
              .lines()
              .enumerate()
              .find(|(_, l)| l.contains(&needle))
            {
              return Some((p, i as u32));
            }
          }
        }
      }
    }
  }
  None
}

fn default_humanoid_areas() -> Vec<String> {
  [
    "torso",
    "torso.core",
    "torso.core.back.spine.upper",
    "torso.core.back.spine.middle",
    "torso.core.back.spine.bottom",
    "torso.core.front",
    "torso.chest.front.right",
    "torso.chest.front.center",
    "torso.chest.front.left",
    "torso.chest.back.right",
    "torso.chest.back.center",
    "torso.chest.back.left",
    "torso.arms.right.shoulder",
    "torso.arms.right.biceps",
    "torso.arms.right.forearm",
    "torso.arms.right.hand",
    "torso.arms.left.shoulder",
    "torso.arms.left.biceps",
    "torso.arms.left.forearm",
    "torso.arms.left.hand",
    "torso.head",
    "torso.head.neck",
    "torso.head.face",
    "torso.head.face.jaw",
    "torso.head.face.mouth",
    "torso.head.face.nose",
    "torso.head.face.eyes.right.eye",
    "torso.head.face.eyes.right.eyelids.upper",
    "torso.head.face.eyes.right.eyelids.lower",
    "torso.head.face.eyes.right.eyebrow",
    "torso.head.face.eyes.left.eye",
    "torso.head.face.eyes.left.eyelids.upper",
    "torso.head.face.eyes.left.eyelids.lower",
    "torso.head.face.eyes.left.eyebrow",
    "torso.head.ears.right",
    "torso.head.ears.left",
    "torso.head.top",
    "torso.head.back",
    "pelvis.waist.left",
    "pelvis.waist.right",
    "pelvis.waist.upper",
    "pelvis.waist.lower",
    "pelvis.front.upper",
    "pelvis.front.lower",
    "pelvis.bottom",
    "pelvis.rear.right",
    "pelvis.rear.left",
    "legs.right.thigh",
    "legs.right.shin",
    "legs.right.foot",
    "legs.left.thigh",
    "legs.left.shin",
    "legs.left.foot",
  ]
  .into_iter()
  .map(|s| s.to_string())
  .collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_index_workspace_and_validate_extends() {
    let tmp = std::env::temp_dir().join(format!("clover_lsp_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("gestures")).unwrap();

    std::fs::write(
      tmp.join("manifest.clover.json"),
      r#"{
  "version": "1.0.0",
  "base": "com.example.fursona",
  "directory": {
    "gesture-packs": {
      "@base.default": {
        "gestures": "@import('./gestures/manifest.clover.json')"
      }
    }
  }
}"#,
    )
    .unwrap();

    let gestures_path = tmp.join("gestures").join("manifest.clover.json");
    let gestures_text = r#"{
  "@base.base_glow": {
    "name": "Base Glow",
    "configs": {
      "*": {
        "targets": {
          "torso.head.ears.*": { "@animation": { "type": "once", "duration": 500, "keyframes": [{ "r": 100 }] } }
        }
      }
    }
  },
  "@base.rave": {
    "name": "Rave",
    "extends": "@base.base_glow"
  }
}"#;
    std::fs::write(&gestures_path, gestures_text).unwrap();

    let mut idx = WorkspaceIndex::default();
    idx.rebuild(&[tmp.clone()], &LspSettings::default());

    assert!(idx.gestures.contains_key("com.example.fursona.base_glow"));
    assert!(idx.gestures.contains_key("com.example.fursona.rave"));

    let issues = validate_document(&gestures_path, gestures_text, &idx);
    assert!(issues.is_empty(), "expected no issues, got: {issues:?}");

    let _ = std::fs::remove_dir_all(&tmp);
  }
}
