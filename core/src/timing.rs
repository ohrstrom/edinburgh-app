//! How far ahead of their time of transmission the EDI frames arrive.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use dablib::dab::EdiTimestamp;

/// Sources may start with a burst of older frames: not counted.
const SETTLE: Duration = Duration::from_secs(5);
const WINDOW: Duration = Duration::from_secs(5);

/// In milliseconds, negative if frames arrive late.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Margin {
    /// Of the latest seconds.
    pub lowest: i64,
    pub highest: i64,
    /// Since the connection was opened.
    pub worst: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timing {
    /// No frame received yet, or the first ones only.
    #[default]
    Unknown,
    /// The frames have no timestamp.
    Missing,
    /// Only the position within a second is known.
    Relative,
    Margin(Margin),
}

#[derive(Default)]
pub struct Margins {
    since: Option<Instant>,
    latest: VecDeque<(Instant, i64)>,
    worst: Option<i64>,
    timing: Timing,
}

impl Margins {
    /// A frame that arrived now, `unix_us` is the same moment as Unix time in microseconds.
    pub fn add(&mut self, timestamp: Option<EdiTimestamp>, now: Instant, unix_us: i64) {
        let since = *self.since.get_or_insert(now);
        let Some(time) = timestamp.and_then(|t| t.unix_us()) else {
            self.latest.clear();
            let relative = timestamp.is_some_and(|t| t.offset_us().is_some());
            self.timing = if relative {
                Timing::Relative
            } else {
                Timing::Missing
            };
            return;
        };
        if now.duration_since(since) < SETTLE {
            self.timing = Timing::Unknown;
            return;
        }
        let margin = (time - unix_us).div_euclid(1000);
        self.latest.push_back((now, margin));
        while let Some((at, _)) = self.latest.front()
            && now.duration_since(*at) > WINDOW
        {
            self.latest.pop_front();
        }
        let worst = self.worst.map_or(margin, |worst| worst.min(margin));
        self.worst = Some(worst);
        let margins = || self.latest.iter().map(|(_, margin)| *margin);
        self.timing = Timing::Margin(Margin {
            lowest: margins().min().unwrap_or(margin),
            highest: margins().max().unwrap_or(margin),
            worst,
        });
    }

    pub fn timing(&self) -> Timing {
        self.timing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIX_2000: i64 = 946_684_800;

    /// `ms` after the start of 2000, with the 5 leap seconds since then.
    fn at(ms: i64) -> Option<EdiTimestamp> {
        Some(EdiTimestamp {
            utco: 5,
            seconds: (ms / 1000) as u32 + 5,
            tsta: (ms % 1000) as u32 * 16_384,
        })
    }

    #[test]
    fn ignores_the_burst_and_shows_the_lowest_margin_of_the_latest_seconds() {
        let start = Instant::now();
        let mut margins = Margins::default();
        let mut add = |ms: i64, margin: i64| {
            let now = start + Duration::from_millis(ms as u64);
            let time = 100_000 + ms;
            margins.add(at(time + margin), now, (UNIX_2000 * 1000 + time) * 1000);
            margins.timing()
        };
        assert_eq!(add(0, -1500), Timing::Unknown);
        assert_eq!(add(4_900, 1000), Timing::Unknown);
        let margin = |lowest, highest, worst| {
            Timing::Margin(Margin {
                lowest,
                highest,
                worst,
            })
        };
        assert_eq!(add(5_000, 2000), margin(2000, 2000, 2000));
        assert_eq!(add(6_000, -20), margin(-20, 2000, -20));
        assert_eq!(add(10_000, 1990), margin(-20, 2000, -20));
        assert_eq!(add(11_001, 1995), margin(1990, 1995, -20));
    }

    #[test]
    fn tells_relative_from_missing_timestamps() {
        let mut margins = Margins::default();
        let mut add = |timestamp| {
            margins.add(timestamp, Instant::now(), 0);
            margins.timing()
        };
        let relative = |tsta| {
            Some(EdiTimestamp {
                utco: 0,
                seconds: 0,
                tsta,
            })
        };
        assert_eq!(add(relative(16_384)), Timing::Relative);
        assert_eq!(add(relative(0xFF_FFFF)), Timing::Missing);
        assert_eq!(add(None), Timing::Missing);
    }
}
