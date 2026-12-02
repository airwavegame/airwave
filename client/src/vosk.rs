use bevy::prelude::*;
use vosk::{DecodingState, Model, Recognizer};

pub struct VoiceModel {
  recognizer: Recognizer,
}

impl Default for VoiceModel {
  fn default() -> Self {
    Self::new()
  }
}

impl VoiceModel {
  pub fn new() -> Self {
    let model = Model::new("assets/vosk").expect("Failed to load Vosk model");
    let grammar = &[
      // Airlines
      "delta",
      "united",
      "american",
      "southwest",
      "jetblue",
      "skywest",
      "speed bird",
      // Numbers
      "zero",
      "one",
      "two",
      "three",
      "four",
      "five",
      "six",
      "seven",
      "eight",
      "niner",
      "nine",
      "ten",
      "eleven",
      "twelve",
      "thirteen",
      "fourteen",
      "fifteen",
      "sixteen",
      "seventeen",
      "eighteen",
      "nineteen",
      "twenty",
      "thirty",
      "forty",
      "fifty",
      "sixty",
      "seventy",
      "eighty",
      "ninety",
      "hundred",
      "thousand",
      "point",
      "decimal",
      // ATC commands
      "altimeter",
      "altitude",
      "and",
      "approach",
      "around",
      "at",
      "center",
      "cleared",
      "climb",
      "contact",
      "continue",
      "correction",
      "cross",
      "departure",
      "descend",
      "direct",
      "disregard",
      "down",
      "feet",
      "flight",
      "fly",
      "for",
      "gate",
      "go",
      "ground",
      "heading",
      "hold",
      "i l s",
      "ident",
      "knots",
      "landing",
      "left",
      "level",
      "line",
      "maintain",
      "navigation",
      "of",
      "on",
      "own",
      "position",
      "resume",
      "right",
      "runway",
      "say",
      "short",
      "squawk",
      "takeoff",
      "taxi",
      "taxiway",
      "the",
      "to",
      "tower",
      "turn",
      "up",
      "via",
      "visual",
      "wait",
      // NATO Phonetic
      "alpha",
      "bravo",
      "charlie",
      "delta",
      "echo",
      "foxtrot",
      "golf",
      "hotel",
      "india",
      "juliet",
      "kilo",
      "lima",
      "mike",
      "november",
      "oscar",
      "papa",
      "que bec",
      "romeo",
      "sierra",
      "tango",
      "uniform",
      "victor",
      "whiskey",
      "x ray",
      "yankee",
      "zulu",
      // Catch-All
      "[unk]",
    ];
    let recognizer = Recognizer::new_with_grammar(&model, 16000.0, grammar)
      .expect("Failed to create recognizer");

    Self { recognizer }
  }

  /// Transcribe one complete utterance of 16 kHz mono samples.
  pub fn transcribe_samples(
    &mut self,
    samples: &[i16],
  ) -> Result<String, String> {
    match self.recognizer.accept_waveform(samples) {
      // A push-to-talk clip has no trailing silence, so the decoder usually
      // stays `Running` and only surfaces the text via `final_result`.
      Ok(DecodingState::Running | DecodingState::Finalized) => {}
      Ok(DecodingState::Failed) => return Err("decode error".to_string()),
      Err(e) => return Err(format!("waveform error: {e}")),
    }

    // Also resets the recognizer for the next utterance.
    match self.recognizer.final_result() {
      vosk::CompleteResult::Single(single) if !single.text.is_empty() => {
        Ok(single.text.to_string())
      }
      _ => Err("no speech recognized".to_string()),
    }
  }
}
