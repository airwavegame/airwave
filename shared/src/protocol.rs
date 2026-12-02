use bevy::{
  ecs::{
    component::Component,
    entity::{Entity, EntityHashMap, MapEntities},
    name::Name,
  },
  math::IVec3,
  prelude::{Command, Resource, World},
};
use engine::plugins::{
  flight::{Aircraft, AircraftBundle, FlightIdentifier, FlightPlan},
  pathfinder::Pathfinder,
  physics::PhysicsBody,
  state::{
    AircraftCommand, AircraftMode, AircraftReply, AircraftTargets, SpatialCache,
  },
  world::{
    Airport, AirportBundle, AirportStatus, Airspace, AirspaceBundle,
    Frequencies, Frequency, Gate, GateBundle, Runway, RunwayBundle,
    RunwayStatus, SpecialTaxiway, Taxiway, TaxiwayBundle,
  },
};
use serde::{Deserialize, Serialize};

/// Filters aircraft within the air or ground range.
/// Air:    alt >= 2000ft
/// Ground: alt <= 1000ft
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AltitudeFilter {
  Air,
  Ground,
}

/// Axis-aligned ground bounds for a radar viewport query (inches).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
  pub top_left: IVec3,
  pub bottom_right: IVec3,
}

impl Region {
  pub fn test_point(&self, pos: IVec3) -> bool {
    let min = self.top_left.min(self.bottom_right);
    let max = self.top_left.max(self.bottom_right);
    pos.x >= min.x && pos.x <= max.x && pos.y >= min.y && pos.y <= max.y
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ProtocolRequest {
  Ping,
  /// Get the map (all airspaces, airports, runways, taxiways, and gates), and other sim data (client init).
  GetSimState,
  GetAllAircraft,
  /// Get all aircraft within an axis-aligned bounding box.
  GetAircraftInRegion {
    region: Region,
    altitude_filter: Option<AltitudeFilter>,
    exclude_airport_id: Entity,
  },
  /// Get all aircraft presently within an airport.
  GetAircraftAtAirport {
    airport_id: Entity,
    altitude_filter: Option<AltitudeFilter>,
  },
  GetManyAircraft {
    idents: Vec<FlightIdentifier>,
  },
  AircraftCommand(AircraftCommand),
  ChatMessage(ChatMessage),
  ChsngeSimSpeed(f32),
  SetAirportStatus {
    airport_id: String,
    status: AirportStatus,
  },
  SetRunwayStatus {
    airport_id: Entity,
    runway_id: Entity,
    status: RunwayStatus,
  },
}

#[derive(Debug, Clone, Serialize, Deserialize, MapEntities)]
pub enum ProtocolReply {
  Pong,
  SimState {
    map: NetworkMapBundle,
    sim_speed: f32,
  },
  Aircraft(Vec<NetworkAircraftBundle>),
  ManyAircraft(Vec<NetworkAircraftBundle>),
  AircraftReply(AircraftReply),
  ChatMessage(ChatMessage),
  SimSpeedChange(f32),
  AirportStatusChanged {
    airport_id: String,
    status: AirportStatus,
  },
  RunwayStatusChanged {
    #[entities]
    airport_id: Entity,
    #[entities]
    runway_id: Entity,
    status: RunwayStatus,
  },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
  pub frequency: Frequency,
  pub message: String,
  pub kind: ChatMessageKind,
  /// Original structured reply.
  pub reply: Option<AircraftReply>,
}

impl ChatMessage {
  pub fn new(
    frequency: Frequency,
    message: String,
    kind: ChatMessageKind,
  ) -> Self {
    Self {
      frequency,
      message,
      kind,
      reply: None,
    }
  }

  pub fn from_reply(reply: AircraftReply) -> Self {
    Self {
      frequency: reply.frequency,
      message: reply.to_string(),
      kind: ChatMessageKind::FromAircraft(reply.identifier),
      reply: Some(reply),
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatMessageKind {
  FromAtc(Option<FlightIdentifier>),
  FromAircraft(FlightIdentifier),
  System(SystemMessageKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemMessageKind {
  Ok,
  Warn,
  Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAirspaceBundle {
  pub server_entity: Entity,
  pub id: Name,
  pub airspace: Airspace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkRunwayBundle {
  pub server_entity: Entity,
  pub id: Name,
  pub runway: Runway,
  pub status: RunwayStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkTaxiwayBundle {
  pub server_entity: Entity,
  pub id: Name,
  pub taxiway: Taxiway,
  pub special: Option<SpecialTaxiway>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkGateBundle {
  pub server_entity: Entity,
  pub id: Name,
  pub gate: Gate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAirportEntry {
  pub server_entity: Entity,
  pub id: Name,
  pub airport: Airport,
  pub frequencies: Frequencies,
  pub statuses: AirportStatus,
  pub runways: Vec<NetworkRunwayBundle>,
  pub taxiways: Vec<NetworkTaxiwayBundle>,
  pub gates: Vec<NetworkGateBundle>,
  pub pathfinder: Pathfinder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkMapBundle {
  pub airspaces: Vec<NetworkAirspaceBundle>,
  pub airports: Vec<NetworkAirportEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkAircraftBundle {
  pub server_entity: Entity,
  pub ident: FlightIdentifier,
  pub flight_plan: FlightPlan,
  pub physics_body: PhysicsBody,
  pub targets: AircraftTargets,
  pub mode: AircraftMode,
  pub frequency: Frequency,
  pub spatial_cache: SpatialCache,
}

impl MapEntities for NetworkAirspaceBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
  }
}

impl MapEntities for NetworkRunwayBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
  }
}

impl MapEntities for NetworkTaxiwayBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
  }
}

impl MapEntities for NetworkGateBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
  }
}

impl MapEntities for NetworkAirportEntry {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
    for runway in &mut self.runways {
      runway.map_entities(entity_mapper);
    }
    for taxiway in &mut self.taxiways {
      taxiway.map_entities(entity_mapper);
    }
    for gate in &mut self.gates {
      gate.map_entities(entity_mapper);
    }
  }
}

impl MapEntities for NetworkMapBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    for airspace in &mut self.airspaces {
      airspace.map_entities(entity_mapper);
    }
    for airport in &mut self.airports {
      airport.map_entities(entity_mapper);
    }
  }
}

/// Maps server-side entity IDs to their client-side counterparts.
/// Populated automatically when `NetworkMapBundle` is applied via
/// `commands.queue(bundle)`. Aircraft bundles must be remapped through this
/// before spawning using `bundle.map_entities(&mut entity_map.0)`.
#[derive(Resource, Default)]
pub struct ServerEntityMap(pub EntityHashMap<Entity>);

/// Records the server-side `Entity` a client entity was spawned from.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerEntity(pub Entity);

/// Spawns all map entities and populates `ServerEntityMap`.
/// Use via `commands.queue(network_map_bundle)`.
impl Command for NetworkMapBundle {
  type Out = ();

  fn apply(self, world: &mut World) -> Self::Out {
    // Collect mappings first to avoid holding a resource borrow while
    // also calling world.spawn().
    let mut mappings: Vec<(Entity, Entity)> = Vec::new();

    for airspace in self.airspaces {
      let server_entity = airspace.server_entity;
      let client_entity = world
        .spawn((AirspaceBundle::from(airspace), ServerEntity(server_entity)))
        .id();
      mappings.push((server_entity, client_entity));
    }

    for airport_entry in self.airports {
      let NetworkAirportEntry {
        server_entity,
        runways,
        taxiways,
        gates,
        ..
      } = airport_entry.clone();

      let mut airport = world.spawn((
        AirportBundle::from(airport_entry),
        ServerEntity(server_entity),
      ));
      let airport = airport.with_children(|children| {
        for runway in runways {
          let server_entity = runway.server_entity;
          let client_entity = children
            .spawn((RunwayBundle::from(runway), ServerEntity(server_entity)))
            .id();
          mappings.push((server_entity, client_entity));
        }

        for taxiway in taxiways {
          let server_entity = taxiway.server_entity;
          let client_entity = if let Some(ref special) = taxiway.special {
            children
              .spawn((
                special.clone(),
                TaxiwayBundle::from(taxiway),
                ServerEntity(server_entity),
              ))
              .id()
          } else {
            children
              .spawn((
                TaxiwayBundle::from(taxiway),
                ServerEntity(server_entity),
              ))
              .id()
          };

          mappings.push((server_entity, client_entity));
        }

        for gate in gates {
          let server_entity = gate.server_entity;
          let client_entity = children
            .spawn((GateBundle::from(gate), ServerEntity(server_entity)))
            .id();
          mappings.push((server_entity, client_entity));
        }
      });
      mappings.push((server_entity, airport.id()));
    }

    let mut entity_map =
      world.get_resource_or_insert_with(ServerEntityMap::default);
    for (server, client) in mappings {
      entity_map.0.insert(server, client);
    }
  }
}

impl From<NetworkAirspaceBundle> for AirspaceBundle {
  fn from(b: NetworkAirspaceBundle) -> Self {
    AirspaceBundle {
      id: b.id,
      airspace: b.airspace,
    }
  }
}

impl From<NetworkRunwayBundle> for RunwayBundle {
  fn from(b: NetworkRunwayBundle) -> Self {
    RunwayBundle {
      id: b.id,
      runway: b.runway,
      status: b.status,
    }
  }
}

impl From<NetworkTaxiwayBundle> for TaxiwayBundle {
  fn from(b: NetworkTaxiwayBundle) -> Self {
    TaxiwayBundle {
      id: b.id,
      taxiway: b.taxiway,
    }
  }
}

impl From<NetworkGateBundle> for GateBundle {
  fn from(b: NetworkGateBundle) -> Self {
    GateBundle {
      id: b.id,
      gate: b.gate,
    }
  }
}

/// Converts only the airport-level components. Runways, taxiways, and gates
/// are separate entities and must be spawned individually from
/// `NetworkAirportEntry::{runways, taxiways, gates}`.
impl From<NetworkAirportEntry> for AirportBundle {
  fn from(b: NetworkAirportEntry) -> Self {
    AirportBundle {
      id: b.id,
      airport: b.airport,
      frequencies: b.frequencies,
      statuses: b.statuses,
      pathfinder: b.pathfinder,
    }
  }
}

impl From<NetworkAircraftBundle> for AircraftBundle {
  fn from(b: NetworkAircraftBundle) -> Self {
    AircraftBundle {
      aircraft: Aircraft,
      ident: b.ident,
      physics_body: b.physics_body,
      targets: b.targets,
      mode: b.mode,
      frequency: b.frequency,
      flight_plan: b.flight_plan,
      spatial_cache: b.spatial_cache,
    }
  }
}

impl MapEntities for NetworkAircraftBundle {
  fn map_entities<E: bevy::ecs::entity::EntityMapper>(
    &mut self,
    entity_mapper: &mut E,
  ) {
    self.server_entity = entity_mapper.get_mapped(self.server_entity);
    self.mode.map_entities(entity_mapper);
    self.flight_plan.map_entities(entity_mapper);
  }
}
