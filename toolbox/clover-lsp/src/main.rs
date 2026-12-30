//! `clover-lsp` — Language Server for Clover `*.clover.json` manifests.

mod indexer;
mod lsp;
mod rustdoc;

#[tokio::main]
async fn main() {
  if let Err(e) = lsp::run_stdio_server().await {
    eprintln!("clover-lsp error: {e}");
    std::process::exit(1);
  }
}
