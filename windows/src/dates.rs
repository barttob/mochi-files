//! Dates in words, as the user has set them in Windows, by the clock that was in use on that day.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
    TzSpecificLocalTimeToSystemTimeEx,
};
use windows::core::PCWSTR;

/// Seconds from 1601-01-01, where Windows counts from, to 1970-01-01.
const TO_1970: i64 = 11_644_473_600;

/// The local date and time of `utc`, in seconds since 1970-01-01: `17/12/2026 17:05`. Empty for one that Windows
/// cannot show.
pub fn words(utc: i64) -> String {
    local(utc, None).map(|time| format!("{} {}", date(&time), hours(&time))).unwrap_or_default()
}

/// The local day of `utc` as it can be in the name of a file, and sorts well there: `2026-12-17`.
pub fn day(utc: i64) -> String {
    local(utc, None).map(|day| format!("{:04}-{:02}-{:02}", day.wYear, day.wMonth, day.wDay)).unwrap_or_default()
}

/// What the user's clock showed at `utc`: year, month, day, hour, minute and second.
pub fn clock(utc: i64) -> Option<[u16; 6]> {
    let time = local(utc, None)?;
    Some([time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond])
}

/// The year, month and day now, where the user is.
pub fn today() -> (i64, i64, i64) {
    let now = unsafe { GetLocalTime() };
    (now.wYear.into(), now.wMonth.into(), now.wDay.into())
}

/// When this day begins where the user is, in seconds since 1970-01-01 UTC. None for one that Windows does not know.
pub fn begins(day: (i64, i64, i64)) -> Option<i64> {
    begins_in(day, None)
}

fn begins_in((year, month, day): (i64, i64, i64), zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> Option<i64> {
    utc([year.try_into().ok()?, month as u16, day as u16, 0, 0, 0], zone)
}

/// When the user's clock showed this year, month, day, hour, minute and second, in seconds since 1970-01-01 UTC.
pub fn at(clock: [u16; 6]) -> Option<i64> {
    utc(clock, None)
}

fn utc(
    [year, month, day, hour, minute, second]: [u16; 6],
    zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>,
) -> Option<i64> {
    let local = SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        wSecond: second,
        ..Default::default()
    };
    let (mut utc, mut file) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe { TzSpecificLocalTimeToSystemTimeEx(zone.map(std::ptr::from_ref), &local, &mut utc) }.ok()?;
    unsafe { SystemTimeToFileTime(&utc, &mut file) }.ok()?;
    let ticks = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
    Some((ticks / 10_000_000) as i64 - TO_1970)
}

/// The clock in `zone` at `utc`; without one it is the user's, with the rules of that year.
fn local(utc: i64, zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from(utc.checked_add(TO_1970)?.checked_mul(10_000_000)?).ok()?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { FileTimeToSystemTime(&file, &mut utc) }.ok()?;
    unsafe { SystemTimeToTzSpecificLocalTimeEx(zone.map(std::ptr::from_ref), &utc, &mut local) }.ok()?;
    Some(local)
}

// Without a locale's name, both take the user's own formats.

fn date(time: &SYSTEMTIME) -> String {
    let mut text = [0; 80];
    let none = PCWSTR::null();
    let length = unsafe { GetDateFormatEx(none, DATE_SHORTDATE, Some(time), none, Some(&mut text), none) };
    until_end(&text, length)
}

fn hours(time: &SYSTEMTIME) -> String {
    let mut text = [0; 80];
    let none = PCWSTR::null();
    let length = unsafe { GetTimeFormatEx(none, TIME_NOSECONDS, Some(time), none, Some(&mut text)) };
    until_end(&text, length)
}

/// The text of `length` units, the last of which ends it.
fn until_end(text: &[u16], length: i32) -> String {
    String::from_utf16_lossy(&text[..(length.max(1) - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Time::EnumDynamicTimeZoneInformation;

    #[test]
    fn summer_and_winter_have_their_own_clocks() {
        let name: Vec<u16> = "Central European Standard Time\0".encode_utf16().collect();
        let zone = (0..)
            .map_while(|i| {
                let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
                (unsafe { EnumDynamicTimeZoneInformation(i, &mut zone) } == 0).then_some(zone)
            })
            .find(|zone| zone.TimeZoneKeyName.starts_with(&name))
            .unwrap();
        // Noon UTC in January and July 2026.
        let hours = [1_768_478_400, 1_784_116_800].map(|utc| local(utc, Some(&zone)).unwrap().wHour);
        assert_eq!(hours, [13, 14]);
        // The day the clock goes forward, 2026-03-29, begins in winter and the next one in summer.
        let days = [29, 30].map(|day| begins_in((2026, 3, day), Some(&zone)).unwrap());
        assert_eq!(days, [1_774_738_800, 1_774_821_600]);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let today = begins(today()).unwrap();
        assert!((today..today + 26 * 3600).contains(&now));
        assert!(words(1_768_478_400).contains("26"), "{}", words(1_768_478_400));
        assert_eq!((words(i64::MAX), day(i64::MAX)), (String::new(), String::new()));
        assert_eq!(day(1_768_478_400), "2026-01-15");
        assert_eq!(utc([2026, 7, 15, 14, 0, 30], Some(&zone)), Some(1_784_116_830));
        assert_eq!(at([2026, 2, 30, 0, 0, 0]), None);
        assert_eq!(clock(1_768_478_401).and_then(at), Some(1_768_478_401));
    }
}
