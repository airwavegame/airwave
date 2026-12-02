use bevy::{
  prelude::*,
  settings::{ReflectSettingsGroup, SettingsGroup},
};

#[derive(Reflect, Resource, SettingsGroup)]
#[reflect(Default, Resource, SettingsGroup)]
pub struct VoiceSettings {
  pub listen: Vec<KeyCode>,
  pub cancel: Vec<KeyCode>,
}

impl Default for VoiceSettings {
  fn default() -> Self {
    Self {
      listen: vec![KeyCode::Space, KeyCode::Insert],
      cancel: vec![KeyCode::Escape, KeyCode::Delete],
    }
  }
}
