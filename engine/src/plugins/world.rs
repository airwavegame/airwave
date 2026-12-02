use std::{collections::HashMap, fmt, str::FromStr};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
  geometry::{inverse_degrees, move_point},
  plugins::pathfinder::{LineObject, Pathfinder},
};

#[derive(Debug, Resource, Default)]
pub struct AirportTemplates(pub HashMap<String, Handle<ImportedAirportAsset>>);

#[derive(Clone, Asset, TypePath, Serialize, Deserialize)]
pub struct ImportedAirportAsset {
  pub airport: AirportBundle,
  pub runways: Vec<RunwayBundle>,
  pub taxiways: Vec<ImportedTaxiway>,
  pub gates: Vec<GateBundle>,
}

impl Translate for ImportedAirportAsset {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.airport.translate(offset);
    for runway in self.runways.iter_mut() {
      runway.translate(offset);
    }
    for taxiway in self.taxiways.iter_mut() {
      taxiway.translate(offset);
    }
    for gate in self.gates.iter_mut() {
      gate.translate(offset);
    }
    self
  }
}

impl ImportedAirportAsset {
  pub fn spawn(
    mut self,
    commands: &mut Commands,
    id: Name,
    translate: IVec2,
  ) -> Entity {
    self.translate(translate);
    self.airport.id = id;

    commands
      .spawn(self.airport)
      .with_children(|c| {
        self.runways.into_iter().for_each(|runway| {
          c.spawn(runway);
        });
        self.taxiways.into_iter().for_each(|taxiway| {
          if let Some(kind) = taxiway.kind {
            c.spawn((taxiway.id, taxiway.taxiway, kind));
          } else {
            c.spawn((taxiway.id, taxiway.taxiway));
          }
        });
        self.gates.into_iter().for_each(|gate| {
          c.spawn(gate);
        });
      })
      .id()
  }

  pub fn line_objects(&self) -> Vec<LineObject> {
    let mut line_objects: Vec<LineObject> = Vec::new();
    line_objects.extend(self.taxiways.iter().map(LineObject::from));
    line_objects.extend(self.runways.iter().map(LineObject::from));
    line_objects.extend(self.gates.iter().map(LineObject::from));

    line_objects
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedTaxiway {
  pub id: Name,
  pub taxiway: Taxiway,
  pub kind: Option<SpecialTaxiway>,
}

impl Extend for ImportedTaxiway {
  fn extend(&mut self, inches: f32) -> &mut Self {
    self.taxiway.extend(inches);
    self
  }
}

impl Translate for ImportedTaxiway {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.taxiway.translate(offset);
    self
  }
}

#[derive(Clone, Bundle, Serialize, Deserialize)]
pub struct AirspaceBundle {
  pub id: Name,
  pub airspace: Airspace,
}

#[derive(Clone, Bundle, Serialize, Deserialize)]
pub struct AirportBundle {
  pub id: Name,
  pub airport: Airport,
  pub frequencies: Frequencies,
  pub statuses: AirportStatus,
  pub pathfinder: Pathfinder,
}

impl AirportBundle {
  pub fn with_statuses(mut self, statuses: AirportStatus) -> Self {
    self.statuses = statuses;
    self
  }

  pub fn find_center_from_pathfinder(&self) -> IVec2 {
    let mut min = IVec2::ZERO;
    let mut max = IVec2::ZERO;
    for edge in self.pathfinder.graph.edge_weights() {
      if edge.x < min.x {
        min.x = edge.x;
      }
      if edge.x > max.x {
        max.x = edge.x;
      }
      if edge.y < min.y {
        min.y = edge.y;
      }
      if edge.y > max.y {
        max.y = edge.y;
      }
    }

    min.as_vec2().midpoint(max.as_vec2()).as_ivec2()
  }
}

#[derive(Clone, Bundle, Serialize, Deserialize)]
pub struct RunwayBundle {
  pub id: Name,
  pub runway: Runway,
  pub status: RunwayStatus,
}

impl RunwayBundle {
  pub fn new_inverse(&self, status: RunwayStatus) -> Self {
    Self {
      id: Name::new(
        RunwayStatus::invert_runway_name(self.id.as_str()).unwrap(),
      ),
      runway: Runway {
        start: self.runway.end(),
        heading: inverse_degrees(self.runway.heading),
        length: self.runway.length,
      },
      status,
    }
  }
}

#[derive(Clone, Bundle, Serialize, Deserialize)]
pub struct TaxiwayBundle {
  pub id: Name,
  pub taxiway: Taxiway,
}

#[derive(Clone, Bundle, Serialize, Deserialize)]
pub struct GateBundle {
  pub id: Name,
  pub gate: Gate,
}

#[derive(
  Debug, Clone, PartialEq, Default, Component, Reflect, Serialize, Deserialize,
)]
pub struct Airspace {
  pub origin: IVec2,
  pub for_airport: Option<Entity>,
}

#[derive(
  Debug,
  Copy,
  Clone,
  PartialEq,
  Default,
  Component,
  Reflect,
  Serialize,
  Deserialize,
)]
pub struct AirportStatus {
  pub divert_arrivals: bool,
  pub delay_departures: bool,
  pub automate_air: bool,
  pub automate_ground: bool,
}

impl AirportStatus {
  pub const DEFAULT: Self = Self {
    divert_arrivals: false,
    delay_departures: false,
    automate_air: false,
    automate_ground: false,
  };

  pub const DIVERTED: Self = Self {
    divert_arrivals: true,
    delay_departures: true,
    automate_air: false,
    automate_ground: false,
  };

  pub const AUTO: Self = Self {
    divert_arrivals: false,
    delay_departures: false,
    automate_air: true,
    automate_ground: true,
  };
}

#[derive(
  Debug, Clone, PartialEq, Default, Component, Reflect, Serialize, Deserialize,
)]
pub struct Airport {
  /// The origin that defines relative offsets of the runways, taxiways, and gates. In inches.
  pub origin: IVec2,
  /// The visual center of the airport. This defines where the camera will be positioned when using the quickview key for ground.
  pub visual_center: IVec2,
  /// The zoom to use when the quickview key for ground is pressed.
  pub visual_zoom: f32,
}

#[derive(
  Debug,
  Clone,
  Copy,
  PartialEq,
  Eq,
  Default,
  Component,
  Reflect,
  Serialize,
  Deserialize,
)]
#[reflect(Default)]
pub struct Frequency {
  /// The whole number of a frequency, `000.xx`, with a 1:1 precision. If whole is `123`, then the frequency is defined as `123.xx`.
  pub whole: u8,
  /// The decimal number of a frequency, `xxx.00`, with a precision of 1 = 0.005. If decimal is `1`, then the frequency is defined as `xxx.005`.
  pub decimal: u8,
}

impl fmt::Display for Frequency {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let millis = self.decimal as u32 * 5;
    let s = format!("{:03}", millis);
    let trimmed = s.trim_end_matches('0');
    if trimmed.is_empty() {
      write!(f, "{}.0", self.whole)
    } else {
      write!(f, "{}.{}", self.whole, trimmed)
    }
  }
}

impl FromStr for Frequency {
  type Err = ();

  fn from_str(s: &str) -> Result<Self, Self::Err> {
    let mut parts = s.splitn(2, '.');
    let whole = parts.next().ok_or(())?.parse::<u8>().map_err(|_| ())?;
    let decimal_str = parts.next().ok_or(())?;

    let decimal = if decimal_str.is_empty() {
      return Err(());
    } else {
      let decimal_int: u32 = decimal_str.parse().map_err(|_| ())?;
      let scale = 10u32.pow(decimal_str.len() as u32);
      (decimal_int * 200 / scale) as u8
    };

    Ok(Frequency { whole, decimal })
  }
}

impl Frequency {
  /// Used to make an AircraftCommand go through regardless if the frequency
  /// matches. Is also used for system messages so they show up globally.
  pub const GLOBAL: Frequency = Frequency::new(0, 0);
  /// Frequency for dormant aircraft and auto-only airports.
  pub const VOID: Frequency = Frequency::new(1, 0);

  /// Default 118.5 for all frequencies except center.
  pub const DEFAULT: Frequency = Frequency::new(118, 100);
  /// Default 118.7 for center.
  pub const DEFAULT_CENTER: Frequency = Frequency::new(118, 140);

  pub const fn new(whole: u8, decimal: u8) -> Self {
    Self { whole, decimal }
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StringFrequencies {
  pub approach: String,
  pub departure: String,
  pub tower: String,
  pub ground: String,
  pub center: String,
}

impl Default for StringFrequencies {
  fn default() -> Self {
    let default = Frequency::DEFAULT.to_string();
    Self {
      approach: default.clone(),
      departure: default.clone(),
      tower: default.clone(),
      ground: default.clone(),
      center: default,
    }
  }
}

#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct Frequencies {
  pub approach: Frequency,
  pub departure: Frequency,
  pub tower: Frequency,
  pub ground: Frequency,
  pub center: Frequency,
}

impl Default for Frequencies {
  fn default() -> Self {
    Self {
      approach: Frequency::DEFAULT,
      departure: Frequency::DEFAULT,
      tower: Frequency::DEFAULT,
      ground: Frequency::DEFAULT,
      center: Frequency::DEFAULT,
    }
  }
}

impl From<StringFrequencies> for Frequencies {
  fn from(value: StringFrequencies) -> Self {
    Self {
      approach: Frequency::from_str(&value.approach).unwrap(),
      departure: Frequency::from_str(&value.departure).unwrap(),
      tower: Frequency::from_str(&value.tower).unwrap(),
      ground: Frequency::from_str(&value.ground).unwrap(),
      center: Frequency::from_str(&value.center).unwrap(),
    }
  }
}

impl Frequencies {
  // TODO: Not great that a player who wants to pop into another airport has
  // the same freq as all the others. This should be fixed by allowing the
  // player to change frequencies AND by using realistic freqs when we actually
  // implement other airports. If either are shipped, we can remove this TODO.
  pub const AUTO_AIRPORT: Self = Self {
    approach: Frequency::VOID,
    departure: Frequency::VOID,
    tower: Frequency::VOID,
    ground: Frequency::VOID,
    center: Frequency::VOID,
  };

  pub fn try_from_string(&self, s: &str) -> Option<&Frequency> {
    match s {
      "approach" => Some(&self.approach),
      "departure" => Some(&self.departure),
      "tower" => Some(&self.tower),
      "ground" => Some(&self.ground),
      "center" => Some(&self.center),

      _ => None,
    }
  }
}

/// Trait for translating the positions of world entities by an offset.
pub trait Translate {
  fn translate(&mut self, offset: IVec2) -> &mut Self;
}

impl Translate for AirportBundle {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.airport.translate(offset);
    self.pathfinder.translate(offset);
    self
  }
}

impl Translate for RunwayBundle {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.runway.translate(offset);
    self
  }
}

impl Translate for TaxiwayBundle {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.taxiway.translate(offset);
    self
  }
}

impl Translate for GateBundle {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.gate.translate(offset);
    self
  }
}

impl Translate for Airspace {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.origin += offset;
    self
  }
}

impl Translate for Airport {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.origin += offset;
    self.visual_center += offset;
    self
  }
}

impl Translate for Runway {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.start += offset;
    self
  }
}

impl Translate for Taxiway {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.a += offset;
    self.b += offset;
    self
  }
}

impl Translate for Gate {
  fn translate(&mut self, offset: IVec2) -> &mut Self {
    self.pos += offset;
    self
  }
}

/// Trait for extending the ends of runways and taxiways.
pub trait Extend {
  fn extend(&mut self, inches: f32) -> &mut Self;
}

impl Extend for Runway {
  fn extend(&mut self, inches: f32) -> &mut Self {
    self.start =
      move_point(self.start.as_vec2(), self.heading, -inches).as_ivec2();
    self.length += (inches * 2.0) as u32;
    self
  }
}

impl Extend for Taxiway {
  fn extend(&mut self, inches: f32) -> &mut Self {
    let a = self.a.as_vec2();
    let b = self.b.as_vec2();
    let dir = (a - b).normalize_or_zero();
    self.a = (a + dir * inches).as_ivec2();
    self.b = (b - dir * inches).as_ivec2();
    self
  }
}

impl Extend for RunwayBundle {
  fn extend(&mut self, inches: f32) -> &mut Self {
    self.runway.extend(inches);
    self
  }
}

impl Extend for TaxiwayBundle {
  fn extend(&mut self, inches: f32) -> &mut Self {
    self.taxiway.extend(inches);
    self
  }
}

impl Extend for ImportedAirportAsset {
  fn extend(&mut self, inches: f32) -> &mut Self {
    self.runways.iter_mut().for_each(|r| {
      r.extend(inches);
    });
    self.taxiways.iter_mut().for_each(|t| {
      t.extend(inches);
    });
    self
  }
}

/// A runway extends from its `start` in the direction of `heading` for `length` inches.
#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct Runway {
  /// Starting point of the runway.
  pub start: IVec2,
  /// Heading of the runway in degrees.
  pub heading: f32,
  /// Length of the runway in inches.
  pub length: u32,
}

impl Runway {
  pub fn end(&self) -> IVec2 {
    move_point(self.start.as_vec2(), self.heading, self.length as f32)
      .as_ivec2()
  }
}

#[derive(
  Debug, Clone, Copy, Default, Component, Reflect, Serialize, Deserialize,
)]
pub struct RunwayStatus {
  pub departing: bool,
  pub arriving: bool,
}

impl RunwayStatus {
  pub const INACTIVE: Self = Self {
    departing: false,
    arriving: false,
  };

  pub const BOTH: Self = Self {
    departing: true,
    arriving: true,
  };

  pub fn active(&self) -> bool {
    self.departing || self.arriving
  }

  /// Inverts a runway name such as 27L to 09R.
  /// Rules: L -> R, R -> L, C -> C, deg -> deg + 180.
  pub fn invert_runway_name(name: impl AsRef<str>) -> Option<String> {
    let name = name.as_ref();
    let mut new_name = String::new();

    let deg = name.get(0..2)?.parse::<u16>().ok()?;
    let deg = (deg + 18) % 36;
    let deg = if deg == 0 { 36 } else { deg };
    new_name.push_str(&format!("{deg:02}"));

    let side = name.get(2..3);
    match side {
      Some("L") => {
        new_name.push('R');
      }
      Some("C") => {
        new_name.push('C');
      }
      Some("R") => {
        new_name.push('L');
      }
      _ => {}
    }

    Some(new_name)
  }
}

/// A taxiway that goes from `a` to `b` (points are in inches).
#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct Taxiway {
  /// Point A of a taxiway in inches.
  pub a: IVec2,
  /// Point B of a taxiway in inches.
  pub b: IVec2,
}

/// An optinoal component for marking special taxiways.
#[derive(
  Debug, Clone, PartialEq, Eq, Component, Reflect, Serialize, Deserialize,
)]
pub enum SpecialTaxiway {
  /// A "gate-taxiway" that connects gates to an apron or other taxiway.
  /// `String` is the ID of the gate.
  Gate(String),
  /// An apron is used as the trunk that connects gate-taxiways together.
  Apron,
  /// A taxiway that is to be used as a threshold (enterance) of a runway.
  /// `String` is the ID of the runway.
  RunwayThreshold(String),
}

#[derive(
  Debug, Clone, PartialEq, Component, Reflect, Serialize, Deserialize,
)]
pub struct Gate {
  /// Position of the gate in inches.
  pub pos: IVec2,
  /// The heading aircraft should face when at the gate, in degrees.
  pub heading: f32,
  /// Whether a gate is currently occupied.
  pub occupied: bool,
}

#[cfg(test)]
mod tests {
  use super::*;

  mod frequency {
    use super::*;

    #[test]
    fn display() {
      assert_eq!(
        Frequency {
          whole: 123,
          decimal: 90
        }
        .to_string(),
        "123.45"
      );
      assert_eq!(
        Frequency {
          whole: 118,
          decimal: 100
        }
        .to_string(),
        "118.5"
      );
      assert_eq!(
        Frequency {
          whole: 119,
          decimal: 1
        }
        .to_string(),
        "119.005"
      );
      assert_eq!(
        Frequency {
          whole: 123,
          decimal: 0
        }
        .to_string(),
        "123.0"
      );
    }

    #[test]
    fn from_str() {
      assert_eq!(
        "123.45".parse::<Frequency>(),
        Ok(Frequency {
          whole: 123,
          decimal: 90
        })
      );
      assert_eq!(
        "118.5".parse::<Frequency>(),
        Ok(Frequency {
          whole: 118,
          decimal: 100
        })
      );
      assert_eq!(
        "119.005".parse::<Frequency>(),
        Ok(Frequency {
          whole: 119,
          decimal: 1
        })
      );
      assert_eq!(
        "123.0".parse::<Frequency>(),
        Ok(Frequency {
          whole: 123,
          decimal: 0
        })
      );
    }

    #[test]
    fn round_trip() {
      assert_eq!("123.45".parse::<Frequency>().unwrap().to_string(), "123.45");
      assert_eq!("118.5".parse::<Frequency>().unwrap().to_string(), "118.5");
      assert_eq!(
        "119.005".parse::<Frequency>().unwrap().to_string(),
        "119.005"
      );
    }
  }

  mod runway_status {
    use super::*;

    #[test]
    fn invert_left() {
      assert_eq!(
        RunwayStatus::invert_runway_name("27L"),
        Some("09R".to_string())
      );
    }

    #[test]
    fn invert_right() {
      assert_eq!(
        RunwayStatus::invert_runway_name("09R"),
        Some("27L".to_string())
      );
    }

    #[test]
    fn invert_center() {
      assert_eq!(
        RunwayStatus::invert_runway_name("18C"),
        Some("36C".to_string())
      );
    }

    #[test]
    fn invert_no_side() {
      assert_eq!(
        RunwayStatus::invert_runway_name("09"),
        Some("27".to_string())
      );
    }

    #[test]
    fn invert_high_heading() {
      assert_eq!(
        RunwayStatus::invert_runway_name("33L"),
        Some("15R".to_string())
      );
    }

    #[test]
    fn invert_malformed_panics() {
      assert!(RunwayStatus::invert_runway_name("AB").is_none());
    }
  }
}
