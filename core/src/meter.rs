//! Values of a level meter: what it shows, and where on its scale.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::model::Levels;

pub const FLOOR_DB: f32 = -60.0;
/// Marks in dBFS and their position (0 to 1): the upper range has more room.
pub const SCALE: [(f32, f32); 8] = [
    (FLOOR_DB, 0.0),
    (-40.0, 0.12),
    (-30.0, 0.24),
    (-20.0, 0.4),
    (-10.0, 0.62),
    (-6.0, 0.76),
    (-3.0, 0.88),
    (0.0, 1.0),
];
/// Fall of the peak: 20 dB in 1.5 s.
const DECAY_DB_PER_SECOND: f32 = 13.3;
const HOLD: Duration = Duration::from_secs(2);
/// Time constant of the RMS: a new level is reached within 1 dB after 600 ms.
const RMS_SECONDS: f32 = 0.3;
/// Without levels for this long there is no audio.
const STALE: Duration = Duration::from_millis(300);

/// Position of a level on the scale.
pub fn position(db: f32) -> f32 {
    let above = SCALE.partition_point(|(mark, _)| *mark <= db);
    if above == 0 || db.is_nan() {
        return 0.0;
    }
    let (from, start) = SCALE[above - 1];
    SCALE.get(above).map_or(1.0, |(to, end)| {
        start + (db - from) / (to - from) * (end - start)
    })
}

/// Displayed values in dBFS. The peak rises immediately and falls slowly, the RMS is an average.
pub struct Meter {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
    /// Highest peak of the last moments.
    pub hold: [f32; 2],
    /// Full scale was exceeded since the last `reset`.
    pub clipped: [bool; 2],
    held: [Instant; 2],
    /// Mean squares: averaged, and of the latest audio.
    power: [f32; 2],
    target: [f32; 2],
    updated: Instant,
    /// When the latest level was taken, and its own time.
    received: Instant,
    latest: Option<Instant>,
}

impl Default for Meter {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            peak: [FLOOR_DB; 2],
            rms: [FLOOR_DB; 2],
            hold: [FLOOR_DB; 2],
            clipped: [false; 2],
            held: [now; 2],
            power: [0.0; 2],
            target: [0.0; 2],
            updated: now,
            received: now,
            latest: None,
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
        let due = levels.partition_point(|(at, _)| *at <= now);
        let levels: Vec<_> = levels.drain(..due).map(|(_, level)| level).collect();
        self.advance(now, &levels);
    }

    /// Show the latest level of a service: peak and RMS in dBFS, the same on both sides.
    pub fn follow(&mut self, level: Option<(Instant, [f32; 2])>) {
        let new = level.filter(|(at, _)| self.latest != Some(*at));
        let levels = new.map(|(at, level)| {
            self.latest = Some(at);
            let [peak, rms] = level.map(|db| 10f32.powf(db / 20.0));
            Levels {
                peak: [peak; 2],
                rms: [rms; 2],
            }
        });
        self.advance(Instant::now(), levels.as_slice());
    }

    fn advance(&mut self, now: Instant, levels: &[Levels]) {
        let passed = now.saturating_duration_since(self.updated).as_secs_f32();
        self.updated = now;
        if !levels.is_empty() {
            self.received = now;
        } else if now.saturating_duration_since(self.received) > STALE {
            self.target = [0.0; 2];
        }
        let decay = DECAY_DB_PER_SECOND * passed;
        for side in 0..2 {
            let peak = levels.iter().map(|l| l.peak[side]).fold(0.0, f32::max);
            self.peak[side] = dbfs(peak).max(self.peak[side] - decay);
            if self.peak[side] >= self.hold[side] {
                self.hold[side] = self.peak[side];
                self.held[side] = now;
            } else if now.saturating_duration_since(self.held[side]) > HOLD {
                self.hold[side] = (self.hold[side] - decay).max(self.peak[side]);
            }
            // the decoder delivers floats, which can exceed full scale
            self.clipped[side] |= peak > 1.0;

            if !levels.is_empty() {
                let sum: f32 = levels.iter().map(|l| l.rms[side].powi(2)).sum();
                self.target[side] = sum / levels.len() as f32;
            }
            let change = 1.0 - (-passed / RMS_SECONDS).exp();
            self.power[side] += (self.target[side] - self.power[side]) * change;
            self.rms[side] = dbfs(self.power[side].sqrt());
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

    #[test]
    fn scale_is_continuous_and_limited() {
        for (db, at) in SCALE {
            assert!((position(db) - at).abs() < 1e-6, "{db}");
        }
        assert!((position(-25.0) - 0.32).abs() < 1e-6);
        assert_eq!((position(-90.0), position(3.0)), (0.0, 1.0));
        assert_eq!(position(f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn peak_falls_slowly_is_held_and_rms_is_averaged() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut meter = Meter {
            updated: start,
            ..Default::default()
        };
        let full = [Levels {
            peak: [1.0; 2],
            rms: [1.0; 2],
        }];
        meter.advance(at(0), &full);
        assert_eq!((meter.peak, meter.rms), ([0.0; 2], [FLOOR_DB; 2]));
        for n in 1..=20 {
            meter.advance(at(n * 30), &full);
        }
        assert!((-1.0..0.0).contains(&meter.rms[0]), "{}", meter.rms[0]);

        meter.advance(at(1600), &[]);
        assert!((meter.peak[0] + 13.3).abs() < 0.1, "{}", meter.peak[0]);
        assert_eq!(meter.hold, [0.0; 2]);
        assert!(meter.rms[0] < -10.0);
        meter.advance(at(60_000), &[]);
        assert_eq!((meter.peak, meter.hold), ([FLOOR_DB; 2], [FLOOR_DB; 2]));
        assert_eq!(meter.rms, [FLOOR_DB; 2]);
    }

    #[test]
    fn takes_the_level_of_a_service_once() {
        let mut meter = Meter::default();
        let level = Some((Instant::now(), [-6.0, -12.0]));
        meter.follow(level);
        assert!((meter.peak[0] + 6.0).abs() < 0.01);
        std::thread::sleep(Duration::from_millis(5));
        meter.follow(level);
        assert!(meter.peak[0] < -6.01);
    }
}
