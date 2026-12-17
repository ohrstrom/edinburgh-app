//! AAC decoding and playback of one service.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use cpal::traits::HostTrait;
use dablib::dab::msc::{AacpResult, AudioFormat};
use faad2::Decoder;
use rodio::{OutputStream, OutputStreamBuilder, Sink, buffer::SamplesBuffer};

use crate::analysis::{Analysis, Analyzer, INTERVAL};
use crate::model::Levels;

/// Measurements with the time at which the audio is heard.
#[derive(Default)]
pub struct Measured {
    pub levels: Vec<(Instant, Levels)>,
    pub analysis: Vec<(Instant, Analysis)>,
}

/// Audio queued before playback starts. Super frames carry 120 ms and arrive with jitter.
const PREBUFFER: Duration = Duration::from_millis(300);
/// Start over when more is queued, e.g. after a source delivered a burst of old data.
const MAX_BUFFER: Duration = Duration::from_secs(3);
const FADE_IN: Duration = Duration::from_millis(200);

pub struct Player {
    use_jack: bool,
    volume: f32,
    // the session has to be dropped before the output it is connected to
    session: Option<Session>,
    output: Option<OutputStream>,
}

struct Session {
    scid: u8,
    format: AudioFormat,
    decoder: Decoder,
    analyzer: Option<Analyzer>,
    sink: Sink,
    buffering: bool,
    faded: Duration,
    /// Duration of an access unit.
    unit: Duration,
}

impl Player {
    pub fn new(use_jack: bool) -> Self {
        Self {
            use_jack,
            volume: 1.0,
            session: None,
            output: None,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if let Some(session) = &self.session {
            session.sink.set_volume(volume);
        }
    }

    /// Stop playback and release the audio device.
    pub fn stop(&mut self) {
        self.session = None;
        self.output = None;
    }

    /// Decode and queue audio.
    /// An error means that the service cannot be played at all.
    pub fn feed(&mut self, audio: &AacpResult) -> Result<Measured> {
        let Some(format) = &audio.audio_format else {
            return Ok(Measured::default());
        };
        let reusable = self.session.as_ref().is_some_and(|s| {
            s.scid == audio.scid
                && s.format.asc == format.asc
                && s.format.samplerate == format.samplerate
        });
        if !reusable {
            self.session = None;
            self.session = Some(self.start(audio.scid, format)?);
        }
        let Some(session) = &mut self.session else {
            return Ok(Measured::default());
        };
        let mut measured = Measured::default();
        for au in &audio.frames {
            session.feed(au, &mut measured);
        }
        Ok(measured)
    }

    /// Drop what is queued, e.g. to play another part of a recording.
    pub fn restart(&mut self) {
        self.session = None;
    }

    /// Audio that is not heard yet.
    pub fn queued(&self) -> Duration {
        self.session
            .as_ref()
            .map_or(Duration::ZERO, Session::queued)
    }

    /// Start the integrated loudness over.
    pub fn reset_loudness(&mut self) {
        let session = self.session.as_mut();
        if let Some(analyzer) = session.and_then(|s| s.analyzer.as_mut()) {
            analyzer.reset();
        }
    }

    fn start(&mut self, scid: u8, format: &AudioFormat) -> Result<Session> {
        tracing::info!("Audio: SubCh {scid} {format}");
        if format.asc.is_empty() {
            return Err(anyhow!("audio format not supported: {format}"));
        }
        let decoder = Decoder::new(&format.asc)
            .map_err(|_| anyhow!("cannot create AAC decoder for {format}"))?;
        if self.output.is_none() {
            self.output = Some(open_output(self.use_jack)?);
        }
        let output = self.output.as_ref().context("no audio output")?;
        let sink = Sink::connect_new(output.mixer());
        sink.set_volume(self.volume);
        sink.pause();
        Ok(Session {
            scid,
            format: format.clone(),
            decoder,
            analyzer: None,
            sink,
            buffering: true,
            faded: Duration::ZERO,
            unit: Duration::ZERO,
        })
    }
}

fn open_output(#[allow(unused_variables)] use_jack: bool) -> Result<OutputStream> {
    #[cfg(all(feature = "jack", target_os = "linux"))]
    let host = if use_jack {
        cpal::host_from_id(cpal::HostId::Jack).context("JACK not available")?
    } else {
        cpal::default_host()
    };
    #[cfg(not(all(feature = "jack", target_os = "linux")))]
    let host = cpal::default_host();

    let device = host
        .default_output_device()
        .context("no audio output device")?;
    let mut output = OutputStreamBuilder::from_device(device)
        .and_then(|builder| builder.open_stream())
        .context("cannot open audio output")?;
    output.log_on_drop(false);
    Ok(output)
}

impl Session {
    fn queued(&self) -> Duration {
        self.unit * self.sink.len() as u32
    }

    fn feed(&mut self, au: &[u8], measured: &mut Measured) {
        let decoded = match self.decoder.decode(au) {
            Ok(decoded) => decoded,
            Err(error) => {
                tracing::warn!("Audio: decoding failed: {error}");
                return;
            }
        };
        // the decoder has no output for the first access unit
        if decoded.samples.is_empty() || decoded.channels == 0 || decoded.sample_rate == 0 {
            return;
        }
        let (channels, rate) = (decoded.channels, decoded.sample_rate);
        let duration =
            Duration::from_secs_f64(decoded.samples.len() as f64 / (channels * rate) as f64);
        let levels = measure(decoded.samples, channels);
        if !self
            .analyzer
            .as_ref()
            .is_some_and(|a| a.is_for(rate, channels))
        {
            self.analyzer = Analyzer::new(rate, channels);
        }
        let analyzer = self.analyzer.as_mut();
        let analysis = analyzer.map_or(Vec::new(), |a| a.feed(decoded.samples));

        let mut samples = decoded.samples.to_vec();
        if self.faded < FADE_IN {
            for (n, frame) in samples.chunks_mut(channels).enumerate() {
                let position = self.faded.as_secs_f32() + n as f32 / rate as f32;
                let gain = (position / FADE_IN.as_secs_f32()).min(1.0);
                frame.iter_mut().for_each(|s| *s *= gain);
            }
            self.faded += duration;
        }

        self.unit = duration;
        let mut queued = self.queued();
        if queued > MAX_BUFFER {
            tracing::warn!("Audio: {queued:?} queued, skipping ahead");
            // also pauses the sink
            self.sink.clear();
            self.buffering = true;
            queued = Duration::ZERO;
        } else if queued.is_zero() && !self.buffering {
            tracing::debug!("Audio: buffer underrun");
            self.sink.pause();
            self.buffering = true;
        }

        self.sink
            .append(SamplesBuffer::new(channels as u16, rate as u32, samples));
        if self.buffering && queued + duration >= PREBUFFER {
            self.sink.play();
            self.buffering = false;
        }
        let heard = Instant::now() + queued;
        measured.levels.push((heard, levels));
        for (frames, analysis) in analysis {
            let end = Duration::from_secs_f64(frames as f64 / rate as f64);
            let at = (heard + end).checked_sub(INTERVAL).unwrap_or(heard);
            measured.analysis.push((at, analysis));
        }
    }
}

fn measure(samples: &[f32], channels: usize) -> Levels {
    let mut levels = Levels::default();
    for side in 0..2 {
        // mono: the same level on both sides
        let channel = side.min(channels - 1);
        let (mut peak, mut sum, mut count) = (0f32, 0f32, 0);
        for sample in samples.iter().skip(channel).step_by(channels) {
            peak = peak.max(sample.abs());
            sum += sample * sample;
            count += 1;
        }
        levels.peak[side] = peak;
        levels.rms[side] = (sum / count.max(1) as f32).sqrt();
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_channels_separately_and_mono_on_both_sides() {
        let stereo = measure(&[0.5, -1.0, -0.5, 1.0], 2);
        assert_eq!(stereo.peak, [0.5, 1.0]);
        assert_eq!(stereo.rms, [0.5, 1.0]);
        assert_eq!(measure(&[0.25, -0.25], 1).peak, [0.25, 0.25]);
    }

    #[test]
    fn rejects_formats_without_decoder_configuration_before_opening_the_device() {
        let mut player = Player::new(false);
        let audio = AacpResult::new(
            1,
            Some(AudioFormat {
                sbr: false,
                ps: false,
                codec: "AAC-LC".into(),
                samplerate: 32,
                bitrate: 64,
                au_count: 4,
                channels: 2,
                asc: Vec::new(),
            }),
            Vec::new(),
        );
        assert!(player.feed(&audio).is_err());
        assert!(player.output.is_none());
    }
}
