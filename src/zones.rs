//! The time zones of the system.

use std::path::Path;
use tz::TimeZone;

/// Most systems have a file for each one.
const FOLDER: &str = "/usr/share/zoneinfo";
/// Android has all in one file, which newer systems can update.
const FILES: [&str; 2] = ["/apex/com.android.tzdata/etc/tz/tzdata", "/system/usr/share/zoneinfo/tzdata"];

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
