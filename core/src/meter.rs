//! Values of a stereo level meter.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::model::Levels;

pub const FLOOR_DB: f32 = -60.0;
const DECAY_DB_PER_SECOND: f32 = 24.0;
const HOLD: Duration = Duration::from_millis(1500);

/// Displayed values in dBFS: immediate rise, slow decay.
pub struct Meter {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
    /// Highest peak of the last moments.
    pub hold: [f32; 2],
    /// Full scale was exceeded since the last `reset`.
    pub clipped: [bool; 2],
    held: [Instant; 2],
    updated: Instant,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            peak: [FLOOR_DB; 2],
            rms: [FLOOR_DB; 2],
            hold: [FLOOR_DB; 2],
            clipped: [false; 2],
            held: [Instant::now(); 2],
            updated: Instant::now(),
        }
    }
}

impl Meter {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Take the levels of the audio heard since the last call.
    pub fn update(&mut self, levels: &mut VecDeque<(Instant, Levels)>) {
        let now = Instant::now();
        let decay = DECAY_DB_PER_SECOND * (now - self.updated).as_secs_f32();
        self.updated = now;
        for value in self.peak.iter_mut().chain(&mut self.rms) {
            *value = (*value - decay).max(FLOOR_DB);
        }
        for side in 0..2 {
            if now - self.held[side] > HOLD {
                self.hold[side] = (self.hold[side] - decay).max(FLOOR_DB);
            }
        }
        while levels.front().is_some_and(|(at, _)| *at <= now) {
            let Some((_, level)) = levels.pop_front() else {
                break;
            };
            for side in 0..2 {
                self.peak[side] = self.peak[side].max(dbfs(level.peak[side]));
                self.rms[side] = self.rms[side].max(dbfs(level.rms[side]));
                if self.peak[side] >= self.hold[side] {
                    self.hold[side] = self.peak[side];
                    self.held[side] = now;
                }
                // the decoder delivers floats, which can exceed full scale
                self.clipped[side] |= level.peak[side] > 1.0;
            }
        }
    }
}

fn dbfs(level: f32) -> f32 {
    (20.0 * level.log10()).max(FLOOR_DB)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn converts_to_dbfs_with_a_floor() {
        assert_eq!(dbfs(1.0), 0.0);
        assert!((dbfs(0.5) + 6.02).abs() < 0.01);
        assert_eq!(dbfs(0.0), FLOOR_DB);
    }

    #[test]
    fn shows_levels_only_when_they_are_heard() {
        let now = Instant::now();
        let full = Levels {
            peak: [1.0; 2],
            rms: [1.0; 2],
        };
        let mut levels = VecDeque::from([(now + Duration::from_secs(60), full)]);
        let mut meter = Meter::default();
        meter.update(&mut levels);
        assert_eq!((meter.peak, levels.len()), ([FLOOR_DB; 2], 1));
        levels.push_front((now, full));
        meter.update(&mut levels);
        assert_eq!((meter.peak, levels.len()), ([0.0; 2], 1));
        assert_eq!((meter.hold, meter.clipped), ([0.0; 2], [false; 2]));
    }

    #[test]
    fn remembers_clipping_per_channel_until_reset() {
        let level = |left| Levels {
            peak: [left, 0.5],
            rms: [0.1; 2],
        };
        let now = Instant::now();
        let mut meter = Meter::default();
        meter.update(&mut VecDeque::from([(now, level(1.2)), (now, level(0.5))]));
        assert_eq!(meter.clipped, [true, false]);
        meter.reset();
        assert_eq!(meter.clipped, [false; 2]);
    }
}
