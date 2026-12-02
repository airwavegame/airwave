use core::f32::consts::PI;

use bevy::prelude::*;
use bevy::time::Virtual;

use serde::{Deserialize, Serialize};

use crate::geometry::{delta_angle, move_point, normalize_angle};
use crate::{
  KNOT_TO_INCHES_PER_SECOND, SimSet, TICK_RATE_HZ,
  plugins::state::{
    ALTITUDE_RATE, AircraftMode, AircraftTargets, SPEED_RATE,
    TOUCHDOWN_SPEED_RATE, TURN_RATE,
  },
};

/// Stall speed in knots (minimum safe flying speed).
const STALL_SPEED_KNOTS: f32 = 140.0;

#[derive(Debug, Clone, Resource, Reflect)]
#[reflect(Resource)]
pub struct SimSpeed(pub f32);

impl Default for SimSpeed {
  fn default() -> Self {
    Self(1.0)
  }
}

#[derive(Debug, Clone, Default)]
pub struct PhysicsPlugin;

impl Plugin for PhysicsPlugin {
  fn build(&self, app: &mut App) {
    app
      .register_type::<SimSpeed>()
      .init_resource::<SimSpeed>()
      .add_systems(PreUpdate, apply_sim_speed)
      .add_systems(
        FixedUpdate,
        (update_from_targets, update_aircraft_position)
          .chain()
          .in_set(SimSet::Physics),
      );
  }
}

/// Physical traits of an aircraft.
#[derive(
  Debug, Default, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct PhysicsBody {
  /// Position in inches.
  pub pos: IVec3,
  /// Heading in degrees.
  pub heading: f32,
  /// Speed in inches per second.
  pub speed: f32,
}

impl PhysicsBody {
  /// Returns the turning distance in inches.
  pub fn turn_distance(&self, new_angle: f32) -> f32 {
    let delta_ang = delta_angle(self.heading, new_angle).abs();

    let turning_radius = 360.0 / TURN_RATE;
    let turning_radius = turning_radius * self.speed;
    let turning_radius = turning_radius / (2.0 * PI);
    let turning_radius = turning_radius * 2.0;

    let percent_of = delta_ang.abs() / 180.0;
    let percent_of = (percent_of * PI + PI * 1.5).sin() / 2.0 + 0.5;

    turning_radius * percent_of
  }
}

fn apply_sim_speed(sim_speed: Res<SimSpeed>, mut time: ResMut<Time<Virtual>>) {
  if sim_speed.is_changed() {
    time.set_relative_speed(sim_speed.0);
  }
}

fn update_from_targets(
  mut query: Query<(&mut PhysicsBody, &AircraftMode, &AircraftTargets)>,
) {
  query.iter_mut().for_each(|(mut body, mode, targets)| {
    if !mode.do_physics() {
      return;
    }

    let mut altitude = body.pos.z;
    let mut heading = body.heading;
    let mut speed = body.speed;

    let altitude_rate = ALTITUDE_RATE as f32 / TICK_RATE_HZ as f32;
    let turn_rate = TURN_RATE / TICK_RATE_HZ as f32;
    let speed_rate = match mode {
      AircraftMode::Takeoff { .. } => KNOT_TO_INCHES_PER_SECOND * 4.5,
      AircraftMode::Touchdown { .. } => TOUCHDOWN_SPEED_RATE,
      _ => SPEED_RATE,
    } / TICK_RATE_HZ as f32;

    let stall_speed = STALL_SPEED_KNOTS * KNOT_TO_INCHES_PER_SECOND;

    // Snap values if they're close enough
    if ((body.pos.z - targets.altitude).abs() as f32) < altitude_rate {
      altitude = targets.altitude;
    }
    if (heading - targets.heading).abs() < turn_rate {
      heading = targets.heading;
    }
    if (speed as i32 - targets.speed as i32).abs() < speed_rate as i32 {
      speed = targets.speed as f32;
    }

    // Change if not equal
    if altitude != targets.altitude {
      // Aircraft can't climb until it reaches stall speed (for takeoff)
      if altitude < targets.altitude && speed < stall_speed {
        // Prevent climbing while below stall speed
      } else if altitude < targets.altitude {
        altitude += altitude_rate as i32;
      } else {
        altitude -= altitude_rate as i32;
      }
    }
    if heading != targets.heading {
      let delta_angle = delta_angle(heading, targets.heading);
      if delta_angle < 0.0 {
        heading -= turn_rate;
      } else {
        heading += turn_rate;
      }
    }
    if speed != targets.speed as f32 {
      if speed < targets.speed as f32 {
        speed += speed_rate;
      } else {
        speed -= speed_rate;
      }
    }

    if altitude != body.pos.z {
      body.pos.z = altitude;
    }
    if heading != body.heading {
      body.heading = normalize_angle(heading);
    }
    if speed != body.speed {
      body.speed = speed;
    }

    // Insta-stop for taxiing. This is to prevent an aircraft from going past a
    // waypoint by stopping instantly instead of rolling to a stop.
    if matches!(mode, AircraftMode::Taxi { .. }) {
      if targets.speed == 0 && body.speed > 0.0 {
        body.speed = 0.0;
      }

      if targets.heading != body.heading {
        body.heading = targets.heading;
      }
    }
  });
}

fn update_aircraft_position(
  mut query: Query<(&mut PhysicsBody, &AircraftMode)>,
) {
  query.iter_mut().for_each(|(mut body, mode)| {
    if !mode.do_physics() {
      return;
    }

    let movement =
      move_point(Vec2::ZERO, body.heading, body.speed / TICK_RATE_HZ as f32);

    body.pos.x += movement.x as i32;
    body.pos.y += movement.y as i32;
  });
}
