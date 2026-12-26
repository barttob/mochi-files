//! Dates in words, as the user has set them in Windows, by the clock that was in use on that day.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx,
};
use windows::core::PCWSTR;

/// Seconds from 1601-01-01, where Windows counts from, to 1970-01-01.
const TO_1970: i64 = 11_644_473_600;

/// The local date and time of `utc`, in seconds since 1970-01-01: `17/12/2026 17:05`. Empty for one that Windows
/// cannot show.
pub fn words(utc: i64) -> String {
    local(utc, None).map(|time| format!("{} {}", date(&time), clock(&time))).unwrap_or_default()
}

/// The local day of `utc` as it can be in the name of a file, and sorts well there: `2026-12-17`.
pub fn day(utc: i64) -> String {
    local(utc, None).map(|day| format!("{:04}-{:02}-{:02}", day.wYear, day.wMonth, day.wDay)).unwrap_or_default()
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

fn clock(time: &SYSTEMTIME) -> String {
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
        assert!(words(1_768_478_400).contains("26"), "{}", words(1_768_478_400));
        assert_eq!((words(i64::MAX), day(i64::MAX)), (String::new(), String::new()));
        assert_eq!(day(1_768_478_400), "2026-01-15");
    }
}
