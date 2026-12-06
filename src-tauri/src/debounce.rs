// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

pub(crate) struct Debounce {
    pub(crate) deadline: Option<Instant>,
    limit: Option<Instant>,
    delay: Duration,
    maximum: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_notifications_cannot_postpone_a_scan() {
        let start = Instant::now();
        let maximum = Duration::from_secs(1);
        let mut changes = Debounce::new(Duration::from_millis(300), maximum);
        for step in 0..10 {
            let now = start + Duration::from_millis(step * 100);
            changes.change(now);
            assert!(!changes.ready(now));
        }
        assert!(changes.ready(start + maximum));
        assert!(!changes.ready(start + maximum));
    }
}

impl Debounce {
    pub(crate) fn new(delay: Duration, maximum: Duration) -> Self {
        Self {
            deadline: None,
            limit: None,
            delay,
            maximum,
        }
    }

    pub(crate) fn change(&mut self, now: Instant) {
        let limit = *self.limit.get_or_insert(now + self.maximum);
        self.deadline = Some((now + self.delay).min(limit));
    }

    pub(crate) fn ready(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            self.limit = None;
            true
        } else {
            false
        }
    }
}
