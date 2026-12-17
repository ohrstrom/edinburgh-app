//! A source that closes the connection, or stops sending.

use std::io::Write;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use edinburgh_app_core::backend::{Backend, Command, Config};
use edinburgh_app_core::model::{Link, State};
use edinburgh_app_core::testing::packets;

fn wait(backend: &Backend, what: &str, condition: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition(&backend.state()) {
        assert!(!backend.crashed(), "backend crashed");
        assert!(Instant::now() < deadline, "timeout: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reconnects_only_when_requested_and_after_data_was_received() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let packets = packets(0x4001 + n as u16, &[(0x4f01, 5)]);
            if n == 0 {
                let mut corrupt = packets[0].clone();
                *corrupt.last_mut().unwrap() ^= 1;
                stream.write_all(&corrupt).unwrap();
            }
            for packet in packets {
                stream.write_all(&packet).unwrap();
            }
            thread::sleep(Duration::from_millis(300));
            if n == 1 {
                // stays open, but silent
                thread::sleep(Duration::from_secs(8));
            }
        }
    });
    let config = Config {
        autoplay: None,
        use_jack: false,
        cache: None,
    };
    let backend = Backend::spawn(config, || {}).unwrap();
    let eid = |s: &State| s.ensemble.as_ref().and_then(|e| e.eid);

    backend.send(Command::Reconnect(true));
    backend.send(Command::Connect(addr.clone()));
    wait(&backend, "first", |s| {
        eid(s) == Some(0x4001) && s.stats.dropped == 1
    });
    // the clock of the recorder includes the dropped frame
    let frames = packets(0x4001, &[(0x4f01, 5)]).len() as i64 + 1;
    wait(&backend, "clock", |_| {
        backend.recording().clock == frames * 24
    });
    wait(&backend, "closed", |s| {
        s.link == Link::Connecting && s.error.is_some()
    });
    wait(&backend, "second", |s| {
        eid(s) == Some(0x4002) && s.error.is_none() && s.stats.dropped == 0
    });
    wait(&backend, "third, after a stall", |s| eid(s) == Some(0x4003));

    backend.send(Command::Disconnect);
    wait(&backend, "disconnect", |s| s.link == Link::Disconnected);

    // never worked: the address is probably wrong
    backend.send(Command::Connect("127.0.0.1:1".into()));
    wait(&backend, "refused", |s| {
        s.link == Link::Disconnected && s.error.is_some()
    });

    backend.send(Command::Reconnect(false));
    backend.send(Command::Connect(addr));
    wait(&backend, "fourth", |s| eid(s) == Some(0x4004));
    wait(&backend, "closed", |s| {
        s.link == Link::Disconnected && s.error.is_some()
    });
}
