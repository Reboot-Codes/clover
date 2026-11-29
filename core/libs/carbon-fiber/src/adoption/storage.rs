//! # Adoption PIN Persistence
//!
//! Provides storage backends for persisting module pairing PINs across reboots.

pub trait AdoptionStorage {
  fn load_pin(&mut self) -> Option<[u8; 6]>;
  fn save_pin(&mut self, pin: &[u8; 6]) -> Result<(), ()>;
  fn clear(&mut self) -> Result<(), ()>;
}

/// No-op storage backend for modules without persistence.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoStorage;

impl AdoptionStorage for NoStorage {
  fn load_pin(&mut self) -> Option<[u8; 6]> {
    None
  }
  fn save_pin(&mut self, _pin: &[u8; 6]) -> Result<(), ()> {
    Ok(())
  }
  fn clear(&mut self) -> Result<(), ()> {
    Ok(())
  }
}

/// In-memory storage backend for unit testing and simulation.
#[derive(Debug, Default, Clone)]
pub struct InMemoryStorage {
  pin: Option<[u8; 6]>,
}

impl InMemoryStorage {
  pub const fn new() -> Self {
    Self { pin: None }
  }

  pub const fn with_pin(pin: [u8; 6]) -> Self {
    Self { pin: Some(pin) }
  }
}

impl AdoptionStorage for InMemoryStorage {
  fn load_pin(&mut self) -> Option<[u8; 6]> {
    self.pin
  }
  fn save_pin(&mut self, pin: &[u8; 6]) -> Result<(), ()> {
    self.pin = Some(*pin);
    Ok(())
  }
  fn clear(&mut self) -> Result<(), ()> {
    self.pin = None;
    Ok(())
  }
}

pub const FLASH_MAGIC: [u8; 4] = *b"CLVR";

/// Computes CRC16-CCITT for flash integrity checks.
pub fn compute_crc(data: &[u8]) -> u16 {
  let mut crc = 0xFFFFu16;
  for &byte in data {
    crc ^= (byte as u16) << 8;
    for _ in 0..8 {
      if (crc & 0x8000) != 0 {
        crc = (crc << 1) ^ 0x1021;
      } else {
        crc <<= 1;
      }
    }
  }
  crc
}

/// Flash storage backend for RP microcontrollers (RP2040 / RP2350).
/// Reads directly from memory-mapped XIP space (`0x1000_0000 + flash_offset`),
/// validating magic `CLVR` bytes and CRC16 checksum.
pub struct FlashAdoptionStorage {
  pub flash_offset: u32,
  pub write_fn: Option<fn(offset: u32, data: &[u8]) -> Result<(), ()>>,
}

impl FlashAdoptionStorage {
  /// Last 4 KiB sector of standard 2 MiB flash on RP2040.
  pub const RP2040_DEFAULT_OFFSET: u32 = 2 * 1024 * 1024 - 4096; // 0x001F_F000
  /// Last 4 KiB sector of standard 4 MiB flash on RP2350.
  pub const RP2350_DEFAULT_OFFSET: u32 = 4 * 1024 * 1024 - 4096; // 0x003F_F000

  pub const fn new(flash_offset: u32) -> Self {
    Self {
      flash_offset,
      write_fn: None,
    }
  }

  pub const fn rp2040() -> Self {
    Self::new(Self::RP2040_DEFAULT_OFFSET)
  }

  pub const fn rp2350() -> Self {
    Self::new(Self::RP2350_DEFAULT_OFFSET)
  }

  pub fn with_writer(mut self, writer: fn(offset: u32, data: &[u8]) -> Result<(), ()>) -> Self {
    self.write_fn = Some(writer);
    self
  }
}

impl AdoptionStorage for FlashAdoptionStorage {
  fn load_pin(&mut self) -> Option<[u8; 6]> {
    #[cfg(feature = "mcu")]
    {
      const FLASH_BASE: usize = 0x1000_0000;
      let ptr = (FLASH_BASE + self.flash_offset as usize) as *const u8;
      let slice = unsafe { core::slice::from_raw_parts(ptr, 12) };
      if slice[0..4] == FLASH_MAGIC {
        let pin: [u8; 6] = slice[4..10].try_into().unwrap();
        let stored_crc = u16::from_le_bytes([slice[10], slice[11]]);
        if compute_crc(&pin) == stored_crc {
          return Some(pin);
        }
      }
      None
    }
    #[cfg(not(feature = "mcu"))]
    {
      None
    }
  }

  fn save_pin(&mut self, pin: &[u8; 6]) -> Result<(), ()> {
    let mut payload = [0u8; 12];
    payload[0..4].copy_from_slice(&FLASH_MAGIC);
    payload[4..10].copy_from_slice(pin);
    let crc = compute_crc(pin);
    payload[10..12].copy_from_slice(&crc.to_le_bytes());

    if let Some(writer) = self.write_fn {
      writer(self.flash_offset, &payload)
    } else {
      Ok(())
    }
  }

  fn clear(&mut self) -> Result<(), ()> {
    if let Some(writer) = self.write_fn {
      let empty = [0xFFu8; 12];
      writer(self.flash_offset, &empty)
    } else {
      Ok(())
    }
  }
}
