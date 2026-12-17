//! Splits the EDI/TCP byte stream into AF packets, using the frame extractor of `dablib`.

use dablib::edi_frame_extractor::EdiFrameExtractor;
use dablib::utils::calc_crc16_ccitt;

const HEADER_LEN: usize = 8;
/// Larger than any ETI frame: a longer packet means "AF" was found inside of payload data.
const MAX_PACKET_LEN: usize = 64 * 1024;

#[derive(Default)]
pub struct Framer {
    extractor: EdiFrameExtractor,
    filled: usize,
}

impl Framer {
    /// Add received bytes, returns the packets completed by them. None: dropped because of a CRC
    /// error, the time it stands for has passed nevertheless.
    pub fn feed(&mut self, mut bytes: &[u8]) -> Vec<Option<Vec<u8>>> {
        let mut packets = Vec::new();

        while !bytes.is_empty() {
            let frame = &mut self.extractor.frame;
            let count = bytes.len().min(frame.data.len() - self.filled);
            frame.data[self.filled..self.filled + count].copy_from_slice(&bytes[..count]);
            self.filled += count;
            bytes = &bytes[count..];

            if self.filled < frame.data.len() {
                break;
            }

            match frame.find_sync_magic() {
                Some(0) => {
                    // on a complete header this resizes the buffer to the packet length
                    if frame.check_completed() {
                        if crc_valid(&frame.data) {
                            packets.push(Some(frame.data.clone()));
                        } else {
                            packets.push(None);
                            tracing::warn!("EDI: CRC mismatch, packet dropped");
                        }
                        frame.reset();
                        self.filled = 0;
                    } else if frame.expected_size > MAX_PACKET_LEN {
                        frame.reset();
                        self.skip(1);
                    }
                }
                Some(offset) => self.skip(offset),
                // the last byte could be the first half of the sync magic
                None => self.skip(HEADER_LEN - 1),
            }
        }

        packets
    }

    // drop the first bytes of the (header sized) buffer
    fn skip(&mut self, count: usize) {
        self.extractor.frame.data.copy_within(count.., 0);
        self.filled -= count;
    }
}

fn crc_valid(packet: &[u8]) -> bool {
    // AR field: the top bit tells if the CRC is used
    if packet[8] & 0x80 == 0 {
        return true;
    }
    let (data, crc) = packet.split_at(packet.len() - 2);
    calc_crc16_ccitt(data) == u16::from_be_bytes([crc[0], crc[1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::af_packet;

    #[test]
    fn extracts_packets_independent_of_read_boundaries() {
        let (a, b) = (af_packet(b"first"), af_packet(b"second packet"));
        let stream = [a.clone(), b.clone()].concat();
        for size in [1, 3, 7, stream.len()] {
            let mut framer = Framer::default();
            let packets: Vec<_> = stream.chunks(size).flat_map(|c| framer.feed(c)).collect();
            assert_eq!(
                packets,
                [Some(a.clone()), Some(b.clone())],
                "chunks of {size}"
            );
        }
    }

    #[test]
    fn synchronizes_after_garbage_and_implausible_lengths() {
        let packet = af_packet(b"payload");
        for garbage in [
            &b"no sync magic in here"[..],
            b"0123456A",
            b"AF\xff\xff\xff\xff\x00\x00",
        ] {
            let mut framer = Framer::default();
            let packets = framer.feed(&[garbage, &packet].concat());
            assert_eq!(packets, [Some(packet.clone())]);
        }
    }

    #[test]
    fn marks_where_packets_with_crc_errors_were_dropped() {
        let good = af_packet(b"good");
        let mut bad = af_packet(b"bad");
        bad[11] ^= 1;
        let packets = Framer::default().feed(&[bad.clone(), good.clone(), bad].concat());
        assert_eq!(packets, [None, Some(good), None]);
    }
}
