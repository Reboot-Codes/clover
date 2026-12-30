use serde::{
  Deserialize,
  Serialize,
};
use strum::VariantNames;

/// Optional axis remapping and IMU pairing for accelerometer/gyroscope components.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AxisOrientationConfig {
  /// Axis permutation `[x_src, y_src, z_src]` in `0..=2` (defaults to `[0, 1, 2]`).
  #[serde(default)]
  pub axes: Option<[u8; 3]>,
  /// Per-axis sign inversion `[inv_x, inv_y, inv_z]` (defaults to `[false, false, false]`).
  #[serde(default)]
  pub invert: Option<[bool; 3]>,
  /// Optional logical IMU group ID pairing an Accelerometer and Gyroscope component.
  #[serde(default)]
  pub imu_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorComponent {
  pub connection: ConnectionType,
  #[serde(default)]
  pub orientation: Option<AxisOrientationConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, VariantNames)]
pub enum ConnectionType {
  #[serde(rename = "modman-proxy")]
  #[strum(serialize = "modman-proxy")]
  ModManProxy,
  #[serde(rename = "simulated")]
  #[strum(serialize = "simulated")]
  Simulated,
}
