pub mod llm;
pub mod network;
pub mod numeric;
pub mod parser;
pub mod settings;
pub mod tcp;
pub mod visuals;
pub mod voice;
pub mod vosk;
pub mod wordify;

use std::time::SystemTime;

use bevy::{
  color::Color,
  ecs::{message::Message, resource::Resource},
  prelude::{Deref, DerefMut, Entity},
  state::state::States,
};
use chrono::{DateTime, Local};

use engine::plugins::world::Frequency;
use shared::protocol::{ChatMessage, ChatMessageKind};

pub const COLOR_ARRIVAL_CALLSIGN: Color = Color::srgb_u8(0x44, 0xff, 0x44);
pub const COLOR_DEPARTURE_CALLSIGN: Color = Color::srgb_u8(0x30, 0x87, 0xf2);
pub const COLOR_SELECTED_CALLSIGN: Color = Color::srgb_u8(0xff, 0xe0, 0x45);

pub fn format_zettel_timestamp(time: SystemTime) -> String {
  let datetime: DateTime<Local> = time.into();
  let millis = datetime.timestamp_subsec_millis();
  format!("{}{:02}", datetime.format("%Y%m%d%H%M%S"), millis)
}

#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum ClientState {
  /// Waiting for user to enter the server address and for the server to Pong back.
  #[default]
  Connecting,
  /// Waiting for the map (airports, runways, taxiways) to arrive from the server.
  LoadingMap,
  /// Map received; waiting for the first aircraft snapshot from the server.
  LoadingAircraft,
  /// All initial data loaded and radar is live.
  Running,
}

#[derive(Debug, Clone, PartialEq, Message)]
pub struct ParseCommand(pub String);

/// State of the connection lifecycle.
#[derive(Resource, Default, PartialEq)]
pub enum ConnectPhase {
  #[default]
  Idle,
  Connecting,
  Reconnecting,
}

/// Which airport the player has selected (for player control).
#[derive(Debug, Clone, PartialEq, Eq, Default, Resource)]
pub struct SelectedAirport(pub Option<Entity>);

#[derive(Resource, Default)]
pub struct DebugSettings {
  pub view_waypoints: bool,
}

#[derive(Resource, Default)]
pub struct ChatMessages(pub Vec<ChatMessage>);

impl ChatMessages {
  pub const MAX_MESSAGES: usize = 100;

  pub fn push(&mut self, message: ChatMessage) {
    while self.0.len() >= Self::MAX_MESSAGES {
      self.0.remove(0);
    }
    self.0.push(message);
  }
}

#[derive(Message)]
pub struct ChatMessageEvent(pub ChatMessage);

#[derive(Resource, Deref, DerefMut)]
pub struct GlobalFrequency(pub Frequency);
