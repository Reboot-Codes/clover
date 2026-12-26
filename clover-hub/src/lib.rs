#![recursion_limit = "512"]
#![feature(stmt_expr_attributes)]
#![feature(ascii_char)]
#![feature(trivial_bounds)]

pub mod logging;
pub mod server;
pub mod utils;

use clap::{
  Arg,
  Command,
};
use log::{
  info,
  warn,
};
use std::ffi::OsString;
use std::num::ParseIntError;
use std::time::Duration;
use tokio::time;
use tokio_util::sync::CancellationToken;

use crate::logging::setup_logging;
use crate::server::{
  run_standalone_service,
  server_main,
};

pub struct Empty {}

pub const DEFAULT_PORT_STR: &str = "6699";
pub const DEFAULT_PORT: u16 = 6699;

#[cfg(feature = "dhat-heap")]
pub static PROFILER: std::sync::Mutex<Option<dhat::Profiler>> = std::sync::Mutex::new(None);

pub fn cli() -> Command {
  Command::new("clover")
    .about("Central command and control for the Clover system.")
    .subcommand_required(true)
    .arg_required_else_help(true)
    .allow_external_subcommands(true)
    .subcommand(
      Command::new("run")
        .args_conflicts_with_subcommands(true)
        .flatten_help(true)
        .args(server_args())
        .subcommand(Command::new("server").args(server_args()))
        .subcommand(Command::new("warehouse").args(standalone_service_args()))
        .subcommand(Command::new("modman").args(standalone_service_args()))
        .subcommand(Command::new("renderer").args(standalone_service_args()))
        .subcommand(Command::new("inference_engine").args(standalone_service_args()))
        .subcommand(Command::new("inference-engine").args(standalone_service_args()))
        .subcommand(Command::new("appdaemon").args(standalone_service_args())),
    )
}

pub fn port_arg() -> Arg {
  Arg::new("port")
    .short('p')
    .long("port")
    .required(false)
    .default_value(DEFAULT_PORT_STR)
    .help(format!(
      "The port on the host to connect to if not on {}.",
      DEFAULT_PORT_STR
    ))
}

pub fn data_dir_arg() -> Arg {
  Arg::new("data_dir")
    .short('d')
    .long("data-dir")
    .required(false)
    .default_value("/opt/clover")
    .help("The data directory to use other than `/opt/clover`")
}

pub fn mirror_displays_arg() -> Arg {
  Arg::new("mirror_displays")
    .long("mirror-displays")
    .required(false)
    .action(clap::ArgAction::SetTrue)
    .help("Mirror proxied displays on desktop preview windows")
}

pub fn submissive_arg() -> Arg {
  Arg::new("submissive")
    .long("submissive")
    .required(false)
    .action(clap::ArgAction::SetTrue)
    .help("Run in submissive node mode, fetching compiled config from the Dominant Warehouse")
}

pub fn master_endpoint_arg() -> Arg {
  Arg::new("master_endpoint")
    .long("master-endpoint")
    .required(false)
    .help("Optional Zenoh endpoint of the Dominant node (e.g. tcp/192.168.1.10:6699)")
}

pub fn server_args() -> Vec<Arg> {
  vec![data_dir_arg(), port_arg(), mirror_displays_arg()]
}

pub fn standalone_service_args() -> Vec<Arg> {
  vec![
    data_dir_arg(),
    port_arg(),
    mirror_displays_arg(),
    submissive_arg(),
    master_endpoint_arg(),
  ]
}

pub fn unwrap_port_arg(arg: Result<u16, ParseIntError>) -> u16 {
  match arg {
    Ok(val) => val,
    Err(e) => {
      warn!(
        "User-provided port did not parse correctly, using default, due to:\n{}",
        e
      );
      DEFAULT_PORT
    }
  }
}

#[cfg(feature = "dhat-heap")]
pub fn flush_dhat_profiler() {
  std::thread::spawn(|| {
    log::info!("Taking DHAT profiler on dedicated OS thread...");
    if let Ok(mut guard) = PROFILER.lock() {
      if let Some(profiler) = guard.take() {
        log::info!("Dropping profiler (writing dhat-heap.json)...");
        drop(profiler);
        log::info!("dhat-heap.json successfully written!");
      }
    }
  });
}

pub fn get_signal_handle(
  big_boy_token: CancellationToken,
  cancellation_token: CancellationToken,
  server_token: Option<CancellationToken>,
) -> tokio::task::JoinHandle<()> {
  tokio::task::spawn(async move {
    tokio::select! {
        _ = cancellation_token.cancelled() => {
            log::debug!("Cancellation token cancelled, signal handle exiting.");
        }
        _ = wait_for_signal_impl(None) => {
            info!("Shutting down...");

            // Signal all services to start shutting down
            cancellation_token.cancel();

            // Now wait for server_token to confirm graceful cleanup finished,
            // OR a second ^C, OR a hard 45s timeout.
            tokio::select! {
                _ = wait_for_signal_impl(None) => {
                    warn!("Second interrupt received! Forcibly exiting!");
                    big_boy_token.cancel();
                },
                _ = tokio::time::sleep(Duration::from_secs(45)) => {
                    warn!("Shutdown timed out after 45s. Forcibly exiting!");
                    big_boy_token.cancel();
                },
                _ = async {
                    if let Some(token) = server_token {
                        token.cancelled().await;
                    } else {
                        // If no server token, just wait to be killed
                        std::future::pending::<()>().await;
                    }
                } => {
                    info!("Server confirmed all services cleanly stopped.");
                }
            }
        }
    }
  })
}

// taken from https://stackoverflow.com/questions/77585473/rust-tokio-how-to-handle-more-signals-than-just-sigint-i-e-sigquit#77591939
/// Waits for a signal that requests a graceful shutdown, like SIGTERM or SIGINT.
#[cfg(unix)]
pub async fn wait_for_signal_impl(server_token: Option<CancellationToken>) {
  use log::debug;
  use tokio::signal::unix::{
    signal,
    SignalKind,
  };

  // Infos here:
  // https://www.gnu.org/software/libc/manual/html_node/Termination-Signals.html
  let mut signal_terminate = signal(SignalKind::terminate()).unwrap();
  let mut signal_interrupt = signal(SignalKind::interrupt()).unwrap();
  let mut token_long = Default::default();

  tokio::select! {
    _ = signal_terminate.recv() => debug!("Received SIGTERM."),
    _ = signal_interrupt.recv() => debug!("Received SIGINT."),
    _ = async {
      match server_token {
        Some(token) => {
          token_long = token;
          token_long.cancelled().await;
        },
        None => {
          let mut interval = time::interval(Duration::from_millis(10));
          loop {
            interval.tick().await;
          }
        }
      }
    } => {}
  };
}

/// Waits for a signal that requests a graceful shutdown, Ctrl-C (SIGINT).
#[cfg(windows)]
pub async fn wait_for_signal_impl() {
  use tokio::signal::windows;

  // Infos here:
  // https://learn.microsoft.com/en-us/windows/console/handlerroutine
  let mut signal_c = windows::ctrl_c().unwrap();
  let mut signal_break = windows::ctrl_break().unwrap();
  let mut signal_close = windows::ctrl_close().unwrap();
  let mut signal_shutdown = windows::ctrl_shutdown().unwrap();

  tokio::select! {
    _ = signal_c.recv() => debug!("Received CTRL_C."),
    _ = signal_break.recv() => debug!("Received CTRL_BREAK."),
    _ = signal_close.recv() => debug!("Received CTRL_CLOSE."),
    _ = signal_shutdown.recv() => debug!("Received CTRL_SHUTDOWN."),
  };
}

/// Run the primary CloverHub process.
pub async fn run(big_boy_token: CancellationToken) {
  let matches = Box::leak(Box::new(cli().get_matches()));
  let subcommand = matches.subcommand();

  match subcommand {
    Some(("run", sub_matches)) => {
      let run_command = sub_matches.subcommand().unwrap_or(("server", sub_matches));
      match run_command {
        ("server", sub_matches) => {
          let logging_provider = setup_logging(true);

          info!("Starting CloverHub!");
          let from_server_token = CancellationToken::new();
          let server_cancellation_token_clone = from_server_token.clone();
          let cancellation_token = CancellationToken::new();
          let data_dir = sub_matches
            .get_one::<String>("data_dir")
            .expect("Default set in Clap.");
          let port = unwrap_port_arg(
            sub_matches
              .get_one::<String>("port")
              .expect("Default provided in Clap.")
              .parse::<u16>(),
          );
          let mirror_displays = sub_matches.get_flag("mirror_displays");

          info!("Running Backend Server...");
          let server_token = cancellation_token.clone();
          let server_handle = tokio::task::spawn(async move {
            server_main(
              data_dir,
              port,
              mirror_displays,
              server_token,
              from_server_token,
            )
            .await;
          });

          let signal_handle = get_signal_handle(
            big_boy_token.clone(),
            cancellation_token,
            Some(server_cancellation_token_clone),
          );

          tokio::select! {
            _ = server_handle => {
              info!("Server completed exit.");
            }
            _ = signal_handle => {}
          }

          info!("Exiting...");
          let _ = logging_provider.shutdown();

          // FLUSH DHAT BEFORE EXIT(0), OR JUST RETURN NATURALLY:
          #[cfg(feature = "dhat-heap")]
          {
            if let Ok(mut guard) = PROFILER.lock() {
              if let Some(profiler) = guard.take() {
                log::info!("Dropping profiler (writing dhat-heap.json)...");
                drop(profiler);
                log::info!("dhat-heap.json successfully written!");
              }
            }
          }

          return;
        }
        (name, sub_matches)
          if matches!(
            name,
            "warehouse" | "modman" | "renderer" | "inference_engine" | "inference-engine" | "appdaemon"
          ) =>
        {
          let logging_provider = setup_logging(true);
          info!("Starting CloverHub standalone service `{name}`!");
          let from_server_token = CancellationToken::new();
          let server_cancellation_token_clone = from_server_token.clone();
          let cancellation_token = CancellationToken::new();
          let data_dir = sub_matches
            .get_one::<String>("data_dir")
            .expect("Default set in Clap.");
          let port = unwrap_port_arg(
            sub_matches
              .get_one::<String>("port")
              .expect("Default provided in Clap.")
              .parse::<u16>(),
          );
          let mirror_displays = sub_matches.get_flag("mirror_displays");
          let submissive = sub_matches.get_flag("submissive");
          let master_endpoint = sub_matches.get_one::<String>("master_endpoint").cloned();

          let svc_name = name.to_string();
          let server_token = cancellation_token.clone();
          let server_handle = tokio::task::spawn(async move {
            run_standalone_service(
              &svc_name,
              data_dir,
              port,
              mirror_displays,
              submissive,
              master_endpoint,
              server_token,
              from_server_token,
            )
            .await;
          });

          let signal_handle = get_signal_handle(
            big_boy_token.clone(),
            cancellation_token,
            Some(server_cancellation_token_clone),
          );

          tokio::select! {
            _ = server_handle => {
              info!("Standalone service `{name}` completed exit.");
            }
            _ = signal_handle => {}
          }

          let _ = logging_provider.shutdown();
          return;
        }
        (name, _) => {
          unreachable!("Unsupported subcommand `{name}`")
        }
      }
    }
    Some((ext, sub_matches)) => {
      let args = sub_matches
        .get_many::<OsString>("")
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
      println!("Calling out to {ext:?} with {args:?}");
    }
    _ => unreachable!(), // If all subcommands are defined above, anything else is unreachable!()
  }
}
