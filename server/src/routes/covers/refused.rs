//! 哪些封面算不了。只在内存里:忘了也只是多算一次。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// 记多久。同一条路径下的图不会变,久一点也对;但上游偶尔会拿一张错误页当图给,
/// 记错了的半天后自己好。
const FORGET_AFTER: Duration =
    Duration::from_secs(12 * 3600);

/// 最多记几张,一张约一百多字节。满了先忘最早的。
const CAPACITY: usize = 1024;

/// 按记下的先后排:期限都一样长,所以最前面的总是最先过期。
#[derive(Default)]
pub(super) struct Refused(VecDeque<(Instant, String)>);

impl Refused {
    pub(super) fn contains(
        &self,
        key: &str,
        now: Instant,
    ) -> bool {
        self.0.iter().any(|(at, refused)| {
            refused == key && !is_stale(*at, now)
        })
    }

    pub(super) fn insert(
        &mut self,
        key: String,
        now: Instant,
    ) {
        while self.0.len() >= CAPACITY
            || self
                .0
                .front()
                .is_some_and(|(at, _)| is_stale(*at, now))
        {
            self.0.pop_front();
        }
        self.0.push_back((now, key));
    }
}

fn is_stale(at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(at) >= FORGET_AFTER
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn a_refusal_is_forgotten_after_half_a_day() {
        let start = Instant::now();
        let mut refused = Refused::default();
        refused.insert("a".to_owned(), start);

        assert!(refused.contains("a", start + 11 * HOUR));
        assert!(!refused.contains("b", start));
        assert!(!refused.contains("a", start + 12 * HOUR));

        refused.insert("b".to_owned(), start + 12 * HOUR);
        assert_eq!(refused.0.len(), 1, "过期的该清掉");
    }

    #[test]
    fn the_oldest_goes_first_when_full() {
        let now = Instant::now();
        let mut refused = Refused::default();
        for n in 0..1025 {
            refused.insert(n.to_string(), now);
        }

        assert_eq!(refused.0.len(), 1024);
        assert!(!refused.contains("0", now));
        assert!(refused.contains("1", now));
        assert!(refused.contains("1024", now));
    }
}
