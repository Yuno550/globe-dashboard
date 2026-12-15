//! Speech to text on this computer (built with `--features voice`).
//! Parakeet and Moonshine run through ONNX Runtime, Whisper through
//! whisper.cpp, all via the transcribe-rs crate (MIT). Audio arrives as 16 kHz
//! mono f32 from the page, is turned into text here, and is never saved.

use crate::models;
use std::path::Path;
use std::sync::Mutex;
use transcribe_rs::onnx::moonshine::{MoonshineModel, MoonshineParams, MoonshineVariant};
use transcribe_rs::onnx::parakeet::{ParakeetModel, ParakeetParams};
use transcribe_rs::onnx::Quantization;
use transcribe_rs::whisper_cpp::{WhisperEngine, WhisperInferenceParams};

enum Engine {
    Parakeet(ParakeetModel),
    Moonshine(MoonshineModel),
    Whisper(WhisperEngine),
}

/// The loaded model and its id. Loading takes a few seconds, so it's kept.
static LOADED: Mutex<Option<(String, Engine)>> = Mutex::new(None);

fn load(data: &Path, id: &str) -> Result<Engine, String> {
    let dir = models::dir(data, id);
    let e = |e: transcribe_rs::TranscribeError| format!("couldn't load the speech model: {e}");
    Ok(match id {
        "parakeet" => Engine::Parakeet(ParakeetModel::load(&dir, &Quantization::Int8).map_err(e)?),
        "moonshine" => Engine::Moonshine(MoonshineModel::load(&dir, MoonshineVariant::Base, &Quantization::default()).map_err(e)?),
        "whisper" => Engine::Whisper(WhisperEngine::load(&dir.join("ggml-small-q5_1.bin")).map_err(e)?),
        _ => return Err("unknown speech model".into()),
    })
}

/// Turns 16 kHz mono samples into text. Blocking: call from spawn_blocking.
pub fn transcribe(data: &Path, samples: &[f32], lang: &str) -> Result<String, String> {
    let id = models::active(data).ok_or("No speech model is installed yet. Open Voice and Ask in Tools.")?;
    let mut slot = LOADED.lock().map_err(|_| "speech model busy")?;
    if slot.as_ref().map(|(i, _)| i != &id).unwrap_or(true) {
        *slot = None;
        *slot = Some((id.clone(), load(data, &id)?));
    }
    let (_, engine) = slot.as_mut().expect("loaded");
    let e = |e: transcribe_rs::TranscribeError| format!("speech model error: {e}");
    let r = match engine {
        Engine::Parakeet(m) => m.transcribe_with(samples, &ParakeetParams::default()).map_err(e)?,
        Engine::Moonshine(m) => m.transcribe_with(samples, &MoonshineParams::default()).map_err(e)?,
        Engine::Whisper(m) => {
            let lang = lang.split(['-', '_']).next().unwrap_or("").to_lowercase();
            let p = WhisperInferenceParams { language: (!lang.is_empty()).then_some(lang), ..Default::default() };
            m.transcribe_with(samples, &p).map_err(e)?
        }
    };
    Ok(r.text.trim().to_string())
}

/// Forgets the loaded model (after a delete or a switch).
pub fn unload() {
    if let Ok(mut s) = LOADED.lock() {
        *s = None;
    }
}
