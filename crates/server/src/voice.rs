//! Speech to text on this computer (built with `--features voice`).
//! Parakeet and Moonshine run through ONNX Runtime via the transcribe-rs crate
//! (MIT). Whisper runs in a separate helper program (northern-lights-whisper, from
//! crates/whisper-helper), because whisper.cpp and llama.cpp (the Ask model) both carry
//! their own copy of ggml and can't be linked into one program. Audio arrives as 16 kHz
//! mono f32 from the page, is turned into text here (or piped to the helper), and is never saved.

use crate::models;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use transcribe_rs::onnx::moonshine::{MoonshineModel, MoonshineParams, MoonshineVariant};
use transcribe_rs::onnx::parakeet::{ParakeetModel, ParakeetParams};
use transcribe_rs::onnx::Quantization;

enum Engine {
    Parakeet(ParakeetModel),
    Moonshine(MoonshineModel),
}

/// Whisper's first use has been logged (it runs in a fresh helper each time).
static WHISPER_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    let id = match models::speech_choice(data) {
        models::Choice::None => return Err("No speech model is installed yet. Open Voice and Ask in Tools.".into()),
        models::Choice::Use(id) => id,
        // Parakeet's int8 files hear wrong words on x86 processors without VNNI (cpu.rs).
        models::Choice::Instead { id, .. } => id,
        models::Choice::Blocked(of) => return Err(models::find(&of).map(models::not_here).unwrap_or_default()),
    };
    if id == "whisper" {
        if !WHISPER_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            println!("Speech model in use: whisper (processor: {})", crate::cpu::describe());
        }
        // The helper is a fresh process each time; one quick retry covers a start that went wrong.
        return whisper(data, samples, lang).or_else(|e| {
            eprintln!("whisper, trying once more: {e}");
            whisper(data, samples, lang)
        });
    }
    let mut slot = crate::util::lock_fresh(&LOADED);
    crate::idle::used(crate::idle::Model::Voice);
    if slot.as_ref().map(|(i, _)| i != &id).unwrap_or(true) {
        *slot = None;
        *slot = Some((id.clone(), load(data, &id)?));
        println!("Speech model loaded: {id} (processor: {})", crate::cpu::describe());
    }
    let (_, engine) = slot.as_mut().expect("loaded");
    let e = |e: transcribe_rs::TranscribeError| format!("speech model error: {e}");
    let r = match engine {
        Engine::Parakeet(m) => m.transcribe_with(&steady(samples), &ParakeetParams::default()).map_err(e)?,
        Engine::Moonshine(m) => m.transcribe_with(&steady(samples), &MoonshineParams::default()).map_err(e)?,
    };
    Ok(r.text.trim().to_string())
}

/// Short clips that start or stop right at the first or last word, or quiet speech,
/// make both local models miss words (Moonshine garbles them; Parakeet can give back
/// nothing at all, as it once did in CI for a flat synthetic voice). So both get a
/// little silence on each side and quiet speech lifted to a steady level (at most 8x,
/// so background hiss isn't blown up).
fn steady(samples: &[f32]) -> Vec<f32> {
    let pad = 16_000 / 4; // a quarter second at 16 kHz
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let gain = if peak > 0.0 { (0.9 / peak).clamp(1.0, 8.0) } else { 1.0 };
    let mut out = Vec::with_capacity(samples.len() + 2 * pad);
    out.resize(pad, 0.0);
    out.extend(samples.iter().map(|s| (s * gain).clamp(-1.0, 1.0)));
    out.resize(out.len() + pad, 0.0);
    out
}

/// The longest the Whisper helper may take for one clip (30 seconds of audio
/// takes a few seconds on an ordinary laptop; loading the model is most of it).
const WHISPER_LIMIT: Duration = Duration::from_secs(120);

/// Where the Whisper helper sits: next to this program.
fn helper_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("couldn't find this program: {e}"))?;
    let dir = exe.parent().ok_or("couldn't find this program's folder")?;
    let at = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    // Folders unpacked before the rename still hold the helper under its old name.
    let old = at("globe-whisper");
    let new = at("northern-lights-whisper");
    Ok(if !new.is_file() && old.is_file() { old } else { new })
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
        return Err("The Whisper helper (northern-lights-whisper) isn't next to this program. It comes with the full download.".into());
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
    // Read its output on their own threads while the audio goes in, so neither
    // side can wait on a full pipe, and stop it if it runs past the time limit.
    let reader = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            b
        })
    };
    let out_t = reader(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err_t = reader(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let bytes: Vec<u8> = samples.iter().flat_map(|f| f.to_le_bytes()).collect();
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(e) = stdin.write_all(&bytes) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("couldn't send audio to the Whisper helper: {e}"));
        }
    }
    let deadline = Instant::now() + WHISPER_LIMIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "Whisper took longer than {} seconds, so it was stopped. Try a shorter clip.",
                    WHISPER_LIMIT.as_secs()
                ));
            }
            Err(e) => return Err(format!("Whisper helper error: {e}")),
        }
    };
    let out = std::process::Output { status, stdout: out_t.join().unwrap_or_default(), stderr: err_t.join().unwrap_or_default() };
    if !out.status.success() {
        // whisper.cpp logs its loading steps first, so the reason is at the end.
        let msg = String::from_utf8_lossy(&out.stderr);
        let last: Vec<&str> = msg.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let tail = last[last.len().saturating_sub(2)..].join(" / ");
        let tail: String = tail.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("Whisper helper error ({}): {tail}", out.status));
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
    #[test]
    fn clips_get_padding_and_a_steady_level() {
        let quiet = vec![0.1f32; 16_000];
        let out = super::steady(&quiet);
        assert_eq!(out.len(), 16_000 + 2 * 4_000);
        assert_eq!(out[0], 0.0);
        assert!((out[4_000] - 0.8).abs() < 1e-6, "quiet speech is lifted, capped at 8x");
        let loud = vec![0.95f32; 100];
        assert!(super::steady(&loud).iter().all(|s| s.abs() <= 0.95 + 1e-6));
    }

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
