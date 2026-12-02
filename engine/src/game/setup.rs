use std::{fs, path::PathBuf, process, time::SystemTime};

use bevy::prelude::*;
use chrono::Duration;

use bevy_common_assets::json::JsonAssetPlugin;
use turborand::TurboRand;

use strum::IntoEnumIterator;

use crate::{
  AIRSPACE_PADDING_RADIUS, AIRSPACE_RADIUS, SimSet, TICK_RATE_HZ, WORLD_RADIUS,
  config::BackendConfig,
  game::RngRes,
  geometry::circle_circle_intersection,
  plugins::{
    flight::{Aircraft, AircraftBundle, Airline, FlightIdentifier, FlightPlan},
    pathfinder::{GroundWaypoint, NodeBehavior, NodeKind},
    physics::{PhysicsBody, SimSpeed},
    state::{AircraftMode, AircraftTargets, ParkedState, SpatialCache},
    world::{
      Airport, AirportStatus, AirportTemplates, Airspace, AirspaceBundle,
      Frequencies, Frequency, Gate, ImportedAirportAsset,
    },
  },
};

const MAX_QUICK_START_SECS: u64 = 30;
const AIRSPACE_NAMES: &[&str] = &[
  "KLAX", "KPHL", "KJFK", "KMGM", "KCLT", "KDFW", "KATL", "KMCO", "EGLL",
  "EGKK", "EGHI",
];

#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum AppState {
  #[default]
  Loading,
  QuickStart,
  InGame,
}

#[derive(Debug, Clone, Default)]
pub struct GameSetupPlugin;

impl Plugin for GameSetupPlugin {
  fn build(&self, app: &mut App) {
    app
      .add_plugins(JsonAssetPlugin::<ImportedAirportAsset>::new(&[
        "airport.json",
      ]))
      .init_resource::<QuickStartPerformance>()
      .add_message::<MapLoaded>()
      .init_state::<AppState>()
      .add_systems(Startup, load_airports)
      .add_systems(
        FixedUpdate,
        (check_quickstart, update_performance_counter)
          .in_set(SimSet::Observe)
          .run_if(in_state(AppState::QuickStart)),
      )
      .add_systems(
        Update,
        (check_airports_loaded).run_if(in_state(AppState::Loading)),
      )
      .add_systems(
        OnEnter(AppState::QuickStart),
        (
          setup_default_airspace,
          setup_random_airspaces,
          spawn_parked_aircraft,
          begin_quickstart,
        )
          .chain(),
      )
      .add_systems(
        OnEnter(AppState::InGame),
        (complete_setup, end_performance_counter, apply_paused_config).chain(),
      );
  }
}

#[derive(Debug, Clone, Message)]
pub struct MapLoaded;

#[derive(Debug, Resource)]
struct QuickStartPerformance {
  ticks: usize,
  start: SystemTime,
  end: SystemTime,
}

impl Default for QuickStartPerformance {
  fn default() -> Self {
    Self {
      ticks: Default::default(),
      start: SystemTime::UNIX_EPOCH,
      end: SystemTime::UNIX_EPOCH,
    }
  }
}

fn update_performance_counter(mut res: ResMut<QuickStartPerformance>) {
  if res.start == SystemTime::UNIX_EPOCH {
    res.start = SystemTime::now();
  }

  res.ticks += 1;
}

fn end_performance_counter(mut res: ResMut<QuickStartPerformance>) {
  res.end = SystemTime::now();
  let duration = res.end.duration_since(res.start).unwrap();

  let simulated_seconds = res.ticks as f64 / TICK_RATE_HZ as f64;
  let sim_dur = Duration::seconds(simulated_seconds.round() as i64);
  let sim_time = format!(
    "{:02}h{:02}m{:02}s",
    sim_dur.num_hours(),
    sim_dur.num_minutes() % 60,
    sim_dur.num_seconds() % 60,
  );

  let actual_seconds = duration.as_secs_f32();
  let factor = simulated_seconds as f32 / actual_seconds;

  info!("simulated {sim_time} at {factor:.00}x normal speed");
}

fn load_airports(mut commands: Commands, asset_server: Res<AssetServer>) {
  info!("Loading airports...");
  let assets_dir = PathBuf::from("assets");
  let mut templates = AirportTemplates::default();

  let mut count = 0;
  if let Ok(entries) = fs::read_dir(&assets_dir) {
    for path in entries
      .flatten()
      .map(|e| e.path())
      .map(|p| p.strip_prefix(&assets_dir).unwrap().to_path_buf())
      .filter(|p| p.to_str().unwrap().ends_with(".airport.json"))
    {
      let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".airport"))
        .unwrap_or("unknown")
        .to_string();

      templates.0.insert(id, asset_server.load(path));
      count += 1;
    }
  }

  if count == 0 {
    // TODO: Show this error in the launcher or something.
    error!("Critical: No maps exist. Exiting...");
    process::exit(1);
  }

  commands.insert_resource(templates);
}

fn check_airports_loaded(
  templates: Res<AirportTemplates>,
  asset_server: Res<AssetServer>,
  mut next_state: ResMut<NextState<AppState>>,
) {
  if templates.0.is_empty() {
    return;
  }

  let all_loaded = templates
    .0
    .values()
    .all(|h| asset_server.is_loaded_with_dependencies(h.id()));

  if all_loaded {
    next_state.set(AppState::QuickStart);
    info!("Airports loaded.");
  }
}

fn setup_default_airspace(
  mut commands: Commands,
  templates: Res<AirportTemplates>,
  assets: Res<Assets<ImportedAirportAsset>>,
  config: Res<BackendConfig>,
) {
  const KEY: &str = "KSFO";

  info!("Setting up default airspace...");
  let Some(handle) = templates.0.get(&KEY.to_lowercase()) else {
    return;
  };
  let Some(airport_asset) = assets.get(handle) else {
    return;
  };

  let id = Name::from(KEY);
  let mut bundle = airport_asset.clone();
  if let Some(frequencies) = config.world.frequencies.get(KEY) {
    bundle.airport.frequencies = frequencies.clone().into();
  } else {
    bundle.airport.frequencies = Frequencies::default();
  }
  if let Some(statuses) = config.world.statuses.get(KEY) {
    bundle.airport.statuses = statuses.clone().into();
  }
  let for_airport = bundle.spawn(&mut commands, id.clone(), IVec2::ZERO);
  commands.spawn(AirspaceBundle {
    id,
    airspace: Airspace {
      origin: IVec2::ZERO,
      for_airport: Some(for_airport),
    },
  });
}

fn setup_random_airspaces(
  mut commands: Commands,
  templates: Res<AirportTemplates>,
  assets: Res<Assets<ImportedAirportAsset>>,
  config: Res<BackendConfig>,
  rng: Res<RngRes>,
) {
  info!("Setting up random airspaces...");
  let rng = rng.0.lock().unwrap();
  let mut placed_positions: Vec<Vec2> = vec![Vec2::ZERO]; // Prefill with default position (origin).

  // TODO: Use the default airport that we made, once it's ported over to Rust.
  let default_asset = templates.0.get("ksfo").and_then(|h| assets.get(h));

  for &name in AIRSPACE_NAMES {
    let mut attempts = 0;
    let position = 'outer: loop {
      if attempts >= 1000 {
        panic!("Unable to find a place for airspace '{name}'");
      }
      attempts += 1;

      let position = Vec2::new(
        (rng.f32() - 0.5) * WORLD_RADIUS,
        (rng.f32() - 0.5) * WORLD_RADIUS,
      );

      for &existing in &placed_positions {
        if circle_circle_intersection(
          position,
          existing,
          AIRSPACE_RADIUS + AIRSPACE_PADDING_RADIUS,
          AIRSPACE_RADIUS + AIRSPACE_PADDING_RADIUS,
        ) {
          continue 'outer;
        }
      }

      break position;
    };

    placed_positions.push(position);

    let origin_inches = position.as_ivec2();

    if let Some(asset) = default_asset {
      let mut bundle = asset.clone();
      if let Some(frequencies) = config.world.frequencies.get(name) {
        bundle.airport.frequencies = frequencies.clone().into();
      } else {
        bundle.airport.frequencies = Frequencies::AUTO_AIRPORT;
      }
      if let Some(statuses) = config.world.statuses.get(name) {
        let statuses = statuses.clone().into();
        bundle.airport.statuses = statuses;
      } else {
        bundle.airport.statuses = AirportStatus::AUTO
      }
      let for_airport =
        bundle.spawn(&mut commands, Name::from(name), origin_inches);

      commands.spawn(AirspaceBundle {
        id: Name::from(name),
        airspace: Airspace {
          origin: origin_inches,
          for_airport: Some(for_airport),
        },
      });
    }
  }
}

fn spawn_parked_aircraft(
  mut commands: Commands,
  airports: Query<&Children>,
  gates: Query<(&Name, &Gate)>,
  rng: Res<RngRes>,
) {
  info!("Spawning parked aircraft...");
  let rng = rng.0.lock().unwrap();
  let airlines: Vec<Airline> = Airline::iter().collect();

  for children in airports.iter() {
    for child in children.iter() {
      let Ok((gate_id, gate)) = gates.get(child) else {
        continue;
      };

      let airline = airlines[(rng.f32() * airlines.len() as f32) as usize];
      let number = (rng.f32() * 9998.0) as u16 + 1;

      commands.spawn(AircraftBundle {
        aircraft: Aircraft,
        ident: FlightIdentifier::new(airline, number),
        physics_body: PhysicsBody {
          pos: IVec3::new(gate.pos.x, gate.pos.y, 0),
          heading: gate.heading,
          speed: 0.0,
        },
        targets: AircraftTargets {
          altitude: 0,
          heading: gate.heading,
          speed: 0,
        },
        mode: AircraftMode::Parked {
          at: GroundWaypoint::new(
            gate_id.to_string(),
            NodeKind::Gate,
            gate.pos,
            NodeBehavior::default(),
          ),
          state: ParkedState::default(),
        },
        frequency: Frequency::VOID,
        flight_plan: FlightPlan::None,
        spatial_cache: SpatialCache::default(),
      });
    }
  }
}

fn complete_setup(mut writer: MessageWriter<MapLoaded>) {
  info!("Setup complete.");
  writer.write(MapLoaded);
}

fn begin_quickstart(
  mut time: ResMut<Time<Virtual>>,
  mut next_state: ResMut<NextState<AppState>>,
  config: Res<BackendConfig>,
) {
  if config.disable_quickstart {
    info!("Skipping quick start...");
    next_state.set(AppState::InGame);
  } else {
    info!("Beginning quick start...");
    time.set_max_delta(std::time::Duration::MAX);
    time.set_relative_speed(1500.0);
  }
}

fn apply_paused_config(
  config: Res<BackendConfig>,
  mut sim_speed: ResMut<SimSpeed>,
) {
  if config.paused {
    sim_speed.0 = 0.0;
  }
}

fn check_quickstart(
  mut next_state: ResMut<NextState<AppState>>,
  mut virtual_time: ResMut<Time<Virtual>>,
  mut fixed_time: ResMut<Time<Fixed>>,
  real_time: Res<Time<Real>>,
  aircraft: Query<
    (&SpatialCache, &FlightIdentifier, &FlightPlan, &AircraftMode),
    Changed<SpatialCache>,
  >,
  airspaces: Query<&Name, With<Airspace>>,
  airports: Query<(&Name, &AirportStatus), With<Airport>>,
) {
  if real_time.elapsed() > core::time::Duration::from_secs(MAX_QUICK_START_SECS)
  {
    info!("Quick start max timeout.");
    virtual_time.set_relative_speed(1.0);
    virtual_time.set_max_delta(std::time::Duration::from_millis(250));
    fixed_time.discard_overstep(std::time::Duration::MAX);
    next_state.set(AppState::InGame);
    return;
  }

  for (spatial_cache, ident, flight_plan) in aircraft
    .iter()
    .filter(|(_, _, _, mode)| matches!(mode, AircraftMode::Flying { .. }))
    .map(|(s, i, f, _)| (s, i, f))
  {
    if let Some((airspace_entity, airport_entity)) =
      spatial_cache.airspace.zip(spatial_cache.closest_airport)
    {
      let airspace = airspaces.get(airspace_entity).unwrap();
      let is_player_controlled = airports
        .iter()
        .find(|(id, _)| *id == airspace)
        .map(|(_, status)| !status.automate_air)
        .unwrap();
      if is_player_controlled
        && let FlightPlan::Active { destination, .. } = flight_plan
        && *destination == airport_entity
      {
        info!("Quick start complete (interrupted by {}).", ident);
        virtual_time.set_relative_speed(1.0);
        virtual_time.set_max_delta(std::time::Duration::from_millis(250));
        fixed_time.discard_overstep(std::time::Duration::MAX);
        next_state.set(AppState::InGame);
        return;
      }
    }
  }
}
