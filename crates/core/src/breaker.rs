//! A circuit breaker for one feed. After a few failures in a row it stops
//! calling the source for a while (with a growing, jittered wait), then lets
//! one test call through. Pure logic with no clock or network, so it's tested.

/// Failures in a row before the breaker opens.
pub const OPEN_AFTER: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Calls go through.
    Closed,
    /// Resting: no calls until the wait is over.
    Open,
    /// One test call is allowed. Success closes it, failure opens it again.
    HalfOpen,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Breaker {
    pub state: State,
    /// Failures in a row.
    pub fails: u32,
    /// When an open breaker lets a test call through (ms since 1970).
    pub open_until: f64,
    base_ms: f64,
    max_ms: f64,
    limit: u32,
}

impl Breaker {
    /// `base_ms` is the first wait after a failure; waits double up to `max_ms`.
    pub fn new(base_ms: f64, max_ms: f64) -> Self {
        Self { state: State::Closed, fails: 0, open_until: 0.0, base_ms: base_ms.max(1.0), max_ms: max_ms.max(base_ms), limit: OPEN_AFTER }
    }

    /// Opens after `n` failures in a row instead of three. Sources that ask
    /// callers to stop at the first error (CelesTrak) use 1.
    pub fn open_after(mut self, n: u32) -> Self {
        self.limit = n.max(1);
        self
    }

    /// Whether a call may go out now. An open breaker turns half-open once its wait is over.
    pub fn allow(&mut self, now_ms: f64) -> bool {
        match self.state {
            State::Closed | State::HalfOpen => true,
            State::Open if now_ms >= self.open_until => {
                self.state = State::HalfOpen;
                true
            }
            State::Open => false,
        }
    }

    pub fn success(&mut self) {
        self.state = State::Closed;
        self.fails = 0;
        self.open_until = 0.0;
    }

    /// Records a failure. `jitter` is a number in [0, 1) that spreads the wait
    /// by plus or minus 20%, so many feeds don't all retry at once.
    /// Returns how long to wait before the next try.
    pub fn failure(&mut self, now_ms: f64, jitter: f64) -> f64 {
        self.fails = self.fails.saturating_add(1);
        let steps = self.fails.saturating_sub(1).min(20);
        let raw = (self.base_ms * 2f64.powi(steps as i32)).min(self.max_ms);
        let j = if jitter.is_finite() { jitter.clamp(0.0, 1.0) } else { 0.5 };
        let wait = raw * (0.8 + 0.4 * j);
        if self.fails >= self.limit || self.state == State::HalfOpen {
            self.state = State::Open;
            self.open_until = now_ms + wait;
        }
        wait
    }

    pub fn word(&self) -> &'static str {
        match self.state {
            State::Closed => "closed",
            State::Open => "open",
            State::HalfOpen => "half-open",
        }
    }
}

/// A number in [0, 1) from any seed (SplitMix64), for jitter without a crate.
pub fn jitter_from(seed: u64) -> f64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_after_three_and_recovers() {
        let mut b = Breaker::new(1000.0, 60_000.0);
        assert!(b.allow(0.0));
        assert_eq!(b.failure(0.0, 0.5), 1000.0);
        assert_eq!(b.state, State::Closed);
        assert_eq!(b.failure(0.0, 0.5), 2000.0);
        let w = b.failure(0.0, 0.5);
        assert_eq!(w, 4000.0);
        assert_eq!(b.state, State::Open);
        assert!(!b.allow(3999.0));
        assert!(b.allow(4000.0));
        assert_eq!(b.state, State::HalfOpen);
        b.success();
        assert_eq!((b.state, b.fails), (State::Closed, 0));
    }

    #[test]
    fn half_open_failure_reopens_and_waits_cap() {
        let mut b = Breaker::new(1000.0, 5000.0);
        for _ in 0..10 {
            b.failure(0.0, 0.5);
        }
        assert!(b.allow(b.open_until));
        let w = b.failure(100.0, 0.5);
        assert_eq!(w, 5000.0, "waits stop growing at the cap");
        assert_eq!(b.state, State::Open);
    }

    #[test]
    fn strict_opens_at_first_failure() {
        let mut b = Breaker::new(900_000.0, 3_600_000.0).open_after(1);
        b.failure(0.0, 0.5);
        assert_eq!(b.state, State::Open);
        assert!(!b.allow(60_000.0));
    }

    #[test]
    fn jitter_spreads_twenty_percent() {
        let mut lo = Breaker::new(1000.0, 1000.0);
        let mut hi = Breaker::new(1000.0, 1000.0);
        assert_eq!(lo.failure(0.0, 0.0), 800.0);
        assert!((hi.failure(0.0, 0.999_999) - 1200.0).abs() < 0.01);
        let mut seen = std::collections::HashSet::new();
        for s in 0..100u64 {
            let j = jitter_from(s);
            assert!((0.0..1.0).contains(&j));
            seen.insert((j * 10.0) as u8);
        }
        assert!(seen.len() >= 8, "jitter covers the range");
    }
}
