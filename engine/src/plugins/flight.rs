use bevy::{ecs::entity::MapEntities, prelude::*};
use serde::{Deserialize, Serialize};

use crate::plugins::{
  physics::PhysicsBody,
  state::{AircraftMode, AircraftTargets, SpatialCache},
  world::Frequency,
};

#[derive(Bundle)]
pub struct AircraftBundle {
  pub aircraft: Aircraft,
  pub ident: FlightIdentifier,
  pub physics_body: PhysicsBody,
  pub targets: AircraftTargets,
  pub mode: AircraftMode,
  pub frequency: Frequency,
  pub flight_plan: FlightPlan,
  pub spatial_cache: SpatialCache,
}

/// Aircraft marker component.
#[derive(Component)]
pub struct Aircraft;

/// Callsign of a flight.
#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Component, Serialize, Deserialize,
)]
pub struct FlightIdentifier {
  pub airline: Airline,
  pub number: u16,
}

impl std::fmt::Display for FlightIdentifier {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}{}", self.airline.code(), self.number)
  }
}

impl core::str::FromStr for FlightIdentifier {
  type Err = ();

  fn from_str(str: &str) -> std::result::Result<Self, Self::Err> {
    if str.len() > 7 {
      return Err(());
    }

    let str = str.to_uppercase();
    let len = str.len();

    let airline = str.get(0..3).and_then(Airline::from_code);
    let number = str.get(3..len).and_then(|s| s.parse::<u16>().ok());
    if let (Some(airline), Some(number)) = (airline, number) {
      Ok(Self { airline, number })
    } else {
      Err(())
    }
  }
}

impl FlightIdentifier {
  pub fn new(airline: Airline, number: u16) -> Self {
    Self { airline, number }
  }
}

#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, strum::EnumIter,
)]
pub enum Airline {
  AAL,
  BAW,
  DAL,
  JBU,
  SKW,
  SWA,
  UAL,
}

impl Airline {
  pub fn from_code(str: impl AsRef<str>) -> Option<Self> {
    let str = str.as_ref();
    match str {
      "AAL" => Some(Self::AAL),
      "BAW" => Some(Self::BAW),
      "DAL" => Some(Self::DAL),
      "JBU" => Some(Self::JBU),
      "SKW" => Some(Self::SKW),
      "SWA" => Some(Self::SWA),
      "UAL" => Some(Self::UAL),
      _ => None,
    }
  }

  pub fn from_callsign_lowercase(str: impl AsRef<str>) -> Option<Self> {
    let str = str.as_ref();
    match str {
      "american" => Some(Self::AAL),
      "speedbird" => Some(Self::BAW),
      "delta" => Some(Self::DAL),
      "jetblue" => Some(Self::JBU),
      "skywest" => Some(Self::SKW),
      "southwest" => Some(Self::SWA),
      "united" => Some(Self::UAL),
      _ => None,
    }
  }
}

impl Airline {
  pub fn code(&self) -> &'static str {
    match self {
      Self::AAL => "AAL",
      Self::BAW => "BAW",
      Self::DAL => "DAL",
      Self::JBU => "JBU",
      Self::SKW => "SKW",
      Self::SWA => "SWA",
      Self::UAL => "UAL",
    }
  }

  pub fn callsign(&self) -> &'static str {
    match self {
      Self::AAL => "American",
      Self::BAW => "Speedbird",
      Self::DAL => "Delta",
      Self::JBU => "JetBlue",
      Self::SKW => "SkyWest",
      Self::SWA => "Southwest",
      Self::UAL => "United",
    }
  }

  pub fn full(&self) -> &'static str {
    match self {
      Self::AAL => "American Airlines",
      Self::BAW => "British Airways",
      Self::DAL => "Delta Air Lines",
      Self::JBU => "JetBlue Airways",
      Self::SKW => "SkyWest Airlines",
      Self::SWA => "Southwest Airlines",
      Self::UAL => "United Airlines",
    }
  }
}

#[derive(
  Debug, Clone, PartialEq, Eq, Default, Component, Serialize, Deserialize,
)]
pub enum FlightPlan {
  #[default]
  None,
  Active {
    /// The departure airport.
    departure: Entity,
    /// The destination airport.
    destination: Entity,
    /// A one-shot timer that triggers when the flight should call for pushback
    /// (ready on ground).
    scheduled_time: Timer,
    /// The speed in inches per second that an aircraft will cruise at.
    cruising_speed: u16,
    /// The altitude in inches that an aircraft will cruise at.
    cruising_altitude: i32,
  },
}

impl MapEntities for FlightPlan {
  fn map_entities<M: EntityMapper>(&mut self, entity_mapper: &mut M) {
    if let FlightPlan::Active {
      departure,
      destination,
      ..
    } = self
    {
      *departure = entity_mapper.get_mapped(*departure);
      *destination = entity_mapper.get_mapped(*destination);
    }
  }
}

impl FlightPlan {
  pub fn ifr_altitude_for_track(track: f32) -> i32 {
    if (0.0..180.0).contains(&track) {
      9000 * 12
    } else {
      10000 * 12
    }
  }

  /// Whether this flight plan departs from or arrives at `airport`.
  pub fn is_related(&self, airport: Option<Entity>) -> bool {
    let Some(airport) = airport else {
      return true;
    };
    match self {
      FlightPlan::Active {
        departure,
        destination,
        ..
      } => *departure == airport || *destination == airport,
      FlightPlan::None => false,
    }
  }
}

#[cfg(test)]
mod tests {
  use core::str::FromStr;

  use super::*;

  #[test]
  fn flight_identifier_from_str() {
    // Normal.
    assert_eq!(
      FlightIdentifier::from_str("AAL1234").unwrap(),
      FlightIdentifier::new(Airline::AAL, 1234)
    );
    assert_eq!(
      FlightIdentifier::from_str("SWA9999").unwrap(),
      FlightIdentifier::new(Airline::SWA, 9999)
    );
    assert!(FlightIdentifier::from_str("SKW123").is_ok());
    assert!(FlightIdentifier::from_str("AAL12").is_ok());
    assert!(FlightIdentifier::from_str("AAL0012").is_ok());

    // Case insensetive.
    assert_eq!(
      FlightIdentifier::from_str("aal1234").unwrap(),
      FlightIdentifier::new(Airline::AAL, 1234)
    );
    assert_eq!(
      FlightIdentifier::from_str("Dal9999").unwrap(),
      FlightIdentifier::new(Airline::DAL, 9999)
    );

    // Invalid identifiers.
    assert!(FlightIdentifier::from_str("XXX123").is_err());
    assert!(FlightIdentifier::from_str("AA1234").is_err());
    assert!(FlightIdentifier::from_str("AAL12A4").is_err());
    assert!(FlightIdentifier::from_str("AALabc").is_err());
    assert!(FlightIdentifier::from_str("AAL").is_err());
    assert!(FlightIdentifier::from_str("AL123").is_err());
  }
}
