//! Optional local models for voice and the Ask box.
//!
//! A fixed list, each file pinned to an exact Hugging Face commit and checked
//! by size and SHA-256 while it downloads. Nothing downloads until the user
//! presses Download, no account or key is used, and Delete removes the files.
//! The values below were read from Hugging Face by the "Check model files"
//! workflow; the download refuses anything that doesn't match them.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Speech,
    Ask,
    /// Reads answers aloud (Kokoro).
    ReadAloud,
}

pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub struct Model {
    pub id: &'static str,
    pub kind: Kind,
    pub name: &'static str,
    pub langs: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    pub note: &'static str,
    pub files: &'static [File],
}

impl Model {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Joins a pinned Hugging Face commit URL and a file name at compile time.
/// (Parakeet's repo history was rewritten upstream in Dec 2026 and the earlier
/// pinned commit is gone; the sizes and fingerprints below are the new commit's,
/// as Hugging Face's own file list gives them.)
macro_rules! parakeet {
    ($f:literal) => {
        concat!("https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/12905fe4f1766394867ef901b8ef4673a1f4fe2b", $f)
    };
}
macro_rules! moonshine {
    ($f:literal) => {
        concat!("https://huggingface.co/moonshine-ai/moonshine/resolve/48b4e427b587bcf67797a5be706d6ddc4a298149/onnx/merged/base/float", $f)
    };
}
macro_rules! kokoro {
    ($f:literal) => {
        concat!("https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231", $f)
    };
}
macro_rules! whisper {
    ($f:literal) => {
        concat!("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1", $f)
    };
}
macro_rules! qwen {
    ($f:literal) => {
        concat!("https://huggingface.co/Qwen/Qwen3-1.7B-GGUF/resolve/90862c4b9d2787eaed51d12237eafdfe7c5f6077", $f)
    };
}

pub const CATALOG: &[Model] = &[
    Model {
        id: "parakeet",
        kind: Kind::Speech,
        name: "Parakeet TDT 0.6B v3 (NVIDIA)",
        langs: "ENGLISH + 24 EUROPEAN LANGUAGES",
        license: "CC BY 4.0",
        license_url: "https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3",
        note: "BEST ACCURACY · NEEDS ABOUT 2 GB FREE MEMORY",
        files: &[
            File {
                name: "encoder-model.int8.onnx",
                url: parakeet!("/encoder-model.int8.onnx"),
                size: 636_386_400,
                sha256: "e8d4ad9e39f32d3fa75d7b688bd125fb9e4e471f84ef633254d8407982c80642",
            },
            File {
                name: "decoder_joint-model.int8.onnx",
                url: parakeet!("/decoder_joint-model.int8.onnx"),
                size: 30_045_854,
                sha256: "f47653b884df8e3ff8fb8153140398c2e3cbc76ef90d1265e2051041e6822c2c",
            },
            File {
                name: "nemo128.onnx",
                url: parakeet!("/nemo128.onnx"),
                size: 138_778,
                sha256: "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07",
            },
            File {
                name: "vocab.txt",
                url: parakeet!("/vocab.txt"),
                size: 93_939,
                sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
            },
            File {
                name: "config.json",
                url: parakeet!("/config.json"),
                size: 221,
                sha256: "eaab520009b972fb278a2ecdadb80661031aac7d14cda8b23b6a89eefe1ddd1c",
            },
        ],
    },
    Model {
        id: "moonshine",
        kind: Kind::Speech,
        name: "Moonshine Base (Useful Sensors)",
        langs: "ENGLISH ONLY",
        license: "MIT",
        license_url: "https://github.com/moonshine-ai/moonshine/blob/main/LICENSE",
        note: "SMALL AND FAST · GOOD FOR LOW-MEMORY COMPUTERS",
        files: &[
            File {
                name: "encoder_model.onnx",
                url: moonshine!("/encoder_model.onnx"),
                size: 80_818_781,
                sha256: "153e128e7abd64a74ee47f2c3f585c3171c4d46cbb368b032827934c4e01e779",
            },
            File {
                name: "decoder_model_merged.onnx",
                url: moonshine!("/decoder_model_merged.onnx"),
                size: 166_211_345,
                sha256: "58778763ca8438963190244d6b26572bdca2cedec56a4b91e828f3f2d69ef3c5",
            },
            File {
                name: "tokenizer.json",
                url: moonshine!("/tokenizer.json"),
                size: 3_761_751,
                sha256: "ad3a2ceb0e84e4da57451d86fa337f8116dcff5f5d106434f8aa0b0de89718b9",
            },
        ],
    },
    Model {
        id: "whisper",
        kind: Kind::Speech,
        name: "Whisper Base (OpenAI, whisper.cpp)",
        langs: "ABOUT 100 LANGUAGES",
        license: "MIT",
        license_url: "https://huggingface.co/ggerganov/whisper.cpp",
        note: "RUNS IN A SEPARATE HELPER PROGRAM · MANY LANGUAGES",
        files: &[File {
            name: "ggml-base.bin",
            url: whisper!("/ggml-base.bin"),
            size: 147_951_465,
            sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        }],
    },
    Model {
        id: "kokoro",
        kind: Kind::ReadAloud,
        name: "Kokoro 82M v1.0 (hexgrad), voice Heart",
        langs: "ENGLISH",
        license: "Apache-2.0 (model) · GPL-3.0 (eSpeak NG, built in)",
        license_url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX",
        note: "READS ANSWERS ALOUD ON THIS COMPUTER · USES ESPEAK NG (GPL-3.0)",
        files: &[
            File {
                name: "model_quantized.onnx",
                url: kokoro!("/onnx/model_quantized.onnx"),
                size: 92_361_116,
                sha256: "fbae9257e1e05ffc727e951ef9b9c98418e6d79f1c9b6b13bd59f5c9028a1478",
            },
            File {
                name: "af_heart.bin",
                url: kokoro!("/voices/af_heart.bin"),
                size: 522_240,
                sha256: "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b",
            },
        ],
    },
    Model {
        id: "qwen3-1.7b",
        kind: Kind::Ask,
        name: "Qwen3 1.7B (Alibaba Qwen)",
        langs: "MANY LANGUAGES",
        license: "Apache-2.0",
        license_url: "https://huggingface.co/Qwen/Qwen3-1.7B-GGUF",
        note: "ANSWERS OTHER QUESTIONS · MAY BE WRONG",
        files: &[File {
            name: "Qwen3-1.7B-Q8_0.gguf",
            url: qwen!("/Qwen3-1.7B-Q8_0.gguf"),
            size: 1_834_426_016,
            sha256: "061b54daade076b5d3362dac252678d17da8c68f07560be70818cace6590cb1a",
        }],
    },
];

pub fn find(id: &str) -> Option<&'static Model> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn dir(data: &Path, id: &str) -> PathBuf {
    data.join("models").join(id)
}

/// Every file is there at its full size (the hash was checked while downloading).
pub fn installed(data: &Path, m: &Model) -> bool {
    m.files.iter().all(|f| std::fs::metadata(dir(data, m.id).join(f.name)).is_ok_and(|md| md.len() == f.size && f.size > 0))
}

pub fn delete(data: &Path, m: &Model) -> Result<(), String> {
    let d = dir(data, m.id);
    if d.exists() {
        std::fs::remove_dir_all(&d).map_err(|e| format!("couldn't delete the model: {e}"))?;
    }
    Ok(())
}

/// The download in progress (one at a time) or the last error.
#[derive(Clone, Default, Debug, serde::Serialize)]
pub struct Progress {
    pub id: String,
    pub got: u64,
    pub total: u64,
    pub pct: f64,
    pub error: Option<String>,
    pub done: bool,
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

pub fn progress() -> Option<Progress> {
    PROGRESS.lock().ok().and_then(|p| p.clone())
}

fn set_progress(f: impl FnOnce(&mut Progress)) {
    if let Ok(mut p) = PROGRESS.lock() {
        if let Some(p) = p.as_mut() {
            f(p);
        }
    }
}

/// Starts a download in the background. Refuses a second one at the same time.
pub fn start_download(data: PathBuf, m: &'static Model) -> Result<(), String> {
    if !fits_cpu(m.id, crate::cpu::int8_speech_ok()) {
        return Err(not_here(m));
    }
    if m.files.iter().any(|f| f.size == 0 || f.sha256.len() != 64) {
        return Err("This model's files aren't pinned yet, so it can't be downloaded safely.".into());
    }
    {
        let mut p = PROGRESS.lock().map_err(|_| "busy")?;
        if p.as_ref().is_some_and(|p| !p.done && p.error.is_none()) {
            return Err("Another model is downloading. Wait for it to finish.".into());
        }
        *p = Some(Progress { id: m.id.into(), total: m.size(), ..Default::default() });
    }
    tokio::spawn(async move {
        let r = download(&data, m).await;
        set_progress(|p| match r {
            Ok(()) => {
                p.done = true;
                p.pct = 100.0;
            }
            Err(e) => {
                // In the log too, so a failed download says why where the program runs.
                eprintln!("Model download ({}) stopped: {e}", p.id);
                p.error = Some(e);
            }
        });
    });
    Ok(())
}

async fn download(data: &Path, m: &Model) -> Result<(), String> {
    let d = dir(data, m.id);
    tokio::fs::create_dir_all(&d).await.map_err(|e| format!("couldn't make the model folder: {e}"))?;
    let client = reqwest::Client::builder()
        .user_agent("northern-lights (personal dashboard; model download)")
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let mut before = 0u64;
    for f in m.files {
        let path = d.join(f.name);
        if std::fs::metadata(&path).is_ok_and(|md| md.len() == f.size) {
            before += f.size;
            set_progress(|p| p.got = before);
            continue;
        }
        let part = d.join(format!("{}.part", f.name));
        // A download that broke off picks up where it stopped: hash what's
        // already on disk and ask only for the rest.
        let (mut hash, mut got) = hash_part(&part, f.size).await;
        set_progress(|p| p.got = before + got);
        let mut req = client.get(f.url);
        if got > 0 {
            req = req.header("Range", format!("bytes={got}-"));
        }
        let res = req.send().await.map_err(|e| format!("couldn't reach Hugging Face: {}", crate::http::why(&e)))?;
        if !res.status().is_success() {
            return Err(format!("Hugging Face answered {} for {}", res.status().as_u16(), f.name));
        }
        let resumed = got > 0 && res.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let mut out = if resumed {
            tokio::fs::OpenOptions::new().append(true).open(&part).await
        } else {
            // A full answer starts the file again.
            hash = Sha256::new();
            got = 0;
            tokio::fs::File::create(&part).await
        }
        .map_err(|e| format!("couldn't write {}: {e}", f.name))?;
        let mut res = res;
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| format!("the download broke off ({}); press Download again to pick up where it stopped", crate::http::why(&e)))?
        {
            got += chunk.len() as u64;
            if got > f.size {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(format!("{} is bigger than expected; stopped", f.name));
            }
            hash.update(&chunk);
            tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await.map_err(|e| format!("couldn't write {}: {e}", f.name))?;
            let total = before + got;
            set_progress(|p| {
                p.got = total;
                p.pct = if p.total > 0 { total as f64 * 100.0 / p.total as f64 } else { 0.0 };
            });
        }
        tokio::io::AsyncWriteExt::flush(&mut out).await.ok();
        drop(out);
        let sum = hex(&hash.finalize());
        if got != f.size || sum != f.sha256 {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(format!("{} didn't match its fingerprint, so it was deleted", f.name));
        }
        tokio::fs::rename(&part, &path).await.map_err(|e| format!("couldn't save {}: {e}", f.name))?;
        before += f.size;
    }
    Ok(())
}

/// The hash and length of a part-downloaded file, to resume it. A part that is
/// missing, unreadable or longer than the whole file starts again from zero.
async fn hash_part(part: &Path, size: u64) -> (Sha256, u64) {
    use tokio::io::AsyncReadExt;
    let mut hash = Sha256::new();
    let Ok(mut f) = tokio::fs::File::open(part).await else { return (hash, 0) };
    let mut buf = vec![0u8; 1 << 20];
    let mut got = 0u64;
    loop {
        match f.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                hash.update(&buf[..n]);
                got += n as u64;
            }
            Err(_) => return (Sha256::new(), 0),
        }
    }
    if got >= size {
        return (Sha256::new(), 0);
    }
    (hash, got)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Which speech model is in use (a small text file next to the models).
pub fn active(data: &Path) -> Option<String> {
    let id = std::fs::read_to_string(data.join("models").join("active.txt")).ok()?;
    let id = id.trim().to_string();
    find(&id).filter(|m| m.kind == Kind::Speech && installed(data, m)).map(|m| m.id.to_string())
}

pub fn set_active(data: &Path, id: &str) -> Result<(), String> {
    let m = find(id).filter(|m| m.kind == Kind::Speech).ok_or("unknown model")?;
    if !fits_cpu(m.id, crate::cpu::int8_speech_ok()) {
        return Err(not_here(m));
    }
    if !installed(data, m) {
        return Err("Download it first.".into());
    }
    std::fs::create_dir_all(data.join("models")).map_err(|e| e.to_string())?;
    std::fs::write(data.join("models").join("active.txt"), id).map_err(|e| e.to_string())
}

/// Languages Parakeet v3 covers (ISO 639-1).
const PARAKEET_LANGS: &[&str] = &[
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt", "pl", "pt", "ro", "sk", "sl", "es",
    "sv", "ru", "uk",
];

/// The suggested speech model for this computer's memory, its processor and the
/// browser's language. `int8_ok` is false on x86 processors without VNNI, where
/// Parakeet's int8 files hear wrong words (see cpu.rs); Whisper (about 100
/// languages) takes its place there, or Moonshine for English on a small computer.
pub fn recommend(ram_gb: f64, lang: &str, int8_ok: bool) -> &'static str {
    let lang = lang.split(['-', '_']).next().filter(|l| !l.is_empty()).unwrap_or("en").to_lowercase();
    // Languages Parakeet doesn't cover use the browser's speech (it asks first).
    if !PARAKEET_LANGS.contains(&lang.as_str()) {
        "browser"
    } else if ram_gb > 0.0 && ram_gb < 6.0 && lang == "en" {
        "moonshine"
    } else if !int8_ok {
        "whisper"
    } else {
        "parakeet"
    }
}

/// Whether a speech model hears right on this processor. Only Parakeet's int8
/// files need VNNI on x86 (cpu.rs says why).
pub fn fits_cpu(id: &str, int8_ok: bool) -> bool {
    int8_ok || id != "parakeet"
}

/// Why a model is off on this computer, in plain words.
pub fn not_here(m: &Model) -> String {
    format!(
        "{} is off on this computer: its int8 files hear wrong words on this processor ({}), which lacks the VNNI instructions they need. Use Whisper (about 100 languages) or Moonshine (English) instead.",
        m.name,
        crate::cpu::describe()
    )
}

/// The speech model that will hear the next clip.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// Nothing installed (or nothing chosen).
    None,
    /// The chosen model.
    Use(String),
    /// The chosen model doesn't fit this processor, so another installed one is used.
    Instead { id: String, of: String },
    /// The chosen model doesn't fit this processor and no other is installed.
    Blocked(String),
}

/// Picks the model to use from the chosen one and those installed. A chosen model
/// that doesn't fit the processor gives way to Whisper, then Moonshine.
pub fn choose(chosen: Option<&str>, installed: &[&str], int8_ok: bool) -> Choice {
    let Some(c) = chosen else { return Choice::None };
    if fits_cpu(c, int8_ok) {
        return Choice::Use(c.to_string());
    }
    match ["whisper", "moonshine"].into_iter().find(|o| installed.contains(o) && fits_cpu(o, int8_ok)) {
        Some(o) => Choice::Instead { id: o.to_string(), of: c.to_string() },
        None => Choice::Blocked(c.to_string()),
    }
}

/// The choice for this computer, from the files on disk.
pub fn speech_choice(data: &Path) -> Choice {
    let installed: Vec<&str> = CATALOG.iter().filter(|m| m.kind == Kind::Speech && installed(data, m)).map(|m| m.id).collect();
    choose(active(data).as_deref(), &installed, crate::cpu::int8_speech_ok())
}

#[cfg_attr(not(feature = "voice"), allow(dead_code))]
/// The speech row in Feed Health: which model hears the mic, and why when it isn't the one chosen.
pub fn speech_status(data: &Path) -> globe_core::model::SourceStatus {
    let name = |id: &str| find(id).map(|m| m.name).unwrap_or("?");
    let cpu = crate::cpu::describe();
    let parakeet_off = if crate::cpu::int8_speech_ok() {
        String::new()
    } else {
        " Parakeet is off here: its int8 files hear wrong words on processors without VNNI.".to_string()
    };
    let (status, note) = match speech_choice(data) {
        Choice::None => ("off", format!("No local speech model chosen yet (Voice and Ask in Tools). Processor: {cpu}.{parakeet_off}")),
        Choice::Use(id) => ("ok", format!("Using {}. Processor: {cpu}.{parakeet_off}", name(&id))),
        Choice::Instead { id, of } => {
            ("ok", format!("Using {} instead of {}, which hears wrong words on this processor ({cpu}, no VNNI).", name(&id), name(&of)))
        }
        Choice::Blocked(of) => (
            "error",
            format!("{} hears wrong words on this processor ({cpu}, no VNNI). Download Whisper or Moonshine in Voice and Ask.", name(&of)),
        ),
    };
    globe_core::model::SourceStatus {
        label: "Speech to text (on this computer)".into(),
        status: status.into(),
        note,
        group: "on this computer".into(),
        ..Default::default()
    }
}

pub fn status_json(data: &Path, kind: Kind, built: bool, ram_gb: f64, lang: &str) -> serde_json::Value {
    let dl = progress().filter(|p| find(&p.id).is_some_and(|m| m.kind == kind) && !p.done);
    let models: Vec<serde_json::Value> = CATALOG
        .iter()
        .filter(|m| m.kind == kind)
        .map(|m| {
            serde_json::json!({
                "id": m.id, "name": m.name, "langs": m.langs, "license": m.license, "license_url": m.license_url,
                "note": m.note, "size_mb": (m.size() as f64 / 1_048_576.0).round(), "installed": installed(data, m),
                "pinned": m.files.iter().all(|f| f.size > 0 && f.sha256.len() == 64),
            })
        })
        .collect();
    match kind {
        Kind::Speech => {
            let int8_ok = crate::cpu::int8_speech_ok();
            // "active" is the model that hears the mic; "chosen" the one picked in the
            // settings, which differs when it doesn't fit this processor.
            let (using, instead_of) = match speech_choice(data) {
                Choice::Use(id) => (id, String::new()),
                Choice::Instead { id, of } => (id, of),
                Choice::Blocked(of) => (String::new(), of),
                Choice::None => (String::new(), String::new()),
            };
            let models: Vec<serde_json::Value> = models
                .into_iter()
                .map(|mut v| {
                    let id = v["id"].as_str().unwrap_or("").to_string();
                    let fits = fits_cpu(&id, int8_ok);
                    v["fits"] = fits.into();
                    v["why"] = if fits { String::new() } else { find(&id).map(not_here).unwrap_or_default() }.into();
                    v
                })
                .collect();
            serde_json::json!({
                "built": built,
                "ready": built && !using.is_empty(),
                "active": using,
                "instead_of": instead_of,
                "recommended": recommend(ram_gb, lang, int8_ok),
                "hardware": if ram_gb > 0.0 { format!("THIS COMPUTER HAS ABOUT {ram_gb:.0} GB OF MEMORY.") } else { String::new() },
                "cpu": crate::cpu::describe(),
                "int8_ok": int8_ok,
                "cpu_note": if int8_ok { String::new() } else {
                    "THIS PROCESSOR LACKS VNNI, SO PARAKEET IS OFF HERE: ITS INT8 FILES HEAR WRONG WORDS ON SUCH PROCESSORS. WHISPER AND MOONSHINE WORK.".to_string()
                },
                "models": models,
                "downloading": dl,
            })
        }
        Kind::Ask | Kind::ReadAloud => {
            let m = &CATALOG.iter().find(|m| m.kind == kind).expect("model of this kind");
            let inst = installed(data, m);
            serde_json::json!({
                "built": built, "ready": built && inst, "installed": inst, "id": m.id, "name": m.name,
                "license": m.license, "license_url": m.license_url, "size_mb": (m.size() as f64 / 1_048_576.0).round(),
                "downloading": dl,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_url_is_https_and_pinned_to_a_commit() {
        for m in CATALOG {
            for f in m.files {
                assert!(f.url.starts_with("https://huggingface.co/"), "{}", f.url);
                assert!(f.url.contains("/resolve/") && f.url.ends_with(f.name), "{}", f.url);
                assert!(f.size > 0 && f.sha256.len() == 64, "{}", f.name);
            }
        }
    }

    #[test]
    fn recommends_by_language_and_memory() {
        assert_eq!(recommend(16.0, "en-US", true), "parakeet");
        assert_eq!(recommend(4.0, "en-US", true), "moonshine");
        assert_eq!(recommend(4.0, "de-DE", true), "parakeet");
        assert_eq!(recommend(16.0, "ja", true), "browser");
        assert_eq!(recommend(16.0, "", true), "parakeet");
    }

    #[test]
    fn no_parakeet_on_x86_without_vnni() {
        assert_eq!(recommend(16.0, "en-US", false), "whisper");
        assert_eq!(recommend(16.0, "de-DE", false), "whisper");
        assert_eq!(recommend(4.0, "en-US", false), "moonshine");
        assert_eq!(recommend(4.0, "de-DE", false), "whisper");
        assert_eq!(recommend(16.0, "ja", false), "browser");
        assert!(fits_cpu("parakeet", true) && !fits_cpu("parakeet", false));
        assert!(fits_cpu("moonshine", false) && fits_cpu("whisper", false));
    }

    #[test]
    fn a_chosen_parakeet_gives_way_without_vnni() {
        assert_eq!(choose(None, &["whisper"], false), Choice::None);
        assert_eq!(choose(Some("parakeet"), &["parakeet"], true), Choice::Use("parakeet".into()));
        assert_eq!(choose(Some("moonshine"), &["moonshine"], false), Choice::Use("moonshine".into()));
        assert_eq!(
            choose(Some("parakeet"), &["parakeet", "moonshine", "whisper"], false),
            Choice::Instead { id: "whisper".into(), of: "parakeet".into() }
        );
        assert_eq!(
            choose(Some("parakeet"), &["parakeet", "moonshine"], false),
            Choice::Instead { id: "moonshine".into(), of: "parakeet".into() }
        );
        assert_eq!(choose(Some("parakeet"), &["parakeet"], false), Choice::Blocked("parakeet".into()));
    }

    #[tokio::test]
    async fn a_broken_download_resumes_from_its_part() {
        let dir = std::env::temp_dir().join(format!("gd-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("m.bin.part");
        let (_, got) = hash_part(&part, 10).await;
        assert_eq!(got, 0, "no part yet");
        std::fs::write(&part, b"abc").unwrap();
        let (mut h, got) = hash_part(&part, 10).await;
        assert_eq!(got, 3);
        h.update(b"def");
        assert_eq!(hex(&h.finalize()), hex(&Sha256::digest(b"abcdef")), "the rest hashes on from the part");
        let (_, got) = hash_part(&part, 3).await;
        assert_eq!(got, 0, "a part as long as the file starts again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hashes_look_right() {
        assert_eq!(hex(&Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
