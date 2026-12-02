pub mod setup;
use itertools::Itertools;
pub use setup::MapLoaded;

use core::time::Duration;
use std::{
  collections::{HashMap, HashSet},
  sync::Mutex,
};

use bevy::prelude::*;
use turborand::{SeededCore, TurboRand, rng::Rng};

use crate::{
  EnginePlugin, KNOT_TO_INCHES_PER_SECOND, MAX_TAXI_SPEED_KNOTS,
  NAUTICALMILES_TO_INCHES, SimSet, TAKEOFF_TO_FLYING_HEIGHT_FEET,
  config::BackendConfig,
  game::setup::{AppState, GameSetupPlugin},
  geometry::{
    angle_between_points, calculate_ils_distance, delta_angle, inverse_degrees,
    move_point,
  },
  plugins::{
    AIRSPACE_RADIUS,
    behavior::{
      AircraftCrossedAirport, AircraftCrossedEventKind, AircraftTaskKind,
      AircraftTasks,
    },
    flight::{Aircraft, FlightIdentifier, FlightPlan},
    pathfinder::{GroundWaypoint, NodeBehavior, NodeKind},
    physics::PhysicsBody,
    state::{
      AircraftMode, AircraftReply, AircraftReplyKind, AircraftTargets,
      FlyingState, ParkedState, SpatialCache, Task, TaxiAntiCollision,
    },
    world::{
      Airport, AirportStatus, Frequencies, Frequency, Gate, Runway,
      RunwayStatus,
    },
  },
};

#[derive(Debug, Clone, Default)]
pub struct GamePlugin;

impl Plugin for GamePlugin {
  fn build(&self, app: &mut App) {
    if !app.world().is_resource_added::<BackendConfig>() {
      app.init_resource::<BackendConfig>();
    }
    let config = app.world().resource::<BackendConfig>();
    let rng = Rng::with_seed(config.seed.0);

    app
      .add_plugins((EnginePlugin, GameSetupPlugin))
      .insert_resource(RngRes(Mutex::new(rng)))
      .insert_resource(ScheduleFlightTimer(Timer::new(
        Duration::from_secs_f32(90.0),
        TimerMode::Repeating,
      )))
      .add_systems(
        FixedUpdate,
        (
          (timer, schedule_flights).chain().in_set(SimSet::Decision),
          (
            airspace_crossed_events,
            ground_taxi_anti_collision,
            auto_atc_arrivals,
            auto_atc_departures,
            auto_atc_ground,
            callouts_on_freq_change,
          )
            .chain()
            .in_set(SimSet::AutoAtc),
        ),
      );
  }
}

#[derive(Resource)]
struct RngRes(pub Mutex<Rng>);

#[derive(Resource)]
struct ScheduleFlightTimer(pub Timer);

fn timer(mut timer: ResMut<ScheduleFlightTimer>, time: Res<Time<Fixed>>) {
  timer.0.tick(time.delta());
}

fn schedule_flights(
  mut tasks: MessageWriter<AircraftTasks>,
  state: Res<State<AppState>>,
  rng: ResMut<RngRes>,
  timer: Res<ScheduleFlightTimer>,
  mut aircraft: Query<(
    Entity,
    &SpatialCache,
    &mut AircraftMode,
    &mut FlightPlan,
  )>,
  airports: Query<(Entity, &Airport, &AirportStatus)>,
) {
  let rng = rng.0.lock().unwrap();
  if timer.0.just_finished() {
    for (departure_entity, departure, departure_status) in airports.iter() {
      // If departures are delayed, skip, otherwise:
      // If this is a player-controlled airport and we're in quick start,
      // don't schedule any departures.
      if departure_status.delay_departures
        || !departure_status.automate_ground
          && matches!(**state, AppState::QuickStart)
      {
        continue;
      }

      if rng.chance(0.8)
        && let Some((aircraft_entity, _, mut mode, mut flight_plan)) = rng
          .sample_iter(aircraft.iter_mut().filter(|(_, cache, mode, _)| {
            matches!(**mode, AircraftMode::Parked { .. })
              && cache
                .closest_airport
                .is_some_and(|ap| ap == departure_entity)
          }))
      {
        let (destination_entity, destination, ..) = rng
          .sample_iter(
            airports
              .iter()
              .filter(|(entity, ..)| *entity != departure_entity),
          )
          .unwrap();

        let track = angle_between_points(
          departure.origin.as_vec2(),
          destination.origin.as_vec2(),
        );

        *flight_plan = FlightPlan::Active {
          departure: departure_entity,
          destination: destination_entity,
          // TODO: Flight timer
          scheduled_time: Timer::new(Duration::from_secs(0), TimerMode::Once),
          cruising_speed: (KNOT_TO_INCHES_PER_SECOND * 250.0) as u16,
          cruising_altitude: FlightPlan::ifr_altitude_for_track(track),
        };

        if let AircraftMode::Parked { state, .. } = &mut *mode {
          *state = ParkedState::ReadyForPushback;
        }

        tasks.write(AircraftTasks {
          kind: AircraftTaskKind::Internal,
          aircraft: aircraft_entity,
          tasks: vec![Task::NamedFrequency("ground".into())],
        });
      }
    }
  }
}

/// Generate callouts if the aircraft's frequency changes.
#[allow(clippy::type_complexity)]
fn callouts_on_freq_change(
  mut replies: MessageWriter<AircraftReply>,
  airports: Query<&AirportStatus>,
  aircraft: Query<
    (
      &FlightIdentifier,
      &Frequency,
      &AircraftMode,
      &SpatialCache,
      &FlightPlan,
      &PhysicsBody,
      &AircraftTargets,
    ),
    (With<Aircraft>, Changed<Frequency>),
  >,
  runways: Query<(&Name, &Runway)>,
) {
  for (ident, freq, mode, spatial_cache, plan, body, targets) in aircraft.iter()
  {
    let mut reply: Option<AircraftReplyKind> = None;
    if let Some(closest_airport) = spatial_cache.closest_airport
      && let Ok(status) = airports.get(closest_airport)
    {
      if let FlightPlan::Active { destination, .. } = plan
        && closest_airport == *destination
      {
        if !status.automate_air && mode.is_flying() {
          reply = Some(AircraftReplyKind::OnArrival {
            present: body.pos.z,
            target: targets.altitude,
          });
        }

        if !status.automate_ground
          && let AircraftMode::Landing {
            runway,
            on_localizer,
            ..
          } = mode
          && *on_localizer
        {
          let found = runways.get(*runway).ok();
          let dist = found.map_or(0.0, |(_, r)| {
            body.pos.truncate().as_vec2().distance(r.start.as_vec2())
              / NAUTICALMILES_TO_INCHES as f32
          });
          reply = Some(AircraftReplyKind::OnLanding {
            runway: found
              .map(|(n, _)| n.to_string())
              .unwrap_or_else(|| "unknown".to_string()),
            dist: dist.round().min(u8::MAX as f32) as u8,
          });
        }

        if !status.automate_ground {
          let runway_name = match mode {
            AircraftMode::Touchdown { runway } => {
              runways.get(*runway).ok().map(|(n, _)| n.to_string())
            }
            AircraftMode::Taxi { current, .. }
              if current.kind == NodeKind::Runway =>
            {
              Some(current.name.clone())
            }
            _ => None,
          };
          if let Some(runway) = runway_name {
            reply = Some(AircraftReplyKind::OnTouchdown { runway });
          }
        }
      } else if let FlightPlan::Active { departure, .. } = plan
        && closest_airport == *departure
      {
        if !status.automate_ground {
          if let AircraftMode::Parked {
            at,
            state: ParkedState::ReadyForPushback,
          } = mode
          {
            reply = Some(AircraftReplyKind::OnReadyPushback {
              gate: at.name.clone(),
            });
          } else if mode.is_taxi() {
            // TODO: OnReadyTakeoff if current or last waypoint is a runway.
          }
        }

        if mode.is_flying() && !status.automate_air {
          reply = Some(AircraftReplyKind::OnDeparture);
        }
      }
    };

    if let Some(reply) = reply {
      replies.write(AircraftReply {
        frequency: *freq,
        identifier: *ident,
        parts: vec![reply],
      });
    }
  }
}

/// Automate Air (from events): Divert arrivals and flip approaches.
fn airspace_crossed_events(
  mut writer: MessageWriter<AircraftTasks>,
  mut crossed_airport: MessageReader<AircraftCrossedAirport>,
  mut aircraft: Query<(
    Entity,
    &AircraftTargets,
    &mut FlightPlan,
    &mut AircraftMode,
  )>,
  airports: Query<(&Airport, &AirportStatus), With<Airport>>,
  frequencies: Query<&Frequencies, With<Airport>>,
) {
  for event in crossed_airport.read() {
    // Departures leaving an automated airspace: hand off to the destination's
    // center frequency.

    // TODO: Better center handoff. Auto airports have a void center freq, so
    // only player-controlled destinations get a usable one; this lets
    // arrivals to player airports be reached on center.
    if let AircraftCrossedEventKind::Exited = event.kind
      && let Ok((entity, _, plan, _)) = aircraft.get(event.aircraft)
      && let FlightPlan::Active {
        departure,
        destination,
        ..
      } = &plan
      && *departure == event.airport
      && let Ok((_, status)) = airports.get(*departure)
      && status.automate_air
      && let Ok(freqs) = frequencies.get(*destination)
    {
      writer.write(AircraftTasks {
        kind: AircraftTaskKind::Internal,
        aircraft: entity,
        tasks: vec![Task::Frequency(freqs.center)],
      });
    }

    if let Ok((entity, targets, mut plan, mut mode)) =
      aircraft.get_mut(event.aircraft)
      && let FlightPlan::Active {
        destination,
        departure,
        cruising_altitude,
        ..
      } = &mut *plan
      && *destination == event.airport
      && let Ok((destination_airport, destination_status)) =
        airports.get(*destination)
    {
      match event.kind {
        AircraftCrossedEventKind::Entered => {
          // Disable DirectTo once an aircraft enters its destination airspace.
          if let AircraftMode::Flying { state } = &mut *mode {
            *state = FlyingState::Normal;
          }

          writer.write(AircraftTasks {
            kind: AircraftTaskKind::Internal,
            aircraft: entity,
            tasks: vec![Task::NamedFrequency("approach".into())],
          });

          // If the airport diverts arrivals, flip their flight plan and RAF.
          if destination_status.divert_arrivals
            && let Ok((departure_airport, ..)) = airports.get(*departure)
          {
            std::mem::swap(destination, departure);

            // TODO: Handle this in the ResumeOwnNavigation task.
            let track = angle_between_points(
              departure_airport.origin.as_vec2(),
              destination_airport.origin.as_vec2(),
            );
            *cruising_altitude = FlightPlan::ifr_altitude_for_track(track);

            writer.write(AircraftTasks {
              kind: AircraftTaskKind::AutoAtc,
              aircraft: entity,
              tasks: vec![Task::ResumeOwnNavigation],
            });
          }
        }
        AircraftCrossedEventKind::Exited => {
          // If the airport is automating air, the approach left the airspace
          // untouched, so flip them around.
          if destination_status.automate_air {
            writer.write(AircraftTasks {
              kind: AircraftTaskKind::AutoAtc,
              aircraft: entity,
              tasks: vec![Task::Heading(
                inverse_degrees(targets.heading) as u16
              )],
            });
          }
        }
      }
    }
  }
}

/// Ground Anti Collision: Stop aircraft if they're about to hit each other.
fn ground_taxi_anti_collision(
  mut writer: MessageWriter<AircraftTasks>,
  mut aircraft: Query<(Entity, &PhysicsBody, &mut AircraftMode, &SpatialCache)>,
  airports: Query<(Entity, &AirportStatus), With<Airport>>,
) {
  let mut airports_to_aircraft: HashMap<Entity, Vec<Entity>> = HashMap::new();
  let mut auto_airports: HashSet<Entity> = HashSet::new();

  for (entity, status) in airports.iter() {
    if status.automate_ground {
      auto_airports.insert(entity);
    }
  }

  for (entity, _, mode, cache) in aircraft.iter() {
    if let AircraftMode::Taxi { .. } = mode
      && let Some(airport) = cache.closest_airport
      && !auto_airports.contains(&airport)
    {
      airports_to_aircraft
        .entry(airport)
        .or_default()
        .push(entity);
    }
  }

  let mut collisions: Vec<Entity> = Vec::new();
  for filtered in airports_to_aircraft.values() {
    collisions.clear();

    for pair in filtered.iter().combinations(2) {
      if let Some((entity, body, ..)) =
        pair.first().and_then(|entity| aircraft.get(**entity).ok())
        && let Some((other_entity, other_body, ..)) =
          pair.last().and_then(|entity| aircraft.get(**entity).ok())
      {
        let pos_vec2 = Vec2::new(body.pos.x as f32, body.pos.y as f32);
        let other_pos_vec2 =
          Vec2::new(other_body.pos.x as f32, other_body.pos.y as f32);

        let distance_squared = pos_vec2.distance_squared(other_pos_vec2);
        let diff_angle_a = delta_angle(
          body.heading,
          angle_between_points(pos_vec2, other_pos_vec2),
        );
        let diff_angle_b = delta_angle(
          other_body.heading,
          angle_between_points(other_pos_vec2, pos_vec2),
        );

        let rel_pos_a = Vec2::new(
          distance_squared * diff_angle_a.to_radians().sin().abs(),
          distance_squared * diff_angle_a.to_radians().cos(),
        );
        let rel_pos_b = Vec2::new(
          distance_squared * diff_angle_b.to_radians().sin().abs(),
          distance_squared * diff_angle_b.to_radians().cos(),
        );

        let min_forward_distance = 0.0;
        let forward_distance = (150.0_f32 * 12.0).powf(2.0);
        let side_distance = (120.0_f32 * 12.0).powf(2.0);

        // First aircraft.
        if rel_pos_a.y >= min_forward_distance
          && rel_pos_a.x <= side_distance
          && rel_pos_a.y <= forward_distance
          && body.speed <= MAX_TAXI_SPEED_KNOTS * KNOT_TO_INCHES_PER_SECOND
        {
          collisions.push(entity);
        }

        // Second aircraft.
        if rel_pos_b.y >= min_forward_distance
          && rel_pos_b.x <= side_distance
          && rel_pos_b.y <= forward_distance
          && other_body.speed
            <= MAX_TAXI_SPEED_KNOTS * KNOT_TO_INCHES_PER_SECOND
        {
          collisions.push(other_entity);
        }
      }
    }

    for entity in filtered.iter() {
      if let Ok((entity, _, mut mode, ..)) = aircraft.get_mut(*entity)
        && let AircraftMode::Taxi { anti_collision, .. } = &mut *mode
      {
        if collisions.contains(&entity)
          && anti_collision == &TaxiAntiCollision::Armed
        {
          *anti_collision = TaxiAntiCollision::Stopped;
          writer.write(AircraftTasks {
            kind: AircraftTaskKind::AutoAtc,
            aircraft: entity,
            tasks: vec![Task::AntiCollisionHalt],
          });
        } else if !collisions.contains(&entity)
          && matches!(
            anti_collision,
            TaxiAntiCollision::Override | TaxiAntiCollision::Stopped
          )
        {
          if anti_collision == &TaxiAntiCollision::Stopped {
            writer.write(AircraftTasks {
              kind: AircraftTaskKind::AutoAtc,
              aircraft: entity,
              tasks: vec![Task::TaxiContinue],
            });
          }

          *anti_collision = TaxiAntiCollision::Armed;
        }
      }
    }
  }
}

/// Automate Ground: Taxi arrivals to gates and sequence departures onto open
/// runways for takeoff.
fn auto_atc_ground(
  mut writer: MessageWriter<AircraftTasks>,
  mut aircraft: Query<(
    Entity,
    &mut PhysicsBody,
    &mut AircraftTargets,
    &mut AircraftMode,
    &mut FlightPlan,
    &SpatialCache,
  )>,
  airports: Query<(Entity, &AirportStatus), With<Airport>>,
  gates: Query<(Entity, &Name, &Gate, &ChildOf)>,
  runways: Query<(Entity, &Name, &Runway, &RunwayStatus, &ChildOf)>,
) {
  let mut open_runways: Vec<Entity> = Vec::new();
  // (queue score, aircraft): lower score = closer to taking off.
  let mut queue: Vec<(usize, Entity)> = Vec::new();
  // Arrivals that need to be sent to a gate.
  let mut arrivals: Vec<Entity> = Vec::new();
  // Gates claimed by arrivals this tick.
  let mut taken_gates: Vec<Entity> = Vec::new();

  for (airport, status) in airports.iter() {
    if !status.automate_ground {
      continue;
    }

    open_runways.clear();
    queue.clear();
    arrivals.clear();
    taken_gates.clear();
    open_runways.extend(
      runways
        .iter()
        .filter(|(_, _, _, runway_status, child_of)| {
          child_of.0 == airport && runway_status.departing
        })
        .map(|(e, ..)| e),
    );

    // Single pass: block occupied runways, queue ground departures, and
    // collect arrivals.
    for (entity, body, _, mode, plan, cache) in aircraft.iter() {
      if cache.closest_airport != Some(airport) {
        continue;
      }
      match mode {
        // The runway is occupied until the aircraft lifts off or exits it.
        AircraftMode::Takeoff { runway }
        | AircraftMode::Touchdown { runway } => {
          open_runways.retain(|r| *r != *runway);
        }
        AircraftMode::Landing { runway, .. } if body.pos.z <= 2000 * 12 => {
          open_runways.retain(|r| *r != *runway);
        }
        // Lined up / holding on a runway: block it until it takes off. This
        // also covers the tick between sequencing and the Taxi -> Takeoff
        // transition.
        AircraftMode::Taxi {
          current:
            GroundWaypoint {
              kind: NodeKind::Runway,
              behavior: NodeBehavior::Takeoff | NodeBehavior::LineUp,
              name,
              ..
            },
          ..
        } => {
          if let Some((runway_entity, ..)) =
            runways.iter().find(|(_, runway_name, _, _, child_of)| {
              child_of.0 == airport && runway_name.as_str() == name.as_str()
            })
          {
            open_runways.retain(|r| *r != runway_entity);
          }
        }
        AircraftMode::Taxi { waypoints, .. } => {
          if let FlightPlan::Active {
            departure,
            destination,
            ..
          } = *plan
          {
            if destination == airport {
              // Send the arrival to its gate.
              arrivals.push(entity);
            } else if departure == airport {
              // Fewer waypoints left = further along to the runway.
              queue.push((waypoints.len(), entity));
            }
          }
        }
        AircraftMode::Parked {
          state: ParkedState::ReadyForPushback,
          ..
        } => {
          if let FlightPlan::Active { departure, .. } = *plan
            && departure == airport
          {
            // Wait for taxiing departures to claim runways first.
            queue.push((usize::MAX, entity));
          }
        }
        _ => {}
      }
    }

    // Send taxiing arrivals to the first available gate.
    for entity in arrivals.drain(..) {
      if let Ok((_, mut body, mut targets, mut mode, mut plan, _)) =
        aircraft.get_mut(entity)
        && let Some((gate_entity, gate_id, available_gate, _)) =
          gates.iter().find(|(gate_entity, _, gate, child_of)| {
            child_of.0 == airport
              && !gate.occupied
              && !taken_gates.contains(gate_entity)
          })
      {
        taken_gates.push(gate_entity);

        // Teleport aircraft to gate.
        body.pos.x = available_gate.pos.x;
        body.pos.y = available_gate.pos.y;
        body.pos.z = 0;
        body.speed = 0.0;
        body.heading = available_gate.heading;

        // Set mode to parked.
        *mode = AircraftMode::Parked {
          at: GroundWaypoint::new(
            gate_id.to_string(),
            NodeKind::Gate,
            available_gate.pos,
            NodeBehavior::default(),
          ),
          state: ParkedState::default(),
        };
        *plan = FlightPlan::None;
        writer.write(AircraftTasks {
          kind: AircraftTaskKind::Internal,
          aircraft: entity,
          tasks: vec![Task::Frequency(Frequency::VOID)],
        });

        // Set targets to match gate.
        targets.heading = available_gate.heading;
        targets.altitude = 0;
        targets.speed = 0;
      }
    }

    if open_runways.is_empty() || queue.is_empty() {
      continue;
    }

    // Closest to takeoff first; one aircraft per open runway.
    queue.sort_unstable_by_key(|(score, _)| *score);

    for (&(_, entity), &runway_entity) in queue.iter().zip(open_runways.iter())
    {
      if let Ok((_, mut body, _, mut mode, ..)) = aircraft.get_mut(entity)
        && let Ok((_, runway_name, runway, ..)) = runways.get(runway_entity)
      {
        body.pos = runway.start.extend(0);
        *mode = AircraftMode::Taxi {
          current: GroundWaypoint {
            name: runway_name.to_string(),
            kind: NodeKind::Runway,
            pos: runway.start,
            behavior: NodeBehavior::Takeoff,
          },
          waypoints: Default::default(),
          anti_collision: Default::default(),
        };
      }
    }
  }
}

/// Distance past the 2500 ft glideslope intercept where arrivals are spawned.
const SEQUENCING_DISTANCE: f32 = NAUTICALMILES_TO_INCHES as f32 * 4.0;
/// Minimum gap between a landing aircraft and the next arrival's spawn point.
const MIN_ARRIVAL_GAP: f32 = NAUTICALMILES_TO_INCHES as f32 * 4.0;

/// Automate Air (arrivals): Sequence arrivals onto open runways.
fn auto_atc_arrivals(
  mut writer: MessageWriter<AircraftTasks>,
  mut aircraft: Query<(
    Entity,
    &mut PhysicsBody,
    &mut AircraftTargets,
    &mut AircraftMode,
    &FlightPlan,
    &SpatialCache,
  )>,
  airports: Query<(Entity, &Airport, &AirportStatus)>,
  runways: Query<(Entity, &Name, &Runway, &RunwayStatus, &ChildOf)>,
) {
  let mut open_runways: Vec<Entity> = Vec::new();
  // (queue score, aircraft): higher score = further along the approach.
  let mut queue: Vec<(f32, Entity)> = Vec::new();

  for (airport_entity, airport, status) in airports.iter() {
    if !status.automate_air {
      continue;
    }

    open_runways.clear();
    queue.clear();
    open_runways.extend(
      runways
        .iter()
        .filter(|(_, _, _, status, child_of)| {
          child_of.0 == airport_entity && status.arriving
        })
        .map(|(e, ..)| e),
    );

    let origin = airport.origin.as_vec2();

    // Single pass: block runways whose leader is too close to the spawn point
    // and queue flying arrivals.
    for (entity, body, _, mode, plan, cache) in aircraft.iter() {
      if cache.airspace.is_none()
        || cache.closest_airport != Some(airport_entity)
      {
        continue;
      }
      if let FlightPlan::Active { destination, .. } = *plan
        && destination == airport_entity
      {
        match *mode {
          // Leader hasn't cleared the spawn point by MIN_ARRIVAL_GAP: block.
          AircraftMode::Landing { runway, .. } => {
            if let Ok((_, _, r, ..)) = runways.get(runway) {
              let spawn_dist =
                calculate_ils_distance(2500.0 * 12.0) + SEQUENCING_DISTANCE;
              let dist = Vec2::new(body.pos.x as f32, body.pos.y as f32)
                .distance(r.start.as_vec2());
              if dist > spawn_dist - MIN_ARRIVAL_GAP {
                open_runways.retain(|e| *e != runway);
              }
            }
          }
          AircraftMode::Flying { .. } => {
            let pos = Vec2::new(body.pos.x as f32, body.pos.y as f32);
            let is_facing_airport =
              delta_angle(body.heading, angle_between_points(pos, origin))
                .abs()
                < 90.0;
            let distance = pos.distance(origin);
            let score = if is_facing_airport {
              AIRSPACE_RADIUS as f32 - distance
            } else {
              AIRSPACE_RADIUS as f32 + distance
            };
            queue.push((score, entity));
          }
          _ => {}
        }
      }
    }

    if open_runways.is_empty() || queue.is_empty() {
      continue;
    }

    // Best first; one aircraft per open runway.
    queue.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

    for (&(_, entity), &runway_entity) in queue.iter().zip(open_runways.iter())
    {
      if let Ok((_, mut body, mut targets, ..)) = aircraft.get_mut(entity)
        && let Ok((_, runway_name, runway, ..)) = runways.get(runway_entity)
      {
        targets.heading = runway.heading;
        targets.altitude = 2500 * 12;
        targets.speed = (200.0 * KNOT_TO_INCHES_PER_SECOND) as u16;

        body.heading = targets.heading;
        body.speed = targets.speed as f32;
        body.pos = move_point(
          runway.start.as_vec2(),
          runway.heading,
          -(calculate_ils_distance(targets.altitude as f32)
            + SEQUENCING_DISTANCE),
        )
        .as_ivec2()
        .extend(targets.altitude);

        writer.write(AircraftTasks {
          kind: AircraftTaskKind::AutoAtc,
          aircraft: entity,
          tasks: vec![
            Task::Land(runway_name.to_string()),
            Task::NamedFrequency("tower".into()),
          ],
        });
      }
    }
  }
}

/// Automate Air (departures): Clear (RAF) departures once they are airborne.
fn auto_atc_departures(
  mut writer: MessageWriter<AircraftTasks>,
  aircraft: Query<(
    Entity,
    &PhysicsBody,
    &AircraftTargets,
    &AircraftMode,
    &FlightPlan,
    &SpatialCache,
  )>,
  airports: Query<&AirportStatus, With<Airport>>,
) {
  for (entity, body, targets, mode, plan, cache) in aircraft.iter() {
    if let AircraftMode::Flying { state } = mode
      && let FlightPlan::Active {
        departure,
        cruising_altitude,
        ..
      } = *plan
      && cache.airspace.is_some()
      && cache.closest_airport == Some(departure)
      && body.pos.z >= (TAKEOFF_TO_FLYING_HEIGHT_FEET * 12.0) as i32
      && (targets.altitude != cruising_altitude
        || !matches!(state, FlyingState::DirectTo(..)))
      && airports.get(departure).is_ok_and(|s| s.automate_air)
    {
      writer.write(AircraftTasks {
        kind: AircraftTaskKind::AutoAtc,
        aircraft: entity,
        tasks: vec![Task::ResumeOwnNavigation],
      });
    }
  }
}
