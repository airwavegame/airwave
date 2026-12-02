use std::{
  collections::HashMap,
  net::{IpAddr, Ipv4Addr, SocketAddr},
  path::Path,
};

use crate::plugins::world::{AirportStatus, StringFrequencies};
use bevy::ecs::resource::Resource;
use serde::{Deserialize, Serialize};

#[derive(Resource, Clone, Serialize, Deserialize)]
pub struct BackendConfig {
  #[serde(default)]
  pub seed: WorldSeed,
  #[serde(default)]
  pub paused: bool,
  #[serde(default)]
  pub disable_quickstart: bool,
  #[serde(default)]
  pub world: WorldConfig,
  /// The socket address to bind the TCP server to.
  #[serde(default = "default_address")]
  pub address: SocketAddr,
}

impl Default for BackendConfig {
  fn default() -> Self {
    Self {
      seed: WorldSeed::default(),
      paused: false,
      disable_quickstart: false,
      world: WorldConfig::default(),
      address: default_address(),
    }
  }
}

fn default_address() -> SocketAddr {
  SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 7478)
}

impl BackendConfig {
  pub fn from_path<T>(path: T) -> Result<Self, String>
  where
    T: AsRef<Path>,
  {
    let path = path.as_ref();
    let config = std::fs::read_to_string(path);
    match config {
      Ok(config) => match toml::from_str(&config) {
        Ok(config) => Ok(config),
        Err(err) => Err(format!("Failed to parse config file: {err}")),
      },
      Err(err) => Err(format!("Failed to read config file: {err}")),
    }
  }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WorldSeed(pub u64);

impl Default for WorldSeed {
  fn default() -> Self {
    let now = std::time::SystemTime::now();
    let since_epoch = now.duration_since(std::time::UNIX_EPOCH).unwrap();
    Self(since_epoch.as_secs())
  }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct AirportStatusConfig {
  #[serde(default)]
  pub divert_arrivals: bool,
  #[serde(default)]
  pub delay_departures: bool,
  #[serde(default)]
  pub automate_air: bool,
  #[serde(default)]
  pub automate_ground: bool,
}

impl From<AirportStatusConfig> for AirportStatus {
  fn from(value: AirportStatusConfig) -> Self {
    Self {
      divert_arrivals: value.divert_arrivals,
      delay_departures: value.delay_departures,
      automate_air: value.automate_air,
      automate_ground: value.automate_ground,
    }
  }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct WorldConfig {
  #[serde(default)]
  pub statuses: HashMap<String, AirportStatusConfig>,
  #[serde(default)]
  pub frequencies: HashMap<String, StringFrequencies>,
}
