pub mod app;
pub mod client;
pub mod presets;
pub mod views;

pub use app::{
  CloverTuiApp,
  TuiRunMode,
};

use std::io;
use tracing::instrument;

#[cfg(unix)]
pub struct StderrSilencer {
  saved_fd: i32,
}

#[cfg(unix)]
impl StderrSilencer {
  pub fn silence() -> Option<Self> {
    unsafe {
      let saved = libc::dup(2);
      if saved < 0 {
        return None;
      }
      let dev_null = libc::open(b"/dev/null\0".as_ptr() as *const libc::c_char, libc::O_WRONLY);
      if dev_null < 0 {
        libc::close(saved);
        return None;
      }
      libc::dup2(dev_null, 2);
      libc::close(dev_null);
      Some(Self { saved_fd: saved })
    }
  }
}

#[cfg(unix)]
impl Drop for StderrSilencer {
  fn drop(&mut self) {
    unsafe {
      libc::dup2(self.saved_fd, 2);
      libc::close(self.saved_fd);
    }
  }
}

use std::io::Write;

/// Restores the terminal to its original state, cleanly disabling mouse capture,
/// restoring alternate screen, disabling raw mode, and showing cursor.
pub fn restore_terminal() {
  let mut stdout = std::io::stdout();
  let _ = ratatui::crossterm::execute!(
    stdout,
    ratatui::crossterm::event::DisableMouseCapture,
    ratatui::crossterm::terminal::LeaveAlternateScreen,
    ratatui::crossterm::cursor::Show
  );
  let _ = ratatui::crossterm::terminal::disable_raw_mode();
  let _ = stdout.flush();
  ratatui::restore();
}

/// RAII guard ensuring terminal is always restored even upon panics or premature returns
pub struct TerminalGuard;

impl Drop for TerminalGuard {
  fn drop(&mut self) {
    restore_terminal();
  }
}

#[instrument(skip(run_mode))]
pub async fn tui_main(
  port: u16,
  host: Option<String>,
  run_mode: TuiRunMode,
) -> Result<(), io::Error> {
  let host_str = host.unwrap_or_else(|| "localhost".to_string());
  let mut app = CloverTuiApp::new(host_str, port, run_mode);
  let _ = app.wait_for_connection(std::time::Duration::from_secs(3)).await;

  #[cfg(unix)]
  let _stderr_silencer = StderrSilencer::silence();

  let _terminal_guard = TerminalGuard;
  let mut terminal = ratatui::init();
  let _ = ratatui::crossterm::execute!(
    std::io::stdout(),
    ratatui::crossterm::event::EnableMouseCapture
  );
  let _ = std::io::stdout().flush();

  let result = app.run(&mut terminal);

  restore_terminal();
  std::mem::forget(_terminal_guard);

  match result {
    Ok(_) => Ok(()),
    Err(e) => Err(io::Error::new(io::ErrorKind::Other, e.to_string())),
  }
}
