//! Speech to text on this computer (built with `--features voice`).
//! Parakeet and Moonshine run through ONNX Runtime via the transcribe-rs crate
//! (MIT). Whisper runs in a separate helper program (globe-whisper, from
//! crates/whisper-helper), because whisper.cpp and llama.cpp (the Ask model) both carry
//! their own copy of ggml and can't be linked into one program. Audio arrives as 16 kHz
//! mono f32 from the page, is turned into text here (or piped to the helper), and is never saved.

use crate::models;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use transcribe_rs::onnx::moonshine::{MoonshineModel, MoonshineParams, MoonshineVariant};
use transcribe_rs::onnx::parakeet::{ParakeetModel, ParakeetParams};
use transcribe_rs::onnx::Quantization;

enum Engine {
    Parakeet(ParakeetModel),
    Moonshine(MoonshineModel),
}

/// The loaded model and its id. Loading takes a few seconds, so it's kept.
static LOADED: Mutex<Option<(String, Engine)>> = Mutex::new(None);

fn load(data: &Path, id: &str) -> Result<Engine, String> {
    let dir = models::dir(data, id);
    let e = |e: transcribe_rs::TranscribeError| format!("couldn't load the speech model: {e}");
    Ok(match id {
        "parakeet" => Engine::Parakeet(ParakeetModel::load(&dir, &Quantization::Int8).map_err(e)?),
        "moonshine" => Engine::Moonshine(MoonshineModel::load(&dir, MoonshineVariant::Base, &Quantization::default()).map_err(e)?),
        _ => return Err("unknown speech model".into()),
    })
}

/// Turns 16 kHz mono samples into text. Blocking: call from spawn_blocking.
pub fn transcribe(data: &Path, samples: &[f32], lang: &str) -> Result<String, String> {
    let id = models::active(data).ok_or("No speech model is installed yet. Open Voice and Ask in Tools.")?;
    if id == "whisper" {
        return whisper(data, samples, lang);
    }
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
    };
    Ok(r.text.trim().to_string())
}

/// Where the Whisper helper sits: next to this program.
fn helper_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("couldn't find this program: {e}"))?;
    let dir = exe.parent().ok_or("couldn't find this program's folder")?;
    Ok(dir.join(format!("globe-whisper{}", std::env::consts::EXE_SUFFIX)))
}

/// Only plain language codes go to the helper; anything else means "auto".
fn whisper_lang(l: &str) -> String {
    let l = l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    if (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()) {
        l
    } else {
        "auto".into()
    }
}

/// Runs Whisper in the helper program: samples go in on stdin, words come back on stdout.
fn whisper(data: &Path, samples: &[f32], lang: &str) -> Result<String, String> {
    let helper = helper_path()?;
    if !helper.is_file() {
        return Err("The Whisper helper (globe-whisper) isn't next to this program. It comes with the full download.".into());
    }
    let model = models::dir(data, "whisper").join("ggml-base.bin");
    if !model.is_file() {
        return Err("Whisper isn't downloaded yet. Open Voice and Ask in Tools.".into());
    }
    let mut child = Command::new(&helper)
        .arg(&model)
        .arg(whisper_lang(lang))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't start the Whisper helper: {e}"))?;
    let bytes: Vec<u8> = samples.iter().flat_map(|f| f.to_le_bytes()).collect();
    {
        let mut stdin = child.stdin.take().ok_or("couldn't talk to the Whisper helper")?;
        stdin.write_all(&bytes).map_err(|e| format!("couldn't send audio to the Whisper helper: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("Whisper helper error: {e}"))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Whisper helper error: {}", msg.trim().chars().take(200).collect::<String>()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Forgets the loaded model (after a delete or a switch).
pub fn unload() {
    if let Ok(mut s) = LOADED.lock() {
        *s = None;
    }
}

#[cfg(test)]
mod tests {
    use super::whisper_lang;

    #[test]
    fn languages_for_whisper() {
        assert_eq!(whisper_lang("en"), "en");
        assert_eq!(whisper_lang("en-US"), "en");
        assert_eq!(whisper_lang("pt_BR"), "pt");
        assert_eq!(whisper_lang(""), "auto");
        assert_eq!(whisper_lang("--x"), "auto");
    }
}
