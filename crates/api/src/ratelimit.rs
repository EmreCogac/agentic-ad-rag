//! In-memory token-bucket rate limiting.

use crate::config::Quota;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// A keyed token bucket. Keys are configured key ids (or one fixed global
/// key), never attacker-chosen strings, so the map stays small.
pub struct RateLimiter {
    capacity: f64,
    refill_per_second: f64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    /// Create a limiter for the given quota.
    pub fn new(quota: Quota) -> Self {
        Self {
            capacity: f64::from(quota.burst),
            refill_per_second: f64::from(quota.per_minute) / 60.0,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Take one token for `key`, or return how long to wait.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        self.check_at(key, Instant::now())
    }

    fn check_at(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bucket = buckets.entry(key.to_owned()).or_insert(Bucket {
            tokens: self.capacity,
            updated: now,
        });
        let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.refill_per_second).min(self.capacity);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let missing = 1.0 - bucket.tokens;
            Err(Duration::from_secs_f64(missing / self.refill_per_second))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter() -> RateLimiter {
        RateLimiter::new(Quota {
            per_minute: 60,
            burst: 3,
        })
    }

    #[test]
    fn allows_burst_then_rejects() {
        let limiter = limiter();
        let now = Instant::now();
        for _ in 0..3 {
            assert!(limiter.check_at("k", now).is_ok());
        }
        let wait = limiter.check_at("k", now).unwrap_err();
        assert!(wait <= Duration::from_secs(1) && wait > Duration::ZERO);
    }

    #[test]
    fn refills_over_time_up_to_capacity() {
        let limiter = limiter();
        let now = Instant::now();
        for _ in 0..3 {
            limiter.check_at("k", now).unwrap();
        }
        assert!(limiter.check_at("k", now).is_err());
        assert!(limiter.check_at("k", now + Duration::from_secs(1)).is_ok());
        // A long idle period never accumulates more than the burst.
        let later = now + Duration::from_secs(3600);
        for _ in 0..3 {
            assert!(limiter.check_at("k", later).is_ok());
        }
        assert!(limiter.check_at("k", later).is_err());
    }

    #[test]
    fn keys_are_independent() {
        let limiter = limiter();
        let now = Instant::now();
        for _ in 0..3 {
            limiter.check_at("a", now).unwrap();
        }
        assert!(limiter.check_at("a", now).is_err());
        assert!(limiter.check_at("b", now).is_ok());
    }
}
