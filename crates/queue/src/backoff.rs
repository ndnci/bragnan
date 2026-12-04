//! Exponential backoff with full jitter: delay = random(0, min(cap, base * 2^(attempt-1))).

#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    pub base_ms: u64,
    pub cap_ms: u64,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            base_ms: 2_000,
            cap_ms: 15 * 60 * 1000,
        }
    }
}

impl Backoff {
    /// Upper bound for the given attempt (1-based).
    pub fn ceiling_ms(&self, attempt: u32) -> u64 {
        let exp = attempt.saturating_sub(1).min(32);
        self.base_ms.saturating_mul(1u64 << exp).min(self.cap_ms)
    }

    pub fn delay_ms(&self, attempt: u32) -> u64 {
        let ceiling = self.ceiling_ms(attempt);
        if ceiling == 0 {
            return 0;
        }
        let r = u64::from_le_bytes(bragnan_core::token::random_bytes::<8>());
        // Keep at least 10% of the ceiling so retries never hammer immediately.
        let floor = ceiling / 10;
        floor + r % (ceiling - floor + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceiling_grows_and_caps() {
        let b = Backoff {
            base_ms: 100,
            cap_ms: 1_000,
        };
        assert_eq!(b.ceiling_ms(1), 100);
        assert_eq!(b.ceiling_ms(2), 200);
        assert_eq!(b.ceiling_ms(4), 800);
        assert_eq!(b.ceiling_ms(5), 1_000);
        assert_eq!(b.ceiling_ms(60), 1_000);
    }

    #[test]
    fn jittered_delay_within_bounds() {
        let b = Backoff::default();
        for attempt in 1..10 {
            for _ in 0..200 {
                let d = b.delay_ms(attempt);
                let c = b.ceiling_ms(attempt);
                assert!(
                    d >= c / 10 && d <= c,
                    "attempt {attempt}: {d} not in [{}, {c}]",
                    c / 10
                );
            }
        }
    }
}
