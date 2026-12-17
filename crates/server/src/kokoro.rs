//! Reads answers aloud on this computer (built with `--features kokoro`).
//!
//! Kokoro 82M v1.0 (Apache-2.0) runs through ONNX Runtime. Kokoro needs the
//! sounds of the words (phonemes), not letters; eSpeak NG turns English text
//! into those. eSpeak NG is GPL-3.0-or-later, and this uses its pure Rust
//! port (the espeak-ng crate), so a copy built with this feature is GPL-3.0
//! as a whole. CREDITS.md and the Credits panel say so.
//!
//! Text in, a 24 kHz mono WAV file out. Nothing is saved.

use crate::models;
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const RATE: u32 = 24_000;
/// Kokoro takes at most 510 sound tokens per call (512 with the two pads).
const MAX_TOKENS: usize = 500;
const STYLE: usize = 256;

/// Kokoro v1.0's sound alphabet: each character's id, from the model's
/// tokenizer.json (onnx-community/Kokoro-82M-v1.0-ONNX, model.vocab).
const VOCAB: &[(char, i64)] = &[
    ('$', 0),
    (';', 1),
    (':', 2),
    (',', 3),
    ('.', 4),
    ('!', 5),
    ('?', 6),
    ('\u{2014}', 9),
    ('\u{2026}', 10),
    ('"', 11),
    ('(', 12),
    (')', 13),
    ('\u{201C}', 14),
    ('\u{201D}', 15),
    (' ', 16),
    ('\u{0303}', 17),
    ('\u{02A3}', 18),
    ('\u{02A5}', 19),
    ('\u{02A6}', 20),
    ('\u{02A8}', 21),
    ('\u{1D5D}', 22),
    ('\u{AB67}', 23),
    ('A', 24),
    ('I', 25),
    ('O', 31),
    ('Q', 33),
    ('S', 35),
    ('T', 36),
    ('W', 39),
    ('Y', 41),
    ('\u{1D4A}', 42),
    ('a', 43),
    ('b', 44),
    ('c', 45),
    ('d', 46),
    ('e', 47),
    ('f', 48),
    ('h', 50),
    ('i', 51),
    ('j', 52),
    ('k', 53),
    ('l', 54),
    ('m', 55),
    ('n', 56),
    ('o', 57),
    ('p', 58),
    ('q', 59),
    ('r', 60),
    ('s', 61),
    ('t', 62),
    ('u', 63),
    ('v', 64),
    ('w', 65),
    ('x', 66),
    ('y', 67),
    ('z', 68),
    ('\u{0251}', 69),
    ('\u{0250}', 70),
    ('\u{0252}', 71),
    ('\u{00E6}', 72),
    ('\u{03B2}', 75),
    ('\u{0254}', 76),
    ('\u{0255}', 77),
    ('\u{00E7}', 78),
    ('\u{0256}', 80),
    ('\u{00F0}', 81),
    ('\u{02A4}', 82),
    ('\u{0259}', 83),
    ('\u{025A}', 85),
    ('\u{025B}', 86),
    ('\u{025C}', 87),
    ('\u{025F}', 90),
    ('\u{0261}', 92),
    ('\u{0265}', 99),
    ('\u{0268}', 101),
    ('\u{026A}', 102),
    ('\u{029D}', 103),
    ('\u{026F}', 110),
    ('\u{0270}', 111),
    ('\u{014B}', 112),
    ('\u{0273}', 113),
    ('\u{0272}', 114),
    ('\u{0274}', 115),
    ('\u{00F8}', 116),
    ('\u{0278}', 118),
    ('\u{03B8}', 119),
    ('\u{0153}', 120),
    ('\u{0279}', 123),
    ('\u{027E}', 125),
    ('\u{027B}', 126),
    ('\u{0281}', 128),
    ('\u{027D}', 129),
    ('\u{0282}', 130),
    ('\u{0283}', 131),
    ('\u{0288}', 132),
    ('\u{02A7}', 133),
    ('\u{028A}', 135),
    ('\u{028B}', 136),
    ('\u{028C}', 138),
    ('\u{0263}', 139),
    ('\u{0264}', 140),
    ('\u{03C7}', 142),
    ('\u{028E}', 143),
    ('\u{0292}', 147),
    ('\u{0294}', 148),
    ('\u{02C8}', 156),
    ('\u{02CC}', 157),
    ('\u{02D0}', 158),
    ('\u{02B0}', 162),
    ('\u{02B2}', 164),
    ('\u{2193}', 169),
    ('\u{2192}', 171),
    ('\u{2197}', 172),
    ('\u{2198}', 173),
    ('\u{1D7B}', 177),
];

fn token(c: char) -> Option<i64> {
    VOCAB.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)
}

struct Loaded {
    session: Session,
    /// The voice: one 256-number style row per input length.
    voice: Vec<f32>,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);
static ESPEAK_DATA: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// Writes eSpeak NG's English data next to the models once, and points eSpeak at it.
fn espeak_ready(data: &Path) -> Result<(), String> {
    ESPEAK_DATA
        .get_or_init(|| {
            let dir = data.join("models").join("espeak-ng-data");
            std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the eSpeak NG folder: {e}"))?;
            espeak_ng::install_bundled_language(&dir, "en").map_err(|e| format!("couldn't set up eSpeak NG: {e}"))?;
            // eSpeak NG reads its data folder from this setting.
            std::env::set_var("ESPEAK_DATA_PATH", &dir);
            Ok(dir)
        })
        .as_ref()
        .map(|_| ())
        .map_err(|e| e.clone())
}

fn load(data: &Path) -> Result<Loaded, String> {
    let m = models::find("kokoro").ok_or("no voice model")?;
    if !models::installed(data, m) {
        return Err("The Kokoro voice isn't downloaded yet. Open Voice and Ask in Tools.".into());
    }
    let dir = models::dir(data, m.id);
    let session = Session::builder()
        .and_then(|mut b| b.commit_from_file(dir.join("model_quantized.onnx")))
        .map_err(|e| format!("couldn't load the Kokoro voice: {e}"))?;
    let raw = std::fs::read(dir.join("af_heart.bin")).map_err(|e| format!("couldn't read the voice file: {e}"))?;
    if raw.len() % (STYLE * 4) != 0 || raw.is_empty() {
        return Err("the voice file is the wrong size".into());
    }
    let voice = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    Ok(Loaded { session, voice })
}

/// eSpeak's English sounds into the spelling Kokoro was trained on (as in
/// Kokoro's own G2P, misaki): two-letter vowels become one letter, and so on.
fn to_kokoro(ipa: &str) -> String {
    let mut s = ipa.replace(['\u{0361}', '^'], "");
    for (a, b) in [
        ("ʔn\u{0329}", "ʔn"),
        ("aɪ", "I"),
        ("aʊ", "W"),
        ("dʒ", "ʤ"),
        ("eɪ", "A"),
        ("tʃ", "ʧ"),
        ("ɔɪ", "Y"),
        ("oʊ", "O"),
        ("əʊ", "O"),
        ("ɚ", "əɹ"),
        ("ɝ", "ɜɹ"),
        ("r", "ɹ"),
        ("x", "k"),
        ("ç", "k"),
        ("ɐ", "ə"),
        ("ɬ", "l"),
        ("\u{0329}", ""),
        ("ː", ""),
    ] {
        s = s.replace(a, b);
    }
    s
}

/// Splits text at sentence ends so each piece stays under Kokoro's limit.
fn pieces(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | ';' | '\n') && cur.trim().len() > 1 {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

fn phonemes(text: &str) -> Result<Vec<i64>, String> {
    let ipa = espeak_ng::text_to_ipa("en-us", text)
        .or_else(|_| espeak_ng::text_to_ipa("en", text))
        .map_err(|e| format!("eSpeak NG couldn't read that: {e}"))?;
    let mut ids: Vec<i64> = to_kokoro(&ipa).chars().filter_map(token).collect();
    // Keep the sentence's own ending, which shapes how it is said.
    if let Some(end) = text.trim_end().chars().last().filter(|c| matches!(c, '.' | '!' | '?')).and_then(token) {
        if ids.last() != Some(&end) {
            ids.push(end);
        }
    }
    ids.truncate(MAX_TOKENS);
    Ok(ids)
}

fn run(l: &mut Loaded, ids: &[i64]) -> Result<Vec<f32>, String> {
    let rows = l.voice.len() / STYLE;
    let row = ids.len().min(rows.saturating_sub(1));
    let style = l.voice[row * STYLE..(row + 1) * STYLE].to_vec();
    let mut padded = Vec::with_capacity(ids.len() + 2);
    padded.push(0);
    padded.extend_from_slice(ids);
    padded.push(0);
    let n = padded.len();
    let e = |e: ort::Error| format!("Kokoro voice error: {e}");
    let input_ids = Tensor::from_array(([1usize, n], padded)).map_err(e)?;
    let style = Tensor::from_array(([1usize, STYLE], style)).map_err(e)?;
    let speed = Tensor::from_array(([1usize], vec![1.0f32])).map_err(e)?;
    let out = l.session.run(ort::inputs!["input_ids" => input_ids, "style" => style, "speed" => speed]).map_err(e)?;
    let (_, audio) = out[0].try_extract_tensor::<f32>().map_err(e)?;
    Ok(audio.iter().map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 }).collect())
}

/// Text to a WAV file. Blocking: call from spawn_blocking.
pub fn speak(data: &Path, text: &str) -> Result<Vec<u8>, String> {
    espeak_ready(data)?;
    let mut slot = crate::util::lock_fresh(&LOADED);
    crate::idle::used(crate::idle::Model::Speak);
    if slot.is_none() {
        *slot = Some(load(data)?);
    }
    let l = slot.as_mut().expect("loaded");
    let mut samples = Vec::new();
    for p in pieces(text) {
        let ids = phonemes(&p)?;
        if ids.is_empty() {
            continue;
        }
        samples.extend(run(l, &ids)?);
        // A short breath between sentences.
        samples.extend(std::iter::repeat(0.0).take(RATE as usize / 8));
    }
    if samples.is_empty() {
        return Err("nothing to read aloud".into());
    }
    Ok(wav(&samples))
}

/// 16-bit mono WAV.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
    }
    b
}

/// Forgets the loaded voice (after a delete).
pub fn unload() {
    if let Ok(mut s) = LOADED.lock() {
        *s = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vowels_become_kokoro_letters() {
        assert_eq!(to_kokoro("hˈeɪ"), "hˈA");
        assert_eq!(to_kokoro("tʃˈaɪnə"), "ʧˈInə");
    }

    #[test]
    fn sentences_split() {
        assert_eq!(pieces("One. Two!  Three"), vec!["One.", "Two!", "Three"]);
    }

    #[test]
    fn vocab_ids_are_unique() {
        let mut ids: Vec<i64> = VOCAB.iter().map(|(_, v)| *v).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), VOCAB.len());
    }

    #[test]
    fn wav_header_adds_up() {
        let w = wav(&[0.0, 0.5]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 4);
    }

    #[test]
    fn english_turns_into_sounds() {
        espeak_ready(&std::env::temp_dir().join("globe-kokoro-test")).unwrap();
        let ids = phonemes("Hello world.").unwrap();
        assert!(ids.len() > 4, "{ids:?}");
    }
}
