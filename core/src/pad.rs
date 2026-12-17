//! Evaluation of PAD statistics for charts.

use dablib::dab::msc::PadStats;

pub struct Category {
    pub name: &'static str,
    pub rgb: [u8; 3],
    bytes: fn(&PadStats) -> usize,
}

/// In stacking order.
pub const CATEGORIES: [Category; 5] = [
    Category {
        name: "DL",
        rgb: [0x8b, 0x6c, 0xe8],
        bytes: |s| s.dl,
    },
    Category {
        name: "MOT",
        rgb: [0x4f, 0xd6, 0xbb],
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
