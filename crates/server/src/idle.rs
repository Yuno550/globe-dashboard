//! Lets go of the local models (speech to text, read aloud, Ask) after a while
//! unused, so a copy left running all day doesn't hold a gigabyte or more of
//! memory for a voice command it may never get. The next use loads the model
//! again (a few seconds). MODEL_IDLE_S sets the wait (default 10 minutes);
//! 0 keeps a loaded model until the program stops.

use std::sync::atomic::{AtomicU64, Ordering};

/// When each model was last used (ms since 1970); 0 when not loaded or already let go.
static VOICE: AtomicU64 = AtomicU64::new(0);
static ASK: AtomicU64 = AtomicU64::new(0);
static SPEAK: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model {
    Voice,
    Ask,
    Speak,
}

fn slot(m: Model) -> &'static AtomicU64 {
    match m {
        Model::Voice => &VOICE,
        Model::Ask => &ASK,
        Model::Speak => &SPEAK,
    }
}

/// Notes that a model is in use now (call when it runs).
#[allow(dead_code)] // unused in a build without voice, Ask and read aloud
pub fn used(m: Model) {
    slot(m).store(crate::util::now_ms() as u64, Ordering::Relaxed);
}

/// The models unused for longer than `idle_ms` at `now`; each is marked as let go.
fn due(now: u64, idle_ms: u64) -> Vec<Model> {
    let mut out = Vec::new();
    for m in [Model::Voice, Model::Ask, Model::Speak] {
        let s = slot(m);
        let t = s.load(Ordering::Relaxed);
        if t > 0 && now.saturating_sub(t) >= idle_ms && s.compare_exchange(t, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            out.push(m);
        }
    }
    out
}

fn unload(m: Model) {
    #[cfg(feature = "voice")]
    {
        if m == Model::Voice {
            crate::voice::unload();
        }
    }
    #[cfg(feature = "ask")]
    {
        if m == Model::Ask {
            crate::ask::unload();
        }
    }
    #[cfg(feature = "kokoro")]
    {
        if m == Model::Speak {
            crate::kokoro::unload();
        }
    }
    let _ = m;
    crate::util::trim_memory();
}

/// Checks now and then, and lets go of models that have sat unused.
pub async fn run(idle_s: u64) {
    if idle_s == 0 || !cfg!(any(feature = "voice", feature = "ask", feature = "kokoro")) {
        return;
    }
    let idle_ms = idle_s * 1000;
    let every = std::time::Duration::from_secs((idle_s / 4).clamp(5, 60));
    loop {
        tokio::time::sleep(every).await;
        for m in due(crate::util::now_ms() as u64, idle_ms) {
            // A model still running finishes first: unload waits for its lock.
            let _ = tokio::task::spawn_blocking(move || unload(m)).await;
            println!("Let go of the {} model after {idle_s} s unused (it loads again when needed).", name(m));
        }
    }
}

fn name(m: Model) -> &'static str {
    match m {
        Model::Voice => "speech",
        Model::Ask => "Ask",
        Model::Speak => "read-aloud",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lets_go_only_after_the_wait_and_only_once() {
        VOICE.store(1_000, Ordering::Relaxed);
        ASK.store(0, Ordering::Relaxed);
        SPEAK.store(5_000, Ordering::Relaxed);
        assert!(due(1_500, 1_000).is_empty(), "used half a wait ago");
        assert_eq!(due(2_000, 1_000), vec![Model::Voice], "the speech model's wait is over; Ask was never loaded");
        assert!(due(2_100, 1_000).is_empty(), "already let go");
        assert_eq!(due(6_000, 1_000), vec![Model::Speak]);
        used(Model::Ask);
        assert!(ASK.load(Ordering::Relaxed) > 0);
    }
}
