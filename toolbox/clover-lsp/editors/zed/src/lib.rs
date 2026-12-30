use zed_extension_api::{
  self as zed,
  settings::LspSettings,
  LanguageServerId,
  Result,
};

struct CloverExtension;

impl zed::Extension for CloverExtension {
  fn new() -> Self {
    Self
  }

  fn language_server_command(
    &mut self,
    language_server_id: &LanguageServerId,
    worktree: &zed::Worktree,
  ) -> Result<zed::Command> {
    if let Ok(lsp_settings) = LspSettings::for_worktree(language_server_id.as_ref(), worktree) {
      if let Some(binary) = lsp_settings.binary {
        if let Some(path) = binary.path {
          return Ok(zed::Command {
            command: path,
            args: binary.arguments.unwrap_or_default(),
            env: Default::default(),
          });
        }
      }
    }

    let path = worktree
      .which("clover-lsp")
      .or_else(|| {
        let env = worktree.shell_env();
        let home = env.iter().find(|(k, _)| k == "HOME").map(|(_, v)| v.as_str())?;
        for rel in [".local/bin/clover-lsp", ".cargo/bin/clover-lsp"] {
          let candidate = format!("{home}/{rel}");
          if std::path::Path::new(&candidate).exists() {
            return Some(candidate);
          }
        }
        None
      })
      .ok_or_else(|| {
        "clover-lsp binary not found on PATH or in ~/.local/bin (run `./toolbox/clover-lsp/install-local.sh`)"
          .to_string()
      })?;

    Ok(zed::Command {
      command: path,
      args: Vec::new(),
      env: Default::default(),
    })
  }

  fn language_server_initialization_options(
    &mut self,
    language_server_id: &LanguageServerId,
    worktree: &zed::Worktree,
  ) -> Result<Option<zed::serde_json::Value>> {
    let settings = LspSettings::for_worktree(language_server_id.as_ref(), worktree)
      .ok()
      .and_then(|s| s.initialization_options);
    Ok(settings)
  }
}

zed::register_extension!(CloverExtension);
