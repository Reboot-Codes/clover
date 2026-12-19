use crate::server::modman::{
  components::{
    models::StreamingConnection,
    video::VideoResolution,
  },
  models::gestures::GestureConfig,
};
use bevy::prelude::Component;
use serde::{
  Deserialize,
  Serialize,
};
use std::collections::HashMap;
use strum::VariantNames;

pub trait DisplayComponent {}

/// Pixel/codec encoding used for a [`DisplayFrameEnvelope`] payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameEncoding {
  /// Raw uncompressed 24-bit RGB byte buffer (`width * height * 3` bytes, row-major).
  ///
  /// Used for small actuator/matrix displays (e.g. 16x16 NeoPixels) where
  /// compression overhead is unnecessary.
  RawRgb,
  /// Baseline JPEG compressed byte buffer encoded with `turbojpeg`.
  ///
  /// Used for Spanner viewports and larger displays up to 720p+.
  Jpeg,
}

/// Wire payload envelope for display frames streamed over Zenoh.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayFrameEnvelope {
  /// Monotonically increasing frame sequence counter.
  pub seq: u64,
  /// Timestamp in milliseconds (UTC) when the frame was extracted.
  pub timestamp_ms: u64,
  /// Image pixel width.
  pub width: u16,
  /// Image pixel height.
  pub height: u16,
  /// Codec/format of [`DisplayFrameEnvelope::data`].
  pub encoding: FrameEncoding,
  /// Encoded frame bytes (`RawRgb` or `Jpeg`).
  pub data: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalDisplayComponent {
  /// Required to initialize rendering pipeline for this display.
  pub resolution: VideoResolution,
  /// Required to calculate PPI (and optionally pixel aspect ratio).
  pub size: DisplaySize,
  pub connection: ConnectionType,
  /// The id of the VDisplay this physical display is a part of, like for a video wall.
  pub virtual_display: Option<String>,
  /// If configured, how the display should react to gesture events. Will be overriden if this display is part of a virtual display.
  pub gesture_config: Option<GestureConfig>,
  pub internal: bool,
  /// Target rendering and dispatch framerate (defaults to 24 FPS for ModManProxy displays when omitted).
  #[serde(default)]
  pub target_fps: Option<u32>,
  /// Whether to mirror this display to an upscaled desktop preview window.
  #[serde(default)]
  pub mirror: Option<bool>,
}

impl DisplayComponent for PhysicalDisplayComponent {}

#[derive(Debug, Clone, Component, Serialize, Deserialize)]
pub struct VirtualDisplayComponent {
  /// Position and Component ID of the displays that make up this Virtual Display
  pub displays: HashMap<String, DisplayPosition>,
  pub resolution: VideoResolution,
  /// If configured, how the display should react to gesture events.
  pub gesture_config: Option<GestureConfig>,
  pub internal: bool,
}

impl DisplayComponent for VirtualDisplayComponent {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayPosition {
  pub x: f64,
  pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// All measurements in CM. Only one is required for square pixels. Otherwise, use both values for rectangular pixels (e.g. 1:2 pixel aspect ratio vs 1:1).
pub struct DisplaySize {
  pub height: Option<f64>,
  pub width: Option<f64>,
}

/// Connection and transport configuration for physical display hardware.
#[derive(Debug, Clone, Serialize, Deserialize, VariantNames)]
pub enum ConnectionType {
  /// Directly attached display managed by the system compositor (Wayland / X11).
  #[cfg(feature = "compositor")]
  #[serde(rename = "direct")]
  #[strum(serialize = "direct")]
  Direct(DirectConnection),
  /// Remote hardware display proxied through ModMan across CAN / serial busses via QOI streams.
  #[serde(rename = "modman-proxy")]
  #[strum(serialize = "modman-proxy")]
  ModManProxy,
  /// Simulated display rendered offscreen for testing in SystemUI without hardware bus blitting.
  #[serde(rename = "simulated")]
  #[strum(serialize = "simulated")]
  Simulated,
  /// Network or media streaming connection.
  #[serde(rename = "stream")]
  #[strum(serialize = "stream")]
  Stream(StreamingConnection),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg(feature = "compositor")]
pub struct DirectConnection {
  /// Set to `@primary` to use the primary display configured by wayland/x11.
  pub display_id: String,
  pub windowed: bool,
}
