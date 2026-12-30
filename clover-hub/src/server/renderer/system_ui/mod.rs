//! # Clover SystemUI
//!
//! The job of SystemUI (and its various APIs) is to create a structured higherachy of attention to ensure that the instance's user is not overwhelmed, and has complete control of Clover.
//!
//! SystemUI has complete control over the content sent to displays through a direct connection to the GPU, or via a bus controlled by Modman. SystemUI will then compose a Composition of Views following X/Y/Z position resolved to relative to the origin of the display, blending modes when handling transparency, and more. SystemUI is heavily based on Bevy's ECS and learning the basics to how that works is suggested before working with CloverHub's default SystemUI implementation.
//!
//! ## Compositions
//!
//! SystemUI as a compositor must analyze the positions of Views within the context of one or more displays. (The latter scenario of multiple displays being handled by one composition is known as a virtual display, similar to ones in desktop operating systems.) A composition has a context that holds the theme, view positions, and global user input. Each client on EvtBuzz that is authorized to do so may own an arbitrary number of top level Composition Views in which it holds an absolute control of context within said view. Drawing over a view is possible if authorized, and Users may choose to permit the view covered to be informed of this in its context.
//!
//! ## Views
//!
//! Views are containers for graphics and context for a specific EvtBuzz Client and/or its inheritants. To save on system resources, views are split into the following types, ordered in least to most overhead.
//!
//! ### Composition Views
//!
//! Composition views use the Component API to render canned graphics commands in commonly used manners (like Buttons, Prompts, etc) and should automatically respect the User's theme unless authorized. (Verified using 3rd party ratings on app listings.) Composition views use the least resources as they are using known values (even when using custom components) which makes rendering easier on SystemUI as it already uses this system internally when composing all top-level views and their subviews when possible. They may also compose other views within themselves as previously mentioned with no extra overhead other than the new content to be rendered with or without passed in context when authorized by the framed view (minus when used as a top level view in a SystemUI implementation, of course).
//!
//! ### Canvas Views
//!
//! Canvas views act as a frame for direct graphics commands to the underlying Bevy library. For security, they are provided with their own ECS world which is composed into the one for the composition as a whole. They have more overhead than composition views as they must stream all operations to SystemUI through EvtBuzz (and Modman and/or the App Daemon if needed), but are less bandwidth-heavy than Stream Views as they rely on the GPU to expand the commands into actual graphics. It's possible to compose views inside of canvases using Tesseract to use a similar security flow to Compositon Views' Frames.
//!
//! ### Stream Views
//!
//! Stream views are used when rendering on the GPU is not possible (e.g. video stream) and all frames must be manually sent to SystemUI. Obviously, this is the heaviest View and is discouraged in favor of Canvas Views when possible. Stream views may compose other views within themselves as authorized via a frame-by-frame stream, however, this should not be used to send View data externally. For that, use CarbonSteel's [Mirroring API].
//!

pub mod plugins;
pub mod systems;
pub mod view_manager;

use std::sync::{
  Arc,
  Mutex,
};

use crate::server::modman::components::video::displays::models::{
  PhysicalDisplayComponent,
  VirtualDisplayComponent,
};
use crate::utils::RecvSync;
use bevy::{
  app::App,
  prelude::*,
};
use queues::*;
#[cfg(feature = "sensor_fusion")]
use plugins::sensor_fusion::{
  self,
  SensorFusion,
};
use serde::{
  Deserialize,
  Serialize,
};

/// Unified wrapper enum representing either a physical hardware display or a composited virtual display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AnyDisplayComponent {
  /// Physical display hardware backed by a driver or bus proxy.
  Physical(PhysicalDisplayComponent),
  /// Virtual display composition aggregating multiple physical or logical views.
  Virtual(VirtualDisplayComponent),
}

/// IPC bridge and resource sharing state between the Tokio async runtime and the Bevy ECS world.
#[derive(Resource)]
pub struct SystemUIIPC {
  /// Stable UUID of the CloverHub instance.
  pub instance_id: String,
  /// Receiver channel delivering graceful shutdown requests to Bevy.
  pub exit_channel: RecvSync<bevy::prelude::AppExit>,
  /// Receiver channel delivering SystemUI navigation/focus events from Zenoh IPC.
  pub input_channel: RecvSync<crate::server::renderer::models::SystemUiInputEvent>,
  /// Receiver channel delivering Polaris widget tree updates from `appdaemon` apps.
  pub polaris_channel: RecvSync<polaris::PolarisTreeUpdate>,
  /// Receiver channel delivering Warehouse confirmation prompts to the SystemUI overlay.
  pub confirmation_channel: RecvSync<crate::server::warehouse::auth::ConfirmationRequest>,
  /// Inactivity timeout after which SystemUI automatically unfocuses.
  pub focus_timeout: std::time::Duration,
  /// Optional Winit event loop proxy to wake up Bevy when shutting down.
  pub event_loop_proxy: Arc<Mutex<Option<bevy::winit::EventLoopProxy<bevy::winit::WakeUp>>>>,
  /// Queue of newly discovered or registered display components awaiting ECS initialization.
  pub display_registration_queue: Arc<Mutex<Queue<(String, AnyDisplayComponent)>>>,
  /// Shared Zenoh session handle for publishing alerts and frames.
  pub zenoh_session: Arc<zenoh::Session>,
  /// Tokio runtime handle allowing Bevy systems to spawn background async tasks.
  pub tokio_handle: tokio::runtime::Handle,
}

/// ECS system that captures Winit's EventLoopProxy so Tokio can wake the event loop on exit.
pub fn capture_event_loop_proxy(
  ipc: Res<SystemUIIPC>,
  proxy: Option<Res<bevy::winit::EventLoopProxyWrapper<bevy::winit::WakeUp>>>,
) {
  if let Some(proxy) = proxy {
    if let Ok(mut guard) = ipc.event_loop_proxy.lock() {
      if guard.is_none() {
        *guard = Some((*proxy).clone());
      }
    }
  }
}

/// Bevy ECS resource tracking the current SystemUI focus state, inactivity timer,
/// and recent input events.
#[derive(Resource, Default, Debug)]
pub struct SystemUiInputState {
  /// Whether SystemUI currently holds interactive focus.
  pub focused: bool,
  /// Most recently processed SystemUI action, if any.
  pub last_action: Option<crate::server::renderer::models::SystemUiAction>,
  /// Instant of the last active SystemUI input (used for inactivity unfocus).
  pub last_input_at: Option<std::time::Instant>,
}

fn publish_focus_state(ipc: &SystemUIIPC, focused: bool) {
  let key = format!(
    "com/reboot-codes/clover/hub/{}/renderer/system-ui/focus",
    ipc.instance_id
  );
  let payload = serde_json::json!({ "focused": focused }).to_string();
  let session = ipc.zenoh_session.clone();
  ipc.tokio_handle.spawn(async move {
    let _ = session.put(&key, payload).await;
  });
}

/// Bevy ECS system that drains [`SystemUIIPC::input_channel`], updates [`SystemUiInputState`],
/// and enforces [`SystemUIIPC::focus_timeout`] inactivity unfocusing.
pub fn process_system_ui_input(
  ipc: Res<SystemUIIPC>,
  mut state: ResMut<SystemUiInputState>,
) {
  use crate::server::renderer::models::SystemUiAction;

  let prev_focused = state.focused;
  let now = std::time::Instant::now();

  while let Ok(event) = ipc.input_channel.0.try_recv() {
    if let Some(explicit_focus) = event.focus {
      state.focused = explicit_focus;
      state.last_input_at = if explicit_focus { Some(now) } else { None };
      tracing::info!("SystemUI focus explicitly set: focused={}", state.focused);
      continue;
    }

    if !event.pressed {
      continue;
    }

    state.last_action = Some(event.action);
    if event.action == SystemUiAction::FocusToggle {
      state.focused = !state.focused;
      state.last_input_at = if state.focused { Some(now) } else { None };
      tracing::info!("SystemUI focus toggled: focused={}", state.focused);
    } else {
      if event.auto_focus && !state.focused {
        state.focused = true;
      }
      if state.focused {
        state.last_input_at = Some(now);
      }
      tracing::info!(
        "SystemUI input action: {:?} (focused={})",
        event.action,
        state.focused
      );
    }
  }

  if state.focused {
    if let Some(last) = state.last_input_at {
      if !ipc.focus_timeout.is_zero() && now.duration_since(last) >= ipc.focus_timeout {
        state.focused = false;
        state.last_input_at = None;
        tracing::info!(
          "SystemUI focus automatically released after {:?} of inactivity",
          ipc.focus_timeout
        );
      }
    }
  }

  if state.focused != prev_focused {
    publish_focus_state(&ipc, state.focused);
  }
}

/// Bevy ECS system that monitors [`SystemUIIPC::exit_channel`] and initiates app exit when triggered.
pub fn shutdown_system(
  ipc: Res<SystemUIIPC>,
  mut app_exit_events: EventWriter<bevy::app::AppExit>,
) {
  while let Ok(exit_state) = ipc.exit_channel.0.try_recv() {
    app_exit_events.write(exit_state);
  }
}

/// Main entrypoint that builds and runs the Bevy [`App`] powering Clover's System UI.
///
/// Configured to run in headless mode with Render-to-Texture (RTT), streaming display frames
/// over Zenoh while maintaining minimal memory usage and zero desktop window overhead.
pub fn system_ui_main(custom_bevy_ipc: SystemUIIPC) {
  use plugins::SystemPluginAppExt;
  let mut app = App::new();

  #[cfg(feature = "sensor_fusion")]
  let sf_bridge = sensor_fusion::SensorFusionZenohBridge {
    instance_id: custom_bevy_ipc.instance_id.clone(),
    session: custom_bevy_ipc.zenoh_session.clone(),
    tokio_handle: custom_bevy_ipc.tokio_handle.clone(),
  };

  app
    .init_resource::<SystemUiInputState>()
    .init_resource::<view_manager::FocusState>()
    .init_resource::<view_manager::ConfirmationQueueState>()
    .init_resource::<view_manager::PluginRegistry>()
    .init_resource::<view_manager::PolarisSurfaces>()
    .init_resource::<view_manager::PolarisStreamRegistry>()
    .add_event::<view_manager::PluginInputEvent>()
    .add_event::<plugins::PluginLifecycleEvent>()
    .add_event::<view_manager::AppInputEvent>()
    .insert_resource(custom_bevy_ipc);

  #[cfg(feature = "sensor_fusion")]
  app
    .insert_resource(sf_bridge)
    .add_system_plugin(SensorFusion)
    .add_systems(
      Update,
      (
        view_manager::handle_sensor_fusion_plugin_input,
        view_manager::sync_sensor_fusion_polaris_surface,
      ),
    );

  app
    .add_systems(Startup, view_manager::init_system_ui_fonts)
    .add_systems(
      Update,
      (
        systems::displays::display_registrar,
        systems::displays::trigger_display_readbacks,
        view_manager::route_system_ui_input,
        view_manager::handle_polaris_app_input,
        view_manager::reconcile_polaris_surfaces,
        view_manager::pump_polaris_streams,
        view_manager::sync_internal_display_chrome,
        view_manager::sync_confirmation_overlay,
        capture_event_loop_proxy,
        shutdown_system,
      ),
    );

  #[cfg(not(feature = "compositor"))]
  {
    use bevy::app::ScheduleRunnerPlugin;
    use bevy::render::{
      settings::{Backends, RenderCreation, WgpuSettings},
      RenderPlugin,
    };
    use bevy::window::{ExitCondition, WindowPlugin};
    use bevy::DefaultPlugins;

    app
      .add_plugins(
        DefaultPlugins
          .set(RenderPlugin {
            render_creation: RenderCreation::Automatic(WgpuSettings {
              backends: Some(Backends::from_env().unwrap_or(Backends::PRIMARY)),
              ..Default::default()
            }),
            ..Default::default()
          })
          .set(WindowPlugin {
            primary_window: None,
            exit_condition: ExitCondition::DontExit,
            ..Default::default()
          })
          .disable::<bevy::log::LogPlugin>(),
      )
      .add_plugins(ScheduleRunnerPlugin::run_loop(std::time::Duration::from_millis(16)));
  }

  #[cfg(feature = "compositor")]
  {
    use bevy::app::ScheduleRunnerPlugin;
    use bevy::render::{
      settings::{Backends, RenderCreation, WgpuSettings},
      RenderPlugin,
    };
    use bevy::window::{ExitCondition, WindowPlugin};
    use bevy::winit::WinitPlugin;
    use bevy::DefaultPlugins;

    app
      .add_plugins(
        DefaultPlugins
          .set(RenderPlugin {
            render_creation: RenderCreation::Automatic(WgpuSettings {
              backends: Some(Backends::from_env().unwrap_or(Backends::PRIMARY)),
              ..Default::default()
            }),
            ..Default::default()
          })
          .set(WindowPlugin {
            primary_window: None,
            exit_condition: ExitCondition::DontExit,
            ..Default::default()
          })
          .disable::<bevy::log::LogPlugin>()
          .disable::<WinitPlugin>(),
      )
      .add_plugins(ScheduleRunnerPlugin::run_loop(std::time::Duration::from_millis(16)));
  }

  app.run();
}
