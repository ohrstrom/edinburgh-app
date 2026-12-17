//! Announcements: why receivers ignore one, and texts for display.

use dablib::dab::{Announcement, Ensemble};

/// ASw flag and cluster of alarms (EN 300 401, 8.1.6)
const ALARM: u16 = 1;
const ALARM_CLUSTER: u8 = 0xff;

/// The reason why no service is interrupted (TS 103 176, 7.3 to 7.6), or None if some are.
pub fn ignored(ensemble: &Ensemble, announcement: &Announcement) -> Option<&'static str> {
    let alarm = announcement.cluster == ALARM_CLUSTER;
    if !ensemble.interrupted_services(announcement).is_empty() {
        return None;
    }
    Some(if announcement.flags.count_ones() != 1 {
        "not exactly one type is signalled"
    } else if alarm != (announcement.flags == ALARM) {
        "alarms, and only these, have to use cluster 255"
    } else if alarm && ensemble.al_flag != Some(true) {
        "the ensemble does not allow alarms (Al flag)"
    } else {
        "no service supports this type in this cluster"
    })
}

pub fn types(names: &[&str]) -> String {
    match names {
        [] => "unknown type".into(),
        names => names.join(", "),
    }
}

pub fn cluster(cluster: u8) -> String {
    match cluster {
        ALARM_CLUSTER => "255 (all services)".into(),
        cluster => cluster.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{announcement, announcement_support, ensemble_with};

    const SERVICES: [(u16, u8); 2] = [(0x4f01, 5), (0x4f02, 6)];
    const TRAFFIC: u16 = 1 << 1;
    const NEWS: u16 = 1 << 4;

    fn reason(flags: u16, cluster: u8) -> Option<&'static str> {
        let figs = [
            announcement_support(0x4f01, TRAFFIC, &[3]),
            announcement(cluster, flags, 6),
        ];
        let ensemble = ensemble_with(0x4001, &SERVICES, &figs);
        assert_eq!(ensemble.announcements.len(), 1);
        ignored(&ensemble, &ensemble.announcements[0])
    }

    #[test]
    fn tells_why_an_announcement_is_ignored() {
        assert_eq!(reason(TRAFFIC, 3), None);
        for (flags, cluster, text) in [
            (TRAFFIC, 4, "no service"),
            (NEWS, 3, "no service"),
            (TRAFFIC | NEWS, 3, "exactly one"),
            (ALARM, 3, "cluster 255"),
            (TRAFFIC, ALARM_CLUSTER, "cluster 255"),
            (ALARM, ALARM_CLUSTER, "Al flag"),
        ] {
            let reason = reason(flags, cluster).unwrap();
            assert!(reason.contains(text), "{flags} {cluster}: {reason}");
        }
    }
}
