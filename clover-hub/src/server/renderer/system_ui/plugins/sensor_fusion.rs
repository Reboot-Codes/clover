//! Compiled-in `SensorFusion` SystemUI plugin adapter (gated by the `sensor_fusion` feature).

pub use ::sensor_fusion::*;

use super::{
  SystemPlugin,
  SystemPluginDescriptor,
};

impl SystemPlugin for SensorFusion {
  fn descriptor(&self) -> SystemPluginDescriptor {
    SystemPluginDescriptor {
      id: SENSOR_FUSION_PLUGIN_ID,
      name: "SensorFusion",
      supports_external_displays: true,
      supports_internal_displays: true,
    }
  }
}
