//! Use of the capacity units (CU) of the main service channel.

/// CUs of a CIF (EN 300 401, 13).
pub const TOTAL: usize = 864;

#[derive(Debug, Default, PartialEq)]
pub struct Occupancy {
    pub used: usize,
    /// Start and size of the gaps.
    pub free: Vec<(usize, usize)>,
    /// Start and size of CUs that are assigned twice, or beyond the end.
    pub conflicts: Vec<(usize, usize)>,
}

/// From the start and size of the sub-channels.
pub fn occupancy(subchannels: impl IntoIterator<Item = (usize, usize)>) -> Occupancy {
    let mut subchannels: Vec<_> = subchannels.into_iter().collect();
    subchannels.sort_unstable();
    let mut occupancy = Occupancy::default();
    let mut end = 0;
    for (start, size) in subchannels {
        if start > end {
            occupancy
                .free
                .push((end, start.min(TOTAL) - end.min(TOTAL)));
        }
        if start < end {
            let size = end.min(start + size) - start;
            occupancy.conflicts.push((start, size));
        }
        if start + size > TOTAL {
            let from = start.max(TOTAL);
            occupancy.conflicts.push((from, start + size - from));
        }
        end = end.max(start + size);
    }
    if end < TOTAL {
        occupancy.free.push((end, TOTAL - end));
    }
    occupancy.free.retain(|(_, size)| *size > 0);
    occupancy.used = TOTAL - occupancy.free.iter().map(|f| f.1).sum::<usize>();
    occupancy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_gaps_independent_of_the_order() {
        let occupancy = occupancy([(100, 50), (0, 72)]);
        assert_eq!(occupancy.free, [(72, 28), (150, 714)]);
        assert_eq!(occupancy.used, 122);
        assert!(occupancy.conflicts.is_empty());
        assert_eq!(super::occupancy([]).free, [(0, TOTAL)]);
        assert!(super::occupancy([(0, TOTAL)]).free.is_empty());
    }

    #[test]
    fn finds_overlaps_and_what_exceeds_the_frame() {
        let overlap = occupancy([(0, 72), (60, 72)]);
        assert_eq!(overlap.conflicts, [(60, 12)]);
        assert_eq!(overlap.used, 132);
        assert_eq!(occupancy([(0, 72), (10, 8)]).conflicts, [(10, 8)]);
        let exceeding = occupancy([(800, 72)]);
        assert_eq!(exceeding.conflicts, [(864, 8)]);
        assert_eq!((exceeding.used, exceeding.free), (64, vec![(0, 800)]));
        assert_eq!(occupancy([(900, 8)]).used, 0);
    }
}
