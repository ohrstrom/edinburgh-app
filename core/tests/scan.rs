//! Scans local servers while connected to one of them.

use std::io::Write;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use edinburgh_app_core::backend::{Backend, Command, Config};
use edinburgh_app_core::model::State;
use edinburgh_app_core::testing::packets;

/// Sends an ensemble to every client, repeated like on air. Returns the port.
fn serve(eid: u16, services: &'static [(u16, u8)]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let packets = packets(eid, services);
                for packet in packets.iter().cycle() {
                    if stream.write_all(packet).is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            });
        }
    });
    port
}

fn wait(backend: &Backend, what: &str, condition: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(&backend.state()) {
        assert!(!backend.crashed(), "backend crashed");
        assert!(Instant::now() < deadline, "timeout: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn finds_ensembles_without_disturbing_the_connected_one() {
    let connected = serve(0x4001, &[(0x4f01, 5)]);
    let other = serve(0x4002, &[(0x4f02, 5), (0x4f03, 6)]);
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let config = Config {
        autoplay: None,
        use_jack: false,
        cache: None,
    };
    let backend = Backend::spawn(config, || {}).unwrap();
    let eid = |s: &State| s.ensemble.as_ref().and_then(|e| e.eid);

    backend.send(Command::Connect(format!("127.0.0.1:{connected}")));
    wait(&backend, "ensemble", |s| eid(s) == Some(0x4001));

    let targets = [other, closed, connected]
        .map(|port| format!("127.0.0.1:{port}").parse().unwrap())
        .to_vec();
    backend.send(Command::Scan(targets));
    wait(&backend, "scan", |s| {
        assert_eq!(eid(s), Some(0x4001), "events of the scan were mixed in");
        s.scan.total == 3 && !s.scan.running
    });

    let state = backend.state();
    assert_eq!(state.scan.done, 3);
    assert_eq!(state.components().len(), 1);
    let mut found: Vec<_> = state
        .scan
        .found
        .iter()
        .map(|f| {
            let sids: Vec<_> = f.services.iter().map(|s| (s.sid, s.audio)).collect();
            (f.eid, f.endpoint.port, f.label.as_str(), sids)
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            (0x4001, connected, "Ensemble", vec![(0x4f01, true)]),
            (
                0x4002,
                other,
                "Ensemble",
                vec![(0x4f02, true), (0x4f03, true)]
            ),
        ]
    );
}
