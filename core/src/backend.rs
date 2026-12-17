//! Network, decoding and audio on a thread of its own. The UI sends commands and reads `State`.

use std::collections::VecDeque;
use std::future::{Future, pending};
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dablib::dab::DabSource;
use dablib::dab::bus::{DabEvent, init_event_bus};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::audio::{Measured, Player};
use crate::cache::Cache;
use crate::framing::Framer;
use crate::history::{ServiceKey, Slide, Text};
use crate::model::{ComponentId, Link, Logo, Replay, Sls, State, Stats};
use crate::recorder::{Recorder, Recording, Settings};
use crate::scan::{Received, ScanTarget, Scanner};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RECONNECT_DELAY: Duration = Duration::from_secs(5);
/// Without any data for this long the connection is taken as lost, if it may be reconnected.
const STALLED: Duration = Duration::from_secs(5);
const MAX_LEVELS: usize = 256;
/// Recorded audio that is queued for playback.
const REPLAY_BUFFER: Duration = Duration::from_millis(600);
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum Command {
    Connect(String),
    /// Connect and play a service as soon as it is known.
    Tune {
        addr: String,
        sid: Option<u32>,
    },
    Disconnect,
    /// Reconnect when a connection that delivered data is lost.
    Reconnect(bool),
    Play(ComponentId),
    Stop,
    Volume(f32),
    ResetLoudness,
    /// Replaces a running scan.
    Scan(Vec<ScanTarget>),
    StopScan,
    /// Drop the results of a target.
    ForgetScan(ScanTarget),
    ClearHistory(ServiceKey),
    Record(Settings),
    ClearRecording,
    /// Measure the levels of all services.
    Monitor(bool),
    /// Play a recorded service from a time (ms) on.
    Replay(ComponentId, i64),
}

/// Service to play once it is known.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    Sid(u32),
    Scid(u8),
}

#[derive(Clone, Debug)]
pub struct Config {
    pub autoplay: Option<Target>,
    pub use_jack: bool,
    /// Directory to keep logos and the PAD history in.
    pub cache: Option<PathBuf>,
}

type SharedState = Arc<Mutex<State>>;

fn lock(state: &SharedState) -> MutexGuard<'_, State> {
    // a panic of the backend must not take down the UI
    state.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Backend {
    state: SharedState,
    recording: Arc<Mutex<Recording>>,
    commands: Option<UnboundedSender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl Backend {
    /// `notify` is called after each change of the state, at the rate of the received data.
    /// The event bus of `dablib` is global: only one backend per process is possible.
    pub fn spawn(config: Config, notify: impl Fn() + Send + 'static) -> io::Result<Self> {
        let state = SharedState::default();
        let (commands, receiver) = unbounded_channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let worker_state = Arc::clone(&state);
        let recording = Arc::new(Mutex::new(Recording::default()));
        let worker_recording = Arc::clone(&recording);
        let thread = thread::Builder::new()
            .name("backend".into())
            .spawn(move || {
                runtime.block_on(
                    Worker::new(config, worker_state, worker_recording).run(notify, receiver),
                );
                // do not wait for a pending name lookup
                runtime.shutdown_background();
            })?;
        Ok(Self {
            state,
            recording,
            commands: Some(commands),
            thread: Some(thread),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub fn recording(&self) -> MutexGuard<'_, Recording> {
        self.recording.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    pub fn crashed(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // the worker ends when the command channel is closed
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Connection {
    Idle,
    Connecting(Pin<Box<dyn Future<Output = io::Result<TcpStream>>>>),
    Open {
        stream: TcpStream,
        framer: Framer,
        buffer: Vec<u8>,
    },
}

enum Input {
    Connected(TcpStream),
    Frames {
        bytes: usize,
        /// None: dropped because of a CRC error
        frames: Vec<Option<Vec<u8>>>,
    },
    Closed(String),
}

impl Connection {
    fn connect(addr: String, delay: Duration) -> Self {
        Self::Connecting(Box::pin(async move {
            sleep(delay).await;
            timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
                .await
                .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
        }))
    }

    /// Cancel safe, as used in `select!`.
    async fn next(&mut self) -> Input {
        match self {
            Self::Idle => pending().await,
            Self::Connecting(connecting) => match connecting.as_mut().await {
                Ok(stream) => Input::Connected(stream),
                Err(error) => Input::Closed(format!("Unable to connect: {error}")),
            },
            Self::Open {
                stream,
                framer,
                buffer,
            } => match stream.read(buffer).await {
                Ok(0) => Input::Closed("Connection closed by peer".into()),
                Ok(bytes) => Input::Frames {
                    bytes,
                    frames: framer.feed(&buffer[..bytes]),
                },
                Err(error) => Input::Closed(format!("Connection lost: {error}")),
            },
        }
    }
}

struct Worker {
    state: SharedState,
    connection: Connection,
    source: DabSource,
    events: UnboundedReceiver<DabEvent>,
    player: Player,
    autoplay: Option<Target>,
    bytes_since_tick: usize,
    reconnect: bool,
    /// Data was received since the user connected.
    established: bool,
    received: Instant,
    scanner: Option<Scanner>,
    cache: Option<Cache>,
    recorder: Option<Recorder>,
    recording: Arc<Mutex<Recording>>,
    /// Service and time of what is played next from the recording.
    replay: Option<(ComponentId, i64)>,
}

impl Worker {
    fn new(config: Config, state: SharedState, recording: Arc<Mutex<Recording>>) -> Self {
        let directory = config.cache.clone().unwrap_or_else(|| {
            let directory = std::env::temp_dir();
            directory.join("edinburgh-gui")
        });
        let recorder = Recorder::new(directory.join("recordings"), Arc::clone(&recording))
            .inspect_err(|error| tracing::warn!("Recorder: not available: {error}"))
            .ok();
        let now = chrono::Utc::now().timestamp();
        let cache = config
            .cache
            .and_then(|directory| match Cache::open(directory, now) {
                Ok((cache, history, logos)) => {
                    let mut state = lock(&state);
                    state.history = history;
                    logos.into_iter().for_each(|logo| state.set_logo(logo));
                    Some(cache)
                }
                Err(error) => {
                    tracing::warn!("Cache: not available: {error}");
                    None
                }
            });
        Self {
            state,
            connection: Connection::Idle,
            source: DabSource::new(None, None, None),
            events: init_event_bus(),
            player: Player::new(config.use_jack),
            autoplay: config.autoplay,
            bytes_since_tick: 0,
            reconnect: false,
            established: false,
            received: Instant::now(),
            scanner: None,
            cache,
            recorder,
            recording,
            replay: None,
        }
    }

    async fn run(mut self, notify: impl Fn(), mut commands: UnboundedReceiver<Command>) {
        const TICK: Duration = Duration::from_secs(1);
        let mut tick = interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut saved = Instant::now();
        let mut replay = interval(Duration::from_millis(50));
        replay.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.command(command),
                    None => break,
                },
                input = self.connection.next() => self.input(input).await,
                received = Scanner::next(&mut self.scanner) => {
                    if !self.scan_received(received).await {
                        continue;
                    }
                }
                _ = replay.tick(), if self.replay.is_some() => {
                    self.continue_replay();
                    continue;
                }
                _ = tick.tick() => {
                    if self.reconnect
                        && matches!(self.connection, Connection::Open { .. })
                        && self.received.elapsed() > STALLED
                    {
                        self.closed("No more data received".into());
                    }
                    let bytes = std::mem::take(&mut self.bytes_since_tick);
                    let mut state = lock(&self.state);
                    if saved.elapsed() >= SAVE_INTERVAL {
                        saved = Instant::now();
                        if let Some(cache) = &self.cache {
                            cache.save(&mut state.history);
                        }
                    }
                    if state.link != Link::Connected {
                        continue;
                    }
                    // the receive rate in DabStats is not calculated
                    state.stats.kbps = bytes as f64 * 8.0 / 1000.0 / TICK.as_secs_f64();
                }
            }
            notify();
        }
        if let Some(cache) = &self.cache {
            cache.save(&mut lock(&self.state).history);
        }
    }

    fn command(&mut self, command: Command) {
        tracing::debug!("{command:?}");
        match command {
            Command::Connect(addr) => {
                self.disconnect(None);
                self.connect(addr, Duration::ZERO);
            }
            Command::Tune { addr, sid } => {
                self.autoplay = sid.map(Target::Sid);
                self.command(Command::Connect(addr));
            }
            Command::Disconnect => {
                self.autoplay = None;
                self.disconnect(None);
            }
            Command::Reconnect(reconnect) => self.reconnect = reconnect,
            Command::Play(id) => {
                self.autoplay = None;
                self.stop_replay();
                let mut state = lock(&self.state);
                if state.component(id).is_some_and(|c| c.is_audio()) {
                    state.error = None;
                    state.set_playing(Some(id));
                }
            }
            Command::Stop => {
                self.autoplay = None;
                self.stop_replay();
                lock(&self.state).set_playing(None);
                self.player.stop();
            }
            Command::ResetLoudness => self.player.reset_loudness(),
            Command::Volume(volume) => self.player.set_volume(volume),
            Command::Scan(targets) => {
                self.scanner = Scanner::start(&targets, &mut lock(&self.state).scan);
            }
            Command::StopScan => {
                self.scanner = None;
                lock(&self.state).scan.running = false;
            }
            Command::ForgetScan(target) => lock(&self.state).scan.forget(&target),
            Command::Record(settings) => {
                if let Some(recorder) = &mut self.recorder {
                    recorder.set(settings);
                }
            }
            Command::Monitor(monitor) => {
                if let Some(recorder) = &mut self.recorder {
                    recorder.monitor(monitor);
                }
            }
            Command::ClearRecording => {
                if self.replay.is_some() {
                    self.command(Command::Stop);
                }
                if let Some(recorder) = &mut self.recorder {
                    recorder.clear();
                }
            }
            Command::Replay(id, time) => {
                let label = self.recording().track(id).map(|t| t.label.clone());
                let Some(label) = label else {
                    return;
                };
                self.autoplay = None;
                self.player.restart();
                self.replay = Some((id, time));
                let mut state = lock(&self.state);
                state.error = None;
                state.set_playing(None);
                state.replay = Some(Replay::new(id, label, time));
            }
            Command::ClearHistory(key) => lock(&self.state).history.clear(key),
        }
    }

    fn recording(&self) -> MutexGuard<'_, Recording> {
        self.recording.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stop_replay(&mut self) {
        if self.replay.take().is_some() {
            self.player.restart();
            let mut state = lock(&self.state);
            state.replay = None;
            state.clear_measured();
        }
    }

    /// Queue recorded audio. Gaps are skipped, at the end it waits for new audio.
    fn continue_replay(&mut self) {
        while self.player.queued() < REPLAY_BUFFER {
            let Some((id, time)) = self.replay else {
                return;
            };
            let Some(stored) = self.recording().find(id, time) else {
                return;
            };
            let result = match stored.read() {
                Ok(audio) => self.player.feed(&audio),
                // deleted in the meantime
                Err(_) => Ok(Measured::default()),
            };
            self.replay = Some((id, stored.start + 1));
            let heard = match &result {
                Ok(measured) => measured.levels.first().map(|(at, _)| *at),
                Err(_) => None,
            };
            self.measured(result);
            let mut state = lock(&self.state);
            if let (Some(replay), Some(heard)) = (&mut state.replay, heard) {
                replay.set_anchor(heard, stored.start, stored.end());
            }
        }
    }

    /// Hand over the measurements of audio that was queued, or stop if it cannot be played.
    fn measured(&mut self, result: anyhow::Result<Measured>) {
        let mut state = lock(&self.state);
        match result {
            Ok(measured) => {
                // nobody takes them while the window is hidden
                fn append<T>(queue: &mut VecDeque<T>, new: Vec<T>) {
                    queue.extend(new);
                    queue.drain(..queue.len().saturating_sub(MAX_LEVELS));
                }
                append(&mut state.levels, measured.levels);
                append(&mut state.analysis, measured.analysis);
            }
            Err(error) => {
                tracing::error!("Audio: {error:#}");
                state.error = Some(format!("Audio: {error:#}"));
                state.set_playing(None);
                state.replay = None;
                self.replay = None;
                self.player.stop();
            }
        }
    }

    /// Returns true if the state changed.
    async fn scan_received(&mut self, received: Received) -> bool {
        let Some(scanner) = &mut self.scanner else {
            return false;
        };
        // `input` leaves no events of the connected ensemble on the bus: all are of the scan
        let events = &mut self.events;
        let updates = || {
            let mut latest = None;
            while let Ok(event) = events.try_recv() {
                if let DabEvent::EnsembleUpdated(ensemble) = event {
                    latest = Some(ensemble);
                }
            }
            latest
        };
        let Some(result) = scanner.handle(received, updates).await else {
            return false;
        };
        let mut state = lock(&self.state);
        scanner.apply(result, &mut state.scan);
        if !state.scan.running {
            self.scanner = None;
        }
        true
    }

    fn connect(&mut self, addr: String, delay: Duration) {
        let mut state = lock(&self.state);
        state.link = Link::Connecting;
        state.addr = addr.clone();
        self.connection = Connection::connect(addr, delay);
    }

    /// The connection ended, but not on request.
    fn closed(&mut self, reason: String) {
        tracing::warn!("{reason}");
        if !(self.reconnect && self.established) {
            self.disconnect(Some(reason));
            return;
        }
        let (addr, playing) = {
            let state = lock(&self.state);
            (state.addr.clone(), state.playing)
        };
        // an earlier target is kept as long as it was not found
        self.autoplay = playing.map(|id| Target::Sid(id.sid)).or(self.autoplay);
        self.disconnect(Some(format!("{reason}, reconnecting")));
        self.established = true;
        self.connect(addr, RECONNECT_DELAY);
    }

    fn disconnect(&mut self, error: Option<String>) {
        self.connection = Connection::Idle;
        self.established = false;
        self.source = DabSource::new(None, None, None);
        self.bytes_since_tick = 0;
        // recordings can be played without a connection
        if self.replay.is_none() {
            self.player.stop();
        }
        let mut state = lock(&self.state);
        state.link = Link::Disconnected;
        state.stats = Stats::default();
        state.error = error;
        state.clear_ensemble();
    }

    async fn input(&mut self, input: Input) {
        match input {
            Input::Connected(stream) => {
                tracing::info!("Connected");
                self.connection = Connection::Open {
                    stream,
                    framer: Framer::default(),
                    buffer: vec![0; 16 * 1024],
                };
                self.received = Instant::now();
                if let Some(recorder) = &mut self.recorder {
                    recorder.connected();
                }
                let mut state = lock(&self.state);
                state.link = Link::Connected;
                state.error = None;
            }
            Input::Closed(reason) => self.closed(reason),
            Input::Frames { bytes, frames } => {
                self.bytes_since_tick += bytes;
                self.received = Instant::now();
                let valid = frames.iter().flatten().count();
                self.established |= valid > 0;
                {
                    let mut state = lock(&self.state);
                    state.stats.bytes += bytes as u64;
                    state.stats.frames += valid as u64;
                    state.stats.dropped += (frames.len() - valid) as u64;
                }
                for frame in frames {
                    if let Some(recorder) = &mut self.recorder {
                        // also for a dropped frame: the audio missing is a gap
                        recorder.frame(chrono::Utc::now().timestamp_millis());
                    }
                    let Some(frame) = frame else {
                        continue;
                    };
                    self.source.feed(&frame).await;
                    // events are emitted while feeding: none are left over after a disconnect
                    while let Ok(event) = self.events.try_recv() {
                        self.event(event);
                    }
                }
            }
        }
    }

    fn event(&mut self, event: DabEvent) {
        match event {
            DabEvent::AacpFramesExtracted(audio) => {
                let playing = {
                    let state = lock(&self.state);
                    if let Some((id, label)) = state.audio_service(audio.scid) {
                        let recorder = self.recorder.as_mut().filter(|r| r.wants(id));
                        if let Some(recorder) = recorder
                            && recorder.audio(id, label, audio.clone())
                        {
                            let pad = state.pad.get(&audio.scid);
                            if let Some(dl) = pad.and_then(|p| p.dl.as_ref()) {
                                recorder.label(id, Text::new(dl));
                            }
                        }
                    }
                    state.playing.map(|id| id.scid) == Some(audio.scid)
                };
                if playing {
                    let result = self.player.feed(&audio);
                    self.measured(result);
                }
            }
            DabEvent::DabStatsUpdated(stats) => {
                let mut state = lock(&self.state);
                let now = chrono::Utc::now().timestamp_micros();
                state
                    .stats
                    .margins
                    .add(stats.timestamp, Instant::now(), now);
                state.apply(DabEvent::DabStatsUpdated(stats));
            }
            DabEvent::DlObjectReceived(dl) => {
                let mut state = lock(&self.state);
                if let Some((id, _)) = state.audio_service(dl.scid)
                    && let Some(recorder) = self.recorder.as_ref().filter(|r| r.records(id))
                {
                    recorder.label(id, Text::new(&dl));
                }
                state.apply(DabEvent::DlObjectReceived(dl));
            }
            // images are decoded without holding the lock
            DabEvent::MotImageReceived(image) => {
                let scid = image.scid;
                let data = Arc::new(image.data.clone());
                let sls = Sls::from(image);
                if let Some(cache) = &mut self.cache {
                    cache.add_image(&sls.picture.md5, &data);
                }
                let mut state = lock(&self.state);
                if let Some((id, _)) = state.audio_service(scid)
                    && let Some(recorder) = self.recorder.as_ref().filter(|r| r.records(id))
                {
                    // many in an hour: in memory only if there is no cache to read them from
                    let data = self.cache.is_none().then(|| Arc::clone(&data));
                    recorder.slide(id, Slide::new(&sls, data));
                }
                state.record_slide(scid, Slide::new(&sls, Some(data)));
                state.set_sls(scid, sls);
            }
            DabEvent::SpiServiceLogoReceived(logo) => {
                let data = logo.data.clone();
                let logo = Logo::from(logo);
                let mut state = lock(&self.state);
                if let Some(cache) = self.cache.as_mut().filter(|_| state.is_better(&logo)) {
                    cache.set_logo(&logo, &data);
                }
                state.set_logo(logo);
            }
            event => {
                let is_ensemble = matches!(event, DabEvent::EnsembleUpdated(_));
                let mut state = lock(&self.state);
                let was_playing = state.playing.is_some();
                state.apply(event);
                if is_ensemble && let Some(id) = self.autoplay.and_then(|t| find_target(&state, t))
                {
                    self.autoplay = None;
                    if self.replay.take().is_some() {
                        state.replay = None;
                        self.player.restart();
                    }
                    state.set_playing(Some(id));
                }
                if was_playing && state.playing.is_none() {
                    tracing::info!("The playing service left the ensemble");
                    self.player.stop();
                }
            }
        }
    }
}

fn find_target(state: &State, target: Target) -> Option<ComponentId> {
    match target {
        Target::Sid(sid) => state.primary_audio(sid),
        Target::Scid(scid) => state
            .components()
            .iter()
            .find(|c| c.id.scid == scid && c.is_audio())
            .map(|c| c.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(backend: &Backend, what: &str, condition: impl Fn(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !condition(&backend.state()) {
            assert!(!backend.crashed(), "backend crashed");
            assert!(Instant::now() < deadline, "timeout: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    // the only test using the backend: the event bus can be initialized once per process
    #[test]
    #[ignore = "needs EDI_ADDR=host:port and an audio device (playback is muted)"]
    fn receives_and_plays_a_live_ensemble() {
        let addr = std::env::var("EDI_ADDR").expect("EDI_ADDR");
        let config = Config {
            autoplay: None,
            use_jack: false,
            cache: None,
        };
        let backend = Backend::spawn(config, || {}).unwrap();
        backend.send(Command::Volume(0.0));

        backend.send(Command::Connect("127.0.0.1:1".into()));
        wait(&backend, "connection error", |s| s.error.is_some());

        for _ in 0..2 {
            backend.send(Command::Connect(addr.clone()));
            wait(&backend, "ensemble", |s| {
                s.ensemble.as_ref().is_some_and(|e| e.complete)
                    && s.components().iter().any(|c| c.is_audio())
            });
            let audio: Vec<_> = {
                let state = backend.state();
                assert_eq!(state.error, None);
                let components = state.components();
                components
                    .iter()
                    .filter(|c| c.is_audio())
                    .map(|c| c.id)
                    .collect()
            };
            for &id in audio.iter().take(2) {
                backend.send(Command::Play(id));
                wait(&backend, "audio", |s| {
                    s.playing == Some(id) && s.levels.len() > 10
                });
                // a source may start with a burst, but then the queue neither grows nor runs dry
                let queued = || {
                    let last = backend.state().levels.back().unwrap().0;
                    last.saturating_duration_since(Instant::now()).as_secs_f32()
                };
                thread::sleep(Duration::from_secs(2));
                let before = queued();
                thread::sleep(Duration::from_secs(8));
                let after = queued();
                println!("{id:?}: {before:.2} s, {after:.2} s queued");
                assert!(after > 0.0 && (after - before).abs() < 0.5);
            }
            wait(&backend, "DL", |s| s.pad.values().any(|p| p.dl.is_some()));
            wait(&backend, "SLS", |s| {
                let pixels = |p: &crate::model::Pad| p.sls.as_ref()?.picture.pixels.clone();
                s.pad.values().any(|p| pixels(p).is_some())
            });
            wait(&backend, "rate", |s| s.stats.kbps > 0.0);

            backend.send(Command::Stop);
            wait(&backend, "stop", |s| s.playing.is_none());
            backend.send(Command::Disconnect);
            wait(&backend, "disconnect", |s| {
                s.link == Link::Disconnected && s.ensemble.is_none() && s.pad.is_empty()
            });
        }
    }
}
