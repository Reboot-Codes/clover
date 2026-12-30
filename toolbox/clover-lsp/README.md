# `clover-lsp` — Clover Manifest Language Server

Language Server Protocol (`stdio`) server for authoring `*.clover.json` manifests, gesture packs, and archetype definitions.

## Features
- **Workspace & `@import` indexing:** Resolves `manifest.clover.json` (or configured `rootManifest`) and recursive `@import('./...')` sub-manifests, plus scans `/opt/clover/repos/**/@repo` (or `CLOVER_REPOS_DIR` / `reposDir`).
- **Diagnostics:** Lenient JSONC syntax validation (`serde_json_lenient`), missing `@import` targets, unresolved `extends` references, and `extends` cycle detection.
- **Autocomplete:** `@import(...)` relative files, `extends` gesture IDs (`@core.*`, `@base.*`, RFQDN), archetype IDs, body area paths, `#type` component selectors (`#neopixels`, `#rgb`, etc.), and `@animation` / `@filter` keys.
- **Go-to-Definition & Hover:** Jump to `@import` target files or `extends` parent gestures, and hover manifest keys to view `carbon-composition` rustdoc comments with links to the published Rustdocs (`https://clover.recorp.cc/rust/...`).

---

## 1. Install the `clover-lsp` Binary

### Option A: Nix Flake (Recommended on NixOS / Nix)
```bash
# Build and install into ~/.local/bin/clover-lsp:
./toolbox/clover-lsp/install-local.sh

# Or build / install via Nix directly:
nix build .#clover-lsp
nix profile install .#clover-lsp
```
You can also add `inputs.clover.packages.${system}.clover-lsp` to `home.packages` or `environment.systemPackages`.

### Option B: Cargo / Dev Shell
```bash
# Fast incremental build using direnv/Cargo into ~/.local/bin/clover-lsp:
./toolbox/clover-lsp/install-dev.sh

# Or install via Cargo directly:
cargo install --path toolbox/clover-lsp
```

---

## 2. Editor Setup & Packaging

### VS Code / Antigravity IDE / VSCodium

#### Option 1: Extension (Automatic)
Source: `toolbox/clover-lsp/editors/vscode/`

Compile and package into a `.vsix`:
```bash
cd toolbox/clover-lsp/editors/vscode
npm install
npm run compile
npm run package
# Produces clover-manifest-lsp-0.1.0.vsix
```

Install the `.vsix`:
```bash
# VS Code:
code --install-extension clover-manifest-lsp-0.1.0.vsix

# Antigravity IDE:
agy --install-extension clover-manifest-lsp-0.1.0.vsix
```
*(Or use **Extensions: Install from VSIX...** in the Command Palette.)*

Publish to Open VSX / VS Code Marketplace:
```bash
# Open VSX (VSCodium / Antigravity):
OVSX_PAT=<your-token> npm run publish:ovsx

# VS Code Marketplace:
VSCE_PAT=<your-token> npm run publish:vscode
```

#### Option 2: Manual Configuration (`settings.json`)
If you are configuring `cloverLsp.*` paths or associating `*.clover.json` with JSONC manually in `settings.json`:
```json
{
  "files.associations": {
    "*.clover.json": "jsonc"
  },
  "cloverLsp.serverPath": "~/.local/bin/clover-lsp",
  "cloverLsp.rootManifest": "",
  "cloverLsp.reposDir": "/opt/clover/repos",
  "cloverLsp.hubEndpoint": "",
  "cloverLsp.docsBaseUrl": "https://clover.recorp.cc/rust"
}
```
*(Or use `"cloverLsp.serverPath": "clover-lsp"` if `~/.local/bin` / `~/.cargo/bin` is on your `$PATH`.)*

### Zed

> **Important:** Zed does **not** allow registering an arbitrary unknown LSP purely in `settings.json`—you must install the Zed extension (`toolbox/clover-lsp/editors/zed`) first. Without the extension installed, Zed will report `"Property clover-lsp is not allowed"` and will not start `clover-lsp`.

#### Option 1: Zed Extension (Automatic)
Source: `toolbox/clover-lsp/editors/zed/` (`extension.toml` + `zed_extension_api` Rust crate).

1. Install `clover-lsp` via `./toolbox/clover-lsp/install-local.sh` (installs to `~/.local/bin/clover-lsp`), `nix profile install .#clover-lsp`, or `cargo install --path toolbox/clover-lsp`. The extension checks `$PATH`, `~/.local/bin/clover-lsp`, and `~/.cargo/bin/clover-lsp`.
2. Ensure the `wasm32-wasip2` (or `wasm32-wasip1` on older Zed) Rust target is installed (`rustup target add wasm32-wasip2`, or included in `rust-toolchain.toml`).
3. In Zed, open the Command Palette (`Cmd/Ctrl+Shift+P`), run **`zed: install dev extension`**, and select `toolbox/clover-lsp/editors/zed`.
4. Map `*.clover.json` to `JSONC` in `~/.config/zed/settings.json`:
   ```json
   {
     "file_types": {
       "JSONC": ["*.clover.json"]
     },
     "languages": {
       "JSONC": {
         "language_servers": ["clover-lsp", "!json-language-server", "..."]
       }
     }
   }
   ```

#### Option 2: Extension Overrides (`~/.config/zed/settings.json`)
Once the Zed extension is installed, you can override the binary path (use an **absolute path**, not `~`) or pass `initialization_options`:
*(Note: Zed's built-in `settings.json` JSON schema may still show a cosmetic `"Property clover-lsp is not allowed"` squiggle for custom extension IDs, even though the extension reads the block.)*
```json
{
  "lsp": {
    "clover-lsp": {
      "binary": {
        "path": "/home/<user>/.local/bin/clover-lsp",
        "arguments": []
      },
      "initialization_options": {
        "reposDir": "/opt/clover/repos",
        "docsBaseUrl": "https://clover.recorp.cc/rust"
      }
    }
  }
}
```

### Neovim (`init.lua`)
```lua
vim.api.nvim_create_autocmd({ "BufReadPost", "BufNewFile" }, {
  pattern = "*.clover.json",
  callback = function(args)
    vim.lsp.start({
      name = "clover-lsp",
      cmd = { "clover-lsp" },
      root_dir = vim.fs.root(args.buf, { "manifest.clover.json", ".git" }),
      init_options = {
        reposDir = "/opt/clover/repos",
        docsBaseUrl = "https://clover.recorp.cc/rust",
        -- rootManifest = "/path/to/manifest.clover.json",
        -- hubEndpoint = "tcp/127.0.0.1:7447",
      },
    })
  end,
})
```

---

## 3. Live CloverHub Connection

You can point `clover-lsp` at a running `clover-hub` Zenoh router endpoint (for example, `tcp/127.0.0.1:7447` locally or `tcp/<hub-ip>:7447` on your suit/network) so the LSP can connect to a live hub instance for component discovery:

- **VS Code / Antigravity (`settings.json`):**
  ```json
  {
    "cloverLsp.hubEndpoint": "tcp/127.0.0.1:7447"
  }
  ```
- **Zed (`~/.config/zed/settings.json`):**
  ```json
  {
    "lsp": {
      "clover-lsp": {
        "initialization_options": {
          "reposDir": "/opt/clover/repos",
          "docsBaseUrl": "https://clover.recorp.cc/rust",
          "hubEndpoint": "tcp/127.0.0.1:7447"
        }
      }
    }
  }
  ```
- **Neovim (`init.lua`):** Uncomment `hubEndpoint = "tcp/127.0.0.1:7447"` in `init_options`.

> **Note:** `hubEndpoint` is wired through `LspSettings` and all three editor clients; live Zenoh querying against ModMan to populate `live_components` is scaffolded and ready to be hooked up alongside `carbon-steel`.
