//! Text shown by the UIs and checks of text entered.

use chrono::{DateTime, Local};
use dablib::dab::spi::model::{Names, SpiTime};

pub fn size(bytes: u64) -> String {
    humansize::format_size(bytes, humansize::DECIMAL)
}

/// Always with two decimals, for values that change all the time.
pub fn size_fixed(bytes: u64) -> String {
    humansize::format_size(bytes, humansize::DECIMAL.decimal_zeroes(2))
}

/// The longest of the SPI names.
pub fn name(names: &Names) -> &str {
    [&names.long_name, &names.medium_name, &names.short_name]
        .into_iter()
        .find_map(|n| n.as_deref())
        .unwrap_or("-")
}

/// Local time of the service.
pub fn time(time: Option<&SpiTime>) -> String {
    time.map(|t| time_as(t, "%Y-%m-%d %H:%M"))
        .unwrap_or_default()
}

/// Local time of the service, or UTC if its offset is not signalled.
pub fn time_as(time: &SpiTime, format: &str) -> String {
    let offset = i64::from(time.lto_minutes.unwrap_or(0)) * 60;
    DateTime::from_timestamp(time.utc + offset, 0)
        .map(|t| t.format(format).to_string())
        .unwrap_or_default()
}

/// The time zone of `time_as`, e.g. UTC+1 or UTC-3:30
pub fn time_zone(time: &SpiTime) -> String {
    let offset = time.lto_minutes.unwrap_or(0);
    let sign = if offset < 0 { '-' } else { '+' };
    match (offset.abs() / 60, offset.abs() % 60) {
        (0, 0) => "UTC".into(),
        (hours, 0) => format!("UTC{sign}{hours}"),
        (hours, minutes) => format!("UTC{sign}{hours}:{minutes:02}"),
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Unix time as local time. The date is left out for today.
pub fn clock(time: i64) -> String {
    let Some(time) = DateTime::from_timestamp(time, 0) else {
        return String::new();
    };
    let time = time.with_timezone(&Local);
    let today = time.date_naive() == Local::now().date_naive();
    let format = if today {
        "%H:%M:%S"
    } else {
        "%Y-%m-%d %H:%M:%S"
    };
    time.format(format).to_string()
}

/// The local day of a Unix time.
pub fn day(time: i64) -> String {
    let Some(time) = DateTime::from_timestamp(time, 0) else {
        return String::new();
    };
    let day = time.with_timezone(&Local).date_naive();
    match (Local::now().date_naive() - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => day.format("%A, %-d %B %Y").to_string(),
    }
}

/// Local time of a Unix time in ms.
pub fn time_of_day(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|t| t.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

/// h:mm:ss or m:ss
pub fn duration(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// host:port
pub fn is_address(addr: &str) -> bool {
    addr.rsplit_once(':')
        .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0))
}

/// URLs are received from the broadcaster: only these may be opened.
pub fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_host_and_port_only() {
        assert!(is_address("edi.example.org:8855") && is_address("[::1]:9201"));
        for addr in ["", "host", ":9201", "host:", "host:0", "host:70000"] {
            assert!(!is_address(addr), "{addr}");
        }
    }

    #[test]
    fn shows_the_local_time_of_a_service() {
        let time = |lto_minutes| SpiTime {
            utc: 1_800_000_000,
            lto_minutes,
        };
        let shown = |lto| {
            let time = time(lto);
            (time_as(&time, "%d %H:%M"), time_zone(&time))
        };
        assert_eq!(shown(None), ("15 08:00".into(), "UTC".into()));
        assert_eq!(shown(Some(60)), ("15 09:00".into(), "UTC+1".into()));
        assert_eq!(shown(Some(-210)), ("15 04:30".into(), "UTC-3:30".into()));
    }

    #[test]
    fn opens_web_urls_only() {
        assert!(is_web_url("https://example.org/"));
        assert!(!is_web_url("file:///etc/passwd") && !is_web_url("ssh://host"));
    }
}
