use core::iter;

use bevy::prelude::*;
use bevy_pancam::PanCam;
use engine::{
  KNOT_TO_FEET_PER_SECOND,
  geometry::angle_between_points,
  plugins::{
    AIRSPACE_RADIUS,
    flight::{Aircraft, FlightIdentifier, FlightPlan},
    pathfinder::{EXTEND_INCHES, NodeBehavior},
    physics::PhysicsBody,
    state::{AircraftMode, FlyingState, ParkedState, SpatialCache},
    world::{Airspace, Gate, Runway, RunwayStatus, Taxiway},
  },
};
use itertools::Itertools;
use shared::{RADAR_APPROACH_FLOOR_IN, RADAR_GROUND_CEILING_IN};

use crate::{
  ClientState, DebugSettings, SelectedAirport,
  network::AircraftFetched,
  visuals::{
    AircraftBlip, AircraftLabel, AircraftLine, AirspaceLabel, BLIP_SIZE,
    CommonMaterial, CommonMesh, GateLabel, IlsCircle, IlsLine,
    IntersectionDebugDot, LAYER_AIRCRAFT, LAYER_AIRCRAFT_LABELS,
    LAYER_AIRCRAFT_LABELS_SELECTED, LAYER_AIRCRAFT_SELECTED, LAYER_PATHFINDING,
    LINE_SIZE, PathfindDot, PathfindLine, RUNWAY_LOCK_APPROACH_RANGE_IN,
    RadarMode, RunwayLabel, RunwayLock, RunwayView, SCALE, SelectedAircraft,
    TaxiwayLabel, TaxiwayView, aircraft_callsign_color,
  },
};

use super::{RUNWAY_WIDTH, RUNWAY_WIDTH_GROUND, TAXIWAY_WIDTH};

#[derive(Debug, Clone, Default)]
pub struct SyncVisualsPlugin;

impl Plugin for SyncVisualsPlugin {
  fn build(&self, app: &mut App) {
    app.add_systems(
      PostUpdate,
      (
        // Airspace
        (update_airspace_view, update_airspace_label_transform),
        // Airport
        (
          update_runway_view,
          update_runway_label_transform,
          update_taxiway_view,
          update_taxiway_label_transform,
          update_gate_view,
          update_gate_label_transform,
          update_active_runway_ils,
          update_runway_lock,
          update_waypoint_visibility,
        ),
        // Aircraft
        (
          update_aircraft_color,
          update_aircraft_visibility,
          update_aircraft_transform,
          update_aircraft_blip_scale,
          update_aircraft_line,
          update_aircraft_line_scale,
          update_aircraft_label_transform,
          update_aircraft_label_text,
          update_aircraft_label_colors,
          update_aircraft_selection,
          update_aircraft_pathfinding_lines,
        ),
      )
        .run_if(in_state(ClientState::Running)),
    );
  }
}

fn update_aircraft_visibility(
  mut aircraft: Query<(&PhysicsBody, &mut Visibility), With<Aircraft>>,
  radar_mode: Res<RadarMode>,
) {
  for (body, mut visibility) in aircraft.iter_mut() {
    let visible = match *radar_mode {
      RadarMode::Approach => body.pos.z >= RADAR_APPROACH_FLOOR_IN,
      RadarMode::Ground => body.pos.z <= RADAR_GROUND_CEILING_IN,
    };

    if matches!(*visibility, Visibility::Visible) && !visible {
      *visibility = Visibility::Hidden;
    } else if matches!(*visibility, Visibility::Hidden) && visible {
      *visibility = Visibility::Visible;
    }
  }
}

fn update_aircraft_transform(
  mut aircraft: Query<(&PhysicsBody, &mut Transform), With<Aircraft>>,
  mut updated: MessageReader<AircraftFetched>,
) {
  if updated.read().next().is_some() {
    for (physics_body, mut transform) in aircraft.iter_mut() {
      transform.translation.x = physics_body.pos.x as f32 * SCALE;
      transform.translation.y = physics_body.pos.y as f32 * SCALE;
    }
  }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn update_aircraft_color(
  aircraft: Query<
    (Entity, &Children, &FlightPlan, &AircraftMode),
    With<Aircraft>,
  >,
  mut visuals: Query<
    &mut MeshMaterial2d<ColorMaterial>,
    Or<(With<AircraftLine>, With<AircraftBlip>)>,
  >,
  mut lines: Query<&mut Visibility, With<AircraftLine>>,
  radar_mode: Res<RadarMode>,
  materials: Res<CommonMaterial>,
  selected: Res<SelectedAircraft>,
  view_airport: Res<SelectedAirport>,
  mut updated: MessageReader<AircraftFetched>,
) {
  let data_updated = updated.read().next().is_some();
  if !radar_mode.is_changed() && !view_airport.is_changed() && !data_updated {
    return;
  }
  for (entity, children, plan, mode) in aircraft.iter() {
    if selected.0 == Some(entity) {
      continue;
    }
    let is_unrelated = !mode.is_on_ground() && !plan.is_related(view_airport.0);
    let is_dormant = matches!(
      mode,
      AircraftMode::Parked {
        state: ParkedState::Dormant,
        ..
      }
    );
    let material = if is_unrelated || is_dormant {
      materials.gray.clone()
    } else {
      match *radar_mode {
        RadarMode::Approach => materials.green.clone(),
        RadarMode::Ground => materials.white.clone(),
      }
    };
    let line_visibility = if is_unrelated || is_dormant {
      Visibility::Hidden
    } else {
      Visibility::Inherited
    };
    for child in children.iter() {
      if let Ok(mut mat) = visuals.get_mut(child) {
        *mat = MeshMaterial2d(material.clone());
      }
      if let Ok(mut vis) = lines.get_mut(child) {
        *vis = line_visibility;
      }
    }
  }
}

fn update_aircraft_line(
  aircraft: Query<(Entity, &PhysicsBody), With<Aircraft>>,
  mut lines: Query<(&mut Transform, &ChildOf), With<AircraftLine>>,
  mut updated: MessageReader<AircraftFetched>,
  radar_mode: Res<RadarMode>,
) {
  if updated.read().next().is_some() || radar_mode.is_changed() {
    for (mut transform, child_of) in lines.iter_mut() {
      let (_, physics_body) = aircraft.get(child_of.parent()).unwrap();
      let length = match *radar_mode {
        RadarMode::Approach => (physics_body.speed * 60.0) * SCALE,
        RadarMode::Ground => 200.0 * 12.0 * SCALE,
      };
      transform.scale.y = length;

      let rot = physics_body.heading.to_radians();
      transform.rotation = Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, -rot);
      transform.translation.x = rot.sin() * length * 0.5;
      transform.translation.y = rot.cos() * length * 0.5;
    }
  }
}

fn update_airspace_view(
  radar_mode: Res<RadarMode>,
  mut airspaces: Query<(&mut Transform, &Airspace)>,
) {
  if radar_mode.is_changed() {
    if matches!(*radar_mode, RadarMode::Approach) {
      for (mut transform, airspace) in airspaces.iter_mut() {
        transform.translation.x = airspace.origin.x as f32 * SCALE;
        transform.translation.y = airspace.origin.y as f32 * SCALE;
      }
    } else if matches!(*radar_mode, RadarMode::Ground) {
      // do nothing
    }
  }
}

fn update_runway_view(
  radar_mode: Res<RadarMode>,
  mut runways: Query<(Entity, &Runway, &mut Transform), Without<RunwayView>>,
  mut view: Query<
    (&mut Transform, &mut MeshMaterial2d<ColorMaterial>, &ChildOf),
    With<RunwayView>,
  >,
  mut runway_labels: Query<&mut Visibility, With<RunwayLabel>>,
  common_material: Res<CommonMaterial>,
) {
  if !radar_mode.is_changed() {
    return;
  }
  let label_visibility = match *radar_mode {
    RadarMode::Ground => Visibility::Visible,
    RadarMode::Approach => Visibility::Hidden,
  };
  for mut vis in runway_labels.iter_mut() {
    *vis = label_visibility;
  }
  let runway_width = match *radar_mode {
    RadarMode::Approach => RUNWAY_WIDTH,
    RadarMode::Ground => RUNWAY_WIDTH_GROUND,
  };
  let runway_color = match *radar_mode {
    RadarMode::Approach => common_material.gray.clone(),
    RadarMode::Ground => common_material.dark_gray.clone(),
  };
  for (mut transform, mut material, child_of) in view.iter_mut() {
    let (_, runway, mut runway_transform) =
      runways.get_mut(child_of.parent()).unwrap();

    let rot = runway.heading.to_radians();
    runway_transform.rotation = Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, -rot);
    let extend_scaled = EXTEND_INCHES * SCALE;
    runway_transform.translation.x =
      runway.start.x as f32 * SCALE - rot.sin() * extend_scaled;
    runway_transform.translation.y =
      runway.start.y as f32 * SCALE - rot.cos() * extend_scaled;

    let length_scaled = (runway.length as f32 + EXTEND_INCHES * 2.0) * SCALE;
    transform.scale.x = runway_width;
    transform.scale.y = length_scaled;
    transform.translation.y = length_scaled * 0.5;

    material.0 = runway_color.clone();
  }
}

#[allow(clippy::type_complexity)]
fn update_taxiway_view(
  radar_mode: Res<RadarMode>,
  mut taxiways: Query<(Entity, &Taxiway, &mut Transform), Without<TaxiwayView>>,
  mut view: Query<(&mut Transform, &ChildOf), With<TaxiwayView>>,
  mut surface_vis: Query<
    &mut Visibility,
    Or<(With<TaxiwayView>, With<TaxiwayLabel>)>,
  >,
) {
  if !radar_mode.is_changed() {
    return;
  }
  let surface_visibility = match *radar_mode {
    RadarMode::Ground => Visibility::Visible,
    RadarMode::Approach => Visibility::Hidden,
  };
  for mut vis in surface_vis.iter_mut() {
    *vis = surface_visibility;
  }
  for (mut transform, child_of) in view.iter_mut() {
    let (_, taxiway, mut taxiway_transform) =
      taxiways.get_mut(child_of.parent()).unwrap();

    let dx = (taxiway.b.x - taxiway.a.x) as f32;
    let dy = (taxiway.b.y - taxiway.a.y) as f32;
    let length_inches = (dx * dx + dy * dy).sqrt();
    if length_inches < 1.0 {
      continue;
    }
    let length_scaled = (length_inches + EXTEND_INCHES * 2.0) * SCALE;

    let rot = dx.atan2(dy);
    taxiway_transform.rotation =
      Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, -rot);
    taxiway_transform.translation.x =
      (taxiway.a.x + taxiway.b.x) as f32 * 0.5 * SCALE;
    taxiway_transform.translation.y =
      (taxiway.a.y + taxiway.b.y) as f32 * 0.5 * SCALE;

    transform.scale.x = TAXIWAY_WIDTH;
    transform.scale.y = length_scaled;
    transform.translation.y = 0.0;
  }
}

fn update_gate_view(
  radar_mode: Res<RadarMode>,
  mut gates: Query<(&Gate, &mut Transform, &mut Visibility)>,
) {
  if !radar_mode.is_changed() {
    return;
  }
  let visibility = match *radar_mode {
    RadarMode::Ground => Visibility::Visible,
    RadarMode::Approach => Visibility::Hidden,
  };
  for (gate, mut transform, mut vis) in gates.iter_mut() {
    *vis = visibility;
    let rot = gate.heading.to_radians();
    transform.rotation = Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, -rot);
    transform.translation.x = gate.pos.x as f32 * SCALE;
    transform.translation.y = gate.pos.y as f32 * SCALE;
  }
}

#[allow(clippy::type_complexity)]
fn update_active_runway_ils(
  mut ils_lines: Query<
    (&ChildOf, &mut Visibility),
    Or<(With<IlsCircle>, With<IlsLine>)>,
  >,
  runways: Query<
    (Entity, &RunwayStatus),
    (With<Runway>, Changed<RunwayStatus>),
  >,
) {
  for (entity, status) in runways.iter() {
    for (_, mut visibility) in
      ils_lines.iter_mut().filter(|(co, _)| co.0 == entity)
    {
      *visibility = match status.arriving {
        true => Visibility::Inherited,
        false => Visibility::Hidden,
      }
    }
  }
}

fn update_runway_lock(
  airport: Res<SelectedAirport>,
  mut locks: Query<&mut RunwayLock>,
  aircraft: Query<(&AircraftMode, &SpatialCache, &PhysicsBody), With<Aircraft>>,
  runways: Query<(Entity, &ChildOf, &Runway)>,
) {
  let Some(airport) = airport.0 else {
    return;
  };

  for (entity, _, runway) in
    runways.iter().filter(|(_, co, ..)| co.0 == airport)
  {
    let mut occupied = false;
    let mut approach_close = false;

    for (mode, _, body) in aircraft
      .iter()
      .filter(|(_, sc, ..)| sc.closest_airport.is_some_and(|a| a == airport))
    {
      match mode {
        AircraftMode::Takeoff { runway: r }
          if *r == entity && body.pos.z < 12 * 500 =>
        {
          occupied = true;
        }
        AircraftMode::Touchdown { runway: r } if *r == entity => {
          occupied = true;
        }
        AircraftMode::Landing { runway: r, .. } if *r == entity => {
          let pos = Vec2::new(body.pos.x as f32, body.pos.y as f32);
          let distance = pos.distance(runway.start.as_vec2());
          if distance < RUNWAY_LOCK_APPROACH_RANGE_IN {
            approach_close = true;
          }
        }
        _ => {}
      }
    }

    let mut lock = locks.get_mut(entity).unwrap();
    let new_lock = RunwayLock {
      occupied,
      approach_close,
    };
    if *lock != new_lock {
      *lock = new_lock;
    }
  }
}

fn update_waypoint_visibility(
  debug_settings: Res<DebugSettings>,
  mut dots: Query<&mut Visibility, With<IntersectionDebugDot>>,
) {
  if !debug_settings.is_changed() {
    return;
  }
  let visibility = if debug_settings.view_waypoints {
    Visibility::Visible
  } else {
    Visibility::Hidden
  };
  for mut vis in dots.iter_mut() {
    *vis = visibility;
  }
}

fn update_gate_label_transform(
  mut labels: Query<&mut Transform, With<GateLabel>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  for mut transform in labels.iter_mut() {
    transform.scale.x = camera_scale;
    transform.scale.y = camera_scale;
  }
}

#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
fn update_aircraft_selection(
  selected: Res<SelectedAircraft>,
  mut prev: Local<Option<Entity>>,
  aircraft: Query<(&Children, &FlightPlan, &AircraftMode), With<Aircraft>>,
  mut visuals: Query<
    (&mut MeshMaterial2d<ColorMaterial>, &mut Transform),
    (
      Or<(With<AircraftBlip>, With<AircraftLine>)>,
      Without<AircraftLabel>,
    ),
  >,
  mut labels: Query<&mut Transform, With<AircraftLabel>>,
  mut lines: Query<
    &mut Visibility,
    (With<AircraftLine>, Without<AircraftLabel>),
  >,
  material: Res<CommonMaterial>,
  radar_mode: Res<RadarMode>,
  view_airport: Res<SelectedAirport>,
) {
  if selected.is_changed() {
    if let Some(entity) = std::mem::replace(&mut *prev, selected.0)
      && let Ok((children, plan, mode)) = aircraft.get(entity)
    {
      let is_unrelated =
        !mode.is_on_ground() && !plan.is_related(view_airport.0);
      let is_dormant = matches!(
        mode,
        AircraftMode::Parked {
          state: ParkedState::Dormant,
          ..
        }
      );
      let normal_mat = if is_unrelated || is_dormant {
        material.gray.clone()
      } else {
        match *radar_mode {
          RadarMode::Approach => material.green.clone(),
          RadarMode::Ground => material.white.clone(),
        }
      };
      let line_visibility = if is_unrelated || is_dormant {
        Visibility::Hidden
      } else {
        Visibility::Inherited
      };
      for child in children.iter() {
        if let Ok((mut mat, mut tf)) = visuals.get_mut(child) {
          *mat = MeshMaterial2d(normal_mat.clone());
          tf.translation.z = LAYER_AIRCRAFT;
        }
        if let Ok(mut tf) = labels.get_mut(child) {
          tf.translation.z = LAYER_AIRCRAFT_LABELS;
        }
        if let Ok(mut vis) = lines.get_mut(child) {
          *vis = line_visibility;
        }
      }
    }
    if let Some(entity) = selected.0
      && let Ok((children, ..)) = aircraft.get(entity)
    {
      for child in children.iter() {
        if let Ok((mut mat, mut tf)) = visuals.get_mut(child) {
          *mat = MeshMaterial2d(material.yellow.clone());
          tf.translation.z = LAYER_AIRCRAFT_SELECTED;
        }
        if let Ok(mut tf) = labels.get_mut(child) {
          tf.translation.z = LAYER_AIRCRAFT_LABELS_SELECTED;
        }
        if let Ok(mut vis) = lines.get_mut(child) {
          *vis = Visibility::Inherited;
        }
      }
    }
  }
}

fn update_aircraft_label_colors(
  view_airport: Res<SelectedAirport>,
  selected: Res<SelectedAircraft>,
  aircraft: Query<
    (Entity, &FlightPlan, &AircraftMode, &Children),
    With<Aircraft>,
  >,
  new_aircraft: Query<Entity, Added<Aircraft>>,
  mut labels: Query<&mut TextColor, With<AircraftLabel>>,
  mut updated: MessageReader<AircraftFetched>,
  materials: Res<CommonMaterial>,
) {
  if !selected.is_changed()
    && !view_airport.is_changed()
    && updated.read().next().is_none()
    && new_aircraft.is_empty()
  {
    return;
  }

  let player_airport = view_airport.0;
  for (entity, plan, mode, children) in aircraft.iter() {
    let is_selected = selected.0 == Some(entity);
    let color = if !is_selected
      && !mode.is_on_ground()
      && !plan.is_related(player_airport)
    {
      materials.color_gray
    } else {
      aircraft_callsign_color(is_selected, plan, player_airport)
    };
    for child in children.iter() {
      if let Ok(mut text_color) = labels.get_mut(child) {
        *text_color = TextColor(color);
      }
    }
  }
}

fn update_aircraft_label_transform(
  mut labels: Query<&mut Transform, With<AircraftLabel>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  const OFFSET_X: f32 = 15.0;
  const OFFSET_Y: f32 = 0.0;

  for mut transform in labels.iter_mut() {
    transform.scale.x = camera_scale;
    transform.scale.y = camera_scale;
    transform.translation.x = OFFSET_X * camera_scale;
    transform.translation.y = OFFSET_Y * camera_scale;
  }
}

fn update_airspace_label_transform(
  mut labels: Query<&mut Transform, With<AirspaceLabel>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  let offset_y = AIRSPACE_RADIUS as f32 * SCALE + 16.0;

  for mut transform in labels.iter_mut() {
    transform.scale.x = camera_scale;
    transform.scale.y = camera_scale;
    transform.translation.y = offset_y;
  }
}

fn update_runway_label_transform(
  mut labels: Query<&mut Transform, With<RunwayLabel>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  for mut transform in labels.iter_mut() {
    transform.scale.x = camera_scale;
    transform.scale.y = camera_scale;
  }
}

#[allow(clippy::type_complexity)]
fn update_taxiway_label_transform(
  mut labels: Query<(&mut Transform, &ChildOf), With<TaxiwayLabel>>,
  taxiways: Query<
    (&Taxiway, &Transform),
    (Without<TaxiwayView>, Without<TaxiwayLabel>),
  >,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  for (mut transform, child_of) in labels.iter_mut() {
    let Ok((taxiway, parent_tf)) = taxiways.get(child_of.parent()) else {
      continue;
    };
    let world_center = Vec3::new(
      (taxiway.a.x + taxiway.b.x) as f32 * 0.5 * SCALE,
      (taxiway.a.y + taxiway.b.y) as f32 * 0.5 * SCALE,
      parent_tf.translation.z,
    );
    // Inverse of Transform::transform_point: world = t + r * (s * local)
    let local = (parent_tf.rotation.inverse()
      * (world_center - parent_tf.translation))
      / parent_tf.scale;
    transform.translation.x = local.x;
    transform.translation.y = local.y;
    transform.rotation = parent_tf.rotation.inverse();
    transform.scale.x = camera_scale;
    transform.scale.y = camera_scale;
  }
}

fn update_aircraft_blip_scale(
  mut blips: Query<&mut Transform, With<AircraftBlip>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  for mut transform in blips.iter_mut() {
    transform.scale.x = BLIP_SIZE * camera_scale;
    transform.scale.y = BLIP_SIZE * camera_scale;
  }
}

fn update_aircraft_line_scale(
  mut lines: Query<&mut Transform, With<AircraftLine>>,
  camera: Single<&Projection, With<PanCam>>,
) {
  let camera_scale = if let Projection::Orthographic(proj) = &*camera {
    proj.scale
  } else {
    1.0
  };

  for mut transform in lines.iter_mut() {
    transform.scale.x = LINE_SIZE * camera_scale;
  }
}

#[allow(clippy::type_complexity)]
fn update_aircraft_label_text(
  aircraft: Query<
    (
      Entity,
      &PhysicsBody,
      &FlightIdentifier,
      &AircraftMode,
      &FlightPlan,
    ),
    With<Aircraft>,
  >,
  mut labels: Query<(&mut Text2d, &ChildOf), With<AircraftLabel>>,
  mut updated: MessageReader<AircraftFetched>,
  selected: Res<SelectedAircraft>,
  view_airport: Res<SelectedAirport>,
) {
  let data_updated = updated.read().next().is_some();
  if !data_updated && !selected.is_changed() && !view_airport.is_changed() {
    return;
  }

  for (mut text, child_of) in labels.iter_mut() {
    let Ok((entity, body, ident, mode, plan)) = aircraft.get(child_of.parent())
    else {
      continue;
    };

    if !mode.is_on_ground()
      && selected.0 != Some(entity)
      && !plan.is_related(view_airport.0)
    {
      let flight_level = (body.pos.z as f32 / 12.0 / 1000.0).round() as i32;
      text.0 = format!("{flight_level:02}");
      continue;
    }

    if mode.is_on_ground() {
      if let AircraftMode::Parked { state, .. } = mode {
        match state {
          ParkedState::Dormant => {
            text.0 = String::new();
            continue;
          }
          ParkedState::Boarding => {
            text.0 = String::new();
            continue;
          }
          _ => {}
        }
      }

      text.0 = format!("{}", ident);
    } else {
      let altitude_hundreds = body.pos.z / 12 / 100;
      let speed_kts =
        (body.speed / (KNOT_TO_FEET_PER_SECOND * 12.0)).round() as i32;
      let mode_text = match mode {
        AircraftMode::Flying { state } => match state {
          FlyingState::Normal => "",
          FlyingState::DirectTo(_) => "",
          FlyingState::HoldingPattern { .. } => "HLD",
        },
        AircraftMode::Landing {
          on_localizer,
          on_glideslope,
          ..
        } => {
          if *on_glideslope {
            "G/S"
          } else if *on_localizer {
            "LOC"
          } else {
            "ILS"
          }
        }
        _ => "",
      };

      text.0 =
        format!("{ident}\n{altitude_hundreds:03} {mode_text}\n{speed_kts:03}",);
    }
  }
}

#[allow(clippy::type_complexity)]
fn update_aircraft_pathfinding_lines(
  mut commands: Commands,
  meshes: Res<CommonMesh>,
  materials: Res<CommonMaterial>,
  selected: Res<SelectedAircraft>,
  mode: Res<RadarMode>,
  aircraft: Query<&AircraftMode>,
  vis: Query<Entity, Or<(With<PathfindLine>, With<PathfindDot>)>>,
) {
  for entity in vis.iter() {
    commands.get_entity(entity).unwrap().despawn();
  }

  if *mode == RadarMode::Ground
    && let Some(selected) = selected.0
    && let Ok(mode) = aircraft.get(selected)
    && let AircraftMode::Taxi {
      current, waypoints, ..
    } = mode
  {
    for point in waypoints.iter() {
      let pos = point.pos.as_vec2() * SCALE;
      let material = match point.behavior {
        NodeBehavior::GoTo => materials.yellow.clone(),
        NodeBehavior::HoldShort => materials.red.clone(),
        NodeBehavior::Takeoff => materials.green.clone(),
        NodeBehavior::LineUp => materials.yellow.clone(),
      };
      commands.spawn((
        Transform::default().with_translation(Vec3::new(
          pos.x,
          pos.y,
          LAYER_PATHFINDING,
        )),
        Mesh2d(meshes.pathfinder_debug_circle.clone()),
        MeshMaterial2d(material),
        PathfindDot,
      ));
    }

    for (a, b) in iter::once(current.pos.as_vec2())
      .chain(waypoints.iter().rev().map(|wp| wp.pos.as_vec2()))
      .map(|pt| pt * SCALE)
      .tuple_windows()
    {
      let midpoint = a.midpoint(b);
      let distance = a.distance(b);
      let angle = angle_between_points(a, b).to_radians();

      commands.spawn((
        Transform::default()
          .with_translation(Vec3::new(
            midpoint.x,
            midpoint.y,
            LAYER_PATHFINDING,
          ))
          .with_scale(Vec3::new(0.1, distance, 1.0))
          .with_rotation(Quat::from_euler(EulerRot::XYZ, 0.0, 0.0, -angle)),
        Mesh2d(meshes.rect.clone()),
        MeshMaterial2d(materials.yellow.clone()),
        PathfindLine,
      ));
    }
  }
}
