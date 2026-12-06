// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

pub(crate) struct Debounce {
    pub(crate) deadline: Option<Instant>,
    limit: Option<Instant>,
    delay: Duration,
    maximum: Duration,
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
