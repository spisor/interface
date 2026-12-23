//! When a limit ends, said as the user's own clock shows it.

use std::time::{SystemTime, UNIX_EPOCH};

const MINUTE: f64 = 60_000.0;
const DAY: i64 = 86_400;

/// Where the time comes from: the system, or one moment and one offset from UTC a test holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clock {
    System,
    Fixed { now: f64, offset_minutes: i64 },
}

impl Clock {
    /// Now, in milliseconds since the Unix epoch.
    pub fn now(self) -> f64 {
        match self {
            Clock::System => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |passed| passed.as_millis() as f64),
            Clock::Fixed { now, .. } => now,
        }
    }

    fn local_seconds(self, moment: f64) -> i64 {
        let seconds = (moment / 1000.0) as i64;
        let offset = match self {
            Clock::System => system::offset_minutes(seconds),
            Clock::Fixed { offset_minutes, .. } => offset_minutes,
        };
        seconds + offset * 60
    }

    /// `until`, milliseconds since the Unix epoch, as `15:40`, `tomorrow 09:05` or `2026-12-31 09:05`, a started
    /// minute counted whole so that a limit is over when the clock shows it; none once it has passed.
    pub fn until(self, until: f64) -> Option<String> {
        let now = self.now();
        if !until.is_finite() || until <= now {
            return None;
        }
        let end = self.local_seconds((until / MINUTE).ceil() * MINUTE);
        let days = end.div_euclid(DAY) - self.local_seconds(now).div_euclid(DAY);
        let minutes = end.rem_euclid(DAY) / 60;
        let time = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        Some(match days {
            0 => time,
            1 => format!("tomorrow {time}"),
            _ => format!("{} {time}", date(end.div_euclid(DAY))),
        })
    }
}

/// The Gregorian date `days` after 1970-01-01, counted in years that begin in March, so a leap day ends one.
fn date(days: i64) -> String {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(unix)]
mod system {
    /// The minutes the user's time zone is ahead of UTC at `seconds`, none where the system cannot tell.
    pub fn offset_minutes(seconds: i64) -> i64 {
        let moment = seconds as libc::time_t;
        let mut local = std::mem::MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: both pointers are to values of the types localtime_r takes, alive for the call, and a zeroed tm is one.
        let local = unsafe {
            if libc::localtime_r(&moment, local.as_mut_ptr()).is_null() {
                return 0;
            }
            local.assume_init()
        };
        i64::from(local.tm_gmtoff) / 60
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    };

    const TICKS_A_SECOND: i64 = 10_000_000;
    const EPOCH_SECONDS: i64 = 11_644_473_600;

    fn filetime(ticks: i64) -> FILETIME {
        FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        }
    }

    /// The minutes the user's time zone is ahead of UTC at `seconds`, none where the system cannot tell.
    pub fn offset_minutes(seconds: i64) -> i64 {
        let ticks = (seconds + EPOCH_SECONDS) * TICKS_A_SECOND;
        let zero = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        let (mut utc, mut local, mut shifted) = (zero, zero, filetime(0));
        // SAFETY: every pointer is to a live value of the type each call takes, and a null zone names the user's own.
        let told = unsafe {
            FileTimeToSystemTime(&filetime(ticks), &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
                && SystemTimeToFileTime(&local, &mut shifted) != 0
        };
        if !told {
            return 0;
        }
        let local_ticks =
            i64::from(shifted.dwHighDateTime) << 32 | i64::from(shifted.dwLowDateTime);
        (local_ticks - ticks) / TICKS_A_SECOND / 60
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;

    /// 2026-12-23 12:00:00 UTC.
    const NOON: f64 = 1_798_027_200_000.0;
    const HOUR: f64 = 3_600_000.0;

    fn until(offset_minutes: i64, later: f64) -> Option<String> {
        Clock::Fixed {
            now: NOON,
            offset_minutes,
        }
        .until(NOON + later)
    }

    #[test]
    fn a_limit_ends_at_a_time_of_the_users_own_clock() {
        assert_eq!(until(0, HOUR * 1.5).as_deref(), Some("13:30"));
        assert_eq!(until(60, HOUR * 1.5).as_deref(), Some("14:30"));
        assert_eq!(until(330, HOUR).as_deref(), Some("18:30"));
        assert_eq!(until(-300, 1.0).as_deref(), Some("07:01"));
    }

    #[test]
    fn a_later_day_is_named_and_a_past_limit_is_none() {
        assert_eq!(until(0, HOUR * 13.0).as_deref(), Some("tomorrow 01:00"));
        assert_eq!(until(720, HOUR).as_deref(), Some("01:00"));
        assert_eq!(
            until(0, HOUR * 24.0 * 10.0).as_deref(),
            Some("2027-01-02 12:00")
        );
        assert_eq!(
            until(0, HOUR * 24.0 * 432.0).as_deref(),
            Some("2028-02-28 12:00")
        );
        assert_eq!(
            until(0, HOUR * 24.0 * 433.0).as_deref(),
            Some("2028-02-29 12:00")
        );
        assert_eq!(until(0, 0.0), None);
        assert_eq!(until(0, -HOUR), None);
        assert_eq!(until(0, f64::NAN), None);
    }

    #[test]
    fn the_systems_offset_is_one_a_time_zone_has() {
        let offset = super::system::offset_minutes((NOON / 1000.0) as i64);
        assert!((-12 * 60..=14 * 60).contains(&offset), "{offset}");
    }
}
