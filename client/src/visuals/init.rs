use bevy::{prelude::*, sprite::Anchor, text::TextBackgroundColor};
use engine::{
  geometry::calculate_ils_distance,
  plugins::{
    ILS_RANGE,
    flight::Aircraft,
    pathfinder::Pathfinder,
    world::{Airport, Airspace, Gate, Runway, SpecialTaxiway, Taxiway},
  },
};

use crate::{
  ClientState,
  visuals::{
    AircraftBlip, AircraftLabel, AircraftLine, AirspaceLabel, BLIP_SIZE,
    CommonMaterial, CommonMesh, GATE_SIZE, GateLabel, GateView,
    ILS_INTERCEPT_ALTITUDE_FT, ILS_WIDTH, IlsCircle, IlsLine,
    IntersectionDebugDot, LABEL_BACKGROUND_OPACITY, LABEL_FONT_SIZE,
    LAYER_AIRCRAFT, LAYER_AIRCRAFT_LABELS, LAYER_GATE_LABELS, LAYER_ILS,
    LAYER_MAP, LAYER_MAP_LABELS, LAYER_TAXIWAY, LINE_SIZE, RUNWAY_WIDTH,
    RunwayLabel, RunwayLock, RunwayView, SCALE, TAXIWAY_WIDTH, TaxiwayLabel,
    TaxiwayView, Z_SCALE,
  },
};

#[derive(Debug, Clone, Default)]
pub struct InitVisualsPlugin;

impl Plugin for InitVisualsPlugin {
  fn build(&self, app: &mut App) {
    // Run in LoadingAircraft too so that Added<Aircraft/Runway/…> is detected
    // on the same frame entities are spawned, before we transition to Running.
    app.add_systems(
      Update,
      (
        create_airspace_visuals,
        (
          create_airport_visuals,
          create_runway_visuals,
          create_taxiway_visuals,
          create_gate_visuals,
          create_waypoint_visuals,
        )
          .chain(),
        create_aircraft_visuals,
      )
        .run_if(not(in_state(ClientState::LoadingMap))),
    );
  }
}

fn create_airspace_visuals(
  mut commands: Commands,
  airspaces: Query<(Entity, &Name), Added<Airspace>>,
  mesh: ResMut<CommonMesh>,
  material: ResMut<CommonMaterial>,
) {
  for (airspace, id) in airspaces.iter() {
    commands
      .get_entity(airspace)
      .unwrap()
      .insert((
        Transform::from_translation(Vec3::new(0.0, 0.0, LAYER_MAP)),
        Mesh2d(mesh.airspace.clone()),
        MeshMaterial2d(material.gray.clone()),
        Visibility::Visible,
      ))
      .with_children(|c| {
        c.spawn((
          Text2d::new(id.to_string()),
          TextFont {
            font_size: FontSize::Px(LABEL_FONT_SIZE),
            ..default()
          },
          TextLayout {
            justify: Justify::Center,
            ..default()
          },
          TextColor(material.color_gray),
          Transform::default().with_translation(Vec3::new(
            0.0,
            0.0,
            LAYER_MAP_LABELS,
          )),
          Visibility::Visible,
          AirspaceLabel,
        ));
      });
  }
}

fn create_airport_visuals(
  mut commands: Commands,
  airports: Query<Entity, Added<Airport>>,
) {
  for airport in airports.iter() {
    commands
      .get_entity(airport)
      .unwrap()
      .insert((Transform::default(), Visibility::Visible));
  }
}

fn create_runway_visuals(
  mut commands: Commands,
  runways: Query<(Entity, &Name), Added<Runway>>,
  mesh: ResMut<CommonMesh>,
  material: ResMut<CommonMaterial>,
) {
  for (runway, id) in runways.iter() {
    commands
      .get_entity(runway)
      .unwrap()
      .insert((
        Transform::default(),
        Visibility::Visible,
        RunwayLock::default(),
      ))
      .with_children(|c| {
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.gray.clone()),
          Transform::default()
            .with_scale(Vec3::new(RUNWAY_WIDTH, 0.0, Z_SCALE))
            .with_translation(Vec3::new(0.0, 0.0, LAYER_MAP)),
          Visibility::Visible,
          RunwayView,
        ));
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.blue.clone()),
          Transform::default()
            .with_translation(Vec3::new(
              0.0,
              -(ILS_RANGE as f32 * SCALE) * 0.5,
              LAYER_ILS,
            ))
            .with_scale(Vec3::new(
              ILS_WIDTH,
              ILS_RANGE as f32 * SCALE,
              Z_SCALE,
            )),
          Visibility::Visible,
          IlsLine,
        ));
        let ils_intercept_distance =
          calculate_ils_distance(ILS_INTERCEPT_ALTITUDE_FT * 12.0) * SCALE;
        c.spawn((
          Mesh2d(mesh.ils_circle.clone()),
          MeshMaterial2d(material.blue.clone()),
          Transform::default().with_translation(Vec3::new(
            0.0,
            -ils_intercept_distance,
            LAYER_ILS,
          )),
          Visibility::Visible,
          IlsCircle,
        ));
        c.spawn((
          Text2d::new(id.to_string()),
          TextFont {
            font_size: FontSize::Px(LABEL_FONT_SIZE),
            ..default()
          },
          TextLayout {
            justify: Justify::Center,
            ..default()
          },
          TextColor(material.color_orange),
          TextBackgroundColor(
            Color::BLACK.with_alpha(LABEL_BACKGROUND_OPACITY),
          ),
          Transform::from_translation(Vec3::new(0.0, 0.0, LAYER_MAP_LABELS)),
          Visibility::Hidden,
          RunwayLabel,
        ));
      });
  }
}

fn create_taxiway_visuals(
  mut commands: Commands,
  taxiways: Query<(Entity, &Name, Option<&SpecialTaxiway>), Added<Taxiway>>,
  mesh: ResMut<CommonMesh>,
  material: ResMut<CommonMaterial>,
) {
  for (taxiway, id, special) in taxiways.iter() {
    commands
      .get_entity(taxiway)
      .unwrap()
      .insert((Transform::default(), Visibility::Visible))
      .with_children(|c| {
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.gray.clone()),
          Transform::default()
            .with_scale(Vec3::new(TAXIWAY_WIDTH, 0.0, Z_SCALE))
            .with_translation(Vec3::new(0.0, 0.0, LAYER_TAXIWAY)),
          Visibility::Hidden,
          TaxiwayView,
        ));

        if let Some(SpecialTaxiway::Apron) = special {
          return;
        }
        c.spawn((
          Text2d::new(id.to_string()),
          TextFont {
            font_size: FontSize::Px(LABEL_FONT_SIZE),
            ..default()
          },
          TextLayout {
            justify: Justify::Center,
            ..default()
          },
          Anchor::CENTER,
          TextColor(material.color_orange),
          TextBackgroundColor(
            Color::BLACK.with_alpha(LABEL_BACKGROUND_OPACITY),
          ),
          Transform::from_translation(Vec3::new(0.0, 0.0, LAYER_MAP_LABELS)),
          Visibility::Hidden,
          TaxiwayLabel,
        ));
      });
  }
}

fn create_gate_visuals(
  mut commands: Commands,
  gates: Query<(Entity, &Name), Added<Gate>>,
  mesh: ResMut<CommonMesh>,
  material: ResMut<CommonMaterial>,
) {
  for (gate, id) in gates.iter() {
    commands
      .get_entity(gate)
      .unwrap()
      .insert((Transform::default(), Visibility::Hidden))
      .with_children(|c| {
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.dark_gray.clone()),
          Transform::default()
            .with_scale(Vec3::new(GATE_SIZE, GATE_SIZE, Z_SCALE))
            .with_translation(Vec3::new(0.0, 0.0, LAYER_MAP)),
          Visibility::Inherited,
          GateView,
        ));
        c.spawn((
          Text2d::new(id.to_string()),
          TextFont {
            font_size: FontSize::Px(LABEL_FONT_SIZE),
            ..default()
          },
          TextLayout {
            justify: Justify::Center,
            ..default()
          },
          TextColor(material.color_orange),
          TextBackgroundColor(
            Color::BLACK.with_alpha(LABEL_BACKGROUND_OPACITY),
          ),
          Transform::from_translation(Vec3::new(0.0, 0.0, LAYER_GATE_LABELS)),
          Visibility::Inherited,
          GateLabel,
        ));
      });
  }
}

fn create_waypoint_visuals(
  mut commands: Commands,
  airports: Query<(Entity, &Pathfinder), Added<Pathfinder>>,
  mesh: Res<CommonMesh>,
  material: Res<CommonMaterial>,
) {
  const DOT_SIZE: f32 = 100.0 * 12.0 * SCALE;

  for (entity, pathfinder) in airports.iter() {
    commands.get_entity(entity).unwrap().with_children(|c| {
      for &node_pos in pathfinder.graph.edge_weights() {
        let world_x = node_pos.x as f32 * SCALE;
        let world_y = node_pos.y as f32 * SCALE;
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.red.clone()),
          Transform::default()
            .with_scale(Vec3::new(DOT_SIZE, DOT_SIZE, Z_SCALE))
            .with_translation(Vec3::new(
              world_x,
              world_y,
              LAYER_AIRCRAFT_LABELS,
            )),
          Visibility::Hidden,
          IntersectionDebugDot,
        ));
      }
    });
  }
}

fn create_aircraft_visuals(
  mut commands: Commands,
  aircraft: Query<Entity, Added<Aircraft>>,
  mesh: ResMut<CommonMesh>,
  material: ResMut<CommonMaterial>,
) {
  for aircraft in aircraft.iter() {
    commands
      .get_entity(aircraft)
      .unwrap()
      .insert((Transform::default(), Visibility::Visible))
      .with_children(|c| {
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.green.clone()),
          Transform::default()
            .with_scale(Vec3::splat(BLIP_SIZE).with_z(Z_SCALE))
            .with_translation(Vec3::new(0.0, 0.0, LAYER_AIRCRAFT)),
          Visibility::Inherited,
          AircraftBlip,
        ));
        c.spawn((
          Mesh2d(mesh.rect.clone()),
          MeshMaterial2d(material.green.clone()),
          Transform::default()
            .with_scale(Vec3::new(LINE_SIZE, 0.0, Z_SCALE))
            .with_translation(Vec3::new(0.0, 0.0, LAYER_AIRCRAFT)),
          Visibility::Inherited,
          AircraftLine,
        ));
        c.spawn((
          Text2d::new(""),
          TextFont {
            font_size: FontSize::Px(LABEL_FONT_SIZE),
            ..default()
          },
          TextColor(material.color_white),
          TextBackgroundColor(
            Color::BLACK.with_alpha(LABEL_BACKGROUND_OPACITY),
          ),
          Transform::default().with_translation(Vec3::new(
            0.0,
            0.0,
            LAYER_AIRCRAFT_LABELS,
          )),
          Anchor::CENTER_LEFT,
          Visibility::Inherited,
          AircraftLabel,
        ));
      });
  }
}
