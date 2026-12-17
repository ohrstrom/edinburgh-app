//! Records the audio services of the ensemble for some time, and their levels for display.
//!
//! Audio is stored as received (AAC), in files of about a minute. All services share one clock:
//! the frames (24 ms) of the EDI stream. So they are aligned exactly, independent of the network.
//! Decoding and writing is done by a thread of its own.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dablib::dab::msc::{AacpResult, AudioFormat};
use faad2::Decoder;
use serde::{Deserialize, Serialize};

use crate::history::{Slide, Text};
use crate::model::ComponentId;

const FRAME_MS: i64 = 24;
const SUPERFRAME_MS: i64 = 120;
/// Resolution of the levels.
pub const BUCKET_MS: i64 = 40;
const BUCKETS: usize = (SUPERFRAME_MS / BUCKET_MS) as usize;
/// Levels are also stored with a coarse resolution, for long periods.
const COARSE: i64 = 25;
const SEGMENT_MS: i64 = 60_000;
/// Per service, also for the slides.
const MAX_LABELS: usize = 5000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// Older recordings are deleted.
    pub minutes: u32,
    /// Services (SId) that are not recorded.
    pub excluded: HashSet<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: 60,
            excluded: HashSet::new(),
        }
    }
}

/// Peak and RMS in steps of half a dB below full scale.
type Level = [u8; 2];
const SILENT: u8 = 254;
const GAP: Level = [255, 255];

static POWER: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|n| 10f32.powf(n as f32 / -20.0)));

fn level(db: f32) -> u8 {
    (-2.0 * db).round().clamp(0.0, SILENT as f32) as u8
}

fn combine(levels: impl Iterator<Item = Level>) -> Level {
    let (mut peak, mut power, mut count) = (u8::MAX, 0.0, 0);
    for level in levels.filter(|l| *l != GAP) {
        peak = peak.min(level[0]);
        power += POWER[level[1] as usize];
        count += 1;
    }
    if count == 0 {
        return GAP;
    }
    [peak, level(10.0 * (power / count as f32).log10())]
}

/// Levels from `first` on, in steps of `step` buckets.
#[derive(Default)]
struct Levels {
    first: i64,
    levels: VecDeque<Level>,
}

impl Levels {
    fn end(&self) -> i64 {
        self.first + self.levels.len() as i64
    }

    fn push(&mut self, index: i64, level: Level) {
        if self.levels.is_empty() {
            self.first = index;
        }
        // received twice after a reconnect
        if index < self.end() {
            return;
        }
        while self.end() < index {
            self.levels.push_back(GAP);
        }
        self.levels.push_back(level);
    }

    fn remove_before(&mut self, index: i64) {
        let count = (index - self.first).clamp(0, self.levels.len() as i64);
        self.levels.drain(..count as usize);
        self.first += count;
    }

    fn range(&self, from: i64, to: i64) -> impl Iterator<Item = Level> + '_ {
        let position = |index: i64| (index - self.first).clamp(0, self.levels.len() as i64);
        let (from, to) = (position(from) as usize, position(to) as usize);
        self.levels.range(from..to.max(from)).copied()
    }
}

struct Segment {
    path: PathBuf,
    format: AudioFormat,
    end: i64,
    /// Start time and position in the file of each super frame.
    frames: Vec<(i64, u32)>,
    len: u32,
}

pub struct Track {
    pub id: ComponentId,
    pub label: String,
    fine: Levels,
    coarse: Levels,
    /// Dynamic labels, with the time at which each was received.
    pub labels: VecDeque<(i64, Text)>,
    /// Slides, also when the same one is received again.
    pub slides: VecDeque<(i64, Slide)>,
    segments: VecDeque<Segment>,
}

impl Track {
    pub fn new(id: ComponentId) -> Self {
        Self {
            id,
            label: String::new(),
            fine: Levels::default(),
            coarse: Levels::default(),
            labels: VecDeque::new(),
            slides: VecDeque::new(),
            segments: VecDeque::new(),
        }
    }

    /// Recorded time, including gaps.
    pub fn range(&self) -> (i64, i64) {
        (self.fine.first * BUCKET_MS, self.fine.end() * BUCKET_MS)
    }

    /// Peak and RMS in dBFS. None if nothing was recorded.
    pub fn level(&self, from: i64, to: i64) -> Option<[f32; 2]> {
        let (first, last) = (from.div_euclid(BUCKET_MS), (to - 1).div_euclid(BUCKET_MS));
        let level = if last - first >= 2 * COARSE {
            let range = first.div_euclid(COARSE)..last.div_euclid(COARSE) + 1;
            combine(self.coarse.range(range.start, range.end))
        } else {
            combine(self.fine.range(first, last + 1))
        };
        (level != GAP).then(|| level.map(|l| l as f32 / -2.0))
    }

    /// The dynamic label shown at a time.
    pub fn label_at(&self, time: i64) -> Option<&Text> {
        let next = self.labels.partition_point(|(start, _)| *start <= time);
        let (_, text) = self.labels.get(next.checked_sub(1)?)?;
        Some(text)
    }

    /// Periods with a peak below the threshold.
    pub fn silences(&self, threshold_db: f32, min_ms: i64) -> Vec<(i64, i64)> {
        let threshold = level(threshold_db);
        let mut silences = Vec::new();
        let mut start = None;
        let mut close = |start: &mut Option<i64>, end: i64| {
            if let Some(start) = start.take().filter(|start| end - start >= min_ms) {
                silences.push((start, end));
            }
        };
        for (n, level) in self.fine.levels.iter().enumerate() {
            let time = (self.fine.first + n as i64) * BUCKET_MS;
            if *level != GAP && level[0] > threshold {
                start.get_or_insert(time);
            } else {
                close(&mut start, time);
            }
        }
        close(&mut start, self.range().1);
        silences
    }

    fn add_levels(&mut self, start: i64, levels: [Level; BUCKETS]) {
        for (n, level) in levels.into_iter().enumerate() {
            let index = start.div_euclid(BUCKET_MS) + n as i64;
            self.fine.push(index, level);
            if (index + 1) % COARSE == 0 {
                let coarse = combine(self.fine.range(index + 1 - COARSE, index + 1));
                self.coarse.push(index.div_euclid(COARSE), coarse);
            }
        }
    }

    fn remove_before(&mut self, time: i64) {
        self.fine.remove_before(time.div_euclid(BUCKET_MS));
        self.coarse
            .remove_before(time.div_euclid(BUCKET_MS * COARSE));
        while self.segments.front().is_some_and(|s| s.end <= time) {
            if let Some(segment) = self.segments.pop_front() {
                let _ = fs::remove_file(segment.path);
            }
        }
        // the one that started before is still shown
        while self.labels.get(1).is_some_and(|(start, _)| *start <= time) {
            self.labels.pop_front();
        }
        while self.slides.front().is_some_and(|(at, _)| *at < time) {
            self.slides.pop_front();
        }
    }
}

/// Where a super frame is stored.
pub(crate) struct Stored {
    pub start: i64,
    path: PathBuf,
    position: u32,
    len: u32,
    scid: u8,
    format: AudioFormat,
}

impl Stored {
    pub fn end(&self) -> i64 {
        self.start + SUPERFRAME_MS
    }

    pub fn read(&self) -> io::Result<AacpResult> {
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.position.into()))?;
        let mut data = vec![0; self.len as usize];
        file.read_exact(&mut data)?;
        let mut rest = data.as_slice();
        let mut frames = Vec::new();
        while let Some((len, next)) = rest.split_first_chunk() {
            let len = (u16::from_be_bytes(*len) as usize).min(next.len());
            let (frame, next) = next.split_at(len);
            frames.push(frame.to_vec());
            rest = next;
        }
        let format = Some(self.format.clone());
        Ok(AacpResult::new(self.scid, format, frames))
    }
}

/// Everything recorded. Times are in ms of the stream clock.
#[derive(Default)]
pub struct Recording {
    pub settings: Settings,
    /// Unix time in ms at which the clock was 0.
    pub origin: i64,
    /// Time of the latest frame.
    pub clock: i64,
    pub tracks: Vec<Track>,
    /// Latest peak and RMS of all services in dBFS, while they are monitored or recorded.
    levels: HashMap<ComponentId, (Instant, [f32; 2])>,
    pub error: Option<String>,
}

impl Recording {
    /// Size of the files.
    pub fn bytes(&self) -> u64 {
        let segments = self.tracks.iter().flat_map(|t| &t.segments);
        segments.map(|s| u64::from(s.len)).sum()
    }

    /// With the time of its measurement.
    pub fn latest_level(&self, id: ComponentId) -> Option<(Instant, [f32; 2])> {
        const MAX_AGE: Duration = Duration::from_secs(1);
        let (at, level) = self.levels.get(&id)?;
        (at.elapsed() < MAX_AGE).then_some((*at, *level))
    }

    pub fn track(&self, id: ComponentId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// The first super frame that starts at this time or later.
    pub(crate) fn find(&self, id: ComponentId, time: i64) -> Option<Stored> {
        let segments = &self.track(id)?.segments;
        let first = segments.partition_point(|s| s.end <= time);
        let segments = segments.iter().skip(first);
        segments
            .filter_map(|segment| {
                let n = segment.frames.partition_point(|(start, _)| *start < time);
                let (start, position) = *segment.frames.get(n)?;
                let end = segment.frames.get(n + 1).map_or(segment.len, |f| f.1);
                Some(Stored {
                    start,
                    path: segment.path.clone(),
                    position,
                    len: end - position,
                    scid: id.scid,
                    format: segment.format.clone(),
                })
            })
            .next()
    }
}

enum Job {
    Audio {
        id: ComponentId,
        label: String,
        start: i64,
        audio: AacpResult,
        record: bool,
    },
    Label {
        id: ComponentId,
        start: i64,
        text: Text,
    },
    Slide {
        id: ComponentId,
        start: i64,
        slide: Slide,
    },
    Clear,
}

pub(crate) struct Recorder {
    recording: Arc<Mutex<Recording>>,
    settings: Settings,
    monitor: bool,
    clock: i64,
    origin: Option<i64>,
    /// A new connection: the time without one is a gap.
    interrupted: bool,
    /// Connected for the first time.
    first: bool,
    /// Services recorded since the last change.
    started: HashSet<ComponentId>,
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

fn lock(recording: &Mutex<Recording>) -> MutexGuard<'_, Recording> {
    recording.lock().unwrap_or_else(|e| e.into_inner())
}

impl Recorder {
    /// Files are kept below `directory` until the end of the program.
    pub fn new(directory: PathBuf, recording: Arc<Mutex<Recording>>) -> io::Result<Self> {
        let (jobs, receiver) = channel();
        let shared = Arc::clone(&recording);
        let thread = thread::Builder::new()
            .name("recorder".into())
            .spawn(move || run(&directory, &shared, &receiver))?;
        Ok(Self {
            recording,
            settings: Settings::default(),
            monitor: false,
            clock: 0,
            origin: None,
            interrupted: false,
            first: true,
            started: HashSet::new(),
            jobs: Some(jobs),
            thread: Some(thread),
        })
    }

    pub fn set(&mut self, settings: Settings) {
        self.settings = settings.clone();
        self.started.clear();
        let mut recording = lock(&self.recording);
        recording.settings = settings;
        recording.error = None;
    }

    /// Delete everything recorded so far.
    pub fn clear(&mut self) {
        self.started.clear();
        self.send(Job::Clear);
    }

    pub fn connected(&mut self) {
        self.interrupted = true;
    }

    /// Advance the clock by a frame.
    pub fn frame(&mut self, now: i64) {
        let origin = *self.origin.get_or_insert(now - FRAME_MS);
        if std::mem::take(&mut self.interrupted) {
            self.first = self.clock == 0;
            self.started.clear();
            self.clock = self.clock.max(now - origin - FRAME_MS);
            // super frames end at multiples of the bucket
            self.clock -= self.clock % SUPERFRAME_MS;
        }
        self.clock += FRAME_MS;
        // Sources start with a burst of older data. Later on the clock may be ahead by that
        // much: correcting it would move what is recorded already.
        let ahead = self.clock - (now - origin);
        if self.first && ahead > 0 {
            self.origin = Some(origin - ahead);
        }
        let mut recording = lock(&self.recording);
        recording.clock = self.clock;
        recording.origin = self.origin.unwrap_or(now);
    }

    /// Measure the levels of all services, also of those that are not recorded.
    pub fn monitor(&mut self, monitor: bool) {
        self.monitor = monitor;
    }

    pub fn wants(&self, id: ComponentId) -> bool {
        self.monitor || self.records(id)
    }

    pub fn records(&self, id: ComponentId) -> bool {
        self.settings.enabled && !self.settings.excluded.contains(&id.sid)
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// A super frame that ended with the latest frame. Returns true for the first one of a
    /// service: its current dynamic label is not known to the recording yet.
    pub fn audio(&mut self, id: ComponentId, label: &str, audio: AacpResult) -> bool {
        let record = self.records(id);
        self.send(Job::Audio {
            id,
            label: label.to_owned(),
            start: self.clock - SUPERFRAME_MS,
            audio,
            record,
        });
        record && self.started.insert(id)
    }

    pub fn label(&self, id: ComponentId, text: Text) {
        self.send(Job::Label {
            id,
            start: self.clock,
            text,
        });
    }

    pub fn slide(&self, id: ComponentId, slide: Slide) {
        self.send(Job::Slide {
            id,
            start: self.clock,
            slide,
        });
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A directory for this process. Those of processes that ended are removed.
struct Directory {
    path: PathBuf,
    // locked as long as the process runs
    _lock: File,
}

impl Directory {
    const LOCK: &str = "lock";

    fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        for entry in fs::read_dir(parent)?.flatten() {
            let path = entry.path();
            let abandoned = File::open(path.join(Self::LOCK))
                .is_ok_and(|lock| !matches!(lock.try_lock(), Err(TryLockError::WouldBlock)));
            if abandoned {
                let _ = fs::remove_dir_all(path);
            }
        }
        let path = parent.join(std::process::id().to_string());
        fs::create_dir_all(&path)?;
        let lock = File::create(path.join(Self::LOCK))?;
        lock.try_lock()?;
        Ok(Self { path, _lock: lock })
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct Source {
    id: ComponentId,
    asc: Vec<u8>,
    decoder: Decoder,
    /// The current file with its start and length.
    file: Option<(File, i64, u32)>,
    /// End of what was recorded last.
    end: i64,
}

fn run(parent: &Path, recording: &Mutex<Recording>, jobs: &Receiver<Job>) {
    let mut writer = Writer {
        recording,
        parent,
        directory: None,
        sources: Vec::new(),
        files: 0,
    };
    for job in jobs {
        match job {
            Job::Label { id, start, text } => writer.label(id, start, text),
            Job::Slide { id, start, slide } => writer.slide(id, start, slide),
            Job::Clear => {
                writer.sources.clear();
                let mut recording = lock(recording);
                for track in &mut recording.tracks {
                    track.remove_before(i64::MAX);
                }
                recording.tracks.clear();
                recording.error = None;
            }
            Job::Audio {
                id,
                label,
                start,
                audio,
                record,
            } => {
                let result = writer.audio(id, label, start, audio, record);
                let mut recording = lock(recording);
                if let Err(error) = result
                    && recording.error.is_none()
                {
                    tracing::error!("Recorder: {error}");
                    recording.error = Some(format!("Recording failed: {error}"));
                }
                let oldest = recording.clock - i64::from(recording.settings.minutes) * 60_000;
                for track in &mut recording.tracks {
                    track.remove_before(oldest);
                }
                recording.tracks.retain(|t| !t.fine.levels.is_empty());
            }
        }
    }
    // the files are deleted with the directory
    lock(recording).tracks.clear();
}

fn push<T>(entries: &mut VecDeque<(i64, T)>, start: i64, entry: T) {
    entries.push_back((start, entry));
    if entries.len() > MAX_LABELS {
        entries.pop_front();
    }
}

struct Writer<'a> {
    recording: &'a Mutex<Recording>,
    parent: &'a Path,
    directory: Option<Directory>,
    sources: Vec<Source>,
    files: u64,
}

impl Writer<'_> {
    fn label(&self, id: ComponentId, start: i64, text: Text) {
        let mut recording = lock(self.recording);
        let Some(track) = recording.tracks.iter_mut().find(|t| t.id == id) else {
            return;
        };
        match track.labels.back_mut() {
            // the DL+ tags can come later
            Some((_, last)) if last.text == text.text => last.tags = text.tags,
            _ => push(&mut track.labels, start, text),
        }
    }

    fn slide(&self, id: ComponentId, start: i64, slide: Slide) {
        let mut recording = lock(self.recording);
        if let Some(track) = recording.tracks.iter_mut().find(|t| t.id == id) {
            push(&mut track.slides, start, slide);
        }
    }

    /// Decodes and writes without holding the lock.
    fn audio(
        &mut self,
        id: ComponentId,
        label: String,
        start: i64,
        audio: AacpResult,
        record: bool,
    ) -> io::Result<()> {
        let Some(format) = audio.audio_format else {
            return Ok(());
        };
        let known = self.sources.iter().position(|s| s.id == id);
        let n = match known.filter(|n| self.sources[*n].asc == format.asc) {
            Some(n) => n,
            None => {
                let Ok(decoder) = Decoder::new(&format.asc) else {
                    return Ok(());
                };
                let end = known.map_or(i64::MIN, |n| self.sources.remove(n).end);
                self.sources.push(Source {
                    id,
                    asc: format.asc.clone(),
                    decoder,
                    file: None,
                    end,
                });
                self.sources.len() - 1
            }
        };
        let source = &mut self.sources[n];
        if record && start < source.end {
            // received again after a reconnect
            return Ok(());
        }
        let levels = measure(&mut source.decoder, &audio.frames);
        let latest = combine(levels.into_iter()).map(|l| l as f32 / -2.0);
        let now = Instant::now();
        lock(self.recording).levels.insert(id, (now, latest));
        if !record {
            return Ok(());
        }
        // created when it is needed for the first time
        if self.directory.is_none() {
            self.directory = Some(Directory::new(self.parent)?);
        }
        let Some(directory) = &self.directory else {
            return Ok(());
        };

        let mut data = Vec::new();
        for frame in &audio.frames {
            data.extend((frame.len() as u16).to_be_bytes());
            data.extend(frame);
        }
        let continued = source.end == start;
        source.end = start + SUPERFRAME_MS;
        let file = source.file.take();
        let file = file.filter(|(_, since, _)| continued && start - since < SEGMENT_MS);
        let (mut file, since, position, path) = match file {
            Some((file, since, position)) => (file, since, position, None),
            None => {
                self.files += 1;
                let path = directory.path.join(format!("{}.aus", self.files));
                (File::create(&path)?, start, 0, Some(path))
            }
        };
        file.write_all(&data)?;
        let len = position + data.len() as u32;
        source.file = Some((file, since, len));

        let mut recording = lock(self.recording);
        let tracks = &mut recording.tracks;
        let n = tracks.iter().position(|t| t.id == id).unwrap_or_else(|| {
            let key = |id: ComponentId| (id.scid, id.sid);
            let n = tracks.partition_point(|t| key(t.id) < key(id));
            tracks.insert(n, Track::new(id));
            n
        });
        let track = &mut tracks[n];
        track.label = label;
        track.add_levels(start, levels);
        if let Some(path) = path {
            track.segments.push_back(Segment {
                path,
                format,
                end: start,
                frames: Vec::new(),
                len: 0,
            });
        }
        if let Some(segment) = track.segments.back_mut() {
            segment.frames.push((start, position));
            segment.end = start + SUPERFRAME_MS;
            segment.len = len;
        }
        Ok(())
    }
}

/// Levels of a super frame, the louder channel for the peak and both for the RMS.
fn measure(decoder: &mut Decoder, frames: &[Vec<u8>]) -> [Level; BUCKETS] {
    let mut samples = Vec::new();
    let mut channels = 1;
    for frame in frames {
        if let Ok(decoded) = decoder.decode(frame) {
            samples.extend_from_slice(decoded.samples);
            channels = decoded.channels.max(1);
        }
    }
    let mut levels = [[SILENT; 2]; BUCKETS];
    let size = (samples.len() / channels).div_ceil(BUCKETS) * channels;
    if size > 0 {
        for (level, samples) in levels.iter_mut().zip(samples.chunks(size)) {
            *level = measure_samples(samples);
        }
    }
    levels
}

fn measure_samples(samples: &[f32]) -> Level {
    let peak = samples.iter().fold(0f32, |peak, s| peak.max(s.abs()));
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    [level(20.0 * peak.log10()), level(10.0 * power.log10())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const ID: ComponentId = ComponentId {
        sid: 0x4f01,
        scid: 5,
    };

    fn track(levels: &[(i64, f32)]) -> Track {
        let mut track = Track::new(ID);
        for (n, db) in levels {
            track.add_levels(n * SUPERFRAME_MS, [[level(*db), level(*db - 6.0)]; BUCKETS]);
        }
        track
    }

    #[test]
    fn shows_levels_gaps_and_silence() {
        let track = track(&[
            (10, -6.0),
            (11, -3.0),
            (12, -90.0),
            (13, -90.0),
            (20, -10.0),
        ]);
        assert_eq!(track.range(), (1200, 2520));
        assert_eq!(track.level(1200, 1240), Some([-6.0, -12.0]));
        // the peak is the maximum, the RMS the average
        let [peak, rms] = track.level(1200, 1440).unwrap();
        assert!(peak == -3.0 && (-10.5..=-10.0).contains(&rms), "{rms}");
        assert_eq!(track.level(1800, 2000), None);
        assert_eq!(track.level(0, 1200), None);

        assert_eq!(track.silences(-60.0, 200), [(1440, 1680)]);
        assert!(track.silences(-60.0, 300).is_empty());
    }

    #[test]
    fn coarse_levels_match_the_fine_ones() {
        let levels: Vec<_> = (0..500)
            .map(|n| (n, if n == 250 { 0.0 } else { -20.0 }))
            .collect();
        let mut track = track(&levels);
        let [peak, rms] = track.level(0, 60_000).unwrap();
        assert_eq!(peak, 0.0);
        assert!((-26.0..=-24.5).contains(&rms), "{rms}");
        assert_eq!(track.level(40_000, 60_000), Some([-20.0, -26.0]));

        track.remove_before(50_000);
        assert_eq!(track.range(), (50_000, 60_000));
        assert_eq!(track.level(0, 60_000), Some([-20.0, -26.0]));
    }

    #[test]
    fn stores_access_units_and_removes_old_ones() {
        let parent = std::env::temp_dir().join(format!("edinburgh-rec-{}", std::process::id()));
        let abandoned = parent.join("1");
        fs::create_dir_all(&abandoned).unwrap();
        fs::write(abandoned.join(Directory::LOCK), b"").unwrap();

        let recording = Arc::new(Mutex::new(Recording::default()));
        let mut recorder = Recorder::new(parent.clone(), Arc::clone(&recording)).unwrap();
        assert!(!recorder.wants(ID));
        recorder.set(Settings {
            enabled: true,
            minutes: 2,
            excluded: HashSet::from([1]),
        });
        assert!(recorder.wants(ID) && !recorder.wants(ComponentId { sid: 1, scid: 5 }));

        // 48 kHz AAC-LC stereo, 960 samples: the content is not valid, but stored anyway
        let format = AudioFormat {
            sbr: false,
            ps: false,
            codec: "AAC-LC".into(),
            samplerate: 48,
            bitrate: 64,
            au_count: 6,
            channels: 2,
            asc: vec![0x11, 0x94],
        };
        recorder.connected();
        let minutes = 5;
        for n in 0..minutes * 500u32 {
            for _ in 0..5 {
                recorder.frame(1_000_000 + i64::from(n) * SUPERFRAME_MS);
            }
            let frames = vec![n.to_be_bytes().to_vec(), vec![7]];
            let audio = AacpResult::new(5, Some(format.clone()), frames);
            recorder.audio(ID, "Service", audio);
        }
        let seen = crate::history::Seen::once(0);
        let text = |tags: &[(String, String)]| Text {
            seen: seen.clone(),
            text: "Text".into(),
            tags: tags.to_vec(),
        };
        let tags = [("ITEM.TITLE".to_owned(), "Text".to_owned())];
        recorder.label(ID, text(&[]));
        recorder.label(ID, text(&tags));
        for _ in 0..2 {
            recorder.slide(
                ID,
                Slide {
                    seen: seen.clone(),
                    md5: "1".into(),
                    mimetype: "image/png".into(),
                    len: 1,
                    dimensions: None,
                    links: Vec::new(),
                    data: None,
                },
            );
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while lock(&recording)
            .track(ID)
            .is_none_or(|t| t.slides.len() < 2)
        {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }

        {
            let recording = lock(&recording);
            let (start, end) = recording.track(ID).unwrap().range();
            assert_eq!((start, end), (180_000, 300_000));
            let track = recording.track(ID).unwrap();
            assert_eq!(track.labels, [(300_000, text(&tags))]);
            assert_eq!(track.label_at(299_999), None);
            let stored = recording.find(ID, 240_010).unwrap();
            assert_eq!(stored.start, 240_120);
            let audio = stored.read().unwrap();
            assert_eq!(audio.frames, [2001u32.to_be_bytes().to_vec(), vec![7]]);
            assert_eq!(audio.audio_format.unwrap().asc, format.asc);
            assert!(recording.find(ID, 300_000).is_none());
            assert_eq!(recording.error, None);
        }
        assert!(!abandoned.exists());
        let directory = parent.join(std::process::id().to_string());
        // 2 or 3 files of a minute and the lock
        assert!(fs::read_dir(&directory).unwrap().count() <= 4);

        drop(recorder);
        assert!(!directory.exists());
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn keeps_one_clock_over_bursts_and_reconnects() {
        let recording = Arc::new(Mutex::new(Recording::default()));
        let directory = std::env::temp_dir().join("edinburgh-unused");
        let mut recorder = Recorder::new(directory, Arc::clone(&recording)).unwrap();
        let time = |recording: &Mutex<Recording>| {
            let recording = lock(recording);
            (recording.clock, recording.origin + recording.clock)
        };
        recorder.connected();
        // 2.4 s at once: the latest frame is from now
        for _ in 0..100 {
            recorder.frame(10_000);
        }
        assert_eq!(time(&recording), (2400, 10_000));
        recorder.frame(10_024);
        assert_eq!(time(&recording), (2424, 10_024));

        // 60 s without connection
        recorder.connected();
        recorder.frame(70_024);
        let (clock, now) = time(&recording);
        assert_eq!((clock - FRAME_MS) % SUPERFRAME_MS, 0);
        assert!((now - 70_024).abs() <= SUPERFRAME_MS, "{now}");
        let origin = lock(&recording).origin;
        for _ in 0..100 {
            recorder.frame(70_030);
        }
        assert_eq!(lock(&recording).origin, origin);
    }
}
