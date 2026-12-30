//! # SystemUI View Manager
//!
//! Primary system event coordinator, focus/activity stack manager, and chrome/viewport
//! allocator for CloverHub's SystemUI.
//!
//! - **Internal / Trusted Displays (`internal: true`):** Reserves Status Bar and Overlay
//!   chrome bounds and computes the remaining [`ContentViewport`] rect.
//! - **External / Untrusted Displays (`internal: false`):** Skips chrome/overlays and assigns
//!   the full display bounds to the active foreground activity.
//!
//! ## Zenoh Endpoints
//!
//! ### Publishers
//! - `com/reboot-codes/clover/hub/{instance_id}/renderer/system-ui/focus`: Emits `{"focused": bool}` on focus transitions.
//! - `com/reboot-codes/clover/hub/{instance_id}/appdaemon/apps/{app_id}/launch`: Requests AppDaemon to start/foreground a selected app.

pub mod canvas;
pub mod chrome;
pub mod compose;
pub mod input;
pub mod models;
pub mod polaris_host;
pub mod stream;

pub use chrome::{
  sync_confirmation_overlay,
  sync_internal_display_chrome,
  ConfirmationOverlayPanel,
  ConfirmationOverlayText,
  InternalDisplayChrome,
  LauncherListText,
  LauncherOverlayPanel,
  StatusBarText,
};
pub use input::route_system_ui_input;
pub use models::{
  init_system_ui_fonts,
  status_bar_height_for_display,
  ActivityTarget,
  AppInputEvent,
  Composition,
  ConfirmationQueueState,
  ContentViewport,
  FocusState,
  LaunchableApp,
  LauncherEntry,
  PluginDescriptor,
  PluginInputEvent,
  PluginRegistry,
  SystemUiFonts,
  Theme,
  View,
  ViewDimensions,
  ViewMixingProps,
  ViewPosition,
  ViewTrait,
  STATUS_BAR_HEIGHT,
};
pub use polaris_host::{
  handle_polaris_app_input,
  reconcile_polaris_surfaces,
  PolarisSurfaces,
  PolarisViewportHost,
};
#[cfg(feature = "sensor_fusion")]
pub use polaris_host::{
  handle_sensor_fusion_plugin_input,
  sync_sensor_fusion_polaris_surface,
};
pub use stream::{
  pump_polaris_streams,
  PolarisStreamRegistry,
  StreamView,
};

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_content_viewport_internal_vs_external() {
    let internal = ContentViewport::compute(128, 64, true);
    assert_eq!(internal.x, 0.0);
    assert_eq!(internal.y, STATUS_BAR_HEIGHT);
    assert_eq!(internal.width, 128.0);
    assert_eq!(internal.height, 64.0 - STATUS_BAR_HEIGHT);

    let external = ContentViewport::compute(16, 16, false);
    assert_eq!(external.x, 0.0);
    assert_eq!(external.y, 0.0);
    assert_eq!(external.width, 16.0);
    assert_eq!(external.height, 16.0);
  }

  #[test]
  fn test_plugin_registry_launcher_entries() {
    let mut reg = PluginRegistry::default();
    reg.apps.push(LaunchableApp {
      id: "com.example.doom".to_string(),
      name: "Doom".to_string(),
      running: true,
    });
    let entries = reg.launcher_entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].label(), "SensorFusion");
    assert_eq!(entries[1].label(), "Doom");
  }

  #[test]
  fn test_status_bar_ppi_scaling() {
    use crate::server::modman::components::video::displays::models::DisplaySize;
    // 128x64 OLED ~ 2.4cm wide -> ~135 PPI
    let ppi = models::compute_display_ppi(
      128,
      64,
      &DisplaySize {
        width: Some(2.4),
        height: Some(1.2),
      },
    )
    .expect("ppi should compute");
    assert!((ppi - 135.46).abs() < 1.0);

    let vp = ContentViewport::compute_with_ppi(128, 64, true, Some(ppi));
    assert_eq!(vp.ppi, Some(ppi));
    let bar_h = models::status_bar_height_for_display_ppi(128.0, 64.0, Some(ppi));
    let font_sz = models::status_bar_font_size_for_display_ppi(128.0, 64.0, Some(ppi));
    assert!(bar_h > font_sz);
    assert!(font_sz >= 7.0 && font_sz < 13.0);
  }
}
