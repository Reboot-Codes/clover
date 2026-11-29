#![no_std]
#![no_main]

use core::cell::RefCell;
use core::ptr::addr_of_mut;
use defmt::*;
use defmt_rtt as _;
use embassy_embedded_hal::shared_bus::blocking::spi::SpiDevice;
use embassy_executor::{
  Executor,
  Spawner,
};
use embassy_rp::{
  gpio::{
    Input,
    Level,
    Output,
    Pull,
  },
  multicore::Stack,
  peripherals::SPI0,
  spi::{
    Config as SpiConfig,
    Spi,
  },
};
use embassy_sync::blocking_mutex::{
  Mutex,
  raw::CriticalSectionRawMutex,
};
use panic_probe as _;
use static_cell::StaticCell;

use carbon_fiber::{
  commands::models::components::indicators::{
    BinaryIndicator,
    IndicatorComponent,
  },
  module::{
    Module,
    comms::{
      CommsWorker,
      can2::{
        CAN2,
        Mcp2515Driver,
        mcp2515_lib as mcp2515,
      },
    },
  },
};

type SpiBus =
  Mutex<CriticalSectionRawMutex, RefCell<Spi<'static, SPI0, embassy_rp::spi::Blocking>>>;

type BlinkieSpiDevice = SpiDevice<
  'static,
  CriticalSectionRawMutex,
  Spi<'static, SPI0, embassy_rp::spi::Blocking>,
  Output<'static>,
>;

type BlinkieComms = CommsWorker<'static, CAN2<Mcp2515Driver<BlinkieSpiDevice, Input<'static>>>>;

static mut CORE1_STACK: Stack<16384> = Stack::new();
static EXECUTOR1: StaticCell<Executor> = StaticCell::new();
static SPI_BUS: StaticCell<SpiBus> = StaticCell::new();

#[cortex_m_rt::exception]
unsafe fn HardFault(ef: &cortex_m_rt::ExceptionFrame) -> ! {
  error!("HardFault! ExceptionFrame: {:?}", defmt::Debug2Format(ef));
  let scb = unsafe { &*cortex_m::peripheral::SCB::PTR };
  error!("CFSR: {:#010x}, HFSR: {:#010x}", scb.cfsr.read(), scb.hfsr.read());
  loop {}
}

#[embassy_executor::task]
async fn comms_task(mut comms: BlinkieComms) {
  info!("comms_task starting on Core 1!");
  info!("Size of comms: {}", core::mem::size_of_val(&comms));
  info!("Before calling comms.run()...");
  let fut = comms.run();
  info!("comms.run() returned future of size: {}, about to await!", core::mem::size_of_val(&fut));
  fut.await;
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
  let p = embassy_rp::init(Default::default());

  info!("Starting up com.reboot-codes.clover.CORE.blinkie...");

  info!("Creating new SPI handle...");
  let spi = Spi::new_blocking(p.SPI0, p.PIN_18, p.PIN_19, p.PIN_16, SpiConfig::default());
  info!("Creating new SPI bus...");
  let spi_bus = SPI_BUS.init(Mutex::new(RefCell::new(spi)));
  info!("Defining MCP2515 pins...");
  let mcp_cs = Output::new(p.PIN_9, Level::High);
  let mcp_int = Input::new(p.PIN_6, Pull::Up);
  info!("Defining MCP2515 device...");
  let mcp_spi = SpiDevice::new(spi_bus, mcp_cs);

  info!("MCP2515 Initalized!");

  info!("Initalizing CAN bus...");
  let can2 = CAN2::mcp2515(mcp_spi, mcp_int).expect("Failed to initialize CAN2 MCP2515");
  info!("Initialized CAN bus!!");

  info!("Creating primary IndicatorComponent...");
  let mut light_comp = IndicatorComponent::new(
    0,
    BinaryIndicator::new(Output::new(p.PIN_25, Level::Low), false),
  );
  info!("Created primary indicator component!!");

  info!("Creating module...");
  let (comms, mut module) = Module::new(
    "blinkie",
    "com.reboot-codes.clover.CORE.blinkie",
    Some([b'1', b'2', b'3', b'4', b'5', b'6']),
  )
  .add_command_component(&mut light_comp)
  .build(can2);
  info!("Created module!!");

  info!("Spawning Comms thread on Core 2...");
  embassy_rp::multicore::spawn_core1(
    p.CORE1,
    unsafe { &mut *addr_of_mut!(CORE1_STACK) },
    move || {
      info!("Core 1 entry point reached!");
      let executor1 = EXECUTOR1.init(Executor::new());
      executor1.run(|spawner| {
        info!("Spawning comms_task on Core 1...");
        spawner.spawn(comms_task(comms)).unwrap();
      });
    },
  );
  info!("Comms thread spawned!");

  info!("Running Module thread...");
  module.run().await;
}
