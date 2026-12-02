pub mod init;
pub mod sync;

use bevy::{color::palettes::css, prelude::*};
use engine::{
  NAUTICALMILES_TO_INCHES,
  plugins::{AIRSPACE_RADIUS, flight::FlightPlan},
};

use crate::{
  COLOR_ARRIVAL_CALLSIGN, COLOR_DEPARTURE_CALLSIGN, COLOR_SELECTED_CALLSIGN,
  visuals::{init::InitVisualsPlugin, sync::SyncVisualsPlugin},
};

pub const SCALE: f32 = 0.003 / 12.0;

pub const LABEL_BACKGROUND_OPACITY: f32 = 0.8;
pub const LABEL_FONT_SIZE: f32 = 16.0;
pub const UI_FONT_SIZE: f32 = 16.0;

pub const RUNWAY_LOCK_APPROACH_RANGE_IN: f32 =
  NAUTICALMILES_TO_INCHES as f32 * 2.0;

const RUNWAY_WIDTH: f32 = 250.0 * 12.0 * SCALE * 6.0;
const RUNWAY_WIDTH_GROUND: f32 = 250.0 * 12.0 * SCALE;
const TAXIWAY_WIDTH: f32 = 200.0 * 12.0 * SCALE;
const GATE_SIZE: f32 = 175.0 * 12.0 * SCALE;
const ILS_WIDTH: f32 = 0.5;
const ILS_CIRCLE_RADIUS: f32 = 1500.0 * 12.0 * SCALE;
const ILS_INTERCEPT_ALTITUDE_FT: f32 = 4000.0;
const BLIP_SIZE: f32 = 12.0;
const LINE_SIZE: f32 = 1.0;

const Z_SCALE: f32 = 1.0;

/// Selected aircraft data label.
const LAYER_AIRCRAFT_LABELS_SELECTED: f32 = 9.0;
/// Aircraft data labels (callsign, altitude, speed).
const LAYER_AIRCRAFT_LABELS: f32 = 8.0;
/// Map labels (runways, airspaces, taxiways).
const LAYER_MAP_LABELS: f32 = 7.0;
/// Selected aircraft blip and heading line.
const LAYER_AIRCRAFT_SELECTED: f32 = 6.0;
/// Normal aircraft blips and heading lines.
const LAYER_AIRCRAFT: f32 = 5.0;
/// Pathfinding gizmos.
const LAYER_PATHFINDING: f32 = 4.0;
/// Gate labels.
const LAYER_GATE_LABELS: f32 = 3.0;
/// Runways, airspaces, and gates.
const LAYER_MAP: f32 = 2.0;
/// Taxiway bodies.
const LAYER_TAXIWAY: f32 = 1.0;
/// ILS lines.
const LAYER_ILS: f32 = 0.0;

#[derive(Debug, Clone, Default)]
pub struct VisualsPlugin;

impl Plugin for VisualsPlugin {
  fn build(&self, app: &mut App) {
    app
      .add_plugins((InitVisualsPlugin, SyncVisualsPlugin, MeshPickingPlugin))
      .init_resource::<CommonMesh>()
      .init_resource::<CommonMaterial>()
      .init_resource::<RadarMode>()
      .init_resource::<EguiFocus>()
      .init_resource::<SelectedAircraft>();
  }
}

pub fn world_to_screen(
  camera: &Camera,
  camera_transform: &GlobalTransform,
  physics_pos: IVec2,
) -> Option<Vec2> {
  let render_pos = Vec3::new(
    physics_pos.x as f32 * SCALE,
    physics_pos.y as f32 * SCALE,
    0.0,
  );
  camera.world_to_viewport(camera_transform, render_pos).ok()
}

#[derive(Resource, Default)]
pub struct EguiFocus {
  pub mouse: bool,
  pub keys: bool,
}

#[derive(Clone, Copy, Resource, Default, PartialEq)]
pub enum RadarMode {
  #[default]
  Approach,
  Ground,
}

impl RadarMode {
  pub fn air(&self) -> bool {
    *self == Self::Approach
  }

  pub fn ground(&self) -> bool {
    *self == Self::Ground
  }
}

#[derive(Resource)]
pub struct CommonMesh {
  pub rect: Handle<Mesh>,
  pub airspace: Handle<Mesh>,
  pub ils_circle: Handle<Mesh>,
  pub pathfinder_debug_circle: Handle<Mesh>,
}

impl FromWorld for CommonMesh {
  fn from_world(world: &mut World) -> Self {
    Self {
      rect: world.add_asset(Rectangle::new(1.0, 1.0)),
      airspace: world.add_asset(
        Circle::new(AIRSPACE_RADIUS as f32 * SCALE)
          .to_ring(1.0)
          .mesh()
          .with_inner(|m| m.resolution(64)),
      ),
      ils_circle: world.add_asset(Circle::new(ILS_CIRCLE_RADIUS).to_ring(1.0)),
      pathfinder_debug_circle: world.add_asset(Circle::new(0.15)),
    }
  }
}

#[derive(Resource)]
pub struct CommonMaterial {
  // Mesh material handles.
  pub blue: Handle<ColorMaterial>,
  pub dark_gray: Handle<ColorMaterial>,
  pub gray: Handle<ColorMaterial>,
  pub green: Handle<ColorMaterial>,
  pub red: Handle<ColorMaterial>,
  pub white: Handle<ColorMaterial>,
  pub yellow: Handle<ColorMaterial>,
  // Matching Color values.
  pub color_blue: Color,
  pub color_dark_gray: Color,
  pub color_gray: Color,
  pub color_green: Color,
  pub color_red: Color,
  pub color_orange: Color,
  pub color_white: Color,
  pub color_yellow: Color,
}

impl FromWorld for CommonMaterial {
  fn from_world(world: &mut World) -> Self {
    let color_blue = Color::from(css::BLUE);
    let color_dark_gray = Color::from(Srgba::rgb(0.25, 0.25, 0.25));
    let color_gray = Color::from(css::GRAY);
    let color_green = Color::from(css::GREEN);
    let color_red = Color::from(css::RED);
    let color_orange = Color::from(css::ORANGE);
    let color_white = Color::from(css::WHITE);
    let color_yellow = Color::from(css::YELLOW);
    Self {
      blue: world.add_asset(color_blue),
      dark_gray: world.add_asset(color_dark_gray),
      gray: world.add_asset(color_gray),
      green: world.add_asset(color_green),
      red: world.add_asset(color_red),
      white: world.add_asset(color_white),
      yellow: world.add_asset(color_yellow),
      color_blue,
      color_dark_gray,
      color_gray,
      color_green,
      color_red,
      color_orange,
      color_white,
      color_yellow,
    }
  }
}

/// Returns the callsign color for a radar blip tag or stripboard row.
pub fn aircraft_callsign_color(
  is_selected: bool,
  plan: &FlightPlan,
  player_airport: Option<Entity>,
) -> Color {
  if is_selected {
    return COLOR_SELECTED_CALLSIGN;
  }
  let Some(airport) = player_airport else {
    return Color::from(css::WHITE);
  };
  let FlightPlan::Active {
    departure,
    destination,
    ..
  } = plan
  else {
    return Color::from(css::WHITE);
  };
  if *destination == airport {
    COLOR_ARRIVAL_CALLSIGN
  } else if *departure == airport {
    COLOR_DEPARTURE_CALLSIGN
  } else {
    Color::from(css::WHITE)
  }
}

#[derive(Component)]
pub struct AircraftBlip;

#[derive(Component)]
pub struct AircraftLine;

#[derive(Component)]
pub struct AircraftLabel;

#[derive(Component)]
pub struct AirspaceLabel;

#[derive(Component)]
pub struct RunwayLabel;

#[derive(Component)]
pub struct RunwayView;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunwayLock {
  pub occupied: bool,
  pub approach_close: bool,
}

impl RunwayLock {
  pub fn any(&self) -> bool {
    self.occupied || self.approach_close
  }
}

#[derive(Component)]
pub struct TaxiwayLabel;

#[derive(Component)]
pub struct TaxiwayView;

#[derive(Component)]
pub struct IlsLine;

#[derive(Component)]
pub struct IlsCircle;

#[derive(Component)]
pub struct GateView;

#[derive(Component)]
pub struct GateLabel;

#[derive(Component)]
pub struct PathfindLine;

#[derive(Component)]
pub struct PathfindDot;

/// Marks a pathfinder intersection point debug dot.
#[derive(Component)]
pub struct IntersectionDebugDot;

#[derive(Resource, Default)]
pub struct SelectedAircraft(pub Option<Entity>);
