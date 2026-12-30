//! # VL53L5CX Multi-Zone ToF Sensor Driver
//!
//! Provides a `no_std` [`SensorDriver`] implementation for ST's VL53L5CX
//! 4×4 / 8×8 multizone Time-of-Flight sensor, along with [`setup_vl53l5cx_chain`]
//! to bring up multiple VL53L5CX sensors on a shared I2C bus by sequencing
//! their `LPn` pins and reassigning I2C addresses from the default `0x29`.

use embedded_hal::{
  delay::DelayNs,
  digital::OutputPin,
  i2c::I2c,
};

use crate::alerts::{
  models::components::AlertPayload,
  module::components::AlertComponentPipeline,
};

use super::SensorDriver;

/// Default 7-bit I2C address of a freshly booted VL53L5CX (`0x52 >> 1`).
pub const VL53L5CX_DEFAULT_ADDR: u8 = 0x29;

/// Expected VL53L5CX device ID (`0xF0`) and revision ID (`0x02`) in page `0x00`.
const VL53L5CX_DEVICE_ID: u8 = 0xF0;
const VL53L5CX_REVISION_ID: u8 = 0x02;

/// Bank select register and banks used for device ID / I2C address configuration.
const REG_BANK_SELECT: u8 = 0x7F;
const BANK_DEFAULT: u8 = 0x02;
const BANK_SYSTEM: u8 = 0x00;
const REG_DEVICE_ID: u8 = 0x00;
const REG_REVISION_ID: u8 = 0x01;
const REG_I2C_SLAVE_ADDR: u8 = 0x04;

/// Supported VL53L5CX ranging grid resolutions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Vl53l5cxResolution {
  /// 4×4 (16 zones).
  #[default]
  Res4x4,
  /// 8×8 (64 zones).
  Res8x8,
}

impl Vl53l5cxResolution {
  /// Returns `(width, height)` for this resolution.
  pub const fn dimensions(self) -> (u8, u8) {
    match self {
      Self::Res4x4 => (4, 4),
      Self::Res8x8 => (8, 8),
    }
  }

  /// Returns total active zone count (`16` or `64`).
  pub const fn zone_count(self) -> usize {
    match self {
      Self::Res4x4 => 16,
      Self::Res8x8 => 64,
    }
  }
}

/// Errors returned during VL53L5CX initialization or ranging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Vl53l5cxError<I2cErr, PinErr> {
  /// I2C bus transaction failed.
  I2c(I2cErr),
  /// `LPn` GPIO toggle failed.
  Pin(PinErr),
  /// Device ID / revision ID mismatch when probing `0x29`.
  InvalidDeviceId { device_id: u8, revision_id: u8 },
}

/// `no_std` driver for an ST VL53L5CX multi-zone ToF sensor.
#[derive(Debug, Clone)]
pub struct Vl53l5cxSensor<I2C> {
  pub i2c: I2C,
  pub address: u8,
  pub resolution: Vl53l5cxResolution,
  pub change_threshold_mm: u16,
  last_frame: [[u16; 8]; 8],
  has_frame: bool,
}

impl<I2C: I2c> Vl53l5cxSensor<I2C> {
  /// Creates a new [`Vl53l5cxSensor`] at [`VL53L5CX_DEFAULT_ADDR`] (`0x29`).
  pub fn new(i2c: I2C, resolution: Vl53l5cxResolution) -> Self {
    Self {
      i2c,
      address: VL53L5CX_DEFAULT_ADDR,
      resolution,
      change_threshold_mm: 10,
      last_frame: [[0; 8]; 8],
      has_frame: false,
    }
  }

  /// Overrides the 7-bit I2C address used for subsequent transactions.
  pub fn with_address(mut self, address: u8) -> Self {
    self.address = address;
    self
  }

  /// Sets the per-zone delta threshold (in mm) required to emit a new [`AlertPayload::DepthMap`].
  pub fn with_change_threshold(mut self, threshold_mm: u16) -> Self {
    self.change_threshold_mm = threshold_mm;
    self
  }

  /// Verifies the VL53L5CX device (`0xF0`) and revision (`0x02`) IDs.
  pub fn verify_device_id<PinErr>(&mut self) -> Result<(), Vl53l5cxError<I2C::Error, PinErr>> {
    self
      .i2c
      .write(self.address, &[REG_BANK_SELECT, BANK_SYSTEM])
      .map_err(Vl53l5cxError::I2c)?;

    let mut ids = [0u8; 2];
    self
      .i2c
      .write_read(self.address, &[REG_DEVICE_ID], &mut ids)
      .map_err(Vl53l5cxError::I2c)?;

    self
      .i2c
      .write(self.address, &[REG_BANK_SELECT, BANK_DEFAULT])
      .map_err(Vl53l5cxError::I2c)?;

    if ids[0] != VL53L5CX_DEVICE_ID || ids[1] != VL53L5CX_REVISION_ID {
      return Err(Vl53l5cxError::InvalidDeviceId {
        device_id: ids[0],
        revision_id: ids[1],
      });
    }
    let _ = REG_REVISION_ID;
    Ok(())
  }

  /// Reassigns this sensor's 7-bit I2C address (must be held as the sole `0x29` responder on the bus).
  pub fn set_i2c_address<PinErr>(
    &mut self,
    new_7bit_addr: u8,
  ) -> Result<(), Vl53l5cxError<I2C::Error, PinErr>> {
    self
      .i2c
      .write(self.address, &[REG_BANK_SELECT, BANK_SYSTEM])
      .map_err(Vl53l5cxError::I2c)?;
    self
      .i2c
      .write(self.address, &[REG_I2C_SLAVE_ADDR, new_7bit_addr & 0x7F])
      .map_err(Vl53l5cxError::I2c)?;
    self.address = new_7bit_addr & 0x7F;
    self
      .i2c
      .write(self.address, &[REG_BANK_SELECT, BANK_DEFAULT])
      .map_err(Vl53l5cxError::I2c)?;
    Ok(())
  }

  /// Reads a single ranging frame (little-endian `u16` mm values) from the sensor.
  ///
  /// Reads `zone_count * 2` bytes starting at `0x00` in the active ranging buffer
  /// and unpacks them into `[[u16; 8]; 8]`.
  pub fn read_depth_map(&mut self) -> Result<[[u16; 8]; 8], I2C::Error> {
    let (w, h) = self.resolution.dimensions();
    let zones = self.resolution.zone_count();
    let mut raw = [0u8; 128];
    let byte_len = zones * 2;
    self
      .i2c
      .write_read(self.address, &[0x00], &mut raw[..byte_len])?;

    let mut grid = [[0u16; 8]; 8];
    for row in 0..h as usize {
      for col in 0..w as usize {
        let idx = (row * w as usize + col) * 2;
        grid[row][col] = u16::from_le_bytes([raw[idx], raw[idx + 1]]);
      }
    }
    Ok(grid)
  }

  /// Returns `true` if `grid` differs from `last_frame` by at least `change_threshold_mm` in any active zone.
  fn frame_changed(&self, grid: &[[u16; 8]; 8]) -> bool {
    if !self.has_frame {
      return true;
    }
    let (w, h) = self.resolution.dimensions();
    for row in 0..h as usize {
      for col in 0..w as usize {
        let diff = grid[row][col].abs_diff(self.last_frame[row][col]);
        if diff >= self.change_threshold_mm {
          return true;
        }
      }
    }
    false
  }
}

impl<I2C: I2c> SensorDriver for Vl53l5cxSensor<I2C> {
  fn poll_payload(
    &mut self,
    _pipeline: &mut AlertComponentPipeline,
    _dt_ms: u32,
  ) -> Option<AlertPayload> {
    let grid = self.read_depth_map().ok()?;
    if !self.frame_changed(&grid) {
      return None;
    }
    self.last_frame = grid;
    self.has_frame = true;
    let (width, height) = self.resolution.dimensions();
    Some(AlertPayload::DepthMap {
      width,
      height,
      distances_mm: grid,
    })
  }
}

/// Initializes `N` VL53L5CX sensors sharing one I2C bus using their `LPn` pins.
///
/// 1. Pulls all `LPn` pins low so no sensor responds on `0x29`.
/// 2. Releases one `LPn` pin at a time, verifies its device ID at `0x29`,
///    reassigns its 7-bit I2C address to `target_addr` if different from `0x29`,
///    and pulls `LPn` low again so a sensor kept at `0x29` cannot collide with
///    subsequent sensors.
/// 3. Pulls all `LPn` pins high and returns the initialized [`Vl53l5cxSensor`] instances.
pub fn setup_vl53l5cx_chain<const N: usize, I2C, P, D>(
  mut make_i2c: impl FnMut() -> I2C,
  sensors: &mut [(&mut P, u8); N],
  delay: &mut D,
  resolution: Vl53l5cxResolution,
) -> Result<[Vl53l5cxSensor<I2C>; N], Vl53l5cxError<I2C::Error, P::Error>>
where
  I2C: I2c,
  P: OutputPin,
  D: DelayNs,
{
  for (lpn, _) in sensors.iter_mut() {
    lpn.set_low().map_err(Vl53l5cxError::Pin)?;
  }
  delay.delay_ms(10);

  let mut initialized: [Option<Vl53l5cxSensor<I2C>>; N] = [const { None }; N];

  for (idx, (lpn, target_addr)) in sensors.iter_mut().enumerate() {
    lpn.set_high().map_err(Vl53l5cxError::Pin)?;
    delay.delay_ms(10);

    let mut sensor = Vl53l5cxSensor::new(make_i2c(), resolution);
    sensor.verify_device_id()?;
    if *target_addr != VL53L5CX_DEFAULT_ADDR {
      sensor.set_i2c_address(*target_addr)?;
    }
    lpn.set_low().map_err(Vl53l5cxError::Pin)?;
    initialized[idx] = Some(sensor);
  }

  for (lpn, _) in sensors.iter_mut() {
    lpn.set_high().map_err(Vl53l5cxError::Pin)?;
  }
  delay.delay_ms(10);

  Ok(initialized.map(|s| s.expect("all N sensors initialized")))
}

#[cfg(test)]
mod tests {
  extern crate std;

  use core::convert::Infallible;
  use embedded_hal::{
    delay::DelayNs,
    digital::{ErrorType as PinErrorType, OutputPin},
    i2c::{ErrorType as I2cErrorType, I2c, Operation},
  };
  use std::{cell::RefCell, rc::Rc, vec::Vec};

  use super::*;
  use crate::alerts::models::components::{AlertMessage, AlertSeverity};

  #[derive(Clone, Default)]
  struct MockBusState {
    /// `(address, bank)` for two simulated sensors indexed by LPn pin state.
    lpn_high: [bool; 2],
    addrs: [u8; 2],
    banks: [u8; 2],
    frames: [[[u16; 8]; 8]; 2],
  }

  #[derive(Clone)]
  struct MockI2c {
    state: Rc<RefCell<MockBusState>>,
  }

  impl I2cErrorType for MockI2c {
    type Error = Infallible;
  }

  impl I2c for MockI2c {
    fn transaction(
      &mut self,
      address: u8,
      operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
      let mut st = self.state.borrow_mut();
      let idx = (0..2)
        .find(|&i| st.lpn_high[i] && st.addrs[i] == address)
        .expect("no active sensor at I2C address");

      let mut last_reg = 0u8;
      for op in operations {
        match op {
          Operation::Write(bytes) => {
            if let Some(&reg) = bytes.first() {
              last_reg = reg;
              if reg == REG_BANK_SELECT && bytes.len() >= 2 {
                st.banks[idx] = bytes[1];
              } else if reg == REG_I2C_SLAVE_ADDR && st.banks[idx] == BANK_SYSTEM && bytes.len() >= 2 {
                st.addrs[idx] = bytes[1];
              }
            }
          }
          Operation::Read(buf) => {
            if st.banks[idx] == BANK_SYSTEM && last_reg == REG_DEVICE_ID && buf.len() >= 2 {
              buf[0] = VL53L5CX_DEVICE_ID;
              buf[1] = VL53L5CX_REVISION_ID;
            } else {
              // Ranging frame bytes (4x4 = 32 bytes or 8x8 = 128 bytes)
              let mut flat = Vec::with_capacity(128);
              for row in 0..8 {
                for col in 0..8 {
                  flat.extend_from_slice(&st.frames[idx][row][col].to_le_bytes());
                }
              }
              let len = buf.len().min(flat.len());
              buf[..len].copy_from_slice(&flat[..len]);
            }
          }
        }
      }
      Ok(())
    }
  }

  struct MockPin {
    idx: usize,
    state: Rc<RefCell<MockBusState>>,
  }

  impl PinErrorType for MockPin {
    type Error = Infallible;
  }

  impl OutputPin for MockPin {
    fn set_low(&mut self) -> Result<(), Self::Error> {
      self.state.borrow_mut().lpn_high[self.idx] = false;
      Ok(())
    }

    fn set_high(&mut self) -> Result<(), Self::Error> {
      self.state.borrow_mut().lpn_high[self.idx] = true;
      Ok(())
    }
  }

  struct NoopDelay;
  impl DelayNs for NoopDelay {
    fn delay_ns(&mut self, _ns: u32) {}
  }

  #[test]
  fn setup_dual_vl53l5cx_chain_reassigns_second_address_and_polls_depth_maps() {
    let state = Rc::new(RefCell::new(MockBusState {
      lpn_high: [true, true],
      addrs: [VL53L5CX_DEFAULT_ADDR, VL53L5CX_DEFAULT_ADDR],
      banks: [BANK_DEFAULT, BANK_DEFAULT],
      frames: [[[0; 8]; 8]; 2],
    }));
    state.borrow_mut().frames[0][0][0] = 420;
    state.borrow_mut().frames[1][0][0] = 840;

    let mut pin_a = MockPin { idx: 0, state: state.clone() };
    let mut pin_b = MockPin { idx: 1, state: state.clone() };
    let mut delay = NoopDelay;

    let mut sensors = setup_vl53l5cx_chain(
      || MockI2c { state: state.clone() },
      &mut [(&mut pin_a, 0x29), (&mut pin_b, 0x30)],
      &mut delay,
      Vl53l5cxResolution::Res8x8,
    )
    .expect("dual VL53L5CX chain setup should succeed");

    assert_eq!(sensors[0].address, 0x29);
    assert_eq!(sensors[1].address, 0x30);

    let mut pipeline = AlertComponentPipeline::new();
    let p0 = sensors[0].poll_payload(&mut pipeline, 16);
    let p1 = sensors[1].poll_payload(&mut pipeline, 16);

    match p0 {
      Some(AlertPayload::DepthMap { width, height, distances_mm }) => {
        assert_eq!((width, height), (8, 8));
        assert_eq!(distances_mm[0][0], 420);
      }
      other => panic!("unexpected payload 0: {other:?}"),
    }
    match p1 {
      Some(AlertPayload::DepthMap { width, height, distances_mm }) => {
        assert_eq!((width, height), (8, 8));
        assert_eq!(distances_mm[0][0], 840);
      }
      other => panic!("unexpected payload 1: {other:?}"),
    }

    // Subsequent poll with unchanged frame is suppressed by change_threshold_mm.
    assert!(sensors[0].poll_payload(&mut pipeline, 16).is_none());

    // Verify AlertMessage with DepthMap roundtrips through postcard.
    let msg = AlertMessage {
      component_id: 2,
      severity: AlertSeverity::Info,
      timestamp_ms: 1234,
      payload: p1.unwrap(),
    };
    let mut buf = [0u8; 256];
    let encoded = postcard::to_slice(&msg, &mut buf).unwrap();
    let decoded: AlertMessage = postcard::from_bytes(encoded).unwrap();
    assert_eq!(decoded, msg);
  }
}
