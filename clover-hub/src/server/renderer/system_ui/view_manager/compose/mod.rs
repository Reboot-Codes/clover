//! Polaris composition re-exports.
//!
//! Replaces the legacy `view_management::compose` stub with [`polaris`].

use bevy::prelude::*;
pub use polaris::*;

#[derive(Component)]
pub struct ComposeView {}
