//! When a player has to be done with its move.

use std::time::{Duration, Instant};

/// When to stop thinking about a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deadline {
    /// There is as much time as the player wants.
    Never,
    /// At this moment.
    At(Instant),
}

impl Deadline {
    /// The moment when `time` has passed from now on. If it is too far away to express as an
    /// [`Instant`], that is [`Never`](Self::Never).
    pub fn after(time: Duration) -> Self {
        Instant::now()
            .checked_add(time)
            .map_or(Self::Never, Self::At)
    }

    /// Whether it is time to stop.
    #[inline]
    pub fn has_passed(self) -> bool {
        match self {
            Self::Never => false,
            Self::At(moment) => Instant::now() >= moment,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_passes_when_its_time_is_over() {
        let soon = Deadline::after(Duration::from_millis(5));
        std::thread::sleep(Duration::from_millis(5));
        assert!(soon.has_passed());
        assert!(!Deadline::after(Duration::from_secs(3600)).has_passed());
        assert!(!Deadline::Never.has_passed());
    }

    #[test]
    fn a_time_too_long_for_the_clock_never_ends() {
        assert_eq!(Deadline::after(Duration::MAX), Deadline::Never);
    }
}
