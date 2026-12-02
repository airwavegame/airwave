use core::ops::RangeInclusive;

use bevy::prelude::*;

use crate::plugins::{
  behavior::BehaviorPlugin,
  physics::PhysicsPlugin,
  state::{AircraftCommand, AircraftReply},
};

/// Global simulation pipeline ordering.
#[derive(SystemSet, Debug, Clone, Hash, PartialEq, Eq)]
pub enum SimSet {
  /// Game decision logic.
  Decision,
  /// Reads [`AircraftCommand`] messages and applies them.
  Input,
  /// Integrates physics.
  Physics,
  /// Rebuilds derived caches (e.g. [`SpatialCache`]).
  Cache,
  /// Mode state transitions that react to physics and derived state.
  Reaction,
  /// Automatic ATC systems.
  AutoAtc,
  /// Read-only observers that observes or changes the meta state.
  Observe,
}

pub mod config;
pub mod game;
pub mod geometry;
pub mod plugins;

pub const TICK_RATE_HZ: u16 = 15;

pub const NAUTICALMILES_TO_INCHES: u32 = 72913;
pub const NAUTICALMILES_TO_FEET: f32 = 6076.115;
pub const KNOT_TO_FEET_PER_SECOND: f32 = 1.68781;

pub const AIRSPACE_RADIUS: f32 = NAUTICALMILES_TO_INCHES as f32 * 30.0;
pub const AIRSPACE_PADDING_RADIUS: f32 = NAUTICALMILES_TO_INCHES as f32 * 20.0;
pub const WORLD_RADIUS: f32 = NAUTICALMILES_TO_INCHES as f32 * 500.0;

pub const UP: f32 = 0.0;
pub const DOWN: f32 = 180.0;
pub const LEFT: f32 = 270.0;
pub const RIGHT: f32 = 90.0;
pub const CLOCKWISE: f32 = 90.0;
pub const COUNTERCLOCKWISE: f32 = 270.0;

pub const MIN_CRUISE_ALTITUDE: f32 = 28000.0;
pub const EAST_CRUISE_ALTITUDE: f32 = 37000.0;
pub const WEST_CRUISE_ALTITUDE: f32 = 38000.0;
pub const TRANSITION_ALTITUDE: f32 = 18000.0;
pub const ARRIVAL_ALTITUDE: f32 = 10000.0;
pub const APPROACH_ALTITUDE: f32 = 3000.0;

pub const DEFAULT_TICK_RATE_TPS: usize = 15;
pub const KNOT_TO_INCHES_PER_SECOND: f32 = 20.2537;

pub const DEPARTURE_WAIT_RANGE: RangeInclusive<u64> = 180..=900;

pub const MAX_TAXI_SPEED_KNOTS: f32 = 20.0;
pub const TAKEOFF_TO_FLYING_HEIGHT_FEET: f32 = 1000.0;

#[derive(Debug, Clone, Default)]
pub struct EnginePlugin;

impl Plugin for EnginePlugin {
  fn build(&self, app: &mut App) {
    app
      .insert_resource(Time::<Fixed>::from_hz(TICK_RATE_HZ as f64))
      .configure_sets(
        FixedUpdate,
        (
          SimSet::Decision,
          SimSet::Input,
          SimSet::Physics,
          SimSet::Cache,
          SimSet::Reaction,
          SimSet::AutoAtc,
          SimSet::Observe,
        )
          .chain(),
      )
      .add_message::<AircraftCommand>()
      .add_message::<AircraftReply>()
      .add_plugins((PhysicsPlugin, BehaviorPlugin));
  }
}
