//! Evaluation of PAD statistics for charts.

use dablib::dab::msc::PadStats;
use dablib::dab::pad::PadFaults;

pub struct Category {
    pub name: &'static str,
    pub rgb: [u8; 3],
    bytes: fn(&PadStats) -> usize,
}

pub const DL_RGB: [u8; 3] = [0x8b, 0x6c, 0xe8];
pub const MOT_RGB: [u8; 3] = [0x4f, 0xd6, 0xbb];

/// In stacking order.
pub const CATEGORIES: [Category; 5] = [
    Category {
        name: "DL",
        rgb: DL_RGB,
        bytes: |s| s.dl,
    },
    Category {
        name: "MOT",
        rgb: MOT_RGB,
        bytes: |s| s.mot,
    },
    Category {
        name: "other",
        rgb: [0xf0, 0xb4, 0x4c],
        bytes: |s| s.other,
    },
    Category {
        name: "overhead",
        rgb: [0x9a, 0xa1, 0xb0],
        bytes: |s| s.pad_overhead,
    },
    Category {
        name: "unused",
        rgb: [0x5a, 0x62, 0x78],
        bytes: |s| s.unused,
    },
];

impl Category {
    pub fn kbps(&self, stats: &PadStats) -> f32 {
        kbps(stats, (self.bytes)(stats))
    }
}

fn kbps(stats: &PadStats, bytes: usize) -> f32 {
    bytes as f32 * 8.0 / stats.duration_ms.max(1) as f32
}

/// PAD of all categories.
pub fn pad_kbps(stats: &PadStats) -> f32 {
    CATEGORIES.iter().map(|c| c.kbps(stats)).sum()
}

/// Average of about the last 10 seconds.
pub fn average_pad_kbps<'a>(stats: impl DoubleEndedIterator<Item = &'a PadStats>) -> Option<f32> {
    let latest: Vec<_> = stats.rev().take(10).map(pad_kbps).collect();
    (!latest.is_empty()).then(|| latest.iter().sum::<f32>() / latest.len() as f32)
}

/// The complete sub-channel.
pub fn total_kbps(stats: &PadStats) -> f32 {
    kbps(stats, stats.total)
}

pub struct Fault {
    pub count: u32,
    pub name: &'static str,
    pub reason: &'static str,
}

/// Encoding faults, only the kinds that occurred.
pub fn faults<'a>(stats: impl Iterator<Item = &'a PadStats>) -> Vec<Fault> {
    let mut sum = PadFaults::default();
    stats.for_each(|s| sum += s.faults);
    let faults = [
        (
            sum.length_mismatch,
            "X-PAD length",
            "X-PAD is not as long as announced, receivers discard it (TS 102 563, 5.4.3)",
        ),
        (
            sum.missing_ci,
            "missing contents indicators",
            "The length of the X-PAD changed without contents indicators (EN 300 401, 7.4.2.2)",
        ),
        (
            sum.missing_dgli,
            "missing length indicators",
            "MSC data groups without a data group length indicator (EN 300 401, 7.4.5.1)",
        ),
        (
            sum.dl_crc,
            "DL CRC",
            "Segments of the dynamic label with a CRC error",
        ),
        (
            sum.mot_crc,
            "MOT CRC",
            "Data groups of the slideshow, or their length indicators, with a CRC error",
        ),
    ];
    faults
        .into_iter()
        .filter(|(count, ..)| *count > 0)
        .map(|(count, name, reason)| Fault {
            count,
            name,
            reason,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_up_the_faults_that_occurred() {
        let stats = |length_mismatch, dl_crc| PadStats {
            faults: PadFaults {
                length_mismatch,
                dl_crc,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(faults([stats(0, 0)].iter()).is_empty());
        let faults = faults([stats(0, 2), stats(0, 0), stats(1, 3)].iter());
        let faults: Vec<_> = faults.iter().map(|f| (f.count, f.name)).collect();
        assert_eq!(faults, [(1, "X-PAD length"), (5, "DL CRC")]);
    }
}
