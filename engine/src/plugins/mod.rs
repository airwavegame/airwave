use crate::NAUTICALMILES_TO_INCHES;

pub mod behavior;
pub mod flight;
pub mod pathfinder;
pub mod physics;
pub mod state;
pub mod world;

pub const ILS_RANGE: u32 = NAUTICALMILES_TO_INCHES * 20;
pub const AIRSPACE_RADIUS: u32 = NAUTICALMILES_TO_INCHES * 30;
