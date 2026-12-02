use bevy::{ecs::entity::MapEntities, prelude::*};

use serde::{Deserialize, Serialize};
use strum::EnumDiscriminants;

use crate::{
  KNOT_TO_INCHES_PER_SECOND,
  geometry::delta_angle,
  plugins::{
    flight::FlightIdentifier,
    pathfinder::{GroundWaypoint, ParsedNode},
    world::Frequency,
  },
};

/// Turn speed in degrees per second.
pub const TURN_RATE: f32 = 2.0;
/// Climb/Descent speed in inches per second.
pub const ALTITUDE_RATE: u16 = 500;
/// Accel/Decel speed in inches per second per second.
pub const SPEED_RATE: f32 = KNOT_TO_INCHES_PER_SECOND * 2.0;
/// Touchdown deceleration in inches per second per second.
pub const TOUCHDOWN_SPEED_RATE: f32 = KNOT_TO_INCHES_PER_SECOND * 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct GameTime(usize);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GoAroundReason {
  Directed,
  TooHigh { altitude: u32 },
  Misaligned,
}

impl core::fmt::Display for GoAroundReason {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      GoAroundReason::Directed => {
        write!(f, "as directed")
      }
      GoAroundReason::TooHigh { altitude } => {
        write!(f, "too high (at: {} feet)", altitude / 12,)
      }
      GoAroundReason::Misaligned => {
        write!(f, "misaligned (runway is likely behind us)")
      }
    }
  }
}

#[derive(
  Debug, Clone, PartialEq, Serialize, Deserialize, EnumDiscriminants,
)]
#[strum_discriminants(name(TaskKind))]
pub enum Task {
  // Comms
  Ident,
  Frequency(Frequency),
  NamedFrequency(String),

  // Physics
  /// Heading in degrees.
  Heading(u16),
  /// Speed in knots.
  Speed(u16),
  /// Altitude in feet.
  Altitude(u16),

  // Navigation
  ResumeOwnNavigation,
  Direct(String),

  // Landing/Takeoff
  Land(String),
  GoAround(GoAroundReason),
  Takeoff(String),

  // Taxiing
  Taxi(Vec<ParsedNode>),
  TaxiContinue,
  TaxiHold,
  AntiCollisionHalt,
  LineUp(String),
}

#[derive(Debug, Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct AircraftCommand {
  pub frequency: Frequency,
  pub identifier: FlightIdentifier,
  pub tasks: Vec<Task>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AircraftReplyKind {
  None,
  Raw(String),

  // Task.
  Invalid(String),
  Frequency(Frequency),
  NamedFrequency(String),
  Heading {
    present: u16,
    target: u16,
  },
  Speed {
    present: u16,
    target: u16,
  },
  Altitude {
    present: i32,
    target: i32,
  },
  ResumeOwnNavigation,
  Direct(String),
  Land(String),
  GoAround {
    runway: String,
    reason: GoAroundReason,
  },
  Takeoff(String),
  Taxi(Vec<String>),
  TaxiContinue,
  TaxiHold,
  LineUp(String),

  // Callouts.
  OnReadyPushback {
    gate: String,
  },
  OnReadyTaxi,
  OnReadyTakeoff,
  OnDeparture,
  OnArrival {
    present: i32,
    target: i32,
  },
  OnLanding {
    runway: String,
    /// Distance from the runway start, in nautical miles.
    dist: u8,
  },
  OnTouchdown {
    runway: String,
  },
}

impl AircraftReplyKind {
  pub fn facility(&self) -> Option<&'static str> {
    Some(match self {
      AircraftReplyKind::OnArrival { .. } => "Approach",
      AircraftReplyKind::OnDeparture => "Departure",
      AircraftReplyKind::OnReadyPushback { .. }
      | AircraftReplyKind::OnReadyTaxi
      | AircraftReplyKind::OnTouchdown { .. } => "Ground",
      AircraftReplyKind::OnReadyTakeoff
      | AircraftReplyKind::OnLanding { .. } => "Tower",
      _ => return None,
    })
  }

  pub fn spoken_callout(&self, callsign: &str) -> Option<String> {
    let facility = self.facility()?;
    Some(format!("{facility}, {callsign}, {}", self.spoken()))
  }

  /// Reply phrased for TTS: runways and numbers per FAA JO 7110.65 §2-4-17.
  pub fn spoken(&self) -> String {
    self.render(true)
  }

  /// Single source of reply wording. `spoken` swaps values (runways, numbers,
  /// gates) for their TTS phrasing; [`Display`](core::fmt::Display) uses raw.
  fn render(&self, spoken: bool) -> String {
    let rwy = |r: &str| if spoken { say_runway(r) } else { r.to_owned() };
    let digits = |s: String| if spoken { say_digits(&s) } else { s };
    let alt = |ft: i32| {
      if spoken {
        say_altitude(ft)
      } else {
        format!("{ft} feet")
      }
    };

    match self {
      AircraftReplyKind::None => String::new(),
      AircraftReplyKind::Raw(raw) => raw.clone(),

      // Tasks.
      AircraftReplyKind::Invalid(invalid) => format!("ERR: {invalid}"),
      AircraftReplyKind::Frequency(frequency) => {
        format!("tuning to {frequency}")
      }
      AircraftReplyKind::NamedFrequency(name) => format!("contact {name}"),
      AircraftReplyKind::Heading { present, target } => format!(
        "turn {} heading {}",
        turn_direction(*present, *target),
        digits(format!("{target:03}"))
      ),
      AircraftReplyKind::Speed { present: _, target } => {
        let knots = (*target as f32 / KNOT_TO_INCHES_PER_SECOND).round() as u16;
        format!("maintain {} knots", digits(knots.to_string()))
      }
      AircraftReplyKind::Altitude { present, target } => {
        let direction = if target > present { "climb" } else { "descend" };
        format!("{direction} maintain {}", alt(target / 12))
      }
      AircraftReplyKind::ResumeOwnNavigation => "resume as filed".to_owned(),
      AircraftReplyKind::Direct(waypoint) => format!("direct to {waypoint}"),
      AircraftReplyKind::Land(runway) => {
        format!("cleared to land runway {}", rwy(runway))
      }
      AircraftReplyKind::GoAround { runway, reason } => {
        format!("runway {}, going around: {reason}", rwy(runway))
      }
      AircraftReplyKind::Takeoff(runway) => {
        format!("cleared for take off runway {}", rwy(runway))
      }
      AircraftReplyKind::Taxi(_) => {
        // TODO: We should probably take in the underlying waypoints or a thin
        // representation so we can serialize to:
        // "taxiing to runway 28R via ...".
        "taxiing".to_owned()
      }
      AircraftReplyKind::TaxiContinue => "continue taxi".to_owned(),
      AircraftReplyKind::TaxiHold => "hold position".to_owned(),
      AircraftReplyKind::LineUp(runway) => {
        format!("line up and wait runway {}", rwy(runway))
      }

      // Callouts.
      AircraftReplyKind::OnReadyPushback { gate } => {
        let gate = if spoken {
          say_alnum(gate)
        } else {
          gate.clone()
        };
        // TODO: change to pushback once it's implemented.
        format!("at gate {gate}, ready for taxi")
      }
      AircraftReplyKind::OnReadyTaxi => "ready for taxi".to_owned(),
      AircraftReplyKind::OnReadyTakeoff => "ready for takeoff".to_owned(),
      AircraftReplyKind::OnDeparture => "flying the SID".to_owned(),
      AircraftReplyKind::OnArrival { present, target } => {
        // Pilots report altitude to the nearest 100 ft.
        let round_100 =
          |inches: i32| (inches as f32 / 1200.0).round() as i32 * 100;
        let (present, target) = (round_100(*present), round_100(*target));
        let mut s = format!("with you at {}", alt(present));
        if target < present {
          s += &format!(" descending through {}", alt(target));
        }
        s
      }
      AircraftReplyKind::OnLanding { runway, dist } => {
        format!("ILS runway {}, {dist} mile final", rwy(runway))
      }
      AircraftReplyKind::OnTouchdown { runway } => {
        format!("on runway {} request taxi to the gate", rwy(runway))
      }
    }
  }
}

const SPOKEN_DIGITS: [&str; 10] = [
  "zero", "one", "two", "three", "four", "five", "six", "seven", "eight",
  "niner",
];

fn turn_direction(present: u16, target: u16) -> &'static str {
  if delta_angle(present as f32, target as f32) > 0.0 {
    "right"
  } else {
    "left"
  }
}

/// "250" -> "two five zero".
fn say_digits(s: &str) -> String {
  s.chars()
    .filter_map(|c| c.to_digit(10))
    .map(|d| SPOKEN_DIGITS[d as usize])
    .collect::<Vec<_>>()
    .join(" ")
}

const SPOKEN_LETTERS: [&str; 26] = [
  "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
  "india", "juliett", "kilo", "lima", "mike", "november", "oscar", "papa",
  "quebec", "romeo", "sierra", "tango", "uniform", "victor", "whiskey",
  "x-ray", "yankee", "zulu",
];

/// "C10" -> "charlie one zero".
fn say_alnum(s: &str) -> String {
  s.chars()
    .filter_map(|c| {
      if let Some(d) = c.to_digit(10) {
        Some(SPOKEN_DIGITS[d as usize])
      } else if c.is_ascii_alphabetic() {
        Some(SPOKEN_LETTERS[(c.to_ascii_uppercase() as u8 - b'A') as usize])
      } else {
        None
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

/// "28R" -> "two eight right", "01L" -> "one left".
fn say_runway(runway: &str) -> String {
  let (num, side) = runway.split_at(
    runway
      .find(|c: char| !c.is_ascii_digit())
      .unwrap_or(runway.len()),
  );
  let side = match side {
    "L" => " left",
    "R" => " right",
    "C" => " center",
    _ => "",
  };
  // US runways drop the leading zero: "01L" -> "one left".
  format!("{}{side}", say_digits(num.trim_start_matches('0')))
}

/// 11000 -> "one one thousand", 4500 -> "four thousand five hundred",
/// 33000 -> "flight level three three zero".
fn say_altitude(feet: i32) -> String {
  if feet >= 18000 {
    return format!("flight level {}", say_digits(&(feet / 100).to_string()));
  }

  let (thousands, hundreds) = (feet / 1000, feet % 1000 / 100);
  let mut s = String::new();
  if thousands > 0 {
    s += &format!("{} thousand", say_digits(&thousands.to_string()));
  }
  if hundreds > 0 {
    s += &format!(" {} hundred", SPOKEN_DIGITS[hundreds as usize]);
  }
  if s.is_empty() {
    "zero".to_owned()
  } else {
    s.trim().to_owned()
  }
}

impl core::fmt::Display for AircraftReplyKind {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(&self.render(false))
  }
}

impl AircraftReplyKind {
  pub fn is_none(&self) -> bool {
    matches!(self, Self::None)
  }
}

#[derive(Debug, Clone, PartialEq, Message, Serialize, Deserialize)]
pub struct AircraftReply {
  pub frequency: Frequency,
  pub identifier: FlightIdentifier,
  pub parts: Vec<AircraftReplyKind>,
}

impl core::fmt::Display for AircraftReply {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    for (i, part) in self.parts.iter().filter(|p| !p.is_none()).enumerate() {
      if i != 0 {
        write!(f, ", ")?;
      } else {
        // TODO: Make the first char of this one uppercase.
      }

      write!(f, "{part}")?;
    }

    write!(f, ".")
  }
}

#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub enum AircraftMode {
  Parked {
    at: GroundWaypoint,
    state: ParkedState,
  },
  Pushback {
    to: GroundWaypoint,
    state: PushbackState,
  },
  Taxi {
    current: GroundWaypoint,
    waypoints: Vec<GroundWaypoint>,
    anti_collision: TaxiAntiCollision,
  },
  Takeoff {
    runway: Entity,
  },
  Flying {
    state: FlyingState,
  },
  Landing {
    runway: Entity,
    on_localizer: bool,
    on_glideslope: bool,
  },
  Touchdown {
    runway: Entity,
  },
}

impl MapEntities for AircraftMode {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    match self {
      AircraftMode::Parked { .. } => {}
      AircraftMode::Pushback { .. } => {}
      AircraftMode::Taxi { .. } => {}
      AircraftMode::Takeoff { runway } => {
        *runway = entity_mapper.get_mapped(*runway);
      }
      AircraftMode::Flying { state } => {
        state.map_entities(entity_mapper);
      }
      AircraftMode::Landing { runway, .. } => {
        *runway = entity_mapper.get_mapped(*runway);
      }
      AircraftMode::Touchdown { runway } => {
        *runway = entity_mapper.get_mapped(*runway);
      }
    }
  }
}

impl AircraftMode {
  pub fn do_physics(&self) -> bool {
    !matches!(self, AircraftMode::Parked { .. })
  }

  pub fn is_in_air(&self) -> bool {
    match self {
      AircraftMode::Parked { .. } => false,
      AircraftMode::Pushback { .. } => false,
      AircraftMode::Taxi { .. } => false,
      AircraftMode::Takeoff { .. } => true,
      AircraftMode::Flying { .. } => true,
      AircraftMode::Landing { .. } => true,
      AircraftMode::Touchdown { .. } => false,
    }
  }

  pub fn is_on_ground(&self) -> bool {
    !self.is_in_air()
  }

  pub fn is_parked(&self) -> bool {
    matches!(self, Self::Parked { .. })
  }

  pub fn is_pushback(&self) -> bool {
    matches!(self, Self::Pushback { .. })
  }

  pub fn is_taxi(&self) -> bool {
    matches!(self, Self::Taxi { .. })
  }

  pub fn is_takeoff(&self) -> bool {
    matches!(self, Self::Takeoff { .. })
  }

  pub fn is_flying(&self) -> bool {
    matches!(self, Self::Flying { .. })
  }

  pub fn is_landing(&self) -> bool {
    matches!(self, Self::Landing { .. })
  }

  pub fn is_touchdown(&self) -> bool {
    matches!(self, Self::Touchdown { .. })
  }

  pub fn current_ground_wp(&self) -> Option<&GroundWaypoint> {
    match self {
      AircraftMode::Parked { at, .. } => Some(at),
      AircraftMode::Pushback { .. } => None,
      AircraftMode::Taxi { current, .. } => Some(current),
      AircraftMode::Takeoff { .. }
      | AircraftMode::Flying { .. }
      | AircraftMode::Landing { .. }
      | AircraftMode::Touchdown { .. } => None,
    }
  }
}

#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct AircraftTargets {
  /// Altitude to maintain in feet.
  pub altitude: i32,
  /// Heading to maintain in degrees.
  pub heading: f32,
  /// Speed to maintain in inches per second.
  pub speed: u16,
}

#[derive(Debug, Clone, PartialEq, Default, Reflect, Serialize, Deserialize)]
#[reflect(Default)]
pub enum HandedDirection {
  #[default]
  Right,
  Left,
}

#[derive(Debug, Clone, PartialEq, Default, Reflect, Serialize, Deserialize)]
#[reflect(Default)]
pub enum ParkedState {
  #[default]
  Dormant,
  Boarding,
  ReadyForPushback,
}

#[derive(Debug, Clone, PartialEq, Default, Reflect, Serialize, Deserialize)]
#[reflect(Default)]
pub enum PushbackState {
  #[default]
  Moving,
  Turning,
  ReadyForTaxi,
}

#[derive(
  Debug, Copy, Clone, Default, PartialEq, Reflect, Serialize, Deserialize,
)]
pub enum TaxiAntiCollision {
  /// Normal operation, will stop if a collision is detected.
  #[default]
  Armed,
  /// Stopped, collision detected. Won't move until collision is cleared.
  Stopped,
  /// Palyer override. Will move despite a collision. Reset after collision is
  /// no longer detected.
  Override,
  /// Player or waypoint ovveride. Won't move unless a continue is given.
  Holding,
}

#[derive(Debug, Clone, PartialEq, Default, Reflect, Serialize, Deserialize)]
#[reflect(Default)]
pub enum FlyingState {
  #[default]
  Normal,
  DirectTo(Entity),
  HoldingPattern {
    origin: IVec2,
    heading: f32,
    direction: HandedDirection,
  },
}

impl MapEntities for FlyingState {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    if let FlyingState::DirectTo(entity) = self {
      *entity = entity_mapper.get_mapped(*entity);
    }
  }
}

/// A cache of spatial data such as the airspace an aircraft is currently flying
/// over and the closest airport.
#[derive(
  Debug,
  Clone,
  Copy,
  PartialEq,
  Eq,
  Component,
  Serialize,
  Deserialize,
  MapEntities,
  Reflect,
  Default,
)]
#[reflect(Component, Default)]
pub struct SpatialCache {
  /// If an aircraft is over an airspace or not (x and y only, altitude not checked).
  #[entities]
  pub airspace: Option<Entity>,
  #[entities]
  pub closest_airport: Option<Entity>,
}
