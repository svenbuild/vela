// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

const FIRST_DELAY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct TrashRetry {
    pub(crate) deadline: Option<Instant>,
    delay: Duration,
}

impl TrashRetry {
    pub(crate) fn failed(&mut self, now: Instant, required: bool, maximum: Duration) {
        if required {
            self.delay = self.delay.saturating_mul(2).max(FIRST_DELAY).min(maximum);
            self.deadline = Some(now + self.delay);
        }
    }

    pub(crate) fn succeeded(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_until_the_poll_interval_and_resets_after_success() {
        let now = Instant::now();
        let maximum = Duration::from_secs(30);
        let mut retry = TrashRetry::default();
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            retry.failed(now, true, maximum);
            assert_eq!(retry.deadline, Some(now + Duration::from_secs(seconds)));
        }
        retry.succeeded();
        assert_eq!(retry.deadline, None);
        retry.failed(now, true, maximum);
        assert_eq!(retry.deadline, Some(now + FIRST_DELAY));
    }

    #[test]
    fn a_failed_fallback_poll_preserves_the_pending_notification() {
        let now = Instant::now();
        let maximum = Duration::from_secs(30);
        let mut retry = TrashRetry::default();
        retry.failed(now, false, maximum);
        assert_eq!(retry.deadline, None);
        retry.failed(now, true, maximum);
        retry.failed(now + Duration::from_millis(500), false, maximum);
        assert_eq!(retry.deadline, Some(now + FIRST_DELAY));
        retry.failed(now + FIRST_DELAY, true, maximum);
        assert_eq!(retry.deadline, Some(now + Duration::from_secs(3)));
    }
}
