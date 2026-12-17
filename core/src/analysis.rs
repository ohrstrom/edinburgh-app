//! Loudness, spectrum and stereo image of decoded audio, 25 times per second.

use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;

use ebur128::{Channel, EbuR128, Mode};
use realfft::{RealFftPlanner, RealToComplex};

pub const RATE: usize = 25;
pub const INTERVAL: Duration = Duration::from_millis(40);
/// Twelfth octaves: four for each of the third octaves from 20 Hz to 20 kHz.
pub const BANDS: usize = 4 * 31;
/// Frequency resolution of the spectrogram, linear from 0 Hz to half the sample rate.
pub const LINES: usize = 256;
pub const FLOOR_DB: f32 = -100.0;

/// For the low bands: these are only a few Hz wide.
const LONG: usize = 16384;
/// For the other bands.
const MEDIUM: usize = 8192;
const LOW_HZ: f32 = 250.0;
/// For the spectrogram: a good resolution in time.
const SHORT: usize = 2048;
/// Points of the stereo image per result.
const SCOPE: usize = 160;

/// EBU R128. None as long as there is not enough (or only silent) audio.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loudness {
    /// LUFS, over 400 ms
    pub momentary: Option<f32>,
    /// LUFS, over 3 s
    pub short_term: Option<f32>,
    /// LUFS, since the start
    pub integrated: Option<f32>,
    /// LU
    pub range: Option<f32>,
    /// dBTP, the highest since the start
    pub true_peak: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub loudness: Loudness,
    /// dBFS, a sine at full scale has 0
    pub bands: [f32; BANDS],
    /// dBFS, from low to high frequencies
    pub lines: Vec<f32>,
    pub sample_rate: usize,
    /// -1 (opposite) to 1 (mono). None for silence.
    pub correlation: Option<f32>,
    /// Pairs of left and right.
    pub scope: Vec<[f32; 2]>,
}

/// Centre frequency of a band in Hz.
pub fn band_frequency(band: usize) -> f32 {
    1000.0 * 10f32.powf((band as f32 - 69.5) / 40.0)
}

struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    size: usize,
}

impl Spectrum {
    fn new(planner: &mut RealFftPlanner<f32>, size: usize) -> Self {
        let window = (0..size)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / size as f32).cos())
            .collect();
        Self {
            fft: planner.plan_fft_forward(size),
            window,
            size,
        }
    }

    /// Power per bin, as the average of both channels. A sine at full scale adds up to 1.
    fn power(&self, channels: &[Vec<f32>; 2]) -> Vec<f32> {
        let mut power = vec![0.0; self.size / 2 + 1];
        let mut input = self.fft.make_input_vec();
        let mut output = self.fft.make_output_vec();
        // amplitude of the window 1/2, its noise bandwidth 1.5 bins
        let scale = (4.0 / self.size as f32).powi(2) / 1.5 / 2.0;
        for channel in channels {
            let latest = &channel[channel.len() - self.size..];
            for ((x, sample), window) in input.iter_mut().zip(latest).zip(&self.window) {
                *x = sample * window;
            }
            // only fails for wrong sizes
            if self.fft.process(&mut input, &mut output).is_ok() {
                for (power, value) in power.iter_mut().zip(&output) {
                    *power += value.norm_sqr() * scale;
                }
            }
        }
        power
    }
}

pub struct Analyzer {
    sample_rate: usize,
    channels: usize,
    ebu: EbuR128,
    long: Spectrum,
    medium: Spectrum,
    short: Spectrum,
    /// Left and right: what the long spectrum needs, and what is not analyzed yet.
    samples: [Vec<f32>; 2],
    pending: usize,
}

impl Analyzer {
    pub fn new(sample_rate: usize, channels: usize) -> Option<Self> {
        let mode = Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::HISTOGRAM;
        let mut ebu = EbuR128::new(channels as u32, sample_rate as u32, mode).ok()?;
        if channels == 1 {
            // played on both speakers
            ebu.set_channel(0, Channel::DualMono).ok()?;
        }
        let mut planner = RealFftPlanner::new();
        Some(Self {
            sample_rate,
            channels,
            ebu,
            long: Spectrum::new(&mut planner, LONG),
            medium: Spectrum::new(&mut planner, MEDIUM),
            short: Spectrum::new(&mut planner, SHORT),
            samples: [vec![0.0; LONG], vec![0.0; LONG]],
            pending: 0,
        })
    }

    pub fn is_for(&self, sample_rate: usize, channels: usize) -> bool {
        (self.sample_rate, self.channels) == (sample_rate, channels)
    }

    /// Start the integrated values over.
    pub fn reset(&mut self) {
        self.ebu.reset();
    }

    /// Interleaved samples. Returns the results with the number of frames fed before them.
    pub fn feed(&mut self, samples: &[f32]) -> Vec<(usize, Analysis)> {
        let hop = self.sample_rate / RATE;
        let mut results = Vec::new();
        let mut done = 0;
        let mut rest = samples;
        while !rest.is_empty() {
            let count = (hop - self.pending).min(rest.len() / self.channels);
            if count == 0 {
                break;
            }
            let (part, next) = rest.split_at(count * self.channels);
            rest = next;
            done += count;
            let _ = self.ebu.add_frames_f32(part);
            for side in 0..2 {
                // mono: the same on both sides
                let channel = side.min(self.channels - 1);
                let part = part.iter().skip(channel).step_by(self.channels);
                self.samples[side].extend(part);
            }
            self.pending += count;
            if self.pending == hop {
                self.pending = 0;
                results.push((done, self.analyze(hop)));
                for samples in &mut self.samples {
                    samples.drain(..samples.len() - LONG);
                }
            }
        }
        results
    }

    fn analyze(&self, hop: usize) -> Analysis {
        let long = self.long.power(&self.samples);
        let medium = self.medium.power(&self.samples);
        let mut bands = [FLOOR_DB; BANDS];
        for (n, band) in bands.iter_mut().enumerate() {
            let center = band_frequency(n);
            let (power, size) = if center < LOW_HZ {
                (&long, LONG)
            } else {
                (&medium, MEDIUM)
            };
            let bins = size as f32 / self.sample_rate as f32;
            *band = db(band_power(power, center * bins));
        }

        let power = self.short.power(&self.samples);
        let per_line = (power.len() - 1) / LINES;
        let lines = power[1..]
            .chunks(per_line)
            .map(|bins| db(bins.iter().copied().fold(0.0, f32::max)))
            .collect();

        let [left, right] = [0, 1].map(|side| {
            let samples = &self.samples[side];
            &samples[samples.len() - hop..]
        });
        let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        let energy = (product(left, left) * product(right, right)).sqrt();
        let scope = left.iter().zip(right).step_by((hop / SCOPE).max(1));

        Analysis {
            loudness: self.loudness(),
            bands,
            lines,
            sample_rate: self.sample_rate,
            correlation: (energy > 1e-6).then(|| product(left, right) / energy),
            scope: scope.map(|(left, right)| [*left, *right]).collect(),
        }
    }

    fn loudness(&self) -> Loudness {
        let value = |result: Result<f64, ebur128::Error>| {
            let value = result.ok().filter(|v| v.is_finite())?;
            Some(value as f32)
        };
        let peaks = (0..self.channels).filter_map(|c| self.ebu.true_peak(c as u32).ok());
        let peak = peaks.fold(0.0, f64::max);
        Loudness {
            momentary: value(self.ebu.loudness_momentary()),
            short_term: value(self.ebu.loudness_shortterm()),
            integrated: value(self.ebu.loudness_global()),
            range: value(self.ebu.loudness_range()),
            true_peak: (peak > 0.0).then(|| 20.0 * peak.log10() as f32),
        }
    }
}

/// Power of a twelfth octave. `center` in bins.
fn band_power(power: &[f32], center: f32) -> f32 {
    if center + 1.0 >= power.len() as f32 {
        return 0.0;
    }
    let edge = 10f32.powf(1.0 / 80.0);
    // bins partly within the band count in part
    let (from, to) = (center / edge + 0.5, center * edge + 0.5);
    let sum: f32 = (from as usize..=to as usize)
        .filter_map(|bin| {
            let part = to.min(bin as f32 + 1.0) - from.max(bin as f32);
            Some(power.get(bin)? * part)
        })
        .sum();
    // A band narrower than what the window resolves (1.5 bins): the level at its centre, so
    // a sine has its full level.
    let bin = center as usize;
    let level = power[bin] + (power[bin + 1] - power[bin]) * center.fract();
    sum.max(1.5 * level)
}

fn db(power: f32) -> f32 {
    (10.0 * power.log10()).max(FLOOR_DB)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: usize = 48_000;

    /// 5 s of a sine, the right channel multiplied by `right`.
    fn analyze(frequency: f32, amplitude: f32, right: f32) -> Analysis {
        let samples: Vec<_> = (0..5 * SAMPLE_RATE)
            .flat_map(|n| {
                let phase = (n as f64 * frequency as f64 / SAMPLE_RATE as f64).fract();
                let sample = amplitude * (2.0 * PI * phase as f32).sin();
                [sample, right * sample]
            })
            .collect();
        let mut analyzer = Analyzer::new(SAMPLE_RATE, 2).unwrap();
        // access units do not match the interval
        let results: Vec<_> = samples
            .chunks(2 * 2048)
            .flat_map(|au| analyzer.feed(au))
            .collect();
        assert_eq!(results.len(), 5 * RATE);
        results.last().unwrap().1.clone()
    }

    #[test]
    fn measures_the_ebu_reference_signal() {
        // EBU Tech 3341, test case 1: 1 kHz with -23 dBFS on both channels is -23 LUFS
        let amplitude = 10f32.powf(-23.0 / 20.0);
        let Loudness {
            momentary,
            short_term,
            integrated,
            range,
            true_peak,
        } = analyze(1000.0, amplitude, 1.0).loudness;
        for value in [momentary, short_term, integrated, true_peak] {
            assert!((value.unwrap() + 23.0).abs() < 0.1, "{value:?}");
        }
        assert!(range.unwrap_or(0.0).abs() < 0.1);
    }

    #[test]
    fn finds_the_band_and_line_of_a_sine() {
        for band in [12, 40, 70, 110] {
            let frequency = band_frequency(band);
            let analysis = analyze(frequency, 0.1, 1.0);
            assert!(
                (analysis.bands[band] + 20.0).abs() < 1.5,
                "{frequency} Hz: {}",
                analysis.bands[band]
            );
            let loudest = |v: &[f32]| (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            assert_eq!(loudest(&analysis.bands), band);
            assert_eq!(analysis.lines.len(), LINES);
            let line = frequency / (SAMPLE_RATE as f32 / 2.0) * LINES as f32;
            assert!((loudest(&analysis.lines) as f32 - line).abs() <= 1.0);
        }
    }

    #[test]
    fn tells_mono_from_opposite_phase_and_silence() {
        let correlation = |right| analyze(1000.0, 0.5, right).correlation;
        assert!((correlation(1.0).unwrap() - 1.0).abs() < 0.001);
        assert!((correlation(-1.0).unwrap() + 1.0).abs() < 0.001);
        assert_eq!(correlation(0.0), None);
        let silence = analyze(1000.0, 0.0, 1.0);
        assert_eq!(silence.loudness.integrated, None);
        assert!(silence.bands.iter().all(|b| *b == FLOOR_DB));
    }
}
