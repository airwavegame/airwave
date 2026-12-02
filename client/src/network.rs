use core::time::Duration;

use bevy::ecs::entity::MapEntities;
use bevy::prelude::*;
use bevy_pancam::PanCam;

use engine::plugins::{
  AIRSPACE_RADIUS,
  flight::{Aircraft, AircraftBundle},
  physics::SimSpeed,
  world::{
    Airport, AirportStatus, Airspace, Gate, Runway, RunwayStatus, Taxiway,
  },
};
use shared::protocol::{
  AltitudeFilter, ChatMessage, NetworkAircraftBundle, ProtocolReply,
  ProtocolRequest, Region, ServerEntity, ServerEntityMap,
};

pub use crate::tcp::{TcpClientChannel, TcpConnectSender};

use crate::{
  ChatMessageEvent, ClientState, ConnectPhase, ParseCommand, SelectedAirport,
  tcp::{TcpEventReceiver, TcpStatusReceiver, spawn_tcp_client},
  visuals::{RadarMode, SCALE},
};

/// Fired each time a fresh aircraft snapshot arrives from the server.
#[derive(Debug, Clone, Message)]
pub struct AircraftFetched;

pub const DESPAWN_TIMEOUT_SECS: f32 = 5.0;

#[derive(Component)]
pub struct DespawnTimer(pub Timer);

impl Default for DespawnTimer {
  fn default() -> Self {
    Self(Timer::new(
      Duration::from_secs_f32(DESPAWN_TIMEOUT_SECS),
      TimerMode::Once,
    ))
  }
}

/// Size in bytes of the most recent aircraft packet received from the server.
#[derive(Resource, Default)]
pub struct LastPacketSize(pub usize);

pub const RADAR_APPROACH_DURATION: f32 = 4.0;
pub const RADAR_GROUND_DURATION: f32 = 0.5;

/// Repeating timer that controls how often we poll the server for aircraft data.
#[derive(Resource)]
pub struct RadarTimers {
  pub air: Timer,
  pub ground: Timer,
}

/// Viewport-derived region, recomputed each frame.
#[derive(Resource, Default)]
struct RegionRes {
  viewport: Option<Region>,
  just_changed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
  fn build(&self, app: &mut App) {
    let (connect_sender, channel, events, status) = spawn_tcp_client();

    app
      .insert_resource(connect_sender)
      .insert_resource(channel)
      .insert_resource(events)
      .insert_resource(status)
      .init_resource::<ServerEntityMap>()
      .init_resource::<LastPacketSize>()
      .init_resource::<RegionRes>()
      .init_resource::<ConnectPhase>()
      .add_message::<ChatMessageEvent>()
      .add_message::<ParseCommand>()
      .add_message::<AircraftFetched>()
      .add_systems(
        OnEnter(ClientState::LoadingMap),
        (cleanup_world, request_map_data).chain(),
      )
      .add_systems(
        OnExit(ClientState::Connecting),
        |mut phase: ResMut<ConnectPhase>| *phase = ConnectPhase::Idle,
      )
      .add_systems(
        OnEnter(ClientState::Running),
        |mut commands: Commands,
         sim_speed: Res<SimSpeed>,
         radar_mode: Res<RadarMode>| {
          commands.insert_resource(RadarTimers {
            air: Timer::new(
              radar_poll_duration(&radar_mode, sim_speed.0),
              TimerMode::Repeating,
            ),
            ground: Timer::new(
              Duration::from_secs_f32(RADAR_GROUND_DURATION),
              TimerMode::Repeating,
            ),
          });
        },
      )
      .add_systems(
        PreUpdate,
        (
          handle_disconnect,
          sync_viewport_region.run_if(in_state(ClientState::Running)),
          request_aircraft_data.run_if(in_state(ClientState::Running)),
        )
          .chain(),
      )
      .add_systems(PreUpdate, poll_network_replies)
      .add_systems(
        Update,
        ((update_poll_duration, tick_timers, tick_despawn_timers)
          .chain()
          .run_if(in_state(ClientState::Running)),),
      );
  }
}

fn handle_disconnect(
  status: Res<TcpStatusReceiver>,
  mut next_state: ResMut<NextState<ClientState>>,
  mut phase: ResMut<ConnectPhase>,
) {
  let Ok(mut rx) = status.rx.try_lock() else {
    return;
  };
  while rx.try_recv().is_ok() {
    next_state.set(ClientState::Connecting);
    *phase = ConnectPhase::Reconnecting;
  }
}

/// Duration of the `air` timer. In Approach mode it drives all polling, so poll
/// fast when the sim speed is off-normal.
fn radar_poll_duration(radar_mode: &RadarMode, sim_speed: f32) -> Duration {
  if radar_mode.air() && sim_speed != 1.0 && sim_speed != 0.0 {
    Duration::from_secs_f32(RADAR_GROUND_DURATION)
  } else {
    Duration::from_secs_f32(RADAR_APPROACH_DURATION)
  }
}

fn update_poll_duration(
  sim_speed: Res<SimSpeed>,
  radar_mode: Res<RadarMode>,
  mut radar_timers: ResMut<RadarTimers>,
) {
  if sim_speed.is_changed() || radar_mode.is_changed() {
    radar_timers
      .air
      .set_duration(radar_poll_duration(&radar_mode, sim_speed.0));
  }
}

fn tick_timers(mut radar_timers: ResMut<RadarTimers>, time: Res<Time<Real>>) {
  radar_timers.air.tick(time.delta());
  radar_timers.ground.tick(time.delta());
}

fn tick_despawn_timers(
  mut commands: Commands,
  mut aircraft: Query<(Entity, &mut DespawnTimer)>,
  mut entity_map: ResMut<ServerEntityMap>,
  time: Res<Time<Real>>,
) {
  for (entity, mut timer) in &mut aircraft {
    timer.0.tick(time.delta());
    if timer.0.is_finished() {
      entity_map.0.retain(|_, &mut ce| ce != entity);
      commands.entity(entity).despawn();
    }
  }
}

fn region_from_camera(
  cam: &Camera,
  cam_transform: &GlobalTransform,
) -> Option<Region> {
  let viewport_size = cam.logical_viewport_size()?;
  let top_left = cam.viewport_to_world_2d(cam_transform, Vec2::ZERO).ok()?;
  let bottom_right = cam
    .viewport_to_world_2d(cam_transform, viewport_size)
    .ok()?;

  let a = IVec3::new(
    (top_left.x / SCALE) as i32,
    (bottom_right.y / SCALE) as i32,
    i32::MIN,
  );
  let b = IVec3::new(
    (bottom_right.x / SCALE) as i32,
    (top_left.y / SCALE) as i32,
    i32::MAX,
  );

  Some(Region {
    top_left: a,
    bottom_right: b,
  })
}

fn sync_viewport_region(
  camera: Single<(&Camera, &GlobalTransform), With<PanCam>>,
  mut sync: ResMut<RegionRes>,
) {
  let (cam, cam_transform) = *camera;
  let new_region = region_from_camera(cam, cam_transform);
  if sync.viewport != new_region {
    sync.viewport = new_region;
    sync.just_changed = true;
  }
}

fn region_outside_airspace(region: &Region, origin: IVec2) -> bool {
  let radius_sq = (AIRSPACE_RADIUS as f32).powi(2);
  let origin = origin.as_vec2();

  [
    Vec2::new(region.top_left.x as f32, region.top_left.y as f32),
    Vec2::new(region.bottom_right.x as f32, region.top_left.y as f32),
    Vec2::new(region.top_left.x as f32, region.bottom_right.y as f32),
    Vec2::new(region.bottom_right.x as f32, region.bottom_right.y as f32),
  ]
  .into_iter()
  .any(|corner| corner.distance_squared(origin) > radius_sq)
}

fn apply_aircraft_bundles_from_network(
  commands: &mut Commands,
  entity_map: &mut ServerEntityMap,
  bundles: Vec<NetworkAircraftBundle>,
) {
  for mut bundle in bundles {
    let server_entity = bundle.server_entity;
    bundle.mode.map_entities(&mut entity_map.0);
    bundle.flight_plan.map_entities(&mut entity_map.0);
    bundle.spatial_cache.map_entities(&mut entity_map.0);

    if let Some(&client_entity) = entity_map.0.get(&server_entity) {
      // TODO: Only apply these if they're different.
      commands.entity(client_entity).insert((
        bundle.physics_body,
        bundle.targets,
        bundle.mode,
        bundle.frequency,
        bundle.flight_plan,
        bundle.spatial_cache,
        DespawnTimer::default(),
      ));
    } else {
      let client_entity = commands
        .spawn((
          AircraftBundle::from(bundle),
          ServerEntity(server_entity),
          DespawnTimer::default(),
        ))
        .id();
      entity_map.0.insert(server_entity, client_entity);
    }
  }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn poll_network_replies(
  mut commands: Commands,
  mut chat_messages: MessageWriter<ChatMessageEvent>,
  mut aircraft_updated: MessageWriter<AircraftFetched>,
  mut entity_map: ResMut<ServerEntityMap>,
  mut next_client_state: ResMut<NextState<ClientState>>,
  mut sim_speed: ResMut<SimSpeed>,
  mut last_packet_size: ResMut<LastPacketSize>,
  client_state: Res<State<ClientState>>,
  events: Res<TcpEventReceiver>,
  channel: Res<TcpClientChannel>,
  mut airports_and_runways: ParamSet<(
    Query<(Entity, &Name, &mut AirportStatus), With<Airport>>,
    Query<(&ChildOf, Entity, &mut RunwayStatus), With<Runway>>,
  )>,
) {
  let mut rx = events.rx.lock().unwrap();

  while let Ok(mut reply) = rx.try_recv() {
    reply.map_entities(&mut entity_map.0);
    match reply {
      ProtocolReply::Pong => {
        if *client_state == ClientState::Connecting {
          info!("Pong received connection verified, loading map.");
          next_client_state.set(ClientState::LoadingMap);
        }
      }
      ProtocolReply::SimState {
        mut map,
        sim_speed: server_sim_speed,
      } => {
        sim_speed.0 = server_sim_speed;

        map.map_entities(&mut entity_map.0);
        commands.queue(map);
        info!("Received map data from server.");

        if *client_state == ClientState::LoadingMap {
          next_client_state.set(ClientState::LoadingAircraft);
          channel.send(ProtocolRequest::GetAllAircraft);
        }
      }
      ProtocolReply::Aircraft(bundles) => {
        if *client_state == ClientState::LoadingAircraft {
          next_client_state.set(ClientState::Running);
        }

        for mut bundle in bundles {
          let server_entity = bundle.server_entity;
          bundle.mode.map_entities(&mut entity_map.0);
          bundle.flight_plan.map_entities(&mut entity_map.0);
          bundle.spatial_cache.map_entities(&mut entity_map.0);

          if let Some(&client_entity) = entity_map.0.get(&server_entity) {
            commands.entity(client_entity).insert((
              bundle.physics_body,
              bundle.targets,
              bundle.mode,
              bundle.frequency,
              bundle.flight_plan,
              DespawnTimer::default(),
            ));
          } else {
            let client_entity = commands
              .spawn((
                AircraftBundle::from(bundle),
                ServerEntity(server_entity),
                DespawnTimer::default(),
              ))
              .id();
            entity_map.0.insert(server_entity, client_entity);
          }
        }

        aircraft_updated.write(AircraftFetched);
      }
      ProtocolReply::ManyAircraft(bundles) => {
        last_packet_size.0 = postcard::to_allocvec(&bundles)
          .map(|b| b.len())
          .unwrap_or(0);

        apply_aircraft_bundles_from_network(
          &mut commands,
          &mut entity_map,
          bundles,
        );

        aircraft_updated.write(AircraftFetched);
      }
      ProtocolReply::AircraftReply(reply) => {
        chat_messages.write(ChatMessageEvent(ChatMessage::from_reply(reply)));
      }
      ProtocolReply::ChatMessage(cmd) => {
        chat_messages.write(ChatMessageEvent(cmd));
      }
      ProtocolReply::SimSpeedChange(speed) => {
        sim_speed.0 = speed;
      }
      ProtocolReply::AirportStatusChanged { airport_id, status } => {
        for (_, id, mut airport_status) in airports_and_runways.p0().iter_mut()
        {
          if id.as_str() == airport_id {
            *airport_status = status;
            break;
          }
        }
      }
      ProtocolReply::RunwayStatusChanged {
        airport_id,
        runway_id,
        status,
      } => {
        if let Some((_, _, mut runway_status)) = airports_and_runways
          .p1()
          .iter_mut()
          .find(|(co, entity, ..)| co.0 == airport_id && *entity == runway_id)
        {
          *runway_status = status;
        }
      }
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn cleanup_world(
  mut commands: Commands,
  mut entity_map: ResMut<ServerEntityMap>,
  mut region_sync: ResMut<RegionRes>,
  mut radar_mode: ResMut<RadarMode>,
  aircraft: Query<Entity, With<Aircraft>>,
  airspaces: Query<Entity, With<Airspace>>,
  airports: Query<Entity, With<Airport>>,
  runways: Query<Entity, With<Runway>>,
  taxiways: Query<Entity, With<Taxiway>>,
  gates: Query<Entity, With<Gate>>,
) {
  for e in aircraft
    .iter()
    .chain(airspaces.iter())
    .chain(airports.iter())
    .chain(runways.iter())
    .chain(taxiways.iter())
    .chain(gates.iter())
  {
    commands.entity(e).despawn();
  }
  entity_map.0.clear();
  region_sync.viewport = None;
  // Reset RadarMode so that the new view entities are synced (triggered by the
  // radar mode changing).
  // TODO: Fix the sync systems to set transforms when a visual entity is added
  // and update them on radar mode change, so this workaround is no longer
  // needed.
  *radar_mode = RadarMode::default();
}

fn request_map_data(channel: Res<TcpClientChannel>) {
  info!("Requesting map data from server...");
  channel.send(ProtocolRequest::GetSimState);
}

fn check_and_request_region(
  channel: &TcpClientChannel,
  radar_mode: &RadarMode,
  region_res: &RegionRes,
  server_airport_id: Entity,
  airspaces: &Query<&Airspace>,
) {
  let Some(region) = region_res.viewport else {
    return;
  };

  let Some(airspace) = airspaces
    .iter()
    .find(|a| a.for_airport == Some(server_airport_id))
  else {
    return;
  };

  if region_outside_airspace(&region, airspace.origin) {
    channel.send(ProtocolRequest::GetAircraftInRegion {
      region,
      altitude_filter: Some(match *radar_mode {
        RadarMode::Approach => AltitudeFilter::Air,
        RadarMode::Ground => AltitudeFilter::Ground,
      }),
      exclude_airport_id: server_airport_id,
    });
  }
}

#[allow(clippy::too_many_arguments)]
fn request_aircraft_data(
  mut region_res: ResMut<RegionRes>,
  channel: Res<TcpClientChannel>,
  radar_timers: Res<RadarTimers>,
  entity_map: Res<ServerEntityMap>,
  radar_mode: Res<RadarMode>,
  view_airport: Res<SelectedAirport>,
  airspaces: Query<&Airspace>,
) {
  if let Some(airport) = view_airport.0 {
    let server_airport_id = entity_map
      .0
      .iter()
      .find(|(_, ce)| **ce == airport)
      .map(|(se, _)| se)
      .copied()
      .unwrap();

    let tick = match *radar_mode {
      RadarMode::Approach => radar_timers.air.just_finished(),
      RadarMode::Ground => radar_timers.ground.just_finished(),
    };
    // If just changed, use the ground timer (0.5s) to act as a debounce timer.
    // Otherwise, obey the tick timer of the current mode.
    if (region_res.just_changed && radar_timers.ground.just_finished()) || tick
    {
      check_and_request_region(
        &channel,
        &radar_mode,
        &region_res,
        server_airport_id,
        &airspaces,
      );
      region_res.just_changed = false;
    }

    if radar_timers.air.just_finished() {
      let altitude_filter = match *radar_mode {
        // If in air mode, request both air and ground every air tick (4s).
        RadarMode::Approach => None,
        // If in ground mode, request air every air tick (4s) and ground on its
        // own tick (0.5s).
        RadarMode::Ground => Some(AltitudeFilter::Air),
      };

      channel.send(ProtocolRequest::GetAircraftAtAirport {
        airport_id: server_airport_id,
        altitude_filter,
      });
    }

    if radar_mode.air() {
      // If in air mode, we use the air tick (slower; 4s) for all aircraft.
      return;
    }

    if radar_timers.ground.just_finished() {
      channel.send(ProtocolRequest::GetAircraftAtAirport {
        airport_id: server_airport_id,
        altitude_filter: Some(AltitudeFilter::Ground),
      });
    }
  }
}
