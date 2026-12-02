use std::{
  path::{Path, PathBuf},
  process::{Child, Command},
};

use eframe::egui::{self, Color32, FontId, TextStyle};

// Matches `UI_FONT_SIZE` in the client.
const UI_FONT_SIZE: f32 = 16.0;
const BANNER_HEIGHT: f32 = 170.0;
const BANNER_ASPECT: f32 = 1.8;
const API_KEY_VAR: &str = "OPENAI_API_KEY";

fn main() -> eframe::Result {
  let _ = dotenv::from_path(child_dir().join(".env"));

  let native_options = eframe::NativeOptions {
    viewport: egui::ViewportBuilder::default()
      .with_title("Airwave")
      .with_inner_size([480.0, 480.0]),
    ..Default::default()
  };

  eframe::run_native(
    "Airwave",
    native_options,
    Box::new(|cc| {
      egui_extras::install_image_loaders(&cc.egui_ctx);
      configure_visuals(&cc.egui_ctx);

      let mut launcher = Launcher::default();
      launcher.selected_mode = LaunchMode::Singleplayer;
      launcher.join_address = "127.0.0.1:7478".into();
      launcher.api_key = std::env::var(API_KEY_VAR).unwrap_or_default();

      Ok(Box::new(launcher))
    }),
  )
}

// Mirrors `configure_egui_visuals` in the client.
fn configure_visuals(ctx: &egui::Context) {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum LaunchMode {
  #[default]
  Idle,
  Singleplayer,
  MultiplayerJoin,
  MultiplayerHost,
  ServerOnly,
}

impl LaunchMode {
  const SELECTABLE: [LaunchMode; 4] = [
    LaunchMode::Singleplayer,
    LaunchMode::MultiplayerHost,
    LaunchMode::MultiplayerJoin,
    LaunchMode::ServerOnly,
  ];

  fn label(&self) -> &'static str {
    match self {
      LaunchMode::Idle => "Idle",
      LaunchMode::Singleplayer => "Singleplayer",
      LaunchMode::MultiplayerJoin => "Join",
      LaunchMode::MultiplayerHost => "Host",
      LaunchMode::ServerOnly => "Server only",
    }
  }

  fn is_running(&self) -> bool {
    *self != LaunchMode::Idle
  }

  fn should_spawn_client(&self) -> bool {
    match self {
      LaunchMode::Idle => false,
      LaunchMode::Singleplayer => true,
      LaunchMode::MultiplayerJoin => true,
      LaunchMode::MultiplayerHost => true,
      LaunchMode::ServerOnly => false,
    }
  }

  fn should_spawn_server(&self) -> bool {
    match self {
      LaunchMode::Idle => false,
      LaunchMode::Singleplayer => true,
      LaunchMode::MultiplayerJoin => false,
      LaunchMode::MultiplayerHost => true,
      LaunchMode::ServerOnly => true,
    }
  }
}

#[derive(Default)]
struct Launcher {
  client: Option<Child>,
  server: Option<Child>,
  launch_mode: LaunchMode,
  selected_mode: LaunchMode,
  join_address: String,
  api_key: String,
}

impl Launcher {
  fn start(&mut self, mode: LaunchMode) {
    self.launch_mode = mode;
    let key = self.api_key.trim();

    if mode.should_spawn_client()
      && let Err(err) = set_env_var(&child_dir().join(".env"), API_KEY_VAR, key)
    {
      eprintln!("failed to save API key to .env: {err}");
    }

    match mode {
      LaunchMode::Idle => {}
      LaunchMode::Singleplayer => {
        spawn_service(
          "airwave_server",
          &mut self.server,
          vec!["--address", "127.0.0.1:7478"],
          key,
        );
        spawn_service(
          "airwave_client",
          &mut self.client,
          vec!["--connect", "127.0.0.1:7478"],
          key,
        );
      }
      LaunchMode::MultiplayerJoin => {
        spawn_service(
          "airwave_client",
          &mut self.client,
          vec!["--connect", self.join_address.trim()],
          key,
        );
      }
      LaunchMode::MultiplayerHost => {
        spawn_service(
          "airwave_server",
          &mut self.server,
          vec!["--address", "[::]:7478"],
          key,
        );
        spawn_service(
          "airwave_client",
          &mut self.client,
          vec!["--connect", "127.0.0.1:7478"],
          key,
        );
      }
      LaunchMode::ServerOnly => {
        spawn_service(
          "airwave_server",
          &mut self.server,
          vec!["--address", "[::]:7478"],
          key,
        );
      }
    }
  }

  fn ui_idle(&mut self, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
      for mode in LaunchMode::SELECTABLE {
        ui.selectable_value(&mut self.selected_mode, mode, mode.label());
      }
    });
    ui.add_space(8.0);

    if self.selected_mode == LaunchMode::MultiplayerJoin {
      ui.horizontal(|ui| {
        ui.label("Server address");
        ui.add(
          egui::TextEdit::singleline(&mut self.join_address)
            .desired_width(f32::INFINITY),
        );
      });
      ui.add_space(8.0);
    }

    if self.selected_mode.should_spawn_client() {
      ui.horizontal(|ui| {
        ui.label("OpenAI API key");
        ui.add(
          egui::TextEdit::singleline(&mut self.api_key)
            .password(true)
            .hint_text("optional, enables voice")
            .desired_width(f32::INFINITY),
        );
      });
      ui.label(
        egui::RichText::new(
          "Voice is transcribed locally. Only the command text is sent to \
           OpenAI, under your own account.",
        )
        .small()
        .weak(),
      );
      ui.horizontal(|ui| {
        ui.hyperlink_to(
          egui::RichText::new("Get a key").small(),
          "https://platform.openai.com/api-keys",
        );
        ui.hyperlink_to(
          egui::RichText::new("OpenAI policies").small(),
          "https://openai.com/policies/",
        );
        ui.hyperlink_to(
          egui::RichText::new("Voice setup guide").small(),
          "https://docs.airwavegame.com/getting-started.html#voice-mode",
        );
      });
    }
  }

  fn ui_running(&mut self, ui: &mut egui::Ui) {
    let status = |slot: &Option<Child>| {
      if slot.is_some() { "running" } else { "offline" }
    };

    egui::Grid::new("status").show(ui, |ui| {
      ui.weak("Mode");
      ui.label(self.launch_mode.label());
      ui.end_row();
      ui.weak("Client");
      ui.label(status(&self.client));
      ui.end_row();
      ui.weak("Server");
      ui.label(status(&self.server));
      ui.end_row();
    });
  }
}

/// Where the children run from, and so where their `.env` and `config.toml`
/// live.
fn child_dir() -> PathBuf {
  if cfg!(debug_assertions) {
    PathBuf::from(".")
  } else {
    // Resolve next to the launcher binary, not the CWD.
    std::env::current_exe()
      .ok()
      .and_then(|exe| exe.parent().map(Path::to_path_buf))
      .unwrap_or_else(|| PathBuf::from("."))
  }
}

/// Sets `key=value` in the `.env` file at `path`, keeping every other line.
/// An empty `value` removes the key.
fn set_env_var(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
  let existing = std::fs::read_to_string(path).unwrap_or_default();

  let mut lines: Vec<String> = existing
    .lines()
    .filter(|line| {
      line
        .split_once('=')
        .is_none_or(|(name, _)| name.trim() != key)
    })
    .map(String::from)
    .collect();

  if !value.is_empty() {
    lines.push(format!("{key}={value}"));
  }

  let mut out = lines.join("\n");
  out.push('\n');
  std::fs::write(path, out)
}

fn spawn(bin: &str, args: Vec<&str>, api_key: &str) -> std::io::Result<Child> {
  let mut command = if cfg!(debug_assertions) {
    let mut command = Command::new("cargo");
    command.args(["drun", "--bin", bin, "--"]);
    command
  } else {
    let dir = child_dir();
    let log = std::fs::File::create(dir.join(format!("{bin}.log")))?;
    let mut command = Command::new(
      dir
        .join(format!("{bin}{}", std::env::consts::EXE_SUFFIX))
        .canonicalize()
        .expect("failed to find path to bins"),
    );
    command
      .current_dir(dir)
      .env("NO_COLOR", "1")
      .stdout(log.try_clone()?)
      .stderr(log);
    command
  };

  // The launcher's own env was loaded from `.env` at startup, so override it
  // with whatever is in the text box now.
  if api_key.is_empty() {
    command.env_remove(API_KEY_VAR);
  } else {
    command.env(API_KEY_VAR, api_key);
  }

  command.args(args).spawn()
}

fn spawn_service(
  bin: &str,
  slot: &mut Option<Child>,
  args: Vec<&str>,
  api_key: &str,
) {
  if slot.is_some() {
    kill_service(slot);
  }

  match spawn(bin, args, api_key) {
    Ok(child) => *slot = Some(child),
    Err(err) => eprintln!("failed to start {bin}: {err}"),
  }
}

fn kill_service(slot: &mut Option<Child>) {
  if let Some(child) = slot {
    // Kill can fail if the child already exited.
    let _ = child.kill();
    let _ = child.wait();

    *slot = None;
  }
}

fn refresh_status(slot: &mut Option<Child>) {
  if let Some(child) = slot
    && matches!(child.try_wait(), Ok(Some(_)))
  {
    *slot = None;
  }
}

// `Child` doesn't kill on drop; without this, closing the launcher orphans
// the client and server.
impl Drop for Launcher {
  fn drop(&mut self) {
    kill_service(&mut self.client);
    kill_service(&mut self.server);
  }
}

impl eframe::App for Launcher {
  fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
    if self.launch_mode.is_running() {
      refresh_status(&mut self.client);
      refresh_status(&mut self.server);

      if self.client.is_some() != self.launch_mode.should_spawn_client()
        || self.server.is_some() != self.launch_mode.should_spawn_server()
      {
        kill_service(&mut self.client);
        kill_service(&mut self.server);

        self.launch_mode = LaunchMode::default();
      }
    }

    let running = self.client.is_some() || self.server.is_some();

    egui::Panel::top("banner")
      .frame(egui::Frame::NONE)
      .resizable(false)
      .show(ui, |ui| {
        let banner = egui::include_image!("../../assets/air-banner.png");

        // Crop to fill the width ("cover"), centered vertically.
        let width = ui.available_width();
        let uv_height = (BANNER_ASPECT * BANNER_HEIGHT / width).min(1.0);
        let uv_top = (1.0 - uv_height) / 2.0;

        ui.add(
          egui::Image::new(banner)
            .fit_to_exact_size(egui::vec2(width, BANNER_HEIGHT))
            .maintain_aspect_ratio(false)
            .uv(egui::Rect::from_min_max(
              egui::pos2(0.0, uv_top),
              egui::pos2(1.0, uv_top + uv_height),
            )),
        );
      });

    egui::Panel::bottom("action")
      .resizable(false)
      .show(ui, |ui| {
        let text = if running { "Stop" } else { "Start" };
        let button = egui::Button::new(egui::RichText::new(text).heading());

        if ui.add_sized([ui.available_width(), 40.0], button).clicked() {
          if running {
            kill_service(&mut self.client);
            kill_service(&mut self.server);
          } else {
            self.start(self.selected_mode);
          }
        }
      });

    egui::CentralPanel::default().show(ui, |ui| {
      ui.horizontal(|ui| {
        ui.heading("Airwave");
        ui.weak(
          egui::RichText::new(option_env!("AIRWAVE_VERSION").unwrap_or("dev"))
            .small(),
        );
      });
      ui.separator();

      if running {
        self.ui_running(ui);
      } else {
        self.ui_idle(ui);
      }
    });

    ui.ctx()
      .request_repaint_after(std::time::Duration::from_secs(1));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn set_env_var_replaces_and_removes() {
    let path = std::env::temp_dir().join("airwave_launcher_test.env");
    std::fs::write(
      &path,
      "# OPENAI_API_KEY=example\nOPENAI_API_KEY=old\nEULA=true\n",
    )
    .unwrap();

    set_env_var(&path, API_KEY_VAR, "new").unwrap();
    assert_eq!(
      std::fs::read_to_string(&path).unwrap(),
      "# OPENAI_API_KEY=example\nEULA=true\nOPENAI_API_KEY=new\n"
    );

    set_env_var(&path, API_KEY_VAR, "").unwrap();
    assert_eq!(
      std::fs::read_to_string(&path).unwrap(),
      "# OPENAI_API_KEY=example\nEULA=true\n"
    );

    let _ = std::fs::remove_file(path);
  }
}
