//! # SystemUI Plugins
//!
//! Defines the compiled-in [`SystemPlugin`] interface, descriptor metadata,
//! input/lifecycle events, and Bevy [`App`] registration helpers for first-party
//! SystemUI activities (such as [`sensor_fusion::SensorFusion`]).

use bevy::prelude::*;

use crate::server::renderer::system_ui::view_manager::{
  PluginDescriptor,
  PluginRegistry,
};

pub use crate::server::renderer::system_ui::view_manager::PluginInputEvent;

/// Static metadata describing a compiled-in [`SystemPlugin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemPluginDescriptor {
  /// Reverse-FQDN identifier (e.g. `"com.reboot-codes.clover.core.sensor-fusion"`).
  pub id: &'static str,
  /// Human-readable display name surfaced in the SystemUI Launcher and Status Bar.
  pub name: &'static str,
  /// Whether this plugin can own external (`internal: false`) displays.
  pub supports_external_displays: bool,
  /// Whether this plugin provides a view for internal (`internal: true`) displays.
  pub supports_internal_displays: bool,
}

impl From<SystemPluginDescriptor> for PluginDescriptor {
  fn from(desc: SystemPluginDescriptor) -> Self {
    Self {
      id: desc.id.to_string(),
      name: desc.name.to_string(),
      supports_external_displays: desc.supports_external_displays,
      supports_internal_displays: desc.supports_internal_displays,
    }
  }
}

/// Lifecycle transition kind emitted by `view_manager` to compiled-in [`SystemPlugin`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginLifecycleKind {
  /// Plugin has become the active foreground activity.
  Activated,
  /// Plugin was backgrounded or lost foreground focus to another target.
  Paused,
  /// Plugin is being torn down or disabled.
  Stopped,
}

/// Bevy ECS event emitted when `view_manager` changes a [`SystemPlugin`]'s lifecycle state.
#[derive(Event, Debug, Clone, PartialEq, Eq)]
pub struct PluginLifecycleEvent {
  pub plugin_id: String,
  pub kind: PluginLifecycleKind,
}

/// Trait implemented by compiled-in SystemUI plugins running directly inside Bevy ECS.
pub trait SystemPlugin: Plugin {
  /// Returns static descriptor metadata used by [`PluginRegistry`] and the Launcher.
  fn descriptor(&self) -> SystemPluginDescriptor;
}

/// Extension trait on [`bevy::app::App`] to register [`SystemPlugin`]s into both Bevy and [`PluginRegistry`].
pub trait SystemPluginAppExt {
  /// Adds `plugin` to the Bevy [`App`] and registers its descriptor in [`PluginRegistry`].
  fn add_system_plugin<P: SystemPlugin>(&mut self, plugin: P) -> &mut Self;
}

impl SystemPluginAppExt for App {
  fn add_system_plugin<P: SystemPlugin>(&mut self, plugin: P) -> &mut Self {
    let desc = plugin.descriptor();
    self.add_plugins(plugin);
    let mut registry = self
      .world_mut()
      .get_resource_or_init::<PluginRegistry>();
    registry.register_descriptor(desc.into());
    self
  }
}

impl SystemPlugin for sensor_fusion::SensorFusion {
  fn descriptor(&self) -> SystemPluginDescriptor {
    SystemPluginDescriptor {
      id: sensor_fusion::SENSOR_FUSION_PLUGIN_ID,
      name: "SensorFusion",
      supports_external_displays: true,
      supports_internal_displays: true,
    }
  }
}
