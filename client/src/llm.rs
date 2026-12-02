use std::{fs, path::PathBuf, time::SystemTime};

use bevy::prelude::*;
use itertools::Itertools;
use regex::Regex;
use rig::{
  client::{CompletionClient, ProviderClient},
  completion::Prompt,
  providers::openai,
};
use serde::{Deserialize, Serialize};
use shared::protocol::{ChatMessage, ProtocolRequest, SystemMessageKind};
use thiserror::Error;
use tokio::sync::mpsc;

use engine::plugins::{
  flight::{Aircraft, Airline, FlightIdentifier},
  state::{AircraftCommand, AircraftMode, Task},
  world::Frequency,
};

use crate::{
  ChatMessageEvent, ChatMessageKind, ChatMessages, GlobalFrequency,
  numeric::parse_numeric,
  parser::parse_tasks,
  tcp::TcpClientChannel,
  voice::{CommandType, PipelineState, TranscriptionReadyEvent},
};

pub struct LlmPlugin;

impl Plugin for LlmPlugin {
  fn build(&self, app: &mut App) {
    if std::env::var("OPENAI_API_KEY").is_err() {
      warn!("OPENAI_API_KEY not present, disabling llm features.");
    } else {
      info!("OPENAI_API_KEY present, enabling llm features.");
      let (sender, receiver) = spawn_llm_worker();

      app
        .insert_resource(sender)
        .insert_resource(receiver)
        .add_systems(Update, poll_prompter_thread);
    }

    app
      .add_message::<TranscriptionReadyEvent>()
      .add_message::<PrompterOutputEvent>()
      .add_systems(
        Update,
        (process_transcription, apply_prompter_output).chain(),
      );
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
  pub user: String,
  pub assistant: String,
}

impl core::fmt::Display for Example {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "User: {}\n Assistant:{}", self.user, self.assistant)?;
    Ok(())
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptObject {
  #[serde(default)]
  pub imports: Vec<String>,
  pub prompt: Vec<String>,
  #[serde(default)]
  pub examples: Vec<Example>,
}

#[derive(Debug, Clone, Copy)]
pub enum PrompterMode {
  Air,
  Ground,
}

#[derive(Debug)]
pub struct PrompterRequest {
  pub id: SystemTime,
  pub entity: Entity,
  pub message: String,
  pub mode: PrompterMode,
}

#[derive(Resource)]
struct PrompterSender(mpsc::UnboundedSender<PrompterRequest>);

#[derive(Resource)]
struct PrompterReceiver(mpsc::UnboundedReceiver<PrompterResult>);

fn spawn_llm_worker() -> (PrompterSender, PrompterReceiver) {
  let (request_tx, mut request_rx) = mpsc::unbounded_channel();
  let (result_tx, result_rx) = mpsc::unbounded_channel();

  std::thread::spawn(move || {
    tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("failed to build tokio runtime for prompter")
      .block_on(async {
        let prompter = Prompter::new();

        while let Some(request) = request_rx.recv().await {
          result_tx.send(prompt(&prompter, request).await).unwrap();
        }
      });
  });

  (PrompterSender(request_tx), PrompterReceiver(result_rx))
}

fn extract_flight_ident(
  str: impl AsRef<str>,
) -> Option<(FlightIdentifier, usize)> {
  let str = str.as_ref();
  let re = Regex::new("(\\d+)").unwrap();
  if let Some(capture) = re.captures(str).and_then(|c| c.get(0)) {
    let start = capture.start();
    let end = capture.end();
    let callsign = str.get(0..start);
    let number = str.get(start..end);

    return callsign.zip(number).and_then(|(str, num)| {
      Airline::from_code(str)
        .zip(num.trim().parse::<u16>().ok())
        .map(|(a, number)| (FlightIdentifier::new(a, number), end))
    });
  }

  None
}

fn extract_vosk_flight_ident(
  str: impl AsRef<str>,
) -> Option<(FlightIdentifier, usize)> {
  let str = str.as_ref();
  let mut parts = str.split(" ").enumerate().peekable();
  let (_, first) = parts.next()?;
  let airline = if first == "speed"
    && let Some((_, next)) = parts.peek()
    && next == &"bird"
  {
    parts.next();
    Some(Airline::BAW)
  } else if first == "jet"
    && let Some((_, next)) = parts.peek()
    && next == &"blue"
  {
    parts.next();
    Some(Airline::JBU)
  } else {
    Airline::from_callsign_lowercase(first)
  };
  if let Some(airline) = airline {
    let mut numeric: Vec<&str> = Vec::new();
    while let Some((_, next)) = parts.peek() {
      if !parse_numeric(next).is_empty() {
        numeric.push(next);
        parts.next();
      } else {
        break;
      }
    }

    let number = parse_numeric(numeric.join(" "));
    if !number.is_empty()
      && let Some((i, _)) = parts.peek()
      && let Ok(number) = number.parse::<u16>()
    {
      let pos = str.split(" ").take(*i).join(" ").len();
      return Some((FlightIdentifier::new(airline, number), pos));
    }
  }

  None
}

/// If the transcription contains the word "disregard", drops that word and everything before it.
fn transcription_after_disregard(text: &str) -> String {
  let t = text.trim();
  let re = Regex::new(r"(?i)\bdisregard\b").unwrap();
  let out = re.find(t).map(|m| t[m.end()..].trim()).unwrap_or(t);
  out.to_string()
}

#[allow(clippy::too_many_arguments)]
fn process_transcription(
  mut ready_reader: MessageReader<TranscriptionReadyEvent>,
  mut state: ResMut<PipelineState>,
  mut chat_messages: ResMut<ChatMessages>,
  frequency: Res<GlobalFrequency>,
  channel: Res<TcpClientChannel>,
  prompter_tx: Option<Res<PrompterSender>>,
  aircraft: Query<
    (Entity, &FlightIdentifier, &AircraftMode, &Frequency),
    With<Aircraft>,
  >,
) {
  for event in ready_reader.read() {
    info!("transcription: \"{}\"", event.text);
    let message = transcription_after_disregard(&event.text);
    if message.is_empty() {
      *state = PipelineState::Idle;
      continue;
    }

    let try_ident = match event.source {
      CommandType::VoiceTranscription => extract_vosk_flight_ident(&message),
      CommandType::TextCommand => extract_flight_ident(&message),
    };

    let msg = ChatMessage::new(
      **frequency,
      message.clone(),
      ChatMessageKind::FromAtc(try_ident.as_ref().map(|(ident, _)| *ident)),
    );
    chat_messages.push(msg.clone());
    channel.send(ProtocolRequest::ChatMessage(msg));
    let Some((parsed_ident, end)) = try_ident else {
      *state = PipelineState::default();
      error!("could not extract a flight ident from: \"{}\"", event.text);
      continue;
    };

    let matched = aircraft
      .iter()
      .find(|(_, ident, ..)| **ident == parsed_ident);

    let message = message.get(end..).unwrap().trim().to_owned();
    if let Some((entity, _, mode, freq)) = matched
      && *freq == **frequency
      && let Some(ref prompter_tx) = prompter_tx
    {
      *state = PipelineState::Processing;
      let _ = prompter_tx.0.send(PrompterRequest {
        id: event.timestamp,
        entity,
        message,
        mode: match mode {
          AircraftMode::Flying { .. } | AircraftMode::Landing { .. } => {
            PrompterMode::Air
          }
          _ => PrompterMode::Ground,
        },
      });
    } else {
      *state = PipelineState::Idle;
      chat_messages.push(ChatMessage::new(
        **frequency,
        format!(
          "No aircraft {parsed_ident} on this frequency. Check callsign and frequency, then try again."
        ),
        ChatMessageKind::System(SystemMessageKind::Error),
      ));
    }
  }
}

async fn prompt(prompter: &Prompter, req: PrompterRequest) -> PrompterResult {
  let prompt_file: &'static str = match &req.mode {
    PrompterMode::Air => "assets/prompts/air.json",
    PrompterMode::Ground => "assets/prompts/ground.json",
  };

  info!("prompting LLM for message: \"{}\"", req.message);
  let tasks = prompter.prompt(prompt_file, &req.message).await?;

  Ok(PrompterOutput {
    id: req.id,
    entity: req.entity,
    tasks,
  })
}

#[derive(Debug)]
pub struct PrompterOutput {
  pub id: SystemTime,
  pub entity: Entity,
  pub tasks: Vec<Task>,
}

pub type PrompterResult = Result<PrompterOutput, PromptError>;

/// Fired when the LLM returns a result (or injected directly to bypass the LLM).
#[derive(Debug, Clone, Message)]
pub struct PrompterOutputEvent {
  pub entity: Entity,
  pub tasks: Vec<Task>,
}

#[derive(Error, Debug)]
pub enum PromptError {
  #[error("failed to load prompt file: {0}")]
  FS(String),
  #[error("failed to deserialize prompt ({1}): {0}")]
  Deserialize(serde_json::Error, PathBuf),
  #[error("LLM error: {0}")]
  Rig(String),
  #[error("no result from LLM for prompt: {0}")]
  NoResult(String),
  #[error("unknown aircraft mode for prompting")]
  UnknownMode,
}

struct Prompter {
  client: openai::Client,
}

impl Prompter {
  fn new() -> Self {
    Self {
      client: openai::Client::from_env(),
    }
  }

  fn load_prompt(path: PathBuf) -> Result<Vec<String>, PromptError> {
    let content = fs::read_to_string(&path)
      .map_err(|_| PromptError::FS(path.to_string_lossy().into_owned()))?;
    let object: PromptObject = serde_json::from_str(&content)
      .map_err(|e| PromptError::Deserialize(e, path))?;

    let mut full_prompt: Vec<String> = Vec::new();

    for import_path in object.imports {
      let lines = Self::load_prompt(import_path.into())?;
      full_prompt.extend(lines);
    }

    full_prompt.extend(object.prompt);
    full_prompt.extend(object.examples.iter().map(|e| e.to_string()));

    Ok(full_prompt)
  }

  fn load_prompt_as_string(path: PathBuf) -> Result<String, PromptError> {
    let lines = Self::load_prompt(path)?;
    Ok(lines.join("\n"))
  }

  async fn send(
    &self,
    system: &str,
    user: &str,
  ) -> Result<String, PromptError> {
    self
      .client
      .agent("gpt-4o-mini")
      .preamble(system)
      .build()
      .prompt(user)
      .await
      .map_err(|e| PromptError::Rig(e.to_string()))
  }

  async fn prompt(
    &self,
    path: &str,
    message: &str,
  ) -> Result<Vec<Task>, PromptError> {
    let system = Self::load_prompt_as_string(path.into())?;
    let result = self.send(&system, message).await?;
    info!("LLM output: \"{result}\"");

    let tasks = parse_tasks(&result);
    if tasks.is_empty() {
      warn!("parse_with_prompt produced no tasks for: {message:?}");
    }

    Ok(tasks)
  }
}

/// Polls the LLM worker thread and fires `PrompterOutputEvent` on success.
fn poll_prompter_thread(
  mut prompter_rx: ResMut<PrompterReceiver>,
  mut state: ResMut<PipelineState>,
  mut output_writer: MessageWriter<PrompterOutputEvent>,
  mut chat_writer: MessageWriter<ChatMessageEvent>,
) {
  if let Ok(result) = prompter_rx.0.try_recv() {
    if *state == PipelineState::Processing {
      *state = PipelineState::Idle;
    }

    match result {
      Ok(output) => {
        info!("LLM success, received tasks: {:?}", output.tasks);
        output_writer.write(PrompterOutputEvent {
          entity: output.entity,
          tasks: output.tasks,
        });
      }
      Err(err) => {
        error!("LLM error: {err:?}");
        if let PromptError::Rig(err) = err
          && err.contains("You have no credits")
        {
          chat_writer.write(ChatMessageEvent(ChatMessage::new(
            Frequency::GLOBAL,
            "You have no credits on your OpenAI account, so voice mode won't work. Go to https://platform.openai.com/settings/organization/billing to add more, or use text mode instead.".into(),
            ChatMessageKind::System(SystemMessageKind::Error),
          )));
        }
      }
    };
  }
}

/// Dispatches ATC commands from `PrompterOutputEvent` (LLM output or injected).
fn apply_prompter_output(
  channel: Res<TcpClientChannel>,
  frequency: Res<GlobalFrequency>,
  mut output_reader: MessageReader<PrompterOutputEvent>,
  idents: Query<&FlightIdentifier, With<Aircraft>>,
) {
  for event in output_reader.read() {
    let cmd = AircraftCommand {
      frequency: **frequency,
      identifier: *idents.get(event.entity).unwrap(),
      tasks: event.tasks.clone(),
    };
    channel.send(ProtocolRequest::AircraftCommand(cmd.clone()));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn flight_ident_overflow_is_rejected() {
    assert!(
      extract_vosk_flight_ident("speedbird eight eleven eighteen nine")
        .is_none()
    );
    assert!(extract_flight_ident("BAW 811189").is_none());
    assert!(
      extract_vosk_flight_ident("speed bird twelve three climb").is_some()
    );
  }
}
