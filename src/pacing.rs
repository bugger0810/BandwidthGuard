//! Pure rate-pacing logic (no Windows, no threads – easy to unit-test).
//!
//! Every packet "occupies" the line for `size / rate` seconds. We keep track of
//! the moment the line becomes free again (`next_free`). A packet that arrives
//! while the line is still busy has to wait until then; a packet that arrives
//! later than that goes straight through.
//!
//! A short burst allowance lets the pacer "catch up" after a late wake-up
//! (Windows timers are not perfectly precise) so the average speed still
//! matches the limit.

/// Computes how long each packet must be delayed to stay below a byte rate.
#[derive(Debug, Clone)]
pub struct Pacer {
    rate: f64,
    burst: f64,
    next_free: f64,
}

impl Pacer {
    /// `rate_bytes_per_s` is the maximum download rate in bytes per second.
    pub fn new(rate_bytes_per_s: f64, burst_seconds: f64) -> Self {
        Self {
            rate: rate_bytes_per_s.max(1.0),
            burst: burst_seconds.max(0.0),
            next_free: f64::NEG_INFINITY,
        }
    }

    /// Seconds to wait before releasing a packet of `size` bytes at time `now`.
    pub fn delay(&mut self, size: usize, now: f64) -> f64 {
        self.next_free = self.next_free.max(now - self.burst) + size as f64 / self.rate;
        (self.next_free - now).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn average_rate_matches_limit() {
        let mut pacer = Pacer::new(10_000.0, 0.03);
        let mut now = 0.0;
        for _ in 0..100 {
            now += pacer.delay(1000, now);
        }
        assert!((9.9..=10.1).contains(&now), "{now}");
    }

    #[test]
    fn small_packet_on_fast_line_is_not_delayed() {
        let mut pacer = Pacer::new(1_625_000.0, 0.03); // 13 Mbit/s
        assert_eq!(pacer.delay(1500, 100.0), 0.0);
    }

    #[test]
    fn two_limiters_are_independent() {
        let mut slow = Pacer::new(1_000.0, 0.03);
        let mut fast = Pacer::new(1_000_000.0, 0.03);
        assert!(slow.delay(5_000, 100.0) > 1.0);
        assert_eq!(fast.delay(5_000, 100.0), 0.0);
    }

    #[test]
    fn idle_time_does_not_build_up_unlimited_credit() {
        let mut pacer = Pacer::new(10_000.0, 0.03);
        pacer.delay(100, 0.0);
        let now = 1_000.0;
        let total: f64 = (0..10).map(|_| pacer.delay(1000, now)).sum();
        assert!(total > 0.5, "{total}");
    }
}
