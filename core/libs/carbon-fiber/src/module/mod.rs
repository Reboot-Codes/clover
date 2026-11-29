use crate::{
  adoption::storage::{
    AdoptionStorage,
    NoStorage,
  },
  alerts::module::AlertComponent,
  commands::{
    models::components::ComponentTarget,
    module::CommandComponent,
  },
  module::comms::{
    CommsToModule,
    CommsWorker,
    ModuleChannels,
    ModuleToComms,
  },
};

#[cfg(feature = "defmt")]
use defmt::{
  debug,
  error,
  info,
  warn,
};
#[cfg(all(feature = "std", not(feature = "defmt")))]
use tracing::{
  debug,
  error,
  info,
  warn,
};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{
  Receiver,
  Sender,
};

pub mod comms;
pub mod hardware;
pub mod rand;

use snafu::Snafu;

#[derive(Debug, Snafu, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DispatchError {
  #[snafu(display("Component with id {component_id} not found."))]
  ComponentNotFound { component_id: u8 },

  #[snafu(display("Target variant mismatched for component {component_id}."))]
  MismatchedTarget { component_id: u8 },

  #[snafu(display("Pipeline buffer is full for component {component_id}."))]
  PipelineFull { component_id: u8 },
}

pub const MAX_COMPONENTS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct AdoptionDisplayInfo {
  pub pin: [u8; 6],
  pub rx_id: u16,
  pub tx_id: u16,
}

pub enum PinDisplayPolicy<H> {
  None,
  Display(u8),
  Custom(H),
}

#[allow(async_fn_in_trait)]
pub trait PinHandler {
  async fn handle(&mut self, info: AdoptionDisplayInfo);
}

impl PinHandler for () {
  async fn handle(&mut self, _info: AdoptionDisplayInfo) {}
}

impl<F, Fut> PinHandler for F
where
  F: FnMut(AdoptionDisplayInfo) -> Fut,
  Fut: core::future::Future<Output = ()>,
{
  async fn handle(&mut self, info: AdoptionDisplayInfo) {
    (self)(info).await;
  }
}

pub struct Module<'a, H = (), S = NoStorage> {
  pub module_id: &'static str,
  pub module_rfqdn: &'static str,
  pub static_pin: Option<[u8; 6]>,
  pub pin_display: PinDisplayPolicy<H>,
  pub storage: S,
  pub command_components: [Option<&'a mut dyn CommandComponent>; MAX_COMPONENTS],
  pub alert_components: [Option<&'a mut dyn AlertComponent>; MAX_COMPONENTS],
  pub count: usize,
}

impl<'a> Module<'a, (), NoStorage> {
  const NONE_CMD: Option<&'a mut dyn CommandComponent> = None;
  const NONE_ALERT: Option<&'a mut dyn AlertComponent> = None;

  pub fn new(
    module_id: &'static str,
    module_rfqdn: &'static str,
    static_pin: Option<[u8; 6]>,
  ) -> Self {
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Created new Module struct in memory!");
    }

    Self {
      module_id,
      module_rfqdn,
      static_pin,
      pin_display: PinDisplayPolicy::None,
      storage: NoStorage,
      command_components: [Self::NONE_CMD; MAX_COMPONENTS],
      alert_components: [Self::NONE_ALERT; MAX_COMPONENTS],
      count: 0,
    }
  }
}

impl<'a, H, S> Module<'a, H, S> {
  pub fn with_storage<NewS: AdoptionStorage>(self, storage: NewS) -> Module<'a, H, NewS> {
    Module {
      module_id: self.module_id,
      module_rfqdn: self.module_rfqdn,
      static_pin: self.static_pin,
      pin_display: self.pin_display,
      storage,
      command_components: self.command_components,
      alert_components: self.alert_components,
      count: self.count,
    }
  }

  pub fn add_command_component(mut self, comp: &'a mut dyn CommandComponent) -> Self {
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Registered new Command Component.");
    }

    let id = comp.id() as usize;
    self.command_components[id] = Some(comp);
    self.count += 1;
    self
  }

  pub fn add_alert_component(mut self, comp: &'a mut dyn AlertComponent) -> Self {
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Registered new Alert Component.");
    }

    let id = comp.id() as usize;
    self.alert_components[id] = Some(comp);
    self.count += 1;
    self
  }

  pub fn display_pin(self, component_id: u8) -> Module<'a, (), S> {
    Module {
      module_id: self.module_id,
      module_rfqdn: self.module_rfqdn,
      static_pin: self.static_pin,
      pin_display: PinDisplayPolicy::Display(component_id),
      storage: self.storage,
      command_components: self.command_components,
      alert_components: self.alert_components,
      count: self.count,
    }
  }

  pub fn handle_pin<F, Fut>(self, handler: F) -> Module<'a, F, S>
  where
    F: FnMut(AdoptionDisplayInfo) -> Fut,
    Fut: core::future::Future<Output = ()>,
  {
    Module {
      module_id: self.module_id,
      module_rfqdn: self.module_rfqdn,
      static_pin: self.static_pin,
      pin_display: PinDisplayPolicy::Custom(handler),
      storage: self.storage,
      command_components: self.command_components,
      alert_components: self.alert_components,
      count: self.count,
    }
  }

  pub fn dispatch_command(
    &mut self,
    component_id: u8,
    target: ComponentTarget,
    transition_ms: u16,
    flags: Option<crate::commands::models::components::GestureFlags>,
    tx_id: [u8; 16],
  ) -> Result<(), DispatchError> {
    if let Some(comp) = &mut self.command_components[component_id as usize] {
      comp
        .on_target(target, transition_ms, flags, tx_id)
        .map_err(|()| DispatchError::MismatchedTarget { component_id })
    } else {
      Err(DispatchError::ComponentNotFound { component_id })
    }
  }

  pub fn dispatch_target(&mut self, component_id: u8, target: ComponentTarget, transition_ms: u16) {
    let _ = self.dispatch_command(component_id, target, transition_ms, None, [0u8; 16]);
  }

  pub fn poll_alerts(
    &mut self,
    dt_ms: u32,
    tx_to_comms: &Sender<'static, CriticalSectionRawMutex, ModuleToComms, 16>,
  ) {
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Polling for new alerts...");
    }

    for slot in self.alert_components.iter_mut().flatten() {
      if let Some(msg) = slot.step(dt_ms) {
        let _ = tx_to_comms.try_send(ModuleToComms::Alert(msg));
      }
    }

    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Finished polling for alerts!");
    }
  }

  pub fn build<Bus>(self, bus: Bus) -> (CommsWorker<'static, Bus, S>, ModuleWorker<'a, H>)
  where
    S: AdoptionStorage,
  {
    self.build_with_channels(bus, &DEFAULT_CHANNELS)
  }

  pub fn build_with_channels<Bus>(
    mut self,
    bus: Bus,
    channels: &'static ModuleChannels<8, 16>,
  ) -> (CommsWorker<'static, Bus, S>, ModuleWorker<'a, H>)
  where
    S: AdoptionStorage,
  {
    let saved_pin = self.storage.load_pin();
    let adoption = crate::adoption::module::ModuleAdoptionContext::new_with_saved_pin(
      self.module_id,
      self.module_rfqdn,
      self.static_pin,
      saved_pin,
    );
    (
      CommsWorker::new(
        bus,
        adoption,
        self.storage,
        channels.to_comms.receiver(),
        channels.to_module.sender(),
      ),
      ModuleWorker {
        module: Module {
          module_id: self.module_id,
          module_rfqdn: self.module_rfqdn,
          static_pin: self.static_pin,
          pin_display: self.pin_display,
          storage: NoStorage,
          command_components: self.command_components,
          alert_components: self.alert_components,
          count: self.count,
        },
        rx_from_comms: channels.to_module.receiver(),
        tx_to_comms: channels.to_comms.sender(),
      },
    )
  }
}

pub static DEFAULT_CHANNELS: ModuleChannels<8, 16> = ModuleChannels::new();

/// Core 0: Owns the components and physical hardware pins.
/// Runs exclusively on the Core 0 local thread.
pub struct ModuleWorker<'a, H = ()> {
  pub module: Module<'a, H, NoStorage>,
  pub rx_from_comms: Receiver<'static, CriticalSectionRawMutex, CommsToModule, 8>,
  pub tx_to_comms: Sender<'static, CriticalSectionRawMutex, ModuleToComms, 16>,
}

impl<'a, H> ModuleWorker<'a, H> {
  pub fn poll_alerts(&mut self, dt_ms: u32) {
    self.module.poll_alerts(dt_ms, &self.tx_to_comms);
  }

  pub fn dispatch_command(
    &mut self,
    component_id: u8,
    target: ComponentTarget,
    transition_ms: u16,
    flags: Option<crate::commands::models::components::GestureFlags>,
    tx_id: [u8; 16],
  ) -> Result<(), DispatchError> {
    self
      .module
      .dispatch_command(component_id, target, transition_ms, flags, tx_id)
  }

  fn process_comms_msg(&mut self, msg: CommsToModule) {
    match msg {
      CommsToModule::DispatchTarget {
        component_id,
        target,
        transition_ms,
        flags,
        tx_id,
      } => {
        #[cfg(any(feature = "defmt", feature = "std"))]
        {
          info!("Dispatching commands...");
        }

        let _ = self.dispatch_command(component_id, target, transition_ms, flags, tx_id);
      }
      CommsToModule::EmergencyStop => {
        #[cfg(any(feature = "defmt", feature = "std"))]
        {
          warn!("E-STOP: Dispatching e-stop!!");
        }

        for slot in self.module.command_components.iter_mut().flatten() {
          slot.backtrack(50);
        }
      }
      CommsToModule::RunSelfTest => {
        #[cfg(any(feature = "defmt", feature = "std"))]
        {
          info!("Running self-test...");
        }

        let mut success = true;
        let mut failed_id = None;
        for slot in self.module.command_components.iter_mut().flatten() {
          if slot.self_test().is_err() {
            success = false;
            failed_id = Some(slot.id());
            break;
          }
        }

        #[cfg(any(feature = "defmt", feature = "std"))]
        {
          if success {
            info!("Self test passed!");
          } else {
            error!("Failed self test!");
          }
        }

        let _ = self.tx_to_comms.try_send(ModuleToComms::SelfTestResult {
          success,
          failed_component_id: failed_id,
          error_code: if success { 0 } else { 1 },
        });
      }
      _ => {}
    }
  }

  fn step_components(&mut self, dt_ms: u32) {
    // 2. Step command components & emit feedback
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Stepping command components...");
    }

    for slot in self.module.command_components.iter_mut().flatten() {
      if let Some((tx_id, feedback)) = slot.step(dt_ms) {
        let _ = self
          .tx_to_comms
          .try_send(ModuleToComms::Telemetry { tx_id, feedback });
      }
    }

    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      debug!("Finished stepping command components!");
    }

    // 3. Poll alert components
    self.poll_alerts(dt_ms);
  }

  pub fn step(&mut self, dt_ms: u32) {
    while let Ok(msg) = self.rx_from_comms.try_receive() {
      #[cfg(any(feature = "defmt", feature = "std"))]
      {
        debug!("Got message from comms thread!");
      }

      match msg {
        CommsToModule::AdoptionStarted { pin, rx_id, tx_id } => {
          let display_target = match &self.module.pin_display {
            PinDisplayPolicy::Display(comp_id) => Some(*comp_id),
            _ => None,
          };
          if let Some(comp_id) = display_target {
            let _ = self.dispatch_command(
              comp_id,
              ComponentTarget::DisplayPairingInfo { pin, rx_id, tx_id },
              0,
              None,
              [0u8; 16],
            );
          }
        }
        CommsToModule::AdoptionConfirmed => {
          let display_target = match &self.module.pin_display {
            PinDisplayPolicy::Display(comp_id) => Some(*comp_id),
            _ => None,
          };
          if let Some(comp_id) = display_target {
            let _ = self.dispatch_command(
              comp_id,
              ComponentTarget::DisplayClear,
              0,
              None,
              [0u8; 16],
            );
          }
        }
        other => self.process_comms_msg(other),
      }

      #[cfg(any(feature = "defmt", feature = "std"))]
      {
        debug!("Finished processing message from comms thread!");
      }
    }

    self.step_components(dt_ms);
  }
}

impl<'a, H: PinHandler> ModuleWorker<'a, H> {
  pub async fn step_async(&mut self, dt_ms: u32) {
    while let Ok(msg) = self.rx_from_comms.try_receive() {
      #[cfg(any(feature = "defmt", feature = "std"))]
      {
        debug!("Got message from comms thread!");
      }

      match msg {
        CommsToModule::AdoptionStarted { pin, rx_id, tx_id } => {
          let info = AdoptionDisplayInfo { pin, rx_id, tx_id };
          let display_target = match &mut self.module.pin_display {
            PinDisplayPolicy::Display(comp_id) => Some(*comp_id),
            PinDisplayPolicy::Custom(handler) => {
              handler.handle(info).await;
              None
            }
            PinDisplayPolicy::None => None,
          };

          if let Some(comp_id) = display_target {
            let _ = self.dispatch_command(
              comp_id,
              ComponentTarget::DisplayPairingInfo { pin, rx_id, tx_id },
              0,
              None,
              [0u8; 16],
            );
          }
        }
        CommsToModule::AdoptionConfirmed => {
          let display_target = match &self.module.pin_display {
            PinDisplayPolicy::Display(comp_id) => Some(*comp_id),
            _ => None,
          };
          if let Some(comp_id) = display_target {
            let _ = self.dispatch_command(
              comp_id,
              ComponentTarget::DisplayClear,
              0,
              None,
              [0u8; 16],
            );
          }
        }
        other => self.process_comms_msg(other),
      }

      #[cfg(any(feature = "defmt", feature = "std"))]
      {
        debug!("Finished processing message from comms thread!");
      }
    }

    self.step_components(dt_ms);
  }

  #[cfg(feature = "embassy-time")]
  pub async fn run(&mut self) -> ! {
    #[cfg(any(feature = "defmt", feature = "std"))]
    {
      info!("Starting CarbonFiber module...");
    }

    loop {
      self.step_async(10).await;
      embassy_time::Timer::after_millis(10).await;
    }
  }
}
