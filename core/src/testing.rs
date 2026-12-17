//! Synthetic EDI for tests. The ensemble types of `dablib` can only be created by decoding.

use std::sync::{Arc, Mutex};

use dablib::dab::spi::SpiProgrammeInformation;
use dablib::dab::spi::binary::Document;
use dablib::dab::spi::model::ProgrammeInformation;
use dablib::dab::{DabSource, Ensemble};
use dablib::utils::calc_crc16_ccitt;

pub fn af_packet(payload: &[u8]) -> Vec<u8> {
    let mut packet = b"AF".to_vec();
    packet.extend((payload.len() as u32).to_be_bytes());
    packet.extend([0, 0, 0x90, b'T']);
    packet.extend(payload);
    packet.extend(calc_crc16_ccitt(&packet).to_be_bytes());
    packet
}

fn edi_frame(cif: u8, figs: &[Vec<u8>]) -> Vec<u8> {
    let mut value = vec![0x40, cif, 0xff, 0x40, 0, 0];
    for n in 0..3 {
        let mut fib = figs.get(n).cloned().unwrap_or_default();
        fib.resize(30, 0xff);
        fib.extend(calc_crc16_ccitt(&fib).to_be_bytes());
        value.extend(fib);
    }
    let mut tag = b"deti".to_vec();
    tag.extend((value.len() as u32 * 8).to_be_bytes());
    tag.extend(value);
    af_packet(&tag)
}

fn label(extension: u8, id: u16, text: &str) -> Vec<u8> {
    let mut fig = vec![(1 << 5) | 21, extension];
    fig.extend(id.to_be_bytes());
    fig.extend(format!("{text:<16}").as_bytes());
    fig.extend([0xff, 0]);
    fig
}

/// EDI packets signalling an ensemble with one DAB+ service per (SId, SubChId).
pub fn packets(eid: u16, services: &[(u16, u8)]) -> Vec<Vec<u8>> {
    let [e0, e1] = eid.to_be_bytes();
    let mut frames = vec![vec![vec![5, 0, e0, e1, 0, 0], label(0, eid, "Ensemble")]];
    for &(sid, scid) in services {
        let [s0, s1] = sid.to_be_bytes();
        frames.push(vec![
            vec![5, 1, scid << 2, 0, 0x88, 48],
            [
                // service, programme type: pop music, dynamic
                [6, 2, s0, s1, 1, 63, (scid << 2) | 2].as_slice(),
                &[5, 17, s0, s1, 0x80, 10],
            ]
            .concat(),
            label(1, sid, &format!("Service {sid:04X}")),
        ]);
    }
    let frames = frames.iter().enumerate();
    frames
        .map(|(cif, figs)| edi_frame(cif as u8, figs))
        .collect()
}

/// FIG 0/18: types (ASu flags) and clusters of a service.
pub fn announcement_support(sid: u16, flags: u16, clusters: &[u8]) -> Vec<u8> {
    let mut fig = vec![6 + clusters.len() as u8, 18];
    fig.extend(sid.to_be_bytes());
    fig.extend(flags.to_be_bytes());
    fig.push(clusters.len() as u8);
    fig.extend(clusters);
    fig
}

/// FIG 0/19: an announcement that starts, or ends without `flags` (ASw).
pub fn announcement(cluster: u8, flags: u16, subchannel: u8) -> Vec<u8> {
    let [f0, f1] = flags.to_be_bytes();
    vec![5, 19, cluster, f0, f1, 0x80 | subchannel]
}

/// FIG 0/15 without its length. "0f" (tuned ensemble) or "8f" alone is the heartbeat.
pub fn ews(data: &[u8]) -> Vec<u8> {
    [&[data.len() as u8], data].concat()
}

/// The ensemble decoded from `packets`.
pub fn ensemble(eid: u16, services: &[(u16, u8)]) -> Ensemble {
    ensemble_with(eid, services, &[])
}

/// With additional FIGs, up to three and one per FIB.
pub fn ensemble_with(eid: u16, services: &[(u16, u8)], figs: &[Vec<u8>]) -> Ensemble {
    let mut packets = packets(eid, services);
    packets.push(edi_frame(packets.len() as u8, figs));
    let latest = Arc::new(Mutex::new(Ensemble::new()));
    let on_update = {
        let latest = Arc::clone(&latest);
        Box::new(move |e: &Ensemble| *latest.lock().unwrap() = e.clone())
    };
    let mut source = DabSource::new(None, Some(on_update), None);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            for packet in packets {
                source.feed(&packet).await;
            }
        });
    let ensemble = latest.lock().unwrap().clone();
    assert!(ensemble.complete);
    ensemble
}

/// A schedule as received in a carousel: programmes with start (Unix time), duration and name.
pub fn schedule(sid: u16, programmes: &[(i64, u16, &str)]) -> SpiProgrammeInformation {
    let element = |tag: u8, content: &[u8]| {
        let len = content.len() as u16;
        let [l0, l1] = len.to_be_bytes();
        [&[tag, 0xfe, l0, l1], content].concat()
    };
    let time = |utc: i64| {
        let day = utc.div_euclid(86400) + 40587;
        let (hours, minutes) = (utc / 3600 % 24, utc / 60 % 60);
        // without seconds, with a local time offset of one hour
        let value = (day << 14) | (1 << 12) | (hours << 6) | minutes;
        let mut bytes = (value as u32).to_be_bytes().to_vec();
        bytes.push(2);
        bytes
    };
    let [s0, s1] = sid.to_be_bytes();
    let service = vec![0x40, 0xe1, 0x40, 0x01, s0, s1];
    let mut content = element(0x24, &element(0x25, &element(0x80, &service)));
    for &(start, duration, name) in programmes {
        let [.., t1, t0] = (start / 60).to_be_bytes();
        let id = [0x81, 3, s1, t1, t0];
        let name = element(0x11, &element(0x01, name.as_bytes()));
        let description = element(0x1a, &element(0x01, b"What it is about"));
        let [d0, d1] = duration.to_be_bytes();
        let at = [element(0x80, &time(start)), vec![0x81, 2, d0, d1]].concat();
        let programme = [
            &id[..],
            &name,
            &element(0x13, &description),
            &element(0x19, &element(0x2c, &at)),
        ];
        content.extend(element(0x1c, &programme.concat()));
    }
    let document = Document::decode(&element(0x02, &element(0x21, &content))).unwrap();
    SpiProgrammeInformation {
        scid: 30,
        address: 1,
        scope: None,
        info: ProgrammeInformation::from_document(&document).unwrap(),
    }
}
