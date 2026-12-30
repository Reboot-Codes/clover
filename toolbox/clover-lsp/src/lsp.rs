//! Zero-dependency stdio JSON-RPC 2.0 Language Server for Clover manifests.

use std::{
  collections::HashMap,
  path::{
    Path,
    PathBuf,
  },
};

use serde_json::{
  json,
  Value,
};
use tokio::io::{
  AsyncBufReadExt,
  AsyncReadExt,
  AsyncWriteExt,
  BufReader,
};

use crate::{
  indexer::{
    extract_import_path,
    validate_document,
    LspSettings,
    WorkspaceIndex,
  },
  rustdoc::{
    RustdocIndex,
    DEFAULT_DOCS_BASE_URL,
  },
};

#[derive(Default)]
pub struct LspState {
  pub workspace_roots: Vec<PathBuf>,
  pub settings: LspSettings,
  pub documents: HashMap<String, String>,
  pub index: WorkspaceIndex,
  pub rustdocs: RustdocIndex,
}

pub async fn run_stdio_server() -> Result<(), Box<dyn std::error::Error>> {
  let stdin = tokio::io::stdin();
  let mut stdout = tokio::io::stdout();
  let mut reader = BufReader::new(stdin);
  let mut state = LspState::default();

  loop {
    let Some(msg) = read_lsp_message(&mut reader).await? else {
      break;
    };

    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    match method {
      "initialize" => {
        if let Some(roots) = params.get("workspaceFolders").and_then(|v| v.as_array()) {
          for wf in roots {
            if let Some(uri) = wf.get("uri").and_then(|v| v.as_str()) {
              if let Some(p) = uri_to_path(uri) {
                state.workspace_roots.push(p);
              }
            }
          }
        } else if let Some(root_uri) = params.get("rootUri").and_then(|v| v.as_str()) {
          if let Some(p) = uri_to_path(root_uri) {
            state.workspace_roots.push(p);
          }
        }

        if let Some(init_opts) = params.get("initializationOptions") {
          if let Ok(settings) = serde_json::from_value::<LspSettings>(init_opts.clone()) {
            state.settings = settings;
          }
        }

        state.index.rebuild(&state.workspace_roots, &state.settings);
        let docs_url = state
          .settings
          .docs_base_url
          .as_deref()
          .unwrap_or(DEFAULT_DOCS_BASE_URL);
        state.rustdocs = RustdocIndex::from_embedded(docs_url);

        let result = json!({
          "capabilities": {
            "textDocumentSync": 1,
            "completionProvider": {
              "resolveProvider": false,
              "triggerCharacters": ["\"", ".", "@", "#", "'", "/"]
            },
            "hoverProvider": true,
            "definitionProvider": true
          },
          "serverInfo": {
            "name": "clover-lsp",
            "version": env!("CARGO_PKG_VERSION")
          }
        });
        if let Some(req_id) = id {
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": result }),
          )
          .await?;
        }
      }
      "initialized" => {}
      "workspace/didChangeConfiguration" => {
        if let Some(settings_val) = params.get("settings").and_then(|s| s.get("cloverLsp").or(Some(s))) {
          if let Ok(settings) = serde_json::from_value::<LspSettings>(settings_val.clone()) {
            state.settings = settings;
            state.index.rebuild(&state.workspace_roots, &state.settings);
        let docs_url = state
          .settings
          .docs_base_url
          .as_deref()
          .unwrap_or(DEFAULT_DOCS_BASE_URL);
        state.rustdocs = RustdocIndex::from_embedded(docs_url);
          }
        }
      }
      "textDocument/didOpen" => {
        if let Some(td) = params.get("textDocument") {
          if let (Some(uri), Some(text)) = (
            td.get("uri").and_then(|v| v.as_str()),
            td.get("text").and_then(|v| v.as_str()),
          ) {
            state.documents.insert(uri.to_string(), text.to_string());
            publish_diagnostics(&mut stdout, uri, text, &state.index).await?;
          }
        }
      }
      "textDocument/didChange" => {
        if let Some(uri) = params
          .get("textDocument")
          .and_then(|t| t.get("uri"))
          .and_then(|v| v.as_str())
        {
          if let Some(text) = params
            .get("contentChanges")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.last())
            .and_then(|c| c.get("text"))
            .and_then(|v| v.as_str())
          {
            state.documents.insert(uri.to_string(), text.to_string());
            publish_diagnostics(&mut stdout, uri, text, &state.index).await?;
          }
        }
      }
      "textDocument/didSave" => {
        state.index.rebuild(&state.workspace_roots, &state.settings);
        let docs_url = state
          .settings
          .docs_base_url
          .as_deref()
          .unwrap_or(DEFAULT_DOCS_BASE_URL);
        state.rustdocs = RustdocIndex::from_embedded(docs_url);
        if let Some(uri) = params
          .get("textDocument")
          .and_then(|t| t.get("uri"))
          .and_then(|v| v.as_str())
        {
          if let Some(text) = state.documents.get(uri) {
            publish_diagnostics(&mut stdout, uri, text, &state.index).await?;
          }
        }
      }
      "textDocument/completion" => {
        if let Some(req_id) = id {
          let items = handle_completion(&params, &state);
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": items }),
          )
          .await?;
        }
      }
      "textDocument/hover" => {
        if let Some(req_id) = id {
          let hover = handle_hover(&params, &state);
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": hover }),
          )
          .await?;
        }
      }
      "textDocument/definition" => {
        if let Some(req_id) = id {
          let def = handle_definition(&params, &state);
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": def }),
          )
          .await?;
        }
      }
      "shutdown" => {
        if let Some(req_id) = id {
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": Value::Null }),
          )
          .await?;
        }
      }
      "exit" => break,
      _ => {
        if let Some(req_id) = id {
          write_lsp_message(
            &mut stdout,
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": Value::Null }),
          )
          .await?;
        }
      }
    }
  }

  Ok(())
}

async fn publish_diagnostics(
  stdout: &mut tokio::io::Stdout,
  uri: &str,
  text: &str,
  index: &WorkspaceIndex,
) -> Result<(), Box<dyn std::error::Error>> {
  let path = uri_to_path(uri).unwrap_or_else(|| PathBuf::from(uri));
  let issues = validate_document(&path, text, index);
  let diags: Vec<Value> = issues
    .into_iter()
    .map(|d| {
      json!({
        "range": {
          "start": { "line": d.line, "character": d.col },
          "end": { "line": d.line, "character": d.col + 1 }
        },
        "severity": if d.is_warning { 2 } else { 1 },
        "source": "clover-lsp",
        "message": d.message
      })
    })
    .collect();

  write_lsp_message(
    stdout,
    &json!({
      "jsonrpc": "2.0",
      "method": "textDocument/publishDiagnostics",
      "params": { "uri": uri, "diagnostics": diags }
    }),
  )
  .await
}

fn handle_completion(params: &Value, state: &LspState) -> Vec<Value> {
  let Some((uri, line_text, col)) = extract_cursor_line(params, &state.documents) else {
    return Vec::new();
  };
  let prefix = &line_text[..col.min(line_text.len())];
  let file_path = uri_to_path(&uri).unwrap_or_default();

  // 1. @import('./...') file path completions
  if prefix.contains("@import(") {
    let dir = file_path.parent().unwrap_or_else(|| Path::new("."));
    return list_clover_files_relative(dir)
      .into_iter()
      .map(|rel| {
        json!({
          "label": rel,
          "kind": 17, // File
          "detail": "Clover sub-manifest"
        })
      })
      .collect();
  }

  // 2. "extends": "..." gesture completions
  if prefix.contains("\"extends\"") {
    let base = state.index.base_for_file(&file_path).unwrap_or_default();
    return state
      .index
      .gestures
      .values()
      .map(|g| {
        let label = if let Some(rest) = g.fqdn.strip_prefix("com.reboot-codes.clover.CORE.") {
          format!("@core.{rest}")
        } else if !base.is_empty() && g.fqdn.starts_with(&base) {
          format!("@base.{}", g.fqdn.trim_start_matches(&base).trim_start_matches('.'))
        } else {
          g.fqdn.clone()
        };
        json!({
          "label": label,
          "kind": 3, // Function/Gesture
          "detail": g.name.clone().unwrap_or_else(|| g.fqdn.clone())
        })
      })
      .collect();
  }

  // 3. Component-type selector shorthand after `#`
  if prefix.contains('#') {
    let types = [
      ("neopixels", "NeoPixel / addressable LED strip"),
      ("rgb", "RGB indicator LED"),
      ("dimmer", "Single-channel dimmer LED"),
      ("binary", "On/off binary indicator"),
      ("indicator", "Any indicator component"),
      ("speaker", "Audio output / speaker"),
      ("movement", "Any movement actuator"),
      ("1dof", "1-DOF actuator"),
      ("2dof", "2-DOF actuator"),
      ("3dof", "3-DOF actuator"),
      ("6dof", "6-DOF actuator"),
    ];
    return types
      .into_iter()
      .map(|(t, desc)| {
        json!({
          "label": t,
          "kind": 12, // Value
          "detail": desc
        })
      })
      .collect();
  }

  // 4. Area & archetype completions + Clover directive keywords
  let mut items = Vec::new();
  for area in state.index.all_known_areas() {
    items.push(json!({
      "label": area,
      "kind": 14, // Keyword / Area
      "detail": "Body area target"
    }));
  }
  for arch in state.index.archetypes.keys() {
    let label = if let Some(rest) = arch.strip_prefix("com.reboot-codes.clover.CORE.") {
      format!("@core.{rest}")
    } else {
      arch.clone()
    };
    items.push(json!({
      "label": label,
      "kind": 7, // Class / Archetype
      "detail": format!("Archetype ({arch})")
    }));
  }
  for (kw, desc) in [
    ("@animation", "Keyframe animation block"),
    ("@filter", "Component type filter for area target"),
    ("@import('./manifest.clover.json')", "Import another Clover manifest"),
    ("extends", "Inherit targets/animations from parent gesture"),
    ("fill_mode", "LED strip fill mode: start | end | both_ends | center"),
    ("gamut", "Static color cycle array for NeoPixel strips"),
    ("keyframes", "Animation keyframe array"),
  ] {
    items.push(json!({
      "label": kw,
      "kind": 15, // Snippet
      "detail": desc
    }));
  }
  items
}

fn handle_hover(params: &Value, state: &LspState) -> Value {
  let Some((uri, line_text, col)) = extract_cursor_line(params, &state.documents) else {
    return Value::Null;
  };
  let Some(token) = quoted_token_at(&line_text, col) else {
    return Value::Null;
  };
  let file_path = uri_to_path(&uri).unwrap_or_default();

  if let Some(g) = state.index.resolve_gesture_ref(&token, &file_path) {
    let mut md = format!("**Gesture:** `{}`", g.fqdn);
    if let Some(ref name) = g.name {
      md.push_str(&format!(" — {name}"));
    }
    if let Some(ref ext) = g.extends {
      md.push_str(&format!("\n\nExtends: `{ext}`"));
    }
    if !g.areas.is_empty() {
      md.push_str(&format!("\n\nTargets: `{}`", g.areas.join("`, `")));
    }
    if token.starts_with("@base.") || token.starts_with("@core.") {
      md.push_str(&format!(
        "\n\n---\n\n*ID syntax:* `{token}` expands to `{}`.",
        g.fqdn
      ));
    }
    return json!({ "contents": { "kind": "markdown", "value": md } });
  }

  if let Some(entries) = state.rustdocs.lookup(&token) {
    let doc_text = state.documents.get(&uri).map(|s| s.as_str()).unwrap_or("");
    let best = pick_best_rustdoc(entries, doc_text, &file_path);
    let field_label = best
      .field_name
      .as_deref()
      .map(|f| format!("`{}::{}`", best.struct_name, f))
      .unwrap_or_else(|| format!("`{}`", best.struct_name));
    let md = format!(
      "**{}** ({})\n\n{}\n\n[View Rustdocs]({})",
      best.json_key, field_label, best.doc, best.docs_url
    );
    return json!({
      "contents": {
        "kind": "markdown",
        "value": md
      }
    });
  }

  if looks_like_clover_id(&token) {
    let base = state.index.base_for_file(&file_path).unwrap_or_default();
    let expanded = crate::indexer::expand_ref(&token, &base);
    let md = format!(
      "**Clover ID** (`{token}` → `{expanded}`)\n\n\
       - **Reverse-FQDN:** `com.<org>.<repo>.<item>`\n\
       - **`@base.<id>`:** Expands using this repo's root `\"base\"` (`{}`)\n\
       - **`@core.<id>`:** References `com.reboot-codes.clover.CORE.<id>`",
      if base.is_empty() { "<unset>" } else { &base }
    );
    return json!({
      "contents": {
        "kind": "markdown",
        "value": md
      }
    });
  }

  Value::Null
}

fn looks_like_clover_id(token: &str) -> bool {
  token.starts_with("@base.")
    || token.starts_with("@core.")
    || (token.contains('.')
      && !token.starts_with("./")
      && !token.starts_with("../")
      && !token.ends_with(".json")
      && !token.contains('*')
      && token.split('.').count() >= 3)
}

fn pick_best_rustdoc<'a>(
  entries: &'a [crate::rustdoc::RustdocEntry],
  doc_text: &str,
  file_path: &Path,
) -> &'a crate::rustdoc::RustdocEntry {
  if entries.len() == 1 {
    return &entries[0];
  }
  let path_str = file_path.to_string_lossy();
  let in_application = path_str.contains("applications")
    || doc_text.contains("\"containers\"")
    || doc_text.contains("\"intents\"")
    || doc_text.contains("\"build\"");
  let in_module = path_str.contains("modules")
    || doc_text.contains("\"location\"")
    || doc_text.contains("\"internal\"");
  let in_gesture = path_str.contains("gesture")
    || doc_text.contains("\"@animation\"")
    || doc_text.contains("\"configs\"")
    || doc_text.contains("\"targets\"");
  let in_manifest_root = doc_text.contains("\"directory\"") && doc_text.contains("\"version\"");

  entries
    .iter()
    .max_by_key(|e| {
      let mut score = 0i32;
      if in_application
        && matches!(
          e.struct_name.as_str(),
          "RawApplicationSpec" | "RawContainerSpec" | "RawBuildConfig" | "RawRepoCreds"
        )
      {
        score += 20;
      }
      if in_module && e.struct_name == "RawModuleSpec" {
        score += 20;
      }
      if in_gesture
        && matches!(
          e.struct_name.as_str(),
          "RawDynamicGestureSpec"
            | "RawArchetypeTargetSpec"
            | "RawAreaTargetSpec"
            | "RawAnimationSpec"
            | "RawGesturePackSpec"
        )
      {
        score += 15;
      }
      if in_manifest_root && matches!(e.struct_name.as_str(), "ManifestSpec" | "RawDirectorySpec")
      {
        score += 25;
      }
      score
    })
    .unwrap_or(&entries[0])
}

fn handle_definition(params: &Value, state: &LspState) -> Value {
  let Some((uri, line_text, col)) = extract_cursor_line(params, &state.documents) else {
    return Value::Null;
  };
  let file_path = uri_to_path(&uri).unwrap_or_default();

  if let Some(rel) = extract_import_path(&line_text) {
    let target = file_path
      .parent()
      .unwrap_or_else(|| Path::new("."))
      .join(rel);
    if target.exists() {
      let target_uri = path_to_uri(&target.canonicalize().unwrap_or(target));
      return json!({
        "uri": target_uri,
        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }
      });
    }
  }

  if let Some(token) = quoted_token_at(&line_text, col) {
    if let Some(g) = state.index.resolve_gesture_ref(&token, &file_path) {
      return json!({
        "uri": path_to_uri(&g.source_file),
        "range": {
          "start": { "line": g.line, "character": 0 },
          "end": { "line": g.line, "character": 0 }
        }
      });
    }
  }

  Value::Null
}

fn extract_cursor_line(
  params: &Value,
  documents: &HashMap<String, String>,
) -> Option<(String, String, usize)> {
  let uri = params
    .get("textDocument")
    .and_then(|t| t.get("uri"))
    .and_then(|v| v.as_str())?
    .to_string();
  let line = params
    .get("position")
    .and_then(|p| p.get("line"))
    .and_then(|v| v.as_u64())? as usize;
  let col = params
    .get("position")
    .and_then(|p| p.get("character"))
    .and_then(|v| v.as_u64())? as usize;
  let text = documents.get(&uri)?;
  let line_text = text.lines().nth(line)?.to_string();
  Some((uri, line_text, col))
}

fn quoted_token_at(line: &str, col: usize) -> Option<String> {
  let bytes = line.as_bytes();
  let pos = col.min(bytes.len());
  let start = bytes[..pos].iter().rposition(|&b| b == b'"')?;
  let end_rel = bytes[start + 1..].iter().position(|&b| b == b'"')?;
  Some(line[start + 1..start + 1 + end_rel].to_string())
}

fn list_clover_files_relative(dir: &Path) -> Vec<String> {
  let mut out = Vec::new();
  let Ok(entries) = std::fs::read_dir(dir) else {
    return out;
  };
  for entry in entries.flatten() {
    let p = entry.path();
    let name = entry.file_name().to_string_lossy().to_string();
    if p.is_dir() && name != ".git" && name != "target" {
      if p.join("manifest.clover.json").exists() {
        out.push(format!("./{name}/manifest.clover.json"));
      }
    } else if name.ends_with(".clover.json") {
      out.push(format!("./{name}"));
    }
  }
  out.sort();
  out
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
  uri.strip_prefix("file://").map(PathBuf::from)
}

fn path_to_uri(path: &Path) -> String {
  format!("file://{}", path.to_string_lossy())
}

async fn read_lsp_message<R: tokio::io::AsyncBufRead + Unpin>(
  reader: &mut R,
) -> Result<Option<Value>, Box<dyn std::error::Error>> {
  let mut content_length: Option<usize> = None;
  let mut line = String::new();

  loop {
    line.clear();
    let n = reader.read_line(&mut line).await?;
    if n == 0 {
      return Ok(None);
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
      break;
    }
    if let Some(len_str) = trimmed.strip_prefix("Content-Length:") {
      content_length = len_str.trim().parse::<usize>().ok();
    }
  }

  let Some(len) = content_length else {
    return Ok(None);
  };
  let mut buf = vec![0u8; len];
  reader.read_exact(&mut buf).await?;
  let val = serde_json::from_slice::<Value>(&buf)?;
  Ok(Some(val))
}

async fn write_lsp_message(
  stdout: &mut tokio::io::Stdout,
  payload: &Value,
) -> Result<(), Box<dyn std::error::Error>> {
  let body = serde_json::to_vec(payload)?;
  let header = format!("Content-Length: {}\r\n\r\n", body.len());
  stdout.write_all(header.as_bytes()).await?;
  stdout.write_all(&body).await?;
  stdout.flush().await?;
  Ok(())
}
