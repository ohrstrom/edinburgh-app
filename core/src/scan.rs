//! Looks for ensembles on ranges of ports, as `ensemble-directory` does.
//!
//! The tasks only receive. Decoding is left to the backend: `DabSource` reports to the global
//! event bus, so its events have to be told apart from those of the connected ensemble.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::pending;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use dablib::dab::{DabSource, Ensemble};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

use crate::framing::Framer;

const PARALLEL: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For receiving all labels, after connecting.
const RECEIVE_TIMEOUT: Duration = Duration::from_secs(10);
/// An ensemble counts as complete when all services known so far have a label. Wait for some
/// frames (24 ms each), so that the services are known.
const MIN_FRAMES: usize = 25;
const MAX_PORTS: u16 = 1000;

/// Ports of a host: "host:port" or "host:first-last".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanTarget {
    pub host: String,
    pub first: u16,
    pub last: u16,
}

impl FromStr for ScanTarget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (host, ports) = s.trim().rsplit_once(':').ok_or("host:port is missing")?;
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err("invalid host".into());
        }
        let (first, last) = ports.split_once('-').unwrap_or((ports, ports));
        let port = |s: &str| match s.trim().parse::<u16>() {
            Ok(port) if port > 0 => Ok(port),
            _ => Err(format!("invalid port: {s}")),
        };
        let (first, last) = (port(first)?, port(last)?);
        if last < first {
            return Err("the last port is below the first".into());
        }
        if last - first >= MAX_PORTS {
            return Err(format!("more than {MAX_PORTS} ports"));
        }
        Ok(Self {
            host: host.into(),
            first,
            last,
        })
    }
}

impl fmt::Display for ScanTarget {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.first)?;
        if self.last != self.first {
            write!(f, "-{}", self.last)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

impl FromStr for Endpoint {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (host, port) = s.trim().rsplit_once(':').ok_or("host:port is missing")?;
        let port = port.parse().map_err(|_| format!("invalid port: {port}"))?;
        Ok(Self {
            host: host.into(),
            port,
        })
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FoundService {
    pub sid: u32,
    pub label: String,
    /// Has a component that can be played.
    pub audio: bool,
}

/// An ensemble found by a scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub endpoint: Endpoint,
    pub eid: u16,
    pub label: String,
    /// Capacity units in use
    pub cus: usize,
    pub services: Vec<FoundService>,
    /// False if the latest scan did not find it any more.
    pub reachable: bool,
}

impl Found {
    /// None without an EId.
    pub fn new(endpoint: Endpoint, ensemble: &Ensemble) -> Option<Self> {
        let mut services: Vec<_> = ensemble
            .services
            .iter()
            .map(|s| FoundService {
                sid: s.sid,
                label: s.label.clone().unwrap_or_else(|| "(no label)".into()),
                audio: s
                    .components
                    .iter()
                    .any(|c| c.transport == dablib::dab::Transport::StreamAudio),
            })
            .collect();
        services.sort_by_cached_key(|s| (s.label.to_lowercase(), s.sid));
        Some(Self {
            endpoint,
            eid: ensemble.eid?,
            label: ensemble.label.clone().unwrap_or_else(|| "-".into()),
            cus: ensemble.subchannels.iter().filter_map(|s| s.size).sum(),
            services,
            reachable: true,
        })
    }
}

/// Progress and results, part of the state shown by the UI.
#[derive(Default)]
pub struct Scan {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Ordered by host and port. Results of earlier scans are kept.
    pub found: Vec<Found>,
    /// As last received since the start of the app. Results in `found` can be older.
    pub ensembles: HashMap<Endpoint, Ensemble>,
}

impl Scan {
    fn update(&mut self, endpoint: Endpoint, ensemble: Option<Ensemble>) {
        let found = ensemble.and_then(|ensemble| {
            let found = Found::new(endpoint.clone(), &ensemble)?;
            self.ensembles.insert(endpoint.clone(), ensemble);
            Some(found)
        });
        let key = |e: &Endpoint| (e.host.clone(), e.port);
        let position = self
            .found
            .binary_search_by_key(&key(&endpoint), |f| key(&f.endpoint));
        match (position, found) {
            (Ok(n), Some(found)) => self.found[n] = found,
            (Ok(n), None) => self.found[n].reachable = false,
            (Err(n), Some(found)) => self.found.insert(n, found),
            (Err(_), None) => {}
        }
    }

    /// An ensemble that was connected: newer than what a scan found there.
    pub(crate) fn refresh(&mut self, addr: &str, ensemble: Ensemble) {
        let Ok(endpoint) = addr.parse::<Endpoint>() else {
            return;
        };
        if ensemble.complete && self.found.iter().any(|f| f.endpoint == endpoint) {
            self.update(endpoint, Some(ensemble));
        }
    }

    pub fn forget(&mut self, target: &ScanTarget) {
        let kept =
            |e: &Endpoint| e.host != target.host || !(target.first..=target.last).contains(&e.port);
        self.found.retain(|f| kept(&f.endpoint));
        self.ensembles.retain(|e, _| kept(e));
    }
}

pub(crate) enum Received {
    Packets(Endpoint, Vec<Vec<u8>>),
    Ended(Endpoint),
}

struct Decoding {
    source: DabSource,
    ensemble: Option<Ensemble>,
    frames: usize,
}

/// A running scan. Dropping it closes all connections.
pub(crate) struct Scanner {
    /// Not finished yet.
    open: HashMap<Endpoint, AbortHandle>,
    decoding: HashMap<Endpoint, Decoding>,
    received: Receiver<Received>,
    _tasks: JoinSet<()>,
}

impl Scanner {
    pub fn start(targets: &[ScanTarget], scan: &mut Scan) -> Option<Self> {
        let endpoints: HashSet<_> = targets
            .iter()
            .flat_map(|t| {
                (t.first..=t.last).map(|port| Endpoint {
                    host: t.host.clone(),
                    port,
                })
            })
            .collect();
        (scan.done, scan.total, scan.running) = (0, endpoints.len(), !endpoints.is_empty());
        if endpoints.is_empty() {
            return None;
        }

        let mut ordered: Vec<_> = endpoints.into_iter().collect();
        ordered.sort_by(|a, b| (&a.host, a.port).cmp(&(&b.host, b.port)));
        let (sender, received) = channel(PARALLEL);
        let semaphore = Arc::new(Semaphore::new(PARALLEL));
        let mut tasks = JoinSet::new();
        let mut open = HashMap::new();
        for endpoint in ordered {
            let (sender, semaphore) = (sender.clone(), Arc::clone(&semaphore));
            let key = endpoint.clone();
            let task = tasks.spawn(async move {
                let Ok(_permit) = semaphore.acquire().await else {
                    return;
                };
                let receiving = receive(&endpoint, &sender);
                if let Err(reason) = receiving.await {
                    tracing::debug!("Scan: {endpoint}: {reason}");
                }
                let _ = sender.send(Received::Ended(endpoint)).await;
            });
            open.insert(key, task);
        }
        Some(Self {
            open,
            decoding: HashMap::new(),
            received,
            _tasks: tasks,
        })
    }

    /// Cancel safe, as used in `select!`.
    pub async fn next(scanner: &mut Option<Self>) -> Received {
        match scanner {
            Some(scanner) => match scanner.received.recv().await {
                Some(received) => received,
                None => pending().await,
            },
            None => pending().await,
        }
    }

    /// Decode received packets. `updates` returns the latest ensemble on the event bus and has to
    /// empty the bus. Returns the result once an endpoint is finished.
    pub async fn handle(
        &mut self,
        received: Received,
        mut updates: impl FnMut() -> Option<Ensemble>,
    ) -> Option<(Endpoint, Option<Ensemble>)> {
        match received {
            Received::Packets(endpoint, packets) => {
                // packets can be left over from a finished endpoint
                if !self.open.contains_key(&endpoint) {
                    return None;
                }
                let decoding = self
                    .decoding
                    .entry(endpoint.clone())
                    .or_insert_with(|| Decoding {
                        source: DabSource::new(None, None, None),
                        ensemble: None,
                        frames: 0,
                    });
                for packet in packets {
                    decoding.source.feed(&packet).await;
                    decoding.frames += 1;
                    if let Some(ensemble) = updates() {
                        decoding.ensemble = Some(ensemble);
                    }
                }
                let complete = decoding.ensemble.as_ref().is_some_and(|e| e.complete);
                if complete && decoding.frames >= MIN_FRAMES {
                    self.finish(endpoint)
                } else {
                    None
                }
            }
            // also with labels missing: better than not showing it at all
            Received::Ended(endpoint) => self.finish(endpoint),
        }
    }

    fn finish(&mut self, endpoint: Endpoint) -> Option<(Endpoint, Option<Ensemble>)> {
        // closes the connection, the next endpoint can start
        self.open.remove(&endpoint)?.abort();
        let ensemble = self.decoding.remove(&endpoint).and_then(|d| d.ensemble);
        Some((endpoint, ensemble))
    }

    pub fn apply(&self, result: (Endpoint, Option<Ensemble>), scan: &mut Scan) {
        scan.update(result.0, result.1);
        scan.done = scan.total - self.open.len();
        scan.running = !self.open.is_empty();
    }
}

async fn receive(endpoint: &Endpoint, sender: &Sender<Received>) -> Result<(), String> {
    let connect = TcpStream::connect((unbracketed(&endpoint.host), endpoint.port));
    let mut stream = timeout(CONNECT_TIMEOUT, connect)
        .await
        .map_err(|_| "connection timed out")?
        .map_err(|e| e.to_string())?;
    let receiving = async {
        let mut framer = Framer::default();
        let mut buffer = vec![0; 16 * 1024];
        loop {
            match stream.read(&mut buffer).await {
                Ok(0) => return Err("closed by peer".to_owned()),
                Ok(count) => {
                    let packets = framer
                        .feed(&buffer[..count])
                        .into_iter()
                        .flatten()
                        .collect();
                    let packets = Received::Packets(endpoint.clone(), packets);
                    if sender.send(packets).await.is_err() {
                        return Ok(());
                    }
                }
                Err(error) => return Err(error.to_string()),
            }
        }
    };
    timeout(RECEIVE_TIMEOUT, receiving)
        .await
        .unwrap_or_else(|_| Err("no complete ensemble".into()))
}

/// [::1] as needed for a tuple of host and port.
fn unbracketed(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::ensemble;

    #[test]
    fn parses_hosts_with_a_port_or_a_range() {
        for text in [
            "edi.example.org:8855",
            "edi.example.org:8101-8104",
            "[::1]:9201",
        ] {
            let target: ScanTarget = text.parse().unwrap();
            assert_eq!(target.to_string(), text);
        }
        for text in [
            "",
            "host",
            ":1",
            "host:",
            "host:0",
            "host:9-8",
            "host:1-70000",
            "host:1-1001",
        ] {
            assert!(text.parse::<ScanTarget>().is_err(), "{text}");
        }
    }

    #[test]
    fn keeps_results_that_are_not_reachable_until_their_target_is_forgotten() {
        let mut scan = Scan::default();
        let endpoint = |port: u16| format!("host:{port}").parse::<Endpoint>().unwrap();
        for (port, eid) in [(2, 0x4002), (1, 0x4001), (2, 0x4003)] {
            scan.update(endpoint(port), Some(ensemble(eid, &[(0x4f01, 5)])));
        }
        scan.update(endpoint(1), None);
        scan.update(endpoint(3), None);
        let list: Vec<_> = scan.found.iter().map(|f| (f.eid, f.reachable)).collect();
        assert_eq!(list, [(0x4001, false), (0x4003, true)]);
        let eid = |scan: &Scan, port| scan.ensembles.get(&endpoint(port)).and_then(|e| e.eid);
        assert_eq!(eid(&scan, 1), Some(0x4001));
        assert_eq!(eid(&scan, 2), Some(0x4003));

        // only what was found
        scan.refresh("host:2", ensemble(0x4004, &[(0x4f01, 5)]));
        scan.refresh("host:3", ensemble(0x4005, &[(0x4f01, 5)]));
        assert_eq!((scan.found[1].eid, scan.found.len()), (0x4004, 2));

        scan.forget(&"host:1".parse().unwrap());
        assert_eq!(scan.found.len(), 1);
        assert_eq!((eid(&scan, 1), eid(&scan, 2)), (None, Some(0x4004)));
        scan.forget(&"other:1-9".parse().unwrap());
        assert_eq!(scan.found.len(), 1);
    }
}
