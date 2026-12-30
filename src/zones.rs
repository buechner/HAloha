//! The time zones of the system, and the one that times are shown in.

use chrono::{DateTime, Duration, FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, Utc};
use std::cell::RefCell;
use std::path::Path;
use tz::TimeZone;

/// Most systems have a file for each one.
const FOLDER: &str = "/usr/share/zoneinfo";
/// Android has all in one file, which newer systems can update.
const FILES: [&str; 2] = ["/apex/com.android.tzdata/etc/tz/tzdata", "/system/usr/share/zoneinfo/tzdata"];

/// The zone of the server, and whether the user wants times in it.
#[derive(Default)]
struct Server {
    name: String,
    wanted: bool,
    zone: Option<TimeZone>,
}

thread_local! {
    // The window and the connection have a thread each, and both are told about it.
    static SERVER: RefCell<Server> = RefCell::default();
}

fn change(change: impl FnOnce(&mut Server)) -> bool {
    SERVER.with_borrow_mut(|server| {
        let before = (server.name.clone(), server.wanted);
        change(server);
        let changed = before != (server.name.clone(), server.wanted);
        if changed {
            server.zone = if server.wanted { find(&server.name) } else { None };
        }
        changed && (before.1 || server.wanted)
    })
}

/// The zone from the configuration of the server. Returns whether times change.
pub fn set_server(name: &str) -> bool {
    change(|server| server.name = name.into())
}

/// The profile of the user, which says "local" or "server". Returns whether times change.
pub fn set_profile(profile: &serde_json::Value) -> bool {
    change(|server| server.wanted = profile["time_zone"] == "server")
}

/// The time zone that times are shown in: that of this computer, or that of the server if the
/// user wants this and the system knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local;

impl Local {
    pub fn now() -> DateTime<Local> {
        Utc::now().with_timezone(&Local)
    }
}

impl chrono::TimeZone for Local {
    type Offset = FixedOffset;

    fn from_offset(_: &FixedOffset) -> Self {
        Local
    }

    fn offset_from_local_date(&self, day: &NaiveDate) -> MappedLocalTime<FixedOffset> {
        self.offset_from_local_datetime(&day.and_time(chrono::NaiveTime::MIN))
    }

    fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
        if SERVER.with_borrow(|server| server.zone.is_none()) {
            return chrono::Local.offset_from_local_datetime(at);
        }
        // Clocks change at most once in these two days. A time can come twice, or not at all.
        let around = [-1, 1].map(|days| self.offset_from_utc_datetime(&(*at + Duration::days(days))));
        let fits = |offset: &FixedOffset| self.offset_from_utc_datetime(&(*at - *offset)) == *offset;
        match around.map(|offset| Some(offset).filter(fits)) {
            [Some(first), Some(second)] if first != second => MappedLocalTime::Ambiguous(first, second),
            [Some(only), _] | [_, Some(only)] => MappedLocalTime::Single(only),
            _ => MappedLocalTime::None,
        }
    }

    fn offset_from_utc_date(&self, day: &NaiveDate) -> FixedOffset {
        self.offset_from_utc_datetime(&day.and_time(chrono::NaiveTime::MIN))
    }

    fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> FixedOffset {
        let of_server = SERVER.with_borrow(|server| {
            let kind = server.zone.as_ref()?.find_local_time_type(at.and_utc().timestamp()).ok()?;
            FixedOffset::east_opt(kind.ut_offset())
        });
        of_server.unwrap_or_else(|| chrono::Local.offset_from_utc_datetime(at).fix())
    }
}

pub fn find(name: &str) -> Option<TimeZone> {
    // Only names, because anything else could lead to other files.
    let valid = name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c));
    if !valid {
        return None;
    }
    if cfg!(target_os = "android") {
        return FILES.iter().find_map(|file| entry(&std::fs::read(file).ok()?, name));
    }
    let known = Path::new(FOLDER).join(name).is_file();
    TimeZone::from_posix_tz(name).ok().filter(|_| known)
}

/// The file begins with a name of 12 bytes and the places of the index and the data. An entry of
/// the index has 40 bytes for the name, and then the place in the data and the length.
fn entry(file: &[u8], name: &str) -> Option<TimeZone> {
    let number = |at: usize| Some(u32::from_be_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    if !file.starts_with(b"tzdata") {
        return None;
    }
    let (index, data) = (number(12)?, number(16)?);
    let found = file.get(index..data)?.chunks_exact(52).position(|e| e[..40].split(|b| *b == 0).next() == Some(name.as_bytes()))?;
    let at = index + found * 52;
    let start = data.checked_add(number(at + 40)?)?;
    TimeZone::from_tz_data(file.get(start..start.checked_add(number(at + 44)?)?)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;
    use serde_json::json;

    /// Seconds from UTC at a time in UTC.
    fn offset(at: &str) -> i32 {
        Local.offset_from_utc_datetime(&at.parse().unwrap()).local_minus_utc()
    }

    #[test]
    fn follows_the_server_if_the_user_wants_it() {
        let own = offset("2026-07-01T12:00:00");
        assert!(!set_server("Asia/Kathmandu") && !set_profile(&json!(null)) && !set_profile(&json!({"time_zone": "local"})));
        assert_eq!(offset("2026-07-01T12:00:00"), own);
        assert!(set_profile(&json!({"time_zone": "server"})) && !set_profile(&json!({"time_zone": "server"})));
        assert_eq!(offset("2026-07-01T12:00:00"), 20_700);
        assert!(set_server("America/New_York"));
        assert_eq!((offset("2026-07-01T12:00:00"), offset("2026-12-01T12:00:00")), (-14_400, -18_000));
        let local = |text: &str| Local.from_local_datetime(&text.parse::<NaiveDateTime>().unwrap());
        assert_eq!(local("2026-07-01T08:00:00").unwrap().to_rfc3339(), "2026-07-01T08:00:00-04:00");
        // The clocks go forward from two to three, and in autumn back from two to one.
        assert!(local("2026-03-08T02:30:00").earliest().is_none());
        assert_eq!(local("2026-03-08T03:00:00").unwrap().to_rfc3339(), "2026-03-08T03:00:00-04:00");
        let twice = local("2026-11-01T01:30:00");
        assert_eq!(twice.earliest().unwrap().to_rfc3339(), "2026-11-01T01:30:00-04:00");
        assert_eq!(twice.latest().unwrap().to_rfc3339(), "2026-11-01T01:30:00-05:00");
        assert_eq!((local("2026-11-01T00:59:00").unwrap() + Duration::hours(2)).to_rfc3339(), "2026-11-01T01:59:00-05:00");
        // A zone that the system does not know.
        assert!(set_server("Mars/Base"));
        assert_eq!(offset("2026-07-01T12:00:00"), own);
        assert!(set_profile(&json!(null)));
    }

    #[test]
    fn reads_the_file_of_android() {
        let zones = ["Asia/Tokyo", "Europe/Berlin"].map(|name| (name, std::fs::read(Path::new(FOLDER).join(name)).unwrap()));
        let mut file = b"tzdata2026c\0".to_vec();
        let data = 24 + 2 * 52;
        for number in [24, data, 0] {
            file.extend(u32::to_be_bytes(number));
        }
        let mut place = 0;
        for (name, zone) in &zones {
            let mut entry = [0; 52];
            entry[..name.len()].copy_from_slice(name.as_bytes());
            entry[40..44].copy_from_slice(&u32::to_be_bytes(place));
            entry[44..48].copy_from_slice(&u32::to_be_bytes(zone.len() as u32));
            file.extend(entry);
            place += zone.len() as u32;
        }
        for (_, zone) in &zones {
            file.extend(zone);
        }
        let hours = |zone: &TimeZone, at| zone.find_local_time_type(at).unwrap().ut_offset() / 3600;
        // In January and in July of 2026.
        for (name, winter, summer) in [("Asia/Tokyo", 9, 9), ("Europe/Berlin", 1, 2)] {
            for zone in [entry(&file, name).unwrap(), find(name).unwrap()] {
                assert_eq!((hours(&zone, 1_768_000_000), hours(&zone, 1_784_000_000)), (winter, summer));
            }
        }
        assert!(entry(&file, "Europe").is_none() && entry(&file[..200], "Asia/Tokyo").is_none() && entry(b"tzdata", "Asia/Tokyo").is_none());
        assert!(find("../../etc/passwd").is_none() && find("Asia/Nowhere").is_none());
    }
}
