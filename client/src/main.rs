use core::net::SocketAddr;
use core::str::FromStr;
use std::collections::VecDeque;

use bevy::input::keyboard::Key;
use bevy::settings::SettingsPlugin;
use bevy::window::WindowMode;
use bevy::{input::mouse::MouseMotion, prelude::*, window::PrimaryWindow};
use bevy_egui::egui::{TextBuffer, Widget};
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use bevy_pancam::{DirectionKeys, PanCam, PanCamPlugin};
use client::visuals::{CommonMaterial, RunwayLock, UI_FONT_SIZE};
use client::voice::VoiceIntegrationActive;
use client::wordify::wordify_flight_number;
use client::{
  COLOR_ARRIVAL_CALLSIGN, COLOR_SELECTED_CALLSIGN, ChatMessageEvent,
  GlobalFrequency,
};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, TextEdit, TextStyle};
use egui_commonmark::{CommonMarkCache, commonmark_str};

use engine::geometry::angle_between_points;
use engine::plugins::state::FlyingState;
use engine::plugins::world::{Frequencies, Runway, RunwayStatus};
use shared::protocol::{
  ChatMessage, ChatMessageKind, ProtocolRequest, ServerEntity,
  SystemMessageKind,
};

use clap::Parser;
use client::{
  ChatMessages, ClientState, ConnectPhase, DebugSettings, ParseCommand,
  SelectedAirport,
  llm::LlmPlugin,
  network::{
    LastPacketSize, NetworkPlugin, RadarTimers, TcpClientChannel,
    TcpConnectSender,
  },
  parser::parse_commands,
  visuals::{
    EguiFocus, RadarMode, SCALE, SelectedAircraft, VisualsPlugin,
    aircraft_callsign_color, world_to_screen,
  },
  voice::{PipelineState, VoicePlugin},
};
use engine::{
  NAUTICALMILES_TO_INCHES,
  plugins::{
    flight::{Aircraft, FlightIdentifier, FlightPlan},
    physics::{PhysicsBody, SimSpeed},
    state::{AircraftMode, Task},
    world::{Airport, AirportStatus, Frequency},
  },
};
use strum::{EnumIter, IntoEnumIterator};
use tts::Tts;

const GROUND_ZOOM_LEVEL: f32 = 0.1;
const DEFAULT_VIEW_AIRPORT_ID: &str = "KSFO";
const SIM_SPEEDS: &[f32] = &[0.0, 0.5, 1.0, 10.0, 50.0, 100.0, 200.0, 500.0];

#[derive(Parser)]
struct Cli {
  /// Automatically connect to a given server address.
  #[arg(short, long, default_value = None)]
  connect: Option<SocketAddr>,
}

fn main() {
  if dotenv::dotenv().is_ok() {
    warn!("no .env file found");
  }

  let args = Cli::parse();

  let server_connection = match args.connect {
    Some(addr) => ServerConnection {
      address: addr.to_string(),
      auto_connect: true,
    },
    None => ServerConnection::default(),
  };

  let mut app = App::new();
  app.add_plugins((
    DefaultPlugins,
    SettingsPlugin::new("com.airwavegame.airwave"),
    PanCamPlugin,
    VisualsPlugin,
    VoicePlugin,
    LlmPlugin,
    NetworkPlugin,
  ));

  app
    .add_plugins(EguiPlugin::default())
    .init_resource::<ChatMessages>()
    .init_resource::<ChatboxFilterMode>()
    .init_resource::<ChatboxString>()
    .init_resource::<DebugSettings>()
    .init_resource::<FPSTracker>()
    .init_resource::<MouseDragState>()
    .init_resource::<RblState>()
    .init_resource::<SelectedAirport>()
    .init_resource::<SimSpeed>()
    .init_resource::<TtsEnabled>()
    .init_state::<ClientState>()
    .insert_resource(GlobalFrequency(Frequency::DEFAULT))
    .insert_resource::<ServerConnection>(server_connection)
    .add_systems(Startup, setup_2d)
    .add_systems(
      OnEnter(ClientState::LoadingMap),
      |mut view_airport: ResMut<SelectedAirport>,
       mut selected: ResMut<SelectedAircraft>| {
        view_airport.0 = None;
        selected.0 = None;
      },
    )
    .add_systems(
      EguiPrimaryContextPass,
      (
        configure_egui_visuals,
        ui_connect.run_if(in_state(ClientState::Connecting)),
        (
          ui_chatbox,
          ui_controls_menu,
          ui_stripboard,
          ui_sweep_indicator,
          ui_rbl,
          ui_command_reference,
          ui_pause_overlay,
          ui_runway_alerts,
        )
          .run_if(in_state(ClientState::Running)),
        egui_disable_pancam,
      ),
    )
    .add_systems(
      Update,
      (
        toggle_fullscreen,
        count_fps,
        track_mouse_drag,
        update_rbl,
        init_view_airport,
        radar_mode_keypress,
        auto_switch_radar_mode_on_zoom,
        parse_command,
        handle_selected_airport_change,
        chat_message_event_handler,
        tts_generator,
      ),
    );
  match Tts::default() {
    Ok(tts) => {
      app.insert_resource(TtsInstance(tts));
    }
    Err(err) => error!("Error initializing TTS instance: {err}"),
  };

  app.run();
}

#[derive(Resource, Default)]
pub struct MouseDragState {
  pub total_delta: f32,
}

#[derive(Resource, Default)]
pub struct RblState {
  active: bool,
  start: Vec2,
  end: Vec2,
}

#[derive(Debug, Clone, Copy, Resource, PartialEq, Eq, Default, EnumIter)]
pub enum ChatboxFilterMode {
  #[default]
  OnFrequency,
  All,
}

impl std::fmt::Display for ChatboxFilterMode {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      ChatboxFilterMode::OnFrequency => write!(f, "Yours"),
      ChatboxFilterMode::All => write!(f, "All"),
    }
  }
}

#[derive(Resource, Default)]
pub struct ChatboxString(pub String);

#[derive(Resource)]
pub struct ServerConnection {
  address: String,
  // Whether to automatically connect (true) or wait for user to press "connect" (false).
  auto_connect: bool,
}

impl Default for ServerConnection {
  fn default() -> Self {
    Self {
      address: "127.0.0.1:7478".to_string(),
      auto_connect: false,
    }
  }
}

#[derive(Resource, Default)]
pub struct FPSTracker {
  frame_count: u32,
  real_elapsed: f32,
  frames_per_second: f32,
}

#[derive(Resource)]
pub struct TtsInstance(Tts);

fn init_view_airport(
  mut view_airport: ResMut<SelectedAirport>,
  airports: Query<(Entity, &Name), Added<Airport>>,
) {
  if view_airport.0.is_some() {
    return;
  }
  // TODO: Don't hard-code this and instead pick this from the client config.
  if let Some((entity, _)) = airports
    .iter()
    .find(|(_, id)| id.as_str() == DEFAULT_VIEW_AIRPORT_ID)
  {
    view_airport.0 = Some(entity);
  }
}

fn setup_2d(mut commands: Commands) {
  commands.spawn((
    Camera2d,
    Camera {
      clear_color: ClearColorConfig::Custom(Color::BLACK),
      ..default()
    },
    PanCam {
      move_keys: DirectionKeys::NONE,
      grab_buttons: vec![MouseButton::Left, MouseButton::Middle],
      mouse_wheel_sensitivity: if cfg!(target_os = "macos") { -1. } else { 1. },
      ..Default::default()
    },
  ));

  // TODO: This isn't correct, for some reason. The distance to select is smaller when the camera is zoomed in and larger when it's zoomed out. We should instead, be agnostic to the zoom of the camera and do the distance check based on world-space (Bevy world, not our world based in inches).
  commands.add_observer(
    |evt: On<Pointer<Click>>,
     camera: Single<(&Camera, &GlobalTransform), With<PanCam>>,
     aircraft: Query<(Entity, &PhysicsBody), With<Aircraft>>,
     mut selected: ResMut<SelectedAircraft>,
     input_mode: Res<EguiFocus>,
     drag_state: Res<MouseDragState>| {
      if evt.button == PointerButton::Primary {
        if input_mode.mouse {
          return;
        }

        // Don't change selection if the user was dragging the camera.
        if drag_state.total_delta > 0.0 {
          return;
        }

        let screen_pos = evt.pointer_location.position;

        let mut closest: Option<(Entity, f32)> = None;
        for (entity, body) in aircraft.iter() {
          let Some(aircraft_screen) = world_to_screen(
            camera.0,
            camera.1,
            IVec2::new(body.pos.x, body.pos.y),
          ) else {
            continue;
          };
          let dist = screen_pos.distance_squared(aircraft_screen);
          if closest.is_none_or(|(_, d)| dist < d) {
            closest = Some((entity, dist));
          }
        }

        selected.0 = match closest {
          Some((entity, dist)) => {
            if dist < 60.0_f32.powf(2.0) {
              Some(entity)
            } else {
              None
            }
          }
          _ => None,
        };
      }
    },
  );
}

fn toggle_fullscreen(
  key_buttons: Res<ButtonInput<Key>>,
  windows: Query<&mut Window, With<PrimaryWindow>>,
) {
  if key_buttons.just_pressed(Key::F11) {
    for mut window in windows {
      if window.focused {
        match window.mode {
          WindowMode::Windowed => {
            window.mode =
              WindowMode::BorderlessFullscreen(MonitorSelection::Current)
          }
          WindowMode::BorderlessFullscreen(..) => {
            window.mode = WindowMode::Windowed
          }
          WindowMode::Fullscreen(..) => window.mode = WindowMode::Windowed,
        }
      }
    }
  }
}

fn track_mouse_drag(
  mouse_buttons: Res<ButtonInput<MouseButton>>,
  mut motion_events: MessageReader<MouseMotion>,
  mut drag_state: ResMut<MouseDragState>,
) {
  if mouse_buttons.just_pressed(MouseButton::Left) {
    drag_state.total_delta = 0.0;
  }
  if mouse_buttons.pressed(MouseButton::Left) {
    for evt in motion_events.read() {
      drag_state.total_delta += evt.delta.length();
    }
  } else {
    motion_events.clear();
  }
}

#[allow(clippy::too_many_arguments)]
fn radar_mode_keypress(
  mut radar_mode: ResMut<RadarMode>,
  view_airport: Res<SelectedAirport>,
  keys: Res<ButtonInput<KeyCode>>,
  channel: Res<TcpClientChannel>,
  input_mode: Res<EguiFocus>,
  sim_speed: Res<SimSpeed>,
  mut camera: Single<(&mut Transform, &mut Projection), With<PanCam>>,
  airports: Query<&Airport>,
) {
  if input_mode.keys {
    return;
  }

  let Some(selected) = view_airport.0.and_then(|e| airports.get(e).ok()) else {
    return;
  };

  if keys.just_pressed(KeyCode::PageUp) {
    *radar_mode = RadarMode::Approach;
    let origin = selected.origin.as_vec2() * SCALE;
    camera.0.translation = Vec3::new(origin.x, origin.y, 0.0);
    if let Projection::Orthographic(ref mut projection) = *camera.1 {
      projection.scale = 1.0;
    }
  } else if keys.just_pressed(KeyCode::PageDown) {
    *radar_mode = RadarMode::Ground;
    let visual_center = selected.visual_center.as_vec2() * SCALE;
    camera.0.translation = Vec3::new(visual_center.x, visual_center.y, 0.0);
    if let Projection::Orthographic(ref mut projection) = *camera.1 {
      projection.scale = selected.visual_zoom;
    }
  } else if keys.just_pressed(KeyCode::BracketLeft) {
    let idx = SIM_SPEEDS
      .iter()
      .position(|&s| (s - sim_speed.0).abs() < 0.01)
      .unwrap_or(2);
    if idx > 0 {
      channel.send(ProtocolRequest::ChsngeSimSpeed(SIM_SPEEDS[idx - 1]));
    }
  } else if keys.just_pressed(KeyCode::BracketRight) {
    let idx = SIM_SPEEDS
      .iter()
      .position(|&s| (s - sim_speed.0).abs() < 0.01)
      .unwrap_or(2);
    if idx + 1 < SIM_SPEEDS.len() {
      channel.send(ProtocolRequest::ChsngeSimSpeed(SIM_SPEEDS[idx + 1]));
    }
  } else if keys.just_pressed(KeyCode::Pause) {
    let target = if sim_speed.0 == 0.0 { 1.0 } else { 0.0 };
    channel.send(ProtocolRequest::ChsngeSimSpeed(target));
  };
}

fn auto_switch_radar_mode_on_zoom(
  mut radar_mode: ResMut<RadarMode>,
  camera: Single<&Projection, With<PanCam>>,
) {
  if let Projection::Orthographic(projection) = &*camera {
    if projection.scale <= GROUND_ZOOM_LEVEL
      && *radar_mode == RadarMode::Approach
    {
      *radar_mode = RadarMode::Ground;
    } else if projection.scale > GROUND_ZOOM_LEVEL
      && *radar_mode == RadarMode::Ground
    {
      *radar_mode = RadarMode::Approach;
    }
  }
}

fn configure_egui_visuals(
  mut contexts: EguiContexts,
  mut done: Local<bool>,
) -> Result {
  if *done {
    return Ok(());
  }
  let ctx = contexts.ctx_mut()?;
  let mut visuals = egui::Visuals::dark();
  visuals.override_text_color = Some(Color32::WHITE);
  ctx.set_visuals(visuals);

  let mut style = (*ctx.global_style()).clone();
  style.text_styles = [
    (TextStyle::Body, FontId::proportional(UI_FONT_SIZE)),
    (TextStyle::Button, FontId::proportional(UI_FONT_SIZE)),
    (TextStyle::Small, FontId::proportional(UI_FONT_SIZE * 0.8)),
    (TextStyle::Heading, FontId::proportional(UI_FONT_SIZE * 1.5)),
    (TextStyle::Monospace, FontId::monospace(UI_FONT_SIZE)),
  ]
  .into();
  ctx.set_global_style(style);
  *done = true;
  Ok(())
}

fn egui_disable_pancam(
  mut contexts: EguiContexts,
  mut pan_cam: Single<&mut PanCam>,
  mut input_mode: ResMut<EguiFocus>,
) -> Result {
  let ctx = contexts.ctx_mut()?;
  input_mode.mouse =
    ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input();
  input_mode.keys = ctx.egui_wants_keyboard_input();

  let block_pan = input_mode.mouse;
  if block_pan && pan_cam.enabled {
    pan_cam.enabled = false;
  } else if !block_pan && !pan_cam.enabled {
    pan_cam.enabled = true;
  }

  Ok(())
}

fn ui_connect(
  mut contexts: EguiContexts,
  mut server_connection: ResMut<ServerConnection>,
  connect_sender: Res<TcpConnectSender>,
  mut phase: ResMut<ConnectPhase>,
) -> Result {
  let ctx = contexts.ctx_mut()?;

  egui::Window::new("Connect to Server")
    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
    .max_width(350.0)
    .movable(false)
    .resizable(false)
    .collapsible(false)
    .show(ctx, |ui| {
      match *phase {
        ConnectPhase::Idle => {
          ui.label("Server address:");
          let response = ui.text_edit_singleline(&mut server_connection.address);
          let enter_pressed = response.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
          if ui.button("Connect").clicked() || enter_pressed || server_connection.auto_connect {
            connect_sender.connect(server_connection.address.clone());
            *phase = ConnectPhase::Connecting;
          }
        }
        ConnectPhase::Connecting => {
          ui.label(format!("Connecting to {}...", server_connection.address));
        }
        ConnectPhase::Reconnecting => {
          ui.label(format!(
            "Connection lost. Reconnecting to {}...",
            server_connection.address
          ));
        }
      };

      ui.separator();

      ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
          ui.spacing_mut().item_spacing.x = 0.0;
          ui.visuals_mut().override_text_color = Some(Color32::YELLOW);
          ui.label("Airwave is in alpha. If you run into issues or have any feedback, please join our ");
          ui.hyperlink_to("Discord", "https://arwv.cc/discord");
          ui.label(" server and let us know!");
        });
      });

      ui.separator();

      ui.scope(|ui| {
        ui.visuals_mut().override_text_color = Some(Color32::GRAY);
        ui.small("Licensed under the GNU AGPL v3.0 or later");
        ui.small("Copyright (C) 2026 the Airwave contributors (contact@airwavegame.com)");
      });
    });

  Ok(())
}

fn chat_message_event_handler(
  mut chat_message_events: MessageReader<ChatMessageEvent>,
  mut chat_messages: ResMut<ChatMessages>,
) {
  for evt in chat_message_events.read() {
    chat_messages.0.push(evt.0.clone());
  }
}

#[derive(Resource, Default)]
struct TtsEnabled(bool);

fn tts_generator(
  mut chat_message_events: MessageReader<ChatMessageEvent>,
  tts_instance: Option<ResMut<TtsInstance>>,
  pipeline_state: Res<PipelineState>,
  tts_enabled: Res<TtsEnabled>,
  frequency: Res<GlobalFrequency>,
  mut message_queue: Local<VecDeque<String>>,
) {
  if let Some(mut tts_instance) = tts_instance {
    if !tts_enabled.0 {
      chat_message_events.clear();
      return;
    }

    for evt in chat_message_events.read() {
      if evt.0.frequency != **frequency {
        continue;
      }

      if let ChatMessageKind::FromAircraft(ident) = evt.0.kind {
        let readable_ident = format!(
          "{} {}",
          ident.airline.callsign(),
          wordify_flight_number(ident.number.to_string())
        );
        let text = evt
          .0
          .reply
          .as_ref()
          .map(|r| {
            r.parts
              .iter()
              .find_map(|p| p.spoken_callout(&readable_ident))
              .unwrap_or_else(|| {
                let parts = r
                  .parts
                  .iter()
                  .filter(|p| !p.is_none())
                  .map(|p| p.spoken())
                  .collect::<Vec<_>>()
                  .join(", ");
                format!("{parts}, {readable_ident}")
              })
          })
          .unwrap_or_else(|| format!("{}, {}", evt.0.message, readable_ident));

        message_queue.push_back(text.clone());
      }
    }

    // If user is not speaking (recording),
    if *pipeline_state != PipelineState::Recording
      // and TTS isn't speaking,
      && !tts_instance.0.is_speaking().is_ok_and(|x| x)
      // get the next message from the queue,
      && let Some(text) = message_queue.pop_front()
      // and speak it.
      && let Err(err) = tts_instance.0.speak(text, false)
    {
      error!("TTS speak failed: {err}");
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn ui_chatbox(
  mut contexts: EguiContexts,
  mut chat_msg: ResMut<ChatboxString>,
  mut command_sender: MessageWriter<ParseCommand>,
  mut frequency: ResMut<GlobalFrequency>,
  mut filter_mode: ResMut<ChatboxFilterMode>,
  mut tts_enabled: ResMut<TtsEnabled>,
  voice_is_active: Option<Res<VoiceIntegrationActive>>,
  tts_exists: Option<Res<TtsInstance>>,
  colors: Res<CommonMaterial>,
  messages: Res<ChatMessages>,
  selected: Res<SelectedAircraft>,
  recording_state: Option<Res<PipelineState>>,
  aircraft: Query<&FlightIdentifier, With<Aircraft>>,
  mut freq: Local<Option<String>>,
) -> Result {
  if freq.is_none() || frequency.is_changed() {
    *freq = Some(frequency.to_string());
  }
  let freq = freq.as_mut().unwrap();

  let ctx = contexts.ctx_mut()?;

  if selected.is_changed() {
    chat_msg.0.clear();
  } else if chat_msg.0.is_empty()
    && let Some(entity) = selected.0
    && let Ok(ident) = aircraft.get(entity)
  {
    chat_msg.0 = format!("{} ", ident);
  }

  let screen = ctx.viewport_rect();
  egui::Window::new("Chatbox")
    .default_pos(screen.left_bottom())
    .pivot(egui::Align2::LEFT_BOTTOM)
    .movable(true)
    .max_width(280.0)
    .show(ctx, |ui| {
      ui.horizontal(|ui| {
        ui.label("Freq:");
        let is_ok = Frequency::from_str(freq).is_ok();
        let text_box = ui.text_edit_singleline(freq);
        if text_box.changed()
          && let Ok(f) = Frequency::from_str(freq)
        {
          **frequency = f;
        }

        if !is_ok {
          ui.label("invalid");
        }
      });

      ui.horizontal(|ui| {
        ui.label("Show:");

        egui::ComboBox::from_id_salt("filter_mode")
          .selected_text(format!("{}", *filter_mode))
          .show_ui(ui, |ui| {
            ChatboxFilterMode::iter().for_each(|m| {
              ui.selectable_value(&mut *filter_mode, m, format!("{m}"));
            });
          });

        let tts_supported = tts_exists.is_some();
        ui.add_enabled(
            tts_supported,
            egui::Checkbox::new(&mut tts_enabled.0, "TTS"),
        )
        .on_disabled_hover_text("TTS is not supported on your system. Please go to our Discord server for help: https://arwv.cc/discord.");
      });

      ui.separator();

      egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .stick_to_bottom(true)
        .max_height(120.0)
        .show(ui, |ui| {
          ui.spacing_mut().item_spacing.y = 4.0;
          if messages.0.is_empty() {
            // TODO: This should count based on the filter mode & results, not globally.
            egui::Label::new(
              egui::RichText::new("No messages yet.")
                .color(Color32::from_gray(200)),
            )
            .ui(ui);
          }

          let selected_ident =
            selected.0.and_then(|entity| aircraft.get(entity).ok());
          for entry in messages.0.iter().filter(|message| match *filter_mode {
            ChatboxFilterMode::OnFrequency => {
              message.frequency == frequency.0
                || message.frequency == Frequency::GLOBAL
            }
            ChatboxFilterMode::All => true,
          }) {
            let matches_selected = match entry.kind {
              ChatMessageKind::FromAircraft(ident)
              | ChatMessageKind::FromAtc(Some(ident)) => {
                selected_ident == Some(&ident)
              }
              _ => false,
            };
            let message: (std::borrow::Cow<'_, str>, Color32) = match entry.kind
            {
              ChatMessageKind::FromAtc(_) => {
                if matches_selected {
                  ("ATC".into(), color_to_egui(COLOR_SELECTED_CALLSIGN))
                } else {
                  ("ATC".into(), color_to_egui(colors.color_red))
                }
              }
              ChatMessageKind::FromAircraft(ident) => (
                ident.to_string().into(),
                if matches_selected {
                  color_to_egui(COLOR_SELECTED_CALLSIGN)
                } else {
                  color_to_egui(COLOR_ARRIVAL_CALLSIGN)
                },
              ),
              ChatMessageKind::System(kind) => match kind {
                SystemMessageKind::Ok => ("OK".into(), Color32::LIGHT_GREEN),
                SystemMessageKind::Warn => {
                  ("WARN".into(), ui.visuals().warn_fg_color)
                }
                SystemMessageKind::Error => {
                  ("ERROR".into(), ui.visuals().error_fg_color)
                }
              },
            };
            let facility = entry
              .reply
              .as_ref()
              .and_then(|r| r.parts.iter().find_map(|p| p.facility()));
            let text = match facility {
              Some(f) => format!("{f}, {}", entry.message),
              None => entry.message.clone(),
            };
            let font_id = egui::TextStyle::Body.resolve(ui.style());
            let fmt = |color| TextFormat {
              font_id: font_id.clone(),
              color,
              ..Default::default()
            };
            let space = ui.spacing().item_spacing.x;
            let mut job = LayoutJob::default();
            job.append(
              &entry.frequency.to_string(),
              0.0,
              fmt(Color32::from_gray(160)),
            );
            job.append(&message.0, space, fmt(message.1));
            job.append(&text, space, fmt(ui.visuals().text_color()));
            ui.label(job);
          }
        });

      ui.separator();

      match recording_state.as_deref() {
        Some(PipelineState::Recording) => {
          ui.label("Recording...");
        }
        Some(PipelineState::Transcribing) => {
          ui.label("Transcribing...");
        }
        Some(PipelineState::Processing) => {
          ui.label("Processing...");
        }
        _ => {
          let focus_chat_shortcut = !ctx.egui_wants_keyboard_input()
            && ui.input(|i| {
              i.key_pressed(egui::Key::T)
                && i.modifiers == egui::Modifiers::NONE
            });

          let input = ui.add(TextEdit::singleline(&mut chat_msg.0));
          if focus_chat_shortcut {
            ctx.input_mut(|i| {
              let _ = i.consume_key(egui::Modifiers::NONE, egui::Key::T);
            });
            input.request_focus();
          }
          if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
          {
            command_sender.write(ParseCommand(chat_msg.0.take()));
            input.request_focus();
          }

          if voice_is_active.is_none() {
            ui.horizontal_wrapped(|ui| {
              ui.spacing_mut().item_spacing.x = 0.0;
              ui.small("Voice mode disabled: No API key. See ");
              let link_color = ui.visuals().hyperlink_color;
              ui.add(egui::Hyperlink::from_label_and_url(
                egui::RichText::new("our docs").small().color(link_color),
                "https://docs.airwavegame.com/#voice-mode",
              ));
              ui.small(" for setup instructions");
            });
          }
        }
      }
    });

  Ok(())
}

fn airport_icao_compact(
  airports: &Query<(Entity, &Name, &Airport), With<Airport>>,
  entity: Entity,
) -> String {
  airports
    .get(entity)
    .map(|(_, id, _)| id.to_string())
    .unwrap_or_else(|_| "—".to_string())
}

fn color_to_egui(color: Color) -> Color32 {
  let c = color.to_srgba();
  Color32::from_rgba_unmultiplied(
    (c.red * 255.0) as u8,
    (c.green * 255.0) as u8,
    (c.blue * 255.0) as u8,
    (c.alpha * 255.0) as u8,
  )
}

fn render_strip(
  ui: &mut egui::Ui,
  strip: &TrafficStrip,
  selected: &Option<Entity>,
  player_airport: Option<Entity>,
) -> egui::Response {
  let callsign_color = color_to_egui(aircraft_callsign_color(
    *selected == Some(strip.entity),
    &strip.plan,
    player_airport,
  ));
  let normal = TextFormat {
    font_id: FontId::monospace(UI_FONT_SIZE),
    color: Color32::WHITE,
    ..Default::default()
  };
  let callsign_fmt = TextFormat {
    color: callsign_color,
    ..normal.clone()
  };

  let cols = 4;
  let spacing = ui.spacing().item_spacing.x;
  let col_w =
    (ui.available_width() - spacing * (cols - 1) as f32) / cols as f32;

  let out = egui::Grid::new(strip.ident.to_string())
    .num_columns(cols)
    .min_col_width(col_w)
    .show(ui, |ui| {
      // Callsign.
      let mut job = LayoutJob::default();
      job.append(&strip.ident.to_string(), 0.0, callsign_fmt);
      ui.label(job);

      // Departure.
      ui.label(&strip.dep);
      // Status Top.
      ui.label(&strip.stat_top);
      // Frequency.
      ui.label(strip.frequency.to_string());
      ui.end_row();

      // Distance.
      ui.label(format!("{:.1} NM ", strip.dist_nm));
      // Destination.
      ui.label(&strip.dest);
      // Status Bottom.
      ui.label(&strip.stat_bottom);
      // TODO: Flight Timer.
      ui.label("");
      ui.end_row();
    });

  // Overlay added after the labels so it sits on top and catches clicks.
  ui.interact(
    out.response.rect,
    out.response.id.with("click"),
    egui::Sense::click(),
  )
  .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(
  Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, EnumIter,
)]
enum TrafficCategory {
  Hoisted,
  Approach,
  Landing,
  TaxiIn,
  Parked,
  TaxiOut,
  Takeoff,
  Departure,
}

impl std::fmt::Display for TrafficCategory {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      TrafficCategory::Hoisted => write!(f, "Selected"),
      TrafficCategory::Approach => write!(f, "Approach"),
      TrafficCategory::Landing => write!(f, "Landing"),
      TrafficCategory::TaxiIn => write!(f, "Taxi In"),
      TrafficCategory::Parked => write!(f, "Parked"),
      TrafficCategory::TaxiOut => write!(f, "Taxi Out"),
      TrafficCategory::Takeoff => write!(f, "Takeoff"),
      TrafficCategory::Departure => write!(f, "Departure"),
    }
  }
}

struct TrafficStrip {
  category: TrafficCategory,
  entity: Entity,
  plan: FlightPlan,

  // Top.
  ident: FlightIdentifier,
  dep: String,
  stat_top: String,
  frequency: Frequency,

  // Bottom.
  dist_nm: f32,
  dest: String,
  stat_bottom: String,
  // TODO: timer.
}

#[allow(clippy::type_complexity)]
fn ui_stripboard(
  mut contexts: EguiContexts,
  view_airport: Res<SelectedAirport>,
  airports: Query<(Entity, &Name, &Airport), With<Airport>>,
  runways: Query<&Name, With<Runway>>,
  aircraft: Query<
    (
      Entity,
      &FlightIdentifier,
      &FlightPlan,
      &PhysicsBody,
      &AircraftMode,
      &Frequency,
    ),
    With<Aircraft>,
  >,
  mut selected_aircraft: ResMut<SelectedAircraft>,
) -> Result {
  let ctx = contexts.ctx_mut()?;

  let Some(player_airport_entity) = view_airport.0 else {
    return Ok(());
  };

  let Ok((_, _, player_airport)) = airports.get(player_airport_entity) else {
    return Ok(());
  };

  let mut strips: Vec<TrafficStrip> = Vec::new();

  for (entity, ident, plan, body, mode, freq) in aircraft.iter() {
    let FlightPlan::Active {
      departure,
      destination,
      ..
    } = plan
    else {
      continue;
    };

    // Filter all unrelated aircraft (not arrivals, departures, or selected).
    let is_selected = selected_aircraft.0.is_some_and(|sel| sel == entity);
    if *departure != player_airport_entity
      && *destination != player_airport_entity
      && !is_selected
    {
      continue;
    }

    let dist_nm = Vec2::new(body.pos.x as f32, body.pos.y as f32)
      .distance(player_airport.origin.as_vec2())
      / NAUTICALMILES_TO_INCHES as f32;

    // Filter all arrivals and departures by distance (keep if selected).
    if !is_selected && dist_nm > 30.0 {
      continue;
    }

    let dep = airport_icao_compact(&airports, *departure);
    let dest = airport_icao_compact(&airports, *destination);

    let (stat_top, stat_bottom): (&'static str, String) = match mode {
      AircraftMode::Parked { at, .. } => ("PARK", at.name.clone()),
      AircraftMode::Pushback { to, .. } => ("PUSH", to.name.clone()),
      AircraftMode::Taxi { current, .. } => ("TAXI", current.name.clone()),
      AircraftMode::Takeoff { runway } => (
        "TKFF",
        runways
          .get(*runway)
          .map(|r| r.to_string())
          .unwrap_or_else(|_| "UNKN".to_string()),
      ),
      AircraftMode::Flying { state } => match state {
        FlyingState::Normal => ("----", "----".into()),
        FlyingState::DirectTo(entity) => (
          "DCT",
          airports
            .get(*entity)
            .map(|a| a.1.to_string())
            .unwrap_or_else(|_| "UNKN".to_string()),
        ),
        FlyingState::HoldingPattern { .. } => ("HOLD", "PTRN".into()),
      },
      AircraftMode::Landing {
        runway,
        on_localizer,
        on_glideslope,
      } => (
        match (on_localizer, on_glideslope) {
          (true, false) => "LOC",
          (true, true) => "G/S",
          _ => "ILS",
        },
        runways
          .get(*runway)
          .map(|r| r.to_string())
          .unwrap_or_else(|_| "UNKN".to_string()),
      ),
      AircraftMode::Touchdown { runway } => (
        "LAND",
        runways
          .get(*runway)
          .map(|r| r.to_string())
          .unwrap_or_else(|_| "UNKN".to_string()),
      ),
    };

    let is_arrival = *destination == player_airport_entity;
    let is_departure = *departure == player_airport_entity;

    let category = if is_arrival && mode.is_flying() {
      TrafficCategory::Approach
    } else if mode.is_landing() {
      TrafficCategory::Landing
    } else if is_arrival && (mode.is_taxi() || mode.is_touchdown()) {
      TrafficCategory::TaxiIn
    } else if is_departure && (mode.is_parked() || mode.is_pushback()) {
      TrafficCategory::Parked
    } else if is_departure && mode.is_taxi() {
      TrafficCategory::TaxiOut
    } else if mode.is_takeoff() {
      TrafficCategory::Takeoff
    } else if is_departure && mode.is_flying() {
      TrafficCategory::Departure
    } else if is_selected {
      TrafficCategory::Hoisted
    } else {
      // TODO: We might want to continue from this, not sure what invalid states we'll catch here.
      TrafficCategory::Hoisted
    };

    strips.push(TrafficStrip {
      category,
      entity,
      plan: plan.clone(),
      //
      ident: *ident,
      dep,
      stat_top: stat_top.into(),
      frequency: *freq,
      //
      dist_nm,
      dest,
      stat_bottom,
      // TODO: timer.
    });
  }

  strips.sort_by(|a, b| b.dist_nm.total_cmp(&a.dist_nm));
  strips.sort_by_key(|s| s.category);

  let screen = ctx.viewport_rect();
  egui::Window::new("Stripboard")
    .default_pos(egui::pos2(screen.right(), screen.top()))
    .movable(true)
    .default_width(350.0)
    .default_height(400.0)
    .show(ctx, |ui| {
      egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
          ui.spacing_mut().item_spacing.y = 2.0;
          let mut last_category: Option<TrafficCategory> = None;
          for strip in strips.iter() {
            if last_category.is_none() || last_category != Some(strip.category) {
              let text = if last_category.is_none() {
                strip.category.to_string()
              } else {
                format!("\n{}", strip.category)
              };
              ui.label(egui::RichText::new(text).strong());
              last_category = Some(strip.category);
            }

            if render_strip(ui, strip, &selected_aircraft.0, view_airport.0).clicked() {
              selected_aircraft.0 = Some(strip.entity);
            }
          }

          if let Some((entity, ident, plan, body, mode, freq)) = selected_aircraft.0.and_then(|entity| aircraft.get(entity).ok()) {
            ui.collapsing("Info", |ui| {
              ui.label(format!("entity: {entity:#?}\nident: {ident:#?}\nplan: {plan:#?}\nbody: {body:#?}\nmode: {mode:#?}\nfrequency: {freq}"));
            });
          }
        });
    });

  Ok(())
}

fn ui_command_reference(
  mut cache: Local<CommonMarkCache>,
  mut contexts: EguiContexts,
) -> Result {
  let ctx = contexts.ctx_mut()?;

  let default_width = 350.0;

  let screen = ctx.viewport_rect();
  egui::Window::new("Command Reference")
    .default_pos(egui::pos2(
      screen.center().x - default_width * 0.5,
      screen.top(),
    ))
    .default_width(default_width)
    .default_open(false)
    .movable(true)
    .show(ctx, |ui| {
      egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
          commonmark_str!(ui, &mut cache, "docs/src/reference/commands.md");
        })
    });

  Ok(())
}

fn parse_command(
  mut reader: MessageReader<ParseCommand>,
  mut selected: ResMut<SelectedAircraft>,
  mut chat_messages: ResMut<ChatMessages>,
  aircraft: Query<(Entity, &FlightIdentifier), With<Aircraft>>,
  channel: Res<TcpClientChannel>,
  frequency: Res<GlobalFrequency>,
) {
  for message in reader.read() {
    let line = message.0.trim();
    if line.is_empty() {
      return;
    }

    let parsed = parse_commands(&message.0, **frequency);

    let msg = ChatMessage::new(
      **frequency,
      line.to_string(),
      ChatMessageKind::FromAtc(parsed.first().map(|cmd| cmd.identifier)),
    );
    chat_messages.push(msg.clone());
    channel.send(ProtocolRequest::ChatMessage(msg));

    for command in parsed.iter() {
      if !command.tasks.is_empty() {
        channel.send(ProtocolRequest::AircraftCommand(command.clone()));
      }
    }

    if let Some(entity) = parsed
      .iter()
      .flat_map(|cmd| cmd.tasks.iter().map(|task| (cmd.identifier, task)))
      .find(|(_, task)| **task == Task::Ident)
      .and_then(|(ident, _)| {
        aircraft
          .iter()
          .find(|(_, flight)| **flight == ident)
          .map(|(entity, _)| entity)
      })
    {
      selected.0 = Some(entity);
    } else if let Some(entity) = parsed
      .iter()
      .find(|cmd| cmd.tasks.is_empty())
      .and_then(|cmd| {
        aircraft
          .iter()
          .find(|(_, flight)| **flight == cmd.identifier)
          .map(|(entity, _)| entity)
      })
    {
      selected.0 = Some(entity);
    }
  }
}

fn count_fps(mut tracker: ResMut<FPSTracker>, time: Res<Time<Real>>) {
  tracker.frame_count += 1;
  tracker.real_elapsed += time.delta_secs();
  if tracker.real_elapsed >= 0.5 {
    tracker.frames_per_second =
      tracker.frame_count as f32 / tracker.real_elapsed;
    tracker.frame_count = 0;
    tracker.real_elapsed = 0.0;
  }
}

fn handle_selected_airport_change(
  mut radar_mode: ResMut<RadarMode>,
  mut frequency: ResMut<GlobalFrequency>,
  view_airport: Res<SelectedAirport>,
  airports: Query<(&Airport, &Frequencies)>,
  mut camera: Single<(&mut Transform, &mut Projection), With<PanCam>>,
  mut last: Local<SelectedAirport>,
) {
  if *view_airport != *last {
    info!("airport changed");
    if let Some((ap, frequencies)) =
      view_airport.0.and_then(|e| airports.get(e).ok())
    {
      *radar_mode = RadarMode::Approach;
      let origin = ap.origin.as_vec2() * SCALE;
      camera.0.translation = Vec3::new(origin.x, origin.y, 0.0);
      if let Projection::Orthographic(ref mut proj) = *camera.1 {
        proj.scale = 1.0;
      }
      frequency.0 = frequencies.approach;
    }

    *last = view_airport.clone();
  }
}

#[allow(clippy::too_many_arguments)]
fn ui_controls_menu(
  mut contexts: EguiContexts,
  mut radar_mode: ResMut<RadarMode>,
  mut frequency: ResMut<GlobalFrequency>,
  mut view_airport: ResMut<SelectedAirport>,
  mut debug_settings: ResMut<DebugSettings>,
  sim_speed: Res<SimSpeed>,
  fps_tracker: Res<FPSTracker>,
  channel: Res<TcpClientChannel>,
  last_packet_size: Res<LastPacketSize>,
  mut camera: Single<(&mut Transform, &mut Projection), With<PanCam>>,
  mut airport_statuses: Query<&mut AirportStatus, With<Airport>>,
  mut runway_statuses: Query<
    (&ChildOf, Entity, &Name, &mut RunwayStatus, &ServerEntity),
    With<Runway>,
  >,
  airports: Query<(Entity, &Name, &Airport, &ServerEntity, &Frequencies)>,
  aircraft: Query<(), With<Aircraft>>,
) -> Result {
  let ctx = contexts.ctx_mut()?;

  let Some(selected_airport) = view_airport
    .0
    .and_then(|e| airports.get(e).ok())
    .map(|(_, _, a, ..)| a)
  else {
    return Result::Ok(());
  };

  let screen = ctx.viewport_rect();
  egui::Window::new("Controls")
    .default_pos(screen.left_top())
    .movable(true)
    .show(ctx, |ui| {
      ui.label(format!("FPS: {:.0} fps", fps_tracker.frames_per_second));

      ui.horizontal(|ui| {
        for &speed in SIM_SPEEDS {
          let label = if speed == 0.0 {
            "⏸".to_string()
          } else {
            format!("{}x", speed)
          };
          let active = (sim_speed.0 - speed).abs() < 0.01;
          ui.add_enabled_ui(!active, |ui| {
            if ui.button(&label).clicked() {
              channel.send(ProtocolRequest::ChsngeSimSpeed(speed));
            }
          });
        }
      });

      ui.separator();

      ui.horizontal(|ui| {
        ui.label("Airport:");
        let selected_label = view_airport
          .0
          .and_then(|e| airports.get(e).ok())
          .map(|(_, id, ..)| id.as_str())
          .unwrap_or("—");
        egui::ComboBox::from_id_salt("sim_view_airport")
          .selected_text(selected_label)
          .show_ui(ui, |ui| {
            let mut sorted: Vec<(Entity, &str)> = airports
              .iter()
              .map(|(e, id, ..)| (e, id.as_str()))
              .collect();
            sorted.sort_by_key(|(_, name)| *name);
            for (entity, label) in sorted {
              ui.selectable_value(&mut view_airport.0, Some(entity), label);
            }
          });
      });

      ui.horizontal(|ui| {
        ui.label("Views:");
        if ui.button("Approach").clicked() {
          *radar_mode = RadarMode::Approach;
          let origin = selected_airport.origin.as_vec2() * SCALE;
          camera.0.translation = Vec3::new(origin.x, origin.y, 0.0);
          if let Projection::Orthographic(ref mut proj) = *camera.1 {
            proj.scale = 1.0;
          }
        }

        if ui.button("Ground").clicked() {
          *radar_mode = RadarMode::Ground;
          let visual_center = selected_airport.visual_center.as_vec2() * SCALE;
          camera.0.translation =
            Vec3::new(visual_center.x, visual_center.y, 0.0);
          if let Projection::Orthographic(ref mut proj) = *camera.1 {
            proj.scale = selected_airport.visual_zoom;
          }
        }
      });

      ui.collapsing("Airport Settings", |ui| {
        if let Some(entity) = view_airport.0
          && let Ok(mut status) = airport_statuses.get_mut(entity)
        {
          let airport_id = airports
            .get(entity)
            .map(|(_, id, ..)| id.as_str())
            .unwrap_or_default();
          let mut changed = false;
          changed |= ui
            .checkbox(&mut status.divert_arrivals, "Divert Arrivals")
            .changed();
          changed |= ui
            .checkbox(&mut status.delay_departures, "Delay Departures")
            .changed();
          changed |= ui
            .checkbox(&mut status.automate_air, "Automate Air")
            .changed();
          changed |= ui
            .checkbox(&mut status.automate_ground, "Automate Ground")
            .changed();
          if changed {
            channel.send(ProtocolRequest::SetAirportStatus {
              airport_id: airport_id.to_string(),
              status: *status,
            });
          }
        }
      });

      ui.collapsing("Runways", |ui| {
        if let Some(airport_id) = view_airport.0
          && let Some(airport_server_entity) = airports
            .get(airport_id)
            .ok()
            .map(|(_, _, _, server, ..)| server.0)
        {
          for (_, _, name, mut status, runway_server_entity) in runway_statuses
            .iter_mut()
            .filter(|(co, ..)| co.0 == airport_id)
          {
            let mut changed = false;
            ui.horizontal(|ui| {
              ui.label(name.as_str());
              changed |= ui.checkbox(&mut status.arriving, "ARR").changed();
              changed |= ui.checkbox(&mut status.departing, "DEP").changed();
              if ui.button("Both").clicked() {
                let new = !(status.arriving && status.departing);
                status.arriving = new;
                status.departing = new;
                changed = true;
              }
            });
            if changed {
              channel.send(ProtocolRequest::SetRunwayStatus {
                airport_id: airport_server_entity,
                runway_id: runway_server_entity.0,
                status: *status,
              });
            }
          }
        }
      });

      ui.collapsing("Frequencies", |ui| {
        if let Some(airport_id) = view_airport.0
          && let Some(frequencies) = airports
            .get(airport_id)
            .ok()
            .map(|(_, _, _, _, frequencies)| frequencies)
        {
          // TODO: Allow changing these (send change request to server).
          let mut picked: Option<Frequency> = None;
          let mut render = |label: &str, freq: Frequency| {
            ui.horizontal(|ui| {
              ui.label(format!("{label}: {freq}"));
              if ui.button("Set").clicked() {
                picked = Some(freq);
              }
            });
          };

          render("Approach", frequencies.approach);
          render("Departure", frequencies.departure);
          render("Tower", frequencies.tower);
          render("Ground", frequencies.ground);
          render("Center", frequencies.center);

          if let Some(picked) = picked {
            frequency.0 = picked;
          }
        }
      });

      ui.separator();

      ui.collapsing("Debug", |ui| {
        let total = aircraft.iter().count();
        let zoom_display = if let Projection::Orthographic(ref proj) = *camera.1
        {
          proj.scale
        } else {
          0.0
        };
        ui.label(format!(
          "Zoom: {:.3}x (inv. {:.3}x)",
          zoom_display,
          1.0 / zoom_display
        ));
        ui.label(format!("{total} aircraft"));
        ui.label(format!("last packet: {} B", last_packet_size.0));

        ui.separator();

        ui.checkbox(&mut debug_settings.view_waypoints, "Path Nodes");
      });
    });

  Ok(())
}

fn ui_pause_overlay(
  mut contexts: EguiContexts,
  sim_speed: Res<SimSpeed>,
) -> Result {
  if sim_speed.0 != 0.0 {
    return Ok(());
  }

  let ctx = contexts.ctx_mut()?;
  let screen = ctx.viewport_rect();

  let painter = ctx.layer_painter(egui::LayerId::new(
    egui::Order::Foreground,
    egui::Id::new("pause_overlay"),
  ));

  let font_id = FontId::new(72.0, egui::FontFamily::Proportional);
  let galley = painter.layout_job(egui::text::LayoutJob::single_section(
    "PAUSED".to_string(),
    TextFormat {
      font_id,
      color: Color32::from_gray(200),
      background: Color32::from_black_alpha(240),
      ..Default::default()
    },
  ));

  let text_width = galley.rect.width();
  let center_x = screen.center().x - text_width / 2.0;
  let bottom_y = screen.top();

  painter.galley(
    egui::Pos2 {
      x: center_x,
      y: bottom_y,
    },
    galley,
    Color32::WHITE,
  );

  Ok(())
}

fn ui_runway_alerts(
  mut contexts: EguiContexts,
  airport: Res<SelectedAirport>,
  radar_mode: Res<RadarMode>,
  runways: Query<(&ChildOf, &Name, &RunwayStatus, &RunwayLock)>,
) -> Result {
  if radar_mode.air() {
    return Ok(());
  }

  let ctx = contexts.ctx_mut()?;

  let Some(airport) = airport.0 else {
    return Ok(());
  };

  let our_runways = runways
    .iter()
    .filter(|(co, _, _, lock)| co.0 == airport && lock.any())
    .collect::<Vec<_>>();

  if our_runways.is_empty() {
    return Ok(());
  }

  egui::Area::new(egui::Id::new("runway_alerts"))
    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 0.0))
    .show(ctx, |ui| {
      egui::Frame::default()
        .fill(Color32::from_black_alpha(240))
        .inner_margin(6.0)
        .show(ui, |ui| {
          egui::Grid::new("runway_alerts_grid")
            .num_columns(our_runways.len())
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
              for (_, name, _, _) in &our_runways {
                ui.colored_label(Color32::from_gray(240), name.as_str());
              }
              ui.end_row();
              for (_, _, _, lock) in &our_runways {
                if lock.occupied {
                  egui::Frame::default()
                    .fill(Color32::RED)
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |ui| {
                      ui.colored_label(Color32::WHITE, "OCC");
                    });
                } else {
                  egui::Frame::default()
                    .stroke(egui::Stroke::new(1.5, Color32::RED))
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |ui| {
                      ui.colored_label(Color32::RED, "LDG");
                    });
                }
              }
              ui.end_row();
            });
        });
    });

  Ok(())
}

fn update_rbl(
  mouse_buttons: Res<ButtonInput<MouseButton>>,
  window: Single<&Window, With<PrimaryWindow>>,
  egui_focus: Res<EguiFocus>,
  mut rbl: ResMut<RblState>,
) {
  if mouse_buttons.just_released(MouseButton::Right) {
    rbl.active = false;
    return;
  }

  let Some(cursor) = window.cursor_position() else {
    return;
  };

  if mouse_buttons.just_pressed(MouseButton::Right) {
    if egui_focus.mouse {
      return;
    }
    rbl.active = true;
    rbl.start = cursor;
    rbl.end = cursor;
  } else if mouse_buttons.pressed(MouseButton::Right) && rbl.active {
    rbl.end = cursor;
  }
}

fn ui_rbl(
  mut contexts: EguiContexts,
  rbl: Res<RblState>,
  camera: Single<(&Camera, &GlobalTransform), With<PanCam>>,
) -> Result {
  const COLOR: Color32 = Color32::WHITE;
  const FONT: FontId = FontId::proportional(UI_FONT_SIZE);

  if !rbl.active {
    return Ok(());
  }

  let ctx = contexts.ctx_mut()?;
  let painter = ctx.layer_painter(egui::LayerId::new(
    egui::Order::Foreground,
    egui::Id::new("rbl"),
  ));

  let Some(start_world) =
    camera.0.viewport_to_world_2d(camera.1, rbl.start).ok()
  else {
    return Ok(());
  };
  let Some(end_world) = camera.0.viewport_to_world_2d(camera.1, rbl.end).ok()
  else {
    return Ok(());
  };

  let dx_inches = (end_world.x - start_world.x) / SCALE;
  let dy_inches = (end_world.y - start_world.y) / SCALE;
  let dist_nm = (dx_inches * dx_inches + dy_inches * dy_inches).sqrt()
    / NAUTICALMILES_TO_INCHES as f32;

  let bearing = angle_between_points(
    rbl.start + rbl.start * -Vec2::Y * 2.0,
    rbl.end + rbl.end * -Vec2::Y * 2.0,
  )
  .rem_euclid(360.0);
  let reciprocal = (bearing + 180.0).rem_euclid(360.0);

  let start = egui::pos2(rbl.start.x, rbl.start.y);
  let end = egui::pos2(rbl.end.x, rbl.end.y);

  painter.line_segment(
    [start, end],
    egui::Stroke::new(1.5, egui::Color32::from_gray(128)),
  );

  painter.text(
    egui::pos2((start.x + end.x) / 2.0, (start.y + end.y) / 2.0 - 10.0),
    egui::Align2::CENTER_CENTER,
    format!("{dist_nm:.1} NM"),
    FONT.clone(),
    COLOR,
  );
  painter.text(
    egui::pos2(start.x, start.y - 10.0),
    egui::Align2::CENTER_CENTER,
    format!("{:03.0}°", reciprocal),
    FONT.clone(),
    COLOR,
  );
  painter.text(
    egui::pos2(end.x, end.y - 10.0),
    egui::Align2::CENTER_CENTER,
    format!("{:03.0}°", bearing),
    FONT,
    COLOR,
  );

  Ok(())
}

fn ui_sweep_indicator(
  mut contexts: EguiContexts,
  radar_timer: Res<RadarTimers>,
  radar_mode: Res<RadarMode>,
) -> Result {
  if *radar_mode != RadarMode::Approach {
    return Ok(());
  }

  const RADIUS: f32 = 10.0;
  const MARGIN: f32 = 20.0;
  const STEP: f32 = 32.0;

  let fraction = radar_timer.air.fraction();
  let step = (fraction * STEP).floor() as usize;
  if step == 0 {
    return Ok(());
  }

  let ctx = contexts.ctx_mut()?;
  let screen = ctx.viewport_rect();

  let center = egui::pos2(screen.right() - MARGIN, screen.bottom() - MARGIN);

  let mut points = vec![center];
  for i in 0..=step {
    let t = i as f32 / STEP;
    let angle = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    points.push(egui::pos2(
      center.x + RADIUS * angle.cos(),
      center.y + RADIUS * angle.sin(),
    ));
  }

  let painter = ctx.layer_painter(egui::LayerId::new(
    egui::Order::Foreground,
    egui::Id::new("sweep_indicator"),
  ));
  painter.add(egui::Shape::Path(egui::epaint::PathShape {
    points,
    closed: true,
    fill: egui::Color32::WHITE,
    stroke: egui::epaint::PathStroke::NONE,
  }));

  Ok(())
}
