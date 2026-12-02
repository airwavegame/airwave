use core::net::SocketAddr;
use std::sync::Mutex;

use bevy::prelude::*;
use tokio::sync::{broadcast, mpsc};

use engine::{
  game::{MapLoaded, setup::AppState},
  plugins::{
    flight::{Aircraft, FlightIdentifier, FlightPlan},
    pathfinder::Pathfinder,
    physics::{PhysicsBody, SimSpeed},
    state::{
      AircraftCommand, AircraftMode, AircraftReply, AircraftTargets,
      SpatialCache,
    },
    world::{
      Airport, AirportStatus, Airspace, Frequencies, Frequency, Gate, Runway,
      RunwayStatus, SpecialTaxiway, Taxiway,
    },
  },
};
use shared::{
  RADAR_APPROACH_FLOOR_IN, RADAR_GROUND_CEILING_IN,
  protocol::{
    AltitudeFilter, NetworkAircraftBundle, NetworkAirportEntry,
    NetworkAirspaceBundle, NetworkGateBundle, NetworkMapBundle,
    NetworkRunwayBundle, NetworkTaxiwayBundle, ProtocolReply, ProtocolRequest,
  },
};

use crate::tcp::{self, IncomingRequest, OutgoingReply};

/// Bevy plugin that wires up the TCP server and the job-processing system.
pub struct ServerNetworkPlugin {
  pub address: SocketAddr,
}

impl Plugin for ServerNetworkPlugin {
  fn build(&self, app: &mut App) {
    let (req_tx, req_rx) = mpsc::unbounded_channel();
    let (res_tx, _) = broadcast::channel(64);

    // Spawn the TCP listener on its own thread/runtime, handing it a clone of
    // the sender so it can submit requests into Bevy.
    tcp::spawn_tcp_server(req_tx.clone(), res_tx.clone(), self.address);

    app
      .insert_resource(TcpChannels {
        rx: Mutex::new(req_rx),
        tx: Mutex::new(res_tx),
      })
      .init_resource::<CachedMap>()
      .init_resource::<CachedAircraft>()
      .insert_resource(AircraftCacheTimer(Timer::new(
        std::time::Duration::from_millis(500),
        TimerMode::Repeating,
      )))
      .add_systems(
        Update,
        (build_map_cache, update_aircraft_cache, process_tcp_jobs)
          .chain()
          .run_if(in_state(AppState::InGame)),
      );
  }
}

#[derive(Resource)]
struct TcpChannels {
  rx: Mutex<mpsc::UnboundedReceiver<IncomingRequest>>,
  tx: Mutex<broadcast::Sender<OutgoingReply>>,
}

/// Cached snapshot of the world map built in [`build_map_cache`].
#[derive(Resource, Default)]
struct CachedMap(pub Option<NetworkMapBundle>);

/// Cached snapshot of all aircraft.
#[derive(Resource, Default)]
struct CachedAircraft(pub Vec<NetworkAircraftBundle>);

/// Timer for updating the aircraft cache every 0.5 seconds.
#[derive(Resource)]
struct AircraftCacheTimer(Timer);

/// Listens for [`MapLoaded`] and builds a [`CachedMap`] from ECS queries.
#[allow(clippy::type_complexity)]
fn build_map_cache(
  mut cached: ResMut<CachedMap>,
  mut reader: MessageReader<MapLoaded>,
  airspaces: Query<(Entity, &Name, &Airspace)>,
  airports: Query<(
    Entity,
    &Name,
    &Airport,
    &Frequencies,
    &AirportStatus,
    &Children,
    &Pathfinder,
  )>,
  runways: Query<(Entity, &Name, &Runway, &RunwayStatus)>,
  taxiways: Query<(Entity, &Name, &Taxiway, Option<&SpecialTaxiway>)>,
  gates: Query<(Entity, &Name, &Gate)>,
) {
  for _ in reader.read() {
    let airspace_bundles = airspaces
      .iter()
      .map(|(entity, id, airspace)| NetworkAirspaceBundle {
        server_entity: entity,
        id: id.clone(),
        airspace: airspace.clone(),
      })
      .collect();

    let airport_entries = airports
      .iter()
      .map(
        |(entity, id, airport, frequencies, statuses, children, pathfinder)| {
          let runway_bundles = children
            .iter()
            .filter_map(|child| runways.get(child).ok())
            .map(|(ce, cid, runway, status)| NetworkRunwayBundle {
              server_entity: ce,
              id: cid.clone(),
              runway: runway.clone(),
              status: *status,
            })
            .collect();

          let taxiway_bundles = children
            .iter()
            .filter_map(|child| taxiways.get(child).ok())
            .map(|(ce, cid, taxiway, special)| NetworkTaxiwayBundle {
              server_entity: ce,
              id: cid.clone(),
              taxiway: taxiway.clone(),
              special: special.cloned(),
            })
            .collect();

          let gate_bundles = children
            .iter()
            .filter_map(|child| gates.get(child).ok())
            .map(|(ce, cid, gate)| NetworkGateBundle {
              server_entity: ce,
              id: cid.clone(),
              gate: gate.clone(),
            })
            .collect();

          NetworkAirportEntry {
            server_entity: entity,
            id: id.clone(),
            airport: airport.clone(),
            frequencies: frequencies.clone(),
            statuses: *statuses,
            runways: runway_bundles,
            taxiways: taxiway_bundles,
            gates: gate_bundles,
            pathfinder: pathfinder.clone(),
          }
        },
      )
      .collect();

    let bundle = NetworkMapBundle {
      airspaces: airspace_bundles,
      airports: airport_entries,
    };

    let byte_size =
      postcard::to_allocvec(&bundle).map(|b| b.len()).unwrap_or(0);

    cached.0 = Some(bundle);

    info!(
      "Map cache built: {} airspace(s), {} airport(s), ~{} bytes.",
      cached.0.as_ref().unwrap().airspaces.len(),
      cached.0.as_ref().unwrap().airports.len(),
      byte_size,
    );
  }
}

/// Updates the aircraft cache every 0.5 seconds with current ECS aircraft data.
#[allow(clippy::type_complexity)]
fn update_aircraft_cache(
  mut initial_build_done: Local<bool>,
  mut timer: ResMut<AircraftCacheTimer>,
  mut cached: ResMut<CachedAircraft>,
  time: Res<Time<Real>>,
  aircraft_query: Query<
    (
      Entity,
      &FlightIdentifier,
      &FlightPlan,
      &PhysicsBody,
      &AircraftTargets,
      &AircraftMode,
      &Frequency,
      &SpatialCache,
    ),
    With<Aircraft>,
  >,
) {
  // Update the cache when this system first runs, which should be after we
  // finish a quick start.
  if !*initial_build_done || timer.0.just_finished() {
    cached.0 = aircraft_query
      .iter()
      .map(
        |(
          entity,
          ident,
          flight_plan,
          physics_body,
          targets,
          mode,
          frequency,
          spatial_cache,
        )| {
          NetworkAircraftBundle {
            server_entity: entity,
            ident: *ident,
            flight_plan: flight_plan.clone(),
            physics_body: physics_body.clone(),
            targets: targets.clone(),
            mode: mode.clone(),
            frequency: *frequency,
            spatial_cache: *spatial_cache,
          }
        },
      )
      .collect();

    if !*initial_build_done {
      *initial_build_done = true;
      timer.0.reset();
      return;
    }
  }

  timer.0.tick(time.delta());
}

/// Drains all pending TCP job requests and sends replies.
#[allow(clippy::too_many_arguments)]
fn process_tcp_jobs(
  mut replies: MessageReader<AircraftReply>,
  mut commands: MessageWriter<AircraftCommand>,
  mut sim_speed: ResMut<SimSpeed>,
  mut cached_map: ResMut<CachedMap>,
  receiver: Res<TcpChannels>,
  cached_aircraft: Res<CachedAircraft>,
  mut airports: Query<(Entity, &Name, &mut AirportStatus), With<Airport>>,
  mut runways: Query<(&ChildOf, Entity, &mut RunwayStatus), With<Runway>>,
) {
  let mut rx = receiver.rx.lock().unwrap();
  let tx = receiver.tx.lock().unwrap();

  while let Ok(req) = rx.try_recv() {
    let reply = match req.request {
      ProtocolRequest::GetSimState => {
        let bundle = cached_map.0.clone().unwrap_or_else(|| NetworkMapBundle {
          airspaces: Vec::new(),
          airports: Vec::new(),
        });
        req.to_direct_reply(ProtocolReply::SimState {
          map: bundle,
          sim_speed: sim_speed.0,
        })
      }
      ProtocolRequest::GetAllAircraft => {
        req.to_direct_reply(ProtocolReply::Aircraft(cached_aircraft.0.clone()))
      }
      ProtocolRequest::GetAircraftInRegion {
        region,
        altitude_filter,
        exclude_airport_id,
      } => {
        let filtered: Vec<_> = cached_aircraft
          .0
          .iter()
          .filter(|bundle| region.test_point(bundle.physics_body.pos))
          .filter(|bundle| {
            bundle.spatial_cache.closest_airport != Some(exclude_airport_id)
          })
          .filter(|bundle| match altitude_filter {
            Some(filter) => match filter {
              AltitudeFilter::Air => {
                bundle.physics_body.pos.z >= RADAR_APPROACH_FLOOR_IN
              }
              AltitudeFilter::Ground => {
                bundle.physics_body.pos.z <= RADAR_GROUND_CEILING_IN
              }
            },
            None => true,
          })
          .cloned()
          .collect();
        req.to_direct_reply(ProtocolReply::ManyAircraft(filtered))
      }
      ProtocolRequest::GetAircraftAtAirport {
        airport_id,
        altitude_filter,
      } => {
        let filtered: Vec<_> = cached_aircraft
          .0
          .iter()
          .filter(|bundle| {
            bundle
              .spatial_cache
              .closest_airport
              .is_some_and(|a| a == airport_id)
          })
          .filter(|bundle| match altitude_filter {
            Some(filter) => match filter {
              AltitudeFilter::Air => {
                bundle.physics_body.pos.z >= RADAR_APPROACH_FLOOR_IN
              }
              AltitudeFilter::Ground => {
                bundle.physics_body.pos.z <= RADAR_GROUND_CEILING_IN
              }
            },
            None => true,
          })
          .cloned()
          .collect();

        req.to_direct_reply(ProtocolReply::ManyAircraft(filtered))
      }
      ProtocolRequest::GetManyAircraft { ref idents } => {
        let filtered: Vec<_> = cached_aircraft
          .0
          .iter()
          .filter(|b| idents.contains(&b.ident))
          .cloned()
          .collect();
        req.to_direct_reply(ProtocolReply::ManyAircraft(filtered))
      }
      ProtocolRequest::AircraftCommand(ref cmd) => {
        let cmd = cmd.clone();
        commands.write(cmd.clone());
        continue;
      }
      ProtocolRequest::ChatMessage(ref msg) => {
        let msg = msg.clone();
        req.to_relay_reply(ProtocolReply::ChatMessage(msg))
      }
      ProtocolRequest::ChsngeSimSpeed(speed) => {
        sim_speed.0 = speed;
        req.to_boradcast_reply(ProtocolReply::SimSpeedChange(speed))
      }
      ProtocolRequest::SetAirportStatus { airport_id, status } => {
        for (_, id, mut airport_status) in airports.iter_mut() {
          if id.as_str() == airport_id {
            *airport_status = status;
            break;
          }
        }
        // Update the map cache.
        if let Some(ref mut map) = cached_map.0 {
          for entry in map.airports.iter_mut() {
            if entry.id.as_str() == airport_id {
              entry.statuses = status;
              break;
            }
          }
        }
        OutgoingReply {
          mode: tcp::ReplyMode::Broadcast,
          reply: ProtocolReply::AirportStatusChanged { airport_id, status },
        }
      }
      ProtocolRequest::SetRunwayStatus {
        airport_id,
        runway_id,
        status,
      } => {
        if let Some((_, _, mut runway_status)) = runways
          .iter_mut()
          .find(|(co, entity, ..)| co.0 == airport_id && *entity == runway_id)
        {
          *runway_status = status;
        }
        // Update the map cache.
        if let Some(ref mut map) = cached_map.0
          && let Some(airport) = map
            .airports
            .iter_mut()
            .find(|a| a.server_entity == airport_id)
          && let Some(runway) = airport
            .runways
            .iter_mut()
            .find(|r| r.server_entity == runway_id)
        {
          runway.status = status;
        }
        OutgoingReply {
          mode: tcp::ReplyMode::Broadcast,
          reply: ProtocolReply::RunwayStatusChanged {
            airport_id,
            runway_id,
            status,
          },
        }
      }
      ProtocolRequest::Ping => req.to_direct_reply(ProtocolReply::Pong),
    };

    tx.send(reply).unwrap();
  }

  for reply in replies.read() {
    if let Err(err) = tx.send(OutgoingReply::new_broadcast(
      ProtocolReply::AircraftReply(reply.clone()),
    )) {
      error!("errnr sending reply broadcast: {err}");
    }
  }
}
