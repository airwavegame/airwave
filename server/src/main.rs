use core::str::FromStr;
use std::{fs, path::PathBuf, time::Duration};

use bevy::{
  app::ScheduleRunnerPlugin, log::LogPlugin, prelude::*,
  state::app::StatesPlugin,
};

use engine::config::BackendConfig;
use engine::game::GamePlugin;
use server::{CLI, Cli, network::ServerNetworkPlugin};

fn main() {
  let Cli {
    address,
    ref audio_path,
    ref config_path,
  } = *CLI;

  let mut app = App::new();
  app.add_plugins((LogPlugin::default(),));

  info!(
    "AIRWAVE version {} (website: https://arwv.cc)",
    option_env!("AIRWAVE_VERSION").unwrap_or("dev")
  );

  if let Err(e) = dotenv::dotenv() {
    warn!(".env file was not provided: {}", e);
  }

  if let Some(audio_path) = audio_path
    && !audio_path.exists()
  {
    match std::fs::create_dir_all(audio_path) {
      Ok(()) => {}
      Err(e) => {
        error!("Unable to create directory: {e}");
        return;
      }
    }
  }

  let default_path = PathBuf::from_str("config.toml").unwrap();
  let path = config_path.clone().unwrap_or(default_path);

  let config: BackendConfig = if fs::exists(&path).ok() == Some(true) {
    info!("Reading config at {}.", path.to_string_lossy());
    BackendConfig::from_path(path).unwrap()
  } else {
    info!("Using default config.");
    BackendConfig::default()
  };

  let bind_address = address.unwrap_or(config.address);

  app.insert_resource(config);
  app.add_plugins((
    MinimalPlugins
      .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(66))),
    AssetPlugin::default(),
    StatesPlugin,
    GamePlugin,
    ServerNetworkPlugin {
      address: bind_address,
    },
  ));

  app.run();
}
