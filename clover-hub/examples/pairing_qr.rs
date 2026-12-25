//! Prints a `clover-hub://pair` URI and terminal QR code from the compiled
//! layered Warehouse configuration (`config.json` + `./config.d/patch-*.json`).
//!
//! Usage:
//! `cargo run -p clover-hub --example pairing_qr -- [--data-dir /opt/clover] [--port 6699] [--endpoint tcp/192.168.1.10:6699]`

use clap::Parser;
use clover_hub::server::warehouse::{
  auth::{
    build_pairing_uri,
    detect_local_zenoh_endpoints,
    render_pairing_qr_terminal,
  },
  config::models::Config,
};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(about = "Print a Spanner Configurator pairing QR code from compiled CloverHub config")]
struct Args {
  /// CloverHub data directory containing `config.json` and `config.d/`.
  #[arg(short = 'd', long = "data-dir", default_value = "/opt/clover")]
  data_dir: PathBuf,
  /// Zenoh router port.
  #[arg(short = 'p', long = "port", default_value_t = 6699)]
  port: u16,
  /// Optional explicit Zenoh endpoint(s) to embed instead of auto-detecting LAN IPs.
  #[arg(short = 'e', long = "endpoint")]
  endpoints: Vec<String>,
}

fn main() -> anyhow::Result<()> {
  let args = Args::parse();
  let config_path = args.data_dir.join("config.json");
  let (cfg, _, imported) = carbon_composition::config::load_layered_config::<Config>(&config_path)?;

  let endpoints = if args.endpoints.is_empty() {
    detect_local_zenoh_endpoints(args.port)
  } else {
    args.endpoints
  };

  let uri = build_pairing_uri(
    &cfg.instance_id,
    &cfg.primary_api_key,
    &endpoints,
    cfg.instance_name.as_deref(),
  );
  let qr = render_pairing_qr_terminal(&uri)?;

  println!("Instance ID : {}", cfg.instance_id);
  if let Some(name) = &cfg.instance_name {
    println!("Name        : {name}");
  }
  println!("Loaded files: {} (+ {} patch file(s))", config_path.display(), imported.len());
  println!("Pairing URI : {uri}\n");
  println!("{qr}");
  Ok(())
}
