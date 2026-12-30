//! # MPU6050 6-Axis IMU Driver & Separate Accel / Gyro Alert Drivers
//!
//! Reads raw accelerometer and gyroscope samples from an InvenSense MPU6050
//! over `embedded_hal::i2c::I2c` and exposes separate [`Accel3AxisSensor`] and
//! [`Gyro3AxisSensor`] [`SensorDriver`] adapters.

use embedded_hal::i2c::I2c;

use crate::{
  alerts::models::components::AlertPayload,
  alerts::module::components::AlertComponentPipeline,
};

use super::SensorDriver;

/// Default 7-bit I2C address (`AD0` low). Use `0x69` if `AD0` is pulled high.
pub const MPU6050_ADDR_DEFAULT: u8 = 0x68;
const REG_PWR_MGMT_1: u8 = 0x6B;
const REG_GYRO_CONFIG: u8 = 0x1B;
const REG_ACCEL_CONFIG: u8 = 0x1C;
const REG_ACCEL_XOUT_H: u8 = 0x3B;

/// Optional axis remapping and sign inversion for custom PCB mounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Mpu6050AxisOrientation {
  /// Axis indices `[x_src, y_src, z_src]` in `0..=2`. Default `[0, 1, 2]`.
  pub axes: [u8; 3],
  /// Sign multipliers (`1` or `-1`) applied after axis remapping. Default `[1, 1, 1]`.
  pub signs: [i8; 3],
}

impl Default for Mpu6050AxisOrientation {
  fn default() -> Self {
    Self {
      axes: [0, 1, 2],
      signs: [1, 1, 1],
    }
  }
}

impl Mpu6050AxisOrientation {
  /// Remaps `[x, y, z]` according to `self.axes` and `self.signs`.
  pub fn apply(&self, raw: [i16; 3]) -> [i16; 3] {
    let pick = |idx: u8, sign: i8| -> i16 {
      let v = raw[idx.min(2) as usize];
      if sign < 0 {
        v.saturating_neg()
      } else {
        v
      }
    };
    [
      pick(self.axes[0], self.signs[0]),
      pick(self.axes[1], self.signs[1]),
      pick(self.axes[2], self.signs[2]),
    ]
  }
}

/// Low-level MPU6050 I2C driver (±2g accel, ±500 deg/s gyro).
#[derive(Debug, Clone)]
pub struct Mpu6050Driver<I2C> {
  pub i2c: I2C,
  pub addr: u8,
  pub orientation: Mpu6050AxisOrientation,
}

impl<I2C: I2c> Mpu6050Driver<I2C> {
  pub fn new(i2c: I2C, addr: u8, orientation: Mpu6050AxisOrientation) -> Self {
    Self {
      i2c,
      addr,
      orientation,
    }
  }

  /// Wakes the MPU6050 out of sleep mode and configures ±2g accel and ±500 deg/s gyro.
  pub fn init(&mut self) -> Result<(), I2C::Error> {
    // Clear sleep bit (PWR_MGMT_1 = 0x00)
    self.i2c.write(self.addr, &[REG_PWR_MGMT_1, 0x00])?;
    // Gyro full scale ±500 deg/s (FS_SEL = 1 -> 0x08; 65.5 LSB / (deg/s))
    self.i2c.write(self.addr, &[REG_GYRO_CONFIG, 0x08])?;
    // Accel full scale ±2g (AFS_SEL = 0 -> 0x00; 16384 LSB / g)
    self.i2c.write(self.addr, &[REG_ACCEL_CONFIG, 0x00])?;
    Ok(())
  }

  /// Reads 14 bytes from `ACCEL_XOUT_H` and returns `(Accel3Axis, Gyro3Axis)` payloads.
  pub fn read_samples(&mut self) -> Result<(AlertPayload, AlertPayload), I2C::Error> {
    let mut buf = [0u8; 14];
    self.i2c.write_read(self.addr, &[REG_ACCEL_XOUT_H], &mut buf)?;

    let raw_ax = i16::from_be_bytes([buf[0], buf[1]]);
    let raw_ay = i16::from_be_bytes([buf[2], buf[3]]);
    let raw_az = i16::from_be_bytes([buf[4], buf[5]]);
    // buf[6..8] is temperature
    let raw_gx = i16::from_be_bytes([buf[8], buf[9]]);
    let raw_gy = i16::from_be_bytes([buf[10], buf[11]]);
    let raw_gz = i16::from_be_bytes([buf[12], buf[13]]);

    // Convert to milli-g (16384 LSB/g) and tenths of deg/s (65.5 LSB/(deg/s) -> *10 / 65.5 ≈ *20 / 131)
    let to_mg = |raw: i16| -> i16 { ((raw as i32 * 1000) / 16384) as i16 };
    let to_tdps = |raw: i16| -> i16 { ((raw as i32 * 20) / 131) as i16 };

    let accel = self.orientation.apply([to_mg(raw_ax), to_mg(raw_ay), to_mg(raw_az)]);
    let gyro = self.orientation.apply([to_tdps(raw_gx), to_tdps(raw_gy), to_tdps(raw_gz)]);

    Ok((
      AlertPayload::Accel3Axis {
        x_mg: accel[0],
        y_mg: accel[1],
        z_mg: accel[2],
      },
      AlertPayload::Gyro3Axis {
        x_tdps: gyro[0],
        y_tdps: gyro[1],
        z_tdps: gyro[2],
      },
    ))
  }
}

/// Separate Accelerometer [`SensorDriver`] adapter with deadband filtering.
#[derive(Debug, Clone, Copy)]
pub struct Accel3AxisSensor<R> {
  pub reader: R,
  pub deadband_mg: i16,
  pub last: [i16; 3],
}

impl<R: FnMut() -> Option<[i16; 3]>> Accel3AxisSensor<R> {
  pub fn new(reader: R, deadband_mg: i16) -> Self {
    Self {
      reader,
      deadband_mg,
      last: [0; 3],
    }
  }
}

impl<R: FnMut() -> Option<[i16; 3]>> SensorDriver for Accel3AxisSensor<R> {
  fn poll_payload(
    &mut self,
    _pipeline: &mut AlertComponentPipeline,
    _dt_ms: u32,
  ) -> Option<AlertPayload> {
    let cur = (self.reader)()?;
    let changed = cur
      .iter()
      .zip(self.last.iter())
      .any(|(&c, &l)| c.saturating_sub(l).abs() >= self.deadband_mg);
    if changed {
      self.last = cur;
      Some(AlertPayload::Accel3Axis {
        x_mg: cur[0],
        y_mg: cur[1],
        z_mg: cur[2],
      })
    } else {
      None
    }
  }
}

/// Separate Gyroscope [`SensorDriver`] adapter with deadband filtering.
#[derive(Debug, Clone, Copy)]
pub struct Gyro3AxisSensor<R> {
  pub reader: R,
  pub deadband_tdps: i16,
  pub last: [i16; 3],
}

impl<R: FnMut() -> Option<[i16; 3]>> Gyro3AxisSensor<R> {
  pub fn new(reader: R, deadband_tdps: i16) -> Self {
    Self {
      reader,
      deadband_tdps,
      last: [0; 3],
    }
  }
}

impl<R: FnMut() -> Option<[i16; 3]>> SensorDriver for Gyro3AxisSensor<R> {
  fn poll_payload(
    &mut self,
    _pipeline: &mut AlertComponentPipeline,
    _dt_ms: u32,
  ) -> Option<AlertPayload> {
    let cur = (self.reader)()?;
    let changed = cur
      .iter()
      .zip(self.last.iter())
      .any(|(&c, &l)| c.saturating_sub(l).abs() >= self.deadband_tdps);
    if changed {
      self.last = cur;
      Some(AlertPayload::Gyro3Axis {
        x_tdps: cur[0],
        y_tdps: cur[1],
        z_tdps: cur[2],
      })
    } else {
      None
    }
  }
}
