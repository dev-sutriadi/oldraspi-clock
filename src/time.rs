//! Calendar arithmetic and the local clock.

pub const DAY_NAMES: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
pub const DAY_SHORT: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
pub const MONTH_NAMES: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

pub const MIN_YEAR: i32 = 1970;
/// The last year whose timestamps fit a 32-bit `time_t`.
pub const MAX_YEAR: i32 = 2037;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    pub day: u32,
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        let ok = (MIN_YEAR..=MAX_YEAR).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in_month(year, month)).contains(&day);
        ok.then_some(Date { year, month, day })
    }

    /// 0 is Monday (Sakamoto's method).
    pub fn weekday(self) -> usize {
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = if self.month < 3 { self.year - 1 } else { self.year };
        let sunday0 = (y + y / 4 - y / 100 + y / 400 + T[self.month as usize - 1] + self.day as i32) % 7;
        ((sunday0 + 6) % 7) as usize
    }

    pub fn next(self) -> Date {
        if self.day < days_in_month(self.year, self.month) {
            Date {
                day: self.day + 1,
                ..self
            }
        } else if self.month < 12 {
            Date {
                month: self.month + 1,
                day: 1,
                ..self
            }
        } else {
            Date {
                year: self.year + 1,
                month: 1,
                day: 1,
            }
        }
    }

    pub fn previous(self) -> Date {
        if self.day > 1 {
            Date {
                day: self.day - 1,
                ..self
            }
        } else if self.month > 1 {
            Date {
                month: self.month - 1,
                day: days_in_month(self.year, self.month - 1),
                ..self
            }
        } else {
            Date {
                year: self.year - 1,
                month: 12,
                day: 31,
            }
        }
    }

    pub fn long(self) -> String {
        let month = MONTH_NAMES[self.month as usize - 1];
        format!(
            "{}, {} {} {}",
            DAY_NAMES[self.weekday()],
            self.day,
            month,
            self.year
        )
    }
}

#[derive(Clone, Debug)]
pub struct Local {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// Abbreviation of the time zone, for example "WITA".
    pub zone: String,
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

// The libc crate marks musl's time_t as due to widen; the cast follows whatever it is.
#[allow(deprecated)]
pub fn local(at: i64) -> Local {
    let t = at as libc::time_t;
    // SAFETY: plain libc call with valid pointers; `tm` is written by localtime_r,
    // and tm_zone points to a string that libc keeps for the life of the process.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let zone = if tm.tm_zone.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(tm.tm_zone as *const _)
                .to_string_lossy()
                .into_owned()
        };
        Local {
            date: Date {
                year: tm.tm_year + 1900,
                month: tm.tm_mon as u32 + 1,
                day: tm.tm_mday as u32,
            },
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: tm.tm_sec as u32,
            zone,
        }
    }
}

/// Timestamp of a local date and time of day.
// time_t is 32 bits on the Pi, so the conversion is not useless there.
#[allow(clippy::useless_conversion)]
pub fn timestamp(date: Date, hour: u32, minute: u32) -> i64 {
    // SAFETY: `tm` is fully initialised before mktime reads it.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = date.year - 1900;
        tm.tm_mon = date.month as i32 - 1;
        tm.tm_mday = date.day as i32;
        tm.tm_hour = hour as i32;
        tm.tm_min = minute as i32;
        tm.tm_isdst = -1;
        i64::from(libc::mktime(&mut tm))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    #[test]
    fn weekdays_and_month_lengths() {
        assert_eq!(d(2026, 12, 24).weekday(), 3); // Thursday
        assert_eq!(d(2000, 1, 1).weekday(), 5); // Saturday
        assert_eq!(d(2024, 2, 29).weekday(), 3);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert!(Date::new(2026, 2, 29).is_none());
    }

    #[test]
    fn steps_across_months_and_years() {
        assert_eq!(d(2026, 12, 31).next(), d(2027, 1, 1));
        assert_eq!(d(2027, 1, 1).previous(), d(2026, 12, 31));
        assert_eq!(d(2028, 3, 1).previous(), d(2028, 2, 29));
    }

    #[test]
    fn local_time_and_timestamp_agree() {
        let at = timestamp(d(2026, 12, 24), 15, 30);
        let l = local(at);
        assert_eq!((l.date, l.hour, l.minute), (d(2026, 12, 24), 15, 30));
    }
}
