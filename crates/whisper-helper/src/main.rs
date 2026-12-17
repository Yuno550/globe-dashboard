//! northern-lights-whisper: a small helper program that turns speech into text with Whisper.
//!
//! The main program can't link whisper.cpp, because the Ask model (llama.cpp) carries
//! its own copy of ggml. So the main program starts this helper when Whisper is the
//! chosen speech model, writes 16 kHz mono f32 little-endian samples to its stdin,
//! and reads the words back from stdout. Nothing is saved to disk.
//!
//! Usage: northern-lights-whisper <path to ggml model> <language code or "auto">

use std::io::{Read, Write};

// ggml's CPU code reads the Windows registry to name the processor, so the
// helper has to link the Windows library that provides those calls.
#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {}
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Longest clip accepted: 60 seconds at 16 kHz.
const MAX_SAMPLES: usize = 16_000 * 60;

fn main() {
    match run() {
        Ok(text) => {
            let mut out = std::io::stdout();
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<String, String> {
    let mut args = std::env::args().skip(1);
    let model = args.next().ok_or("missing model path")?;
    let lang = args.next().unwrap_or_else(|| "auto".into());
    if !lang_ok(&lang) {
        return Err("bad language code".into());
    }
    let mut raw = Vec::new();
    std::io::stdin().read_to_end(&mut raw).map_err(|e| format!("couldn't read audio: {e}"))?;
    let samples = to_samples(&raw)?;
    if samples.is_empty() {
        return Ok(String::new());
    }
    let ctx =
        WhisperContext::new_with_params(&model, WhisperContextParameters::default()).map_err(|e| format!("couldn't load Whisper: {e}"))?;
    let mut state = ctx.create_state().map_err(|e| format!("Whisper error: {e}"))?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(if lang == "auto" { "auto" } else { lang.as_str() }));
    params.set_translate(false);
    params.set_no_context(true);
    params.set_single_segment(false);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    state.full(params, &samples).map_err(|e| format!("Whisper error: {e}"))?;
    let n = state.full_n_segments().map_err(|e| format!("Whisper error: {e}"))?;
    let mut text = String::new();
    for i in 0..n {
        let piece = state.full_get_segment_text(i).map_err(|e| format!("Whisper error: {e}"))?;
        text.push_str(&piece);
    }
    Ok(text.trim().to_string())
}

/// Only plain language codes ("en", "fr", "yue") or "auto" go to Whisper.
fn lang_ok(l: &str) -> bool {
    l == "auto" || ((2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()))
}

fn to_samples(raw: &[u8]) -> Result<Vec<f32>, String> {
    if raw.len() % 4 != 0 {
        return Err("audio length isn't whole samples".into());
    }
    if raw.len() / 4 > MAX_SAMPLES {
        return Err("clip is longer than 60 seconds".into());
    }
    Ok(raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes() {
        assert!(lang_ok("en") && lang_ok("auto") && lang_ok("yue"));
        assert!(!lang_ok("") && !lang_ok("EN") && !lang_ok("en-us") && !lang_ok("--help"));
    }

    #[test]
    fn samples_from_bytes() {
        let raw: Vec<u8> = [0.5f32, -1.0].iter().flat_map(|f| f.to_le_bytes()).collect();
        assert_eq!(to_samples(&raw).unwrap(), vec![0.5, -1.0]);
        assert!(to_samples(&[0, 1, 2]).is_err());
    }
}
