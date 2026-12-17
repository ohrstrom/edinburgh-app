//! Use of the FIC: names of the FIGs, and those repeated too slowly.

use dablib::dab::fic_stats::{FicStats, FigEntryStats, FigStats};

/// Ensembles that are fine are up to 1 % slower than nominal, as FIGs only fit into frames of 24 ms.
const TOLERANCE: f32 = 1.1;

/// EN 300 401, tables 3 and 4.
pub fn name(kind: u8, ext: u8) -> &'static str {
    match (kind, ext) {
        (0, 0) => "Ensemble information",
        (0, 1) => "Sub-channel organization",
        (0, 2) => "Service organization",
        (0, 3) => "Service component in packet mode",
        (0, 4) => "Service component with CA",
        (0, 5) => "Service component language",
        (0, 6) => "Service linking",
        (0, 7) => "Configuration information",
        (0, 8) => "Service component global definition",
        (0, 9) => "Country, LTO, international table",
        (0, 10) => "Date and time",
        (0, 13) => "User application information",
        (0, 14) => "FEC of sub-channels",
        (0, 15) => "Emergency warning (EWS)",
        (0, 17) => "Programme type",
        (0, 18) => "Announcement support",
        (0, 19) => "Announcement switching",
        (0, 20) => "Service component information",
        (0, 21) => "Frequency information",
        (0, 24) => "Services in other ensembles",
        (0, 25) => "Announcement support, other ensembles",
        (0, 26) => "Announcement switching, other ensembles",
        (1 | 2, 0) => "Ensemble label",
        (1 | 2, 1) => "Programme service label",
        (1 | 2, 4) => "Service component label",
        (1 | 2, 5) => "Data service label",
        _ => "not known",
    }
}

/// The entries of these FIGs are identified by SId.
pub fn has_sid(fig: &FigStats) -> bool {
    matches!((fig.kind, fig.ext), (0, 2 | 8 | 13 | 17 | 18) | (1, 1 | 5))
}

/// Entries whose average interval is longer than nominal, the slowest first.
pub fn slow(fig: &FigStats) -> Vec<&FigEntryStats> {
    let Some(nominal) = fig.nominal_ms else {
        return Vec::new();
    };
    let limit = (nominal as f32 * TOLERANCE) as u32;
    let mut slow: Vec<_> = fig
        .entries
        .iter()
        .filter(|e| e.interval_ms.is_some_and(|ms| ms > limit))
        .collect();
    slow.sort_by_key(|e| std::cmp::Reverse(e.interval_ms));
    slow
}

/// Part of the FIC in %.
pub fn share(stats: &FicStats, bytes: usize) -> f32 {
    bytes as f32 * 100.0 / stats.capacity.max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_entries_that_are_repeated_too_slowly() {
        let entry = |id, interval_ms| FigEntryStats {
            id,
            scids: None,
            interval_ms,
            longest_ms: Some(5000),
        };
        let mut fig = FigStats {
            kind: 1,
            ext: 1,
            count: 4,
            bytes: 88,
            nominal_ms: Some(1000),
            entries: vec![
                entry(1, Some(1011)),
                entry(2, Some(1200)),
                entry(3, Some(1560)),
                // not repeated yet
                entry(4, None),
            ],
        };
        let ids = |fig: &FigStats| slow(fig).iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(&fig), [3, 2]);
        fig.nominal_ms = None;
        assert!(slow(&fig).is_empty());
    }
}
