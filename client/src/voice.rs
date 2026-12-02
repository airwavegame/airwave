use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bevy::prelude::*;
use cpal::{
  SampleFormat,
  traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::settings::VoiceSettings;
use crate::{visuals::EguiFocus, vosk::VoiceModel};

#[derive(Debug, Clone, Message)]
pub struct AudioCapturedEvent {
  pub samples: Vec<f32>,
  pub timestamp: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandType {
  VoiceTranscription,
  TextCommand,
}

impl std::fmt::Display for CommandType {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      CommandType::VoiceTranscription => write!(f, "VOICE"),
      CommandType::TextCommand => write!(f, "TXT"),
    }
  }
}

#[derive(Debug, Clone, Message)]
pub struct TranscriptionReadyEvent {
  pub text: String,
  pub timestamp: SystemTime,
  pub source: CommandType,
}

/// Marker resource that is inserted if an OpenAI key is provided for voice integration.
#[derive(Resource)]
pub struct VoiceIntegrationActive;

pub struct VoicePlugin;

impl Plugin for VoicePlugin {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<PipelineState>()
      .add_message::<AudioCapturedEvent>()
      .add_message::<TranscriptionReadyEvent>();

    // Disable voice (transcription and LLM integration) if OpenAI key not found.
    if std::env::var("OPENAI_API_KEY").is_err() {
      warn!("OPENAI_API_KEY not present, disabling voice input.");
      return;
    }

    let (cmd_tx, sample_rx) = spawn_recording_thread();
    let (transcription_tx, transcription_rx) =
      spawn_transcription_thread(VoiceModel::new());

    app
      .insert_resource(VoiceIntegrationActive)
      .insert_resource(RecordingCmdSender(cmd_tx))
      .insert_resource(RecordingSampleReceiver(Arc::new(Mutex::new(sample_rx))))
      .insert_resource(TranscriptionSender(transcription_tx))
      .insert_resource(TranscriptionReceiver(Arc::new(Mutex::new(
        transcription_rx,
      ))))
      .add_systems(
        Update,
        (
          handle_ptt_keys,
          poll_samples,
          forward_audio_to_transcription,
          poll_transcription_thread,
        )
          .chain(),
      );
  }
}

/// PTT recording state shown in the UI.
#[derive(Resource, Default, PartialEq, Eq, Debug)]
pub enum PipelineState {
  #[default]
  Idle,
  Recording,
  Transcribing,
  Processing,
}

enum RecordingCmd {
  Start,
  StopAndReturn,
  Discard,
}

enum RecordingResult {
  Samples(Vec<f32>, SystemTime),
  Discarded,
}

#[derive(Resource)]
struct RecordingCmdSender(SyncSender<RecordingCmd>);

#[derive(Resource)]
struct RecordingSampleReceiver(Arc<Mutex<Receiver<RecordingResult>>>);

fn spawn_recording_thread()
-> (SyncSender<RecordingCmd>, Receiver<RecordingResult>) {
  let (cmd_tx, cmd_rx) = mpsc::sync_channel(4);
  let (result_tx, result_rx) = mpsc::sync_channel(4);

  std::thread::spawn(move || {
    let host = cpal::default_host();

    while let Ok(RecordingCmd::Start) = cmd_rx.recv() {
      let timestamp = SystemTime::now();
      let device = match host.default_input_device() {
        Some(d) => d,
        None => {
          error!("PTT: no input device found");
          let _ = result_tx.send(RecordingResult::Discarded);
          continue;
        }
      };

      let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(e) => {
          error!("PTT: failed to query input config: {e}");
          let _ = result_tx.send(RecordingResult::Discarded);
          continue;
        }
      };

      let sample_rate = supported.sample_rate();
      let channels = supported.channels();
      let stream_config = supported.config();

      let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
      let samples_cb = samples.clone();

      let stream = match supported.sample_format() {
        SampleFormat::F32 => device.build_input_stream(
          &stream_config,
          move |data: &[f32], _| {
            if let Ok(mut s) = samples_cb.lock() {
              s.extend_from_slice(data);
            }
          },
          |err| error!("cpal input error: {err}"),
          None,
        ),
        SampleFormat::I16 => device.build_input_stream(
          &stream_config,
          move |data: &[i16], _| {
            if let Ok(mut s) = samples_cb.lock() {
              s.extend(data.iter().map(|&x| x as f32 / i16::MAX as f32));
            }
          },
          |err| error!("cpal input error: {err}"),
          None,
        ),
        fmt => {
          error!("PTT: unsupported sample format {fmt:?}");
          let _ = result_tx.send(RecordingResult::Discarded);
          continue;
        }
      };

      let stream = match stream {
        Ok(s) => s,
        Err(e) => {
          error!("PTT: failed to open microphone: {e}");
          let _ = result_tx.send(RecordingResult::Discarded);
          continue;
        }
      };

      if let Err(e) = stream.play() {
        error!("PTT: failed to start stream: {e}");
        let _ = result_tx.send(RecordingResult::Discarded);
        continue;
      }

      match cmd_rx.recv() {
        Ok(RecordingCmd::StopAndReturn) => {
          drop(stream);
          let raw = samples.lock().unwrap().clone();
          let data = resample_to_16k(raw, sample_rate, channels);
          let _ = result_tx.send(RecordingResult::Samples(data, timestamp));
        }
        _ => {
          drop(stream);
          let _ = result_tx.send(RecordingResult::Discarded);
        }
      }
    }
  });

  (cmd_tx, result_rx)
}

fn resample_to_16k(
  interleaved: Vec<f32>,
  in_rate: u32,
  channels: u16,
) -> Vec<f32> {
  const TARGET: u32 = 16_000;

  let ch = channels as usize;
  let mono: Vec<f32> = if ch == 1 {
    interleaved
  } else {
    interleaved
      .chunks(ch)
      .map(|frame| frame.iter().sum::<f32>() / ch as f32)
      .collect()
  };

  if in_rate == TARGET || mono.is_empty() {
    return mono;
  }

  let ratio = in_rate as f64 / TARGET as f64;
  let out_len = (mono.len() as f64 / ratio).ceil() as usize;
  (0..out_len)
    .map(|i| {
      let src = i as f64 * ratio;
      let lo = src.floor() as usize;
      let hi = (lo + 1).min(mono.len() - 1);
      let frac = (src - src.floor()) as f32;
      mono[lo] * (1.0 - frac) + mono[hi] * frac
    })
    .collect()
}

/// Clamp an f32 sample (±1.0) to i16 range.
fn to_i16(s: f32) -> i16 {
  (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

#[derive(Resource)]
struct TranscriptionSender(SyncSender<(Vec<f32>, SystemTime)>);

#[derive(Resource)]
struct TranscriptionReceiver(Arc<Mutex<Receiver<TranscriptionResult>>>);

#[derive(Debug)]
pub struct TranscriptionResult {
  pub id: SystemTime,
  pub result: Result<String, &'static str>,
}

fn spawn_transcription_thread(
  mut vosk: VoiceModel,
) -> (
  SyncSender<(Vec<f32>, SystemTime)>,
  Receiver<TranscriptionResult>,
) {
  let (samples_tx, samples_rx) =
    mpsc::sync_channel::<(Vec<f32>, SystemTime)>(4);
  let (result_tx, result_rx) = mpsc::sync_channel::<TranscriptionResult>(4);

  std::thread::spawn(move || {
    while let Ok((samples, timestamp)) = samples_rx.recv() {
      let result = transcribe_samples(&mut vosk, samples);
      let _ = result_tx.send(TranscriptionResult {
        id: timestamp,
        result,
      });
    }
  });

  (samples_tx, result_rx)
}

fn transcribe_samples(
  vosk: &mut VoiceModel,
  samples: Vec<f32>,
) -> Result<String, &'static str> {
  if samples.is_empty() {
    return Err("no audio captured");
  }

  let pcm: Vec<i16> = samples.iter().copied().map(to_i16).collect();
  let text = vosk
    .transcribe_samples(&pcm)
    .map_err(|_| "failed to transcribe samples")?;
  let text = text.trim();
  if text.is_empty() {
    return Err("empty transcription");
  }

  Ok(text.to_string())
}

fn handle_ptt_keys(
  voice_settings: Res<VoiceSettings>,
  key_input: Res<ButtonInput<KeyCode>>,
  mut state: ResMut<PipelineState>,
  cmd_tx: Res<RecordingCmdSender>,
  egui_focus: Res<EguiFocus>,
) {
  if !egui_focus.keys {
    for key in voice_settings.listen.iter().copied() {
      if key_input.just_pressed(key) && *state != PipelineState::Recording {
        *state = PipelineState::Recording;
        _ = cmd_tx.0.try_send(RecordingCmd::Start);
      } else if key_input.just_released(key)
        && *state == PipelineState::Recording
      {
        _ = cmd_tx.0.try_send(RecordingCmd::StopAndReturn);
      }
    }

    for key in voice_settings.cancel.iter().copied() {
      if key_input.just_pressed(key) && *state == PipelineState::Recording {
        *state = PipelineState::Idle;
        _ = cmd_tx.0.try_send(RecordingCmd::Discard);
      }
    }
  }
}

/// Drains samples from the recording thread and fires `AudioCapturedEvent`.
fn poll_samples(
  sample_rx: Res<RecordingSampleReceiver>,
  mut state: ResMut<PipelineState>,
  mut audio_writer: MessageWriter<AudioCapturedEvent>,
) {
  let Ok(rx) = sample_rx.0.try_lock() else {
    return;
  };

  match rx.try_recv() {
    Ok(RecordingResult::Samples(samples, timestamp)) => {
      if *state == PipelineState::Recording {
        *state = PipelineState::Transcribing;
        audio_writer.write(AudioCapturedEvent { samples, timestamp });
      }
    }
    Ok(RecordingResult::Discarded) => {
      if *state != PipelineState::Idle {
        *state = PipelineState::Idle;
      }
    }
    Err(mpsc::TryRecvError::Empty) => {}
    Err(mpsc::TryRecvError::Disconnected) => {
      if *state != PipelineState::Idle {
        *state = PipelineState::Idle;
        error!("PTT: recording thread disconnected");
      }
    }
  }
}

/// Bridges `AudioCapturedEvent` into the Vosk transcription thread.
fn forward_audio_to_transcription(
  mut audio_reader: MessageReader<AudioCapturedEvent>,
  transcribe_tx: Res<TranscriptionSender>,
) {
  for event in audio_reader.read() {
    let _ = transcribe_tx
      .0
      .try_send((event.samples.clone(), event.timestamp));
  }
}

/// Polls the Vosk thread and fires `TranscriptionReadyEvent` on success.
fn poll_transcription_thread(
  transcription_rx: Res<TranscriptionReceiver>,
  mut state: ResMut<PipelineState>,
  mut ready_writer: MessageWriter<TranscriptionReadyEvent>,
) {
  let Ok(rx) = transcription_rx.0.try_lock() else {
    return;
  };

  match rx.try_recv() {
    Ok(transcription) => match transcription.result {
      Ok(text) => {
        ready_writer.write(TranscriptionReadyEvent {
          text,
          timestamp: transcription.id,
          source: CommandType::VoiceTranscription,
        });
      }
      Err(e) => {
        error!("PTT: transcription failed: {e}");
        if *state == PipelineState::Transcribing {
          *state = PipelineState::Idle;
        }
      }
    },
    Err(mpsc::TryRecvError::Empty) => {}
    Err(mpsc::TryRecvError::Disconnected) => {
      error!("PTT: transcription thread disconnected");
      if *state != PipelineState::Idle {
        *state = PipelineState::Idle;
      }
    }
  }
}
