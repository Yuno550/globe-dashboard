//! Layer 2 of the Ask box (built with `--features ask`): a small model that
//! runs inside this program through llama.cpp (llama-cpp-2 crate, MIT or
//! Apache-2.0). No internet, no keys. Answers are plain text and the page
//! always marks them "may be wrong".

use crate::models;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();
static MODEL: Mutex<Option<LlamaModel>> = Mutex::new(None);

const SYSTEM: &str = "You are Northern Lights and answer questions for a live world map. Reply in one to three short plain sentences, no lists, no markdown. \
If you are not sure, say you don't know. Never give instructions to run code or visit links.";
const MAX_TOKENS: i32 = 160;

fn backend() -> Result<&'static LlamaBackend, String> {
    if let Some(b) = BACKEND.get() {
        return Ok(b);
    }
    let b = LlamaBackend::init().map_err(|e| format!("couldn't start the local model: {e}"))?;
    Ok(BACKEND.get_or_init(|| b))
}

/// Strips Qwen's thinking block and anything that looks like markup.
pub fn tidy(s: &str) -> String {
    let mut t = s.to_string();
    while let (Some(a), Some(b)) = (t.find("<think>"), t.find("</think>")) {
        if b < a {
            break;
        }
        t.replace_range(a..b + "</think>".len(), "");
    }
    let t = t.replace("<think>", "").replace("</think>", "");
    let t: String = t.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(700).collect()
}

/// Answers one question. Blocking: call from spawn_blocking.
pub fn answer(data: &Path, q: &str) -> Result<String, String> {
    let q: String = q.chars().filter(|c| !c.is_control()).take(400).collect();
    answer_with(data, SYSTEM, &format!("{q} /no_think"), MAX_TOKENS, 2048).map(|t| tidy(&t))
}

/// The assistant's local model: a longer prompt (the map summary) and room
/// for a few action lines. Returns the raw text, thinking removed.
pub fn assistant(data: &Path, system: &str, user: &str) -> Result<String, String> {
    answer_with(data, system, user, 260, 4096).map(|t| strip_think(&t))
}

fn strip_think(s: &str) -> String {
    let mut t = s.to_string();
    while let (Some(a), Some(b)) = (t.find("<think>"), t.find("</think>")) {
        if b < a {
            break;
        }
        t.replace_range(a..b + "</think>".len(), "");
    }
    t.replace("<think>", "").replace("</think>", "")
}

/// One run of the local model with a system and a user message. Blocking.
fn answer_with(data: &Path, system: &str, user: &str, max_tokens: i32, n_ctx: u32) -> Result<String, String> {
    let m = models::CATALOG.iter().find(|m| m.kind == models::Kind::Ask).ok_or("no model")?;
    if !models::installed(data, m) {
        return Err("The Ask model isn't downloaded.".into());
    }
    let be = backend()?;
    let mut slot = crate::util::lock_fresh(&MODEL);
    crate::idle::used(crate::idle::Model::Ask);
    if slot.is_none() {
        let path = models::dir(data, m.id).join(m.files[0].name);
        let model =
            LlamaModel::load_from_file(be, &path, &LlamaModelParams::default()).map_err(|e| format!("couldn't load the model: {e}"))?;
        *slot = Some(model);
    }
    let model = slot.as_ref().expect("model");
    let tmpl = model.chat_template(None).map_err(|e| format!("model has no chat template: {e}"))?;
    let user: String = user.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    let chat = vec![
        LlamaChatMessage::new("system".into(), system.into()).map_err(|e| e.to_string())?,
        LlamaChatMessage::new("user".into(), user).map_err(|e| e.to_string())?,
    ];
    let prompt = model.apply_chat_template(&tmpl, &chat, true).map_err(|e| format!("prompt error: {e}"))?;
    let params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(n_ctx));
    let mut ctx = model.new_context(be, params).map_err(|e| format!("couldn't start the model: {e}"))?;
    let tokens = model.vocab().tokenize(prompt.as_bytes(), false, true);
    if tokens.len() as u32 + max_tokens as u32 + 16 > n_ctx {
        return Err("question too long".into());
    }
    let mut batch = LlamaBatch::new(n_ctx as usize, 1);
    let last = tokens.len() as i32 - 1;
    for (i, t) in tokens.iter().enumerate() {
        batch.add(*t, i as i32, &[0], i as i32 == last).map_err(|e| e.to_string())?;
    }
    ctx.decode(&mut batch).map_err(|e| format!("model error: {e}"))?;
    let mut sampler = LlamaSampler::chain_simple([LlamaSampler::temp(0.3), LlamaSampler::dist(7), LlamaSampler::greedy()]);
    let mut out: Vec<u8> = Vec::new();
    let mut n = batch.n_tokens();
    for _ in 0..max_tokens {
        let tok = sampler.sample(&ctx, batch.n_tokens() - 1);
        sampler.accept(tok);
        if model.vocab().is_eog(tok) {
            break;
        }
        out.extend_from_slice(&model.vocab().token_to_piece(tok, true, None));
        batch.clear();
        batch.add(tok, n, &[0], true).map_err(|e| e.to_string())?;
        n += 1;
        ctx.decode(&mut batch).map_err(|e| format!("model error: {e}"))?;
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn unload() {
    if let Ok(mut s) = MODEL.lock() {
        *s = None;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn removes_thinking_and_markup_whitespace() {
        assert_eq!(super::tidy("<think>\nhmm\n</think>\n\nParis is the capital."), "Paris is the capital.");
        assert_eq!(super::tidy("a\u{0}b  c"), "ab c");
    }
}
