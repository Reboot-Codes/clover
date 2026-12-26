//! Zenoh-backed frame stream subscription and Bevy `Image` texture updates for [`polaris::PolarisWidget::StreamView`].

use std::collections::HashMap;
use std::sync::mpsc::{sync_channel, Receiver, TrySendError};
use std::sync::Mutex;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde::Deserialize;

use crate::server::renderer::system_ui::SystemUIIPC;

/// A stream of frames to display in a display's composition. No rendering commands can be applied to it,
/// however it does respect position, sizing, and blending rules.
#[derive(Component)]
pub struct StreamView {
  pub stream_id: String,
}

/// Decoded RGBA8 frame ready for upload into a Bevy [`Image`] asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedStreamFrame {
  pub width: u32,
  pub height: u32,
  pub rgba: Vec<u8>,
}

#[derive(Deserialize)]
struct JsonRgbaFrame {
  width: u32,
  height: u32,
  rgba: Vec<u8>,
}

/// Resolves a `stream_id` to its full Zenoh key expression.
///
/// If `stream_id` already starts with `com/`, it is used verbatim; otherwise it resolves to
/// `com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/streams/{stream_id}`.
pub fn resolve_stream_key(instance_id: &str, stream_id: &str) -> String {
  if stream_id.starts_with("com/") {
    stream_id.to_string()
  } else {
    format!("com/reboot-codes/clover/hub/{instance_id}/renderer/polaris/streams/{stream_id}")
  }
}

/// Decodes an incoming `StreamView` payload (PNG/JPEG/WebP bytes, JSON `{width, height, rgba}`,
/// or `[u32_le width][u32_le height][rgba8]` binary) into RGBA8 pixels.
pub fn decode_stream_frame(bytes: &[u8]) -> Option<DecodedStreamFrame> {
  if let Ok(img) = image::load_from_memory(bytes) {
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width > 0 && height > 0 {
      return Some(DecodedStreamFrame {
        width,
        height,
        rgba: rgba.into_raw(),
      });
    }
  }

  if let Ok(json_frame) = serde_json::from_slice::<JsonRgbaFrame>(bytes) {
    let expected = (json_frame.width as usize)
      .saturating_mul(json_frame.height as usize)
      .saturating_mul(4);
    if json_frame.width > 0 && json_frame.height > 0 && json_frame.rgba.len() == expected {
      return Some(DecodedStreamFrame {
        width: json_frame.width,
        height: json_frame.height,
        rgba: json_frame.rgba,
      });
    }
  }

  if bytes.len() > 8 {
    let width = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let height = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let expected = (width as usize)
      .saturating_mul(height as usize)
      .saturating_mul(4);
    if width > 0 && height > 0 && bytes.len() == 8 + expected {
      return Some(DecodedStreamFrame {
        width,
        height,
        rgba: bytes[8..].to_vec(),
      });
    }
  }

  None
}

struct StreamChannel {
  handle: Handle<Image>,
  rx: Mutex<Receiver<DecodedStreamFrame>>,
}

/// Manages active Zenoh stream subscriptions and their Bevy [`Image`] handles.
#[derive(Resource, Default)]
pub struct PolarisStreamRegistry {
  streams: HashMap<String, StreamChannel>,
}

impl PolarisStreamRegistry {
  /// Returns a Bevy `Handle<Image>` for `stream_id`, spawning a Zenoh subscriber if needed.
  pub fn ensure_stream(
    &mut self,
    stream_id: &str,
    ipc: &SystemUIIPC,
    images: &mut Assets<Image>,
  ) -> Handle<Image> {
    let key = resolve_stream_key(&ipc.instance_id, stream_id);
    if let Some(existing) = self.streams.get(&key) {
      return existing.handle.clone();
    }

    let placeholder = Image::new(
      Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
      },
      TextureDimension::D2,
      vec![0, 0, 0, 255],
      TextureFormat::Rgba8UnormSrgb,
      RenderAssetUsages::default(),
    );
    let handle = images.add(placeholder);

    let (tx, rx) = sync_channel::<DecodedStreamFrame>(2);
    let session = ipc.zenoh_session.clone();
    let sub_key = key.clone();
    ipc.tokio_handle.spawn(async move {
      let Ok(sub) = session.declare_subscriber(&sub_key).await else {
        tracing::warn!("Failed to subscribe Polaris StreamView on {sub_key}");
        return;
      };
      while let Ok(sample) = sub.recv_async().await {
        let bytes = sample.payload().to_bytes();
        if let Some(frame) = decode_stream_frame(&bytes) {
          match tx.try_send(frame) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => break,
          }
        }
      }
    });

    self.streams.insert(key, StreamChannel {
      handle: handle.clone(),
      rx: Mutex::new(rx),
    });
    handle
  }
}

/// Drains decoded stream frames from Zenoh subscribers and updates Bevy [`Image`] assets.
pub fn pump_polaris_streams(
  registry: Res<PolarisStreamRegistry>,
  mut images: ResMut<Assets<Image>>,
) {
  for channel in registry.streams.values() {
    let mut latest = None;
    if let Ok(guard) = channel.rx.lock() {
      while let Ok(frame) = guard.try_recv() {
        latest = Some(frame);
      }
    }
    if let Some(frame) = latest {
      if let Some(img) = images.get_mut(&channel.handle) {
        *img = Image::new(
          Extent3d {
            width: frame.width,
            height: frame.height,
            depth_or_array_layers: 1,
          },
          TextureDimension::D2,
          frame.rgba,
          TextureFormat::Rgba8UnormSrgb,
          RenderAssetUsages::default(),
        );
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_resolve_stream_key_relative_and_absolute() {
    assert_eq!(
      resolve_stream_key("inst-1", "cam0"),
      "com/reboot-codes/clover/hub/inst-1/renderer/polaris/streams/cam0"
    );
    assert_eq!(
      resolve_stream_key("inst-1", "com/reboot-codes/clover/hub/inst-1/custom/stream"),
      "com/reboot-codes/clover/hub/inst-1/custom/stream"
    );
  }

  #[test]
  fn test_decode_stream_frame_binary_rgba_and_png() {
    let mut raw = Vec::new();
    raw.extend_from_slice(&2u32.to_le_bytes());
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
    let decoded = decode_stream_frame(&raw).expect("binary RGBA frame should decode");
    assert_eq!(decoded.width, 2);
    assert_eq!(decoded.height, 1);
    assert_eq!(decoded.rgba.len(), 8);

    let mut png_bytes = std::io::Cursor::new(Vec::new());
    let img = image::RgbaImage::from_raw(1, 1, vec![10, 20, 30, 255]).unwrap();
    image::DynamicImage::ImageRgba8(img)
      .write_to(&mut png_bytes, image::ImageFormat::Png)
      .unwrap();
    let decoded_png = decode_stream_frame(png_bytes.get_ref()).expect("PNG frame should decode");
    assert_eq!(decoded_png.width, 1);
    assert_eq!(decoded_png.height, 1);
    assert_eq!(decoded_png.rgba, vec![10, 20, 30, 255]);
  }
}
