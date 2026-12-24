//! The alarms, when they are due, and how they are saved.

use crate::time::{self, Date};
use std::{fs, io, path::PathBuf};

/// An alarm missed by more than this (the Pi was off, or the clock jumped) stays silent.
const LATE_LIMIT: i64 = 10 * 60;
pub const MAX_ALARMS: usize = 100;
pub const MAX_LABEL: usize = 40;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Alarm {
    pub on: bool,
    pub hour: u32,
    pub minute: u32,
    /// Bit 0 is Monday. Zero means that it rings once.
    pub days: u8,
    /// Rings on this date only; `days` is then zero.
    pub date: Option<Date>,
    pub label: String,
}

impl Alarm {
    fn occurs_on(&self, date: Date) -> bool {
        match self.date {
            Some(d) => d == date,
            None => self.days == 0 || self.days & 1 << date.weekday() != 0,
        }
    }

    fn rings_once(&self) -> bool {
        self.days == 0 || self.date.is_some()
    }

    /// The first time after `now` at which it rings.
    pub fn next_after(&self, now: i64) -> Option<i64> {
        let at = |d: Date| time::timestamp(d, self.hour, self.minute);
        if let Some(d) = self.date {
            return Some(at(d)).filter(|&t| t > now);
        }
        let mut date = time::local(now).date;
        for _ in 0..9 {
            if self.occurs_on(date) && at(date) > now {
                return Some(at(date));
            }
            date = date.next();
        }
        None
    }

    /// Whether it became due after `since` and not too long before `now`.
    fn due(&self, since: i64, now: i64) -> bool {
        let today = time::local(now).date;
        let since = since.max(now - LATE_LIMIT);
        [today.previous(), today].into_iter().any(|d| {
            let t = time::timestamp(d, self.hour, self.minute);
            self.occurs_on(d) && t > since && t <= now
        })
    }

    pub fn when(&self) -> String {
        if let Some(d) = self.date {
            return format!("{:02}-{:02}-{}", d.day, d.month, d.year);
        }
        match self.days {
            0 => "Sekali".into(),
            0x7f => "Setiap hari".into(),
            0x1f => "Senin-Jumat".into(),
            0x60 => "Sabtu-Minggu".into(),
            days => (0..7)
                .filter(|i| days & 1 << i != 0)
                .map(|i| time::DAY_SHORT[i])
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    fn to_line(&self) -> String {
        let days: String = (0..7)
            .map(|i| if self.days & 1 << i != 0 { '1' } else { '0' })
            .collect();
        let date = self
            .date
            .map_or("-".into(), |d| format!("{}-{}-{}", d.year, d.month, d.day));
        let on = if self.on { "on" } else { "off" };
        format!(
            "{on} {:02}:{:02} {days} {date} {}",
            self.hour, self.minute, self.label
        )
    }

    fn from_line(line: &str) -> Option<Alarm> {
        let mut parts = line.splitn(5, ' ');
        let on = match parts.next()? {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let (h, m) = parts.next()?.split_once(':')?;
        let (hour, minute) = (
            h.parse().ok().filter(|&h| h < 24)?,
            m.parse().ok().filter(|&m| m < 60)?,
        );
        let days = parts.next()?;
        if days.len() != 7 {
            return None;
        }
        let days = days
            .bytes()
            .enumerate()
            .fold(0, |v, (i, b)| v | u8::from(b == b'1') << i);
        let date = match parts.next()? {
            "-" => None,
            text => {
                let mut n = text.splitn(3, '-');
                Some(Date::new(
                    n.next()?.parse().ok()?,
                    n.next()?.parse().ok()?,
                    n.next()?.parse().ok()?,
                )?)
            }
        };
        let label = parts.next().unwrap_or("").chars().take(MAX_LABEL).collect();
        Some(Alarm {
            on,
            hour,
            minute,
            days,
            date,
            label,
        })
    }
}

/// Switches off the one-time alarms that just rang and returns every alarm that is due.
pub fn take_due(alarms: &mut [Alarm], since: i64, now: i64) -> Vec<Alarm> {
    let mut due = Vec::new();
    for a in alarms.iter_mut().filter(|a| a.on) {
        if a.due(since, now) {
            due.push(a.clone());
            a.on = !a.rings_once();
        }
    }
    due
}

pub fn parse(text: &str) -> Vec<Alarm> {
    text.lines()
        .filter_map(Alarm::from_line)
        .take(MAX_ALARMS)
        .collect()
}

pub fn format(alarms: &[Alarm]) -> String {
    alarms.iter().map(|a| a.to_line() + "\n").collect()
}

fn path() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?;
    Some(base.join("rclock").join("alarms"))
}

pub fn load() -> io::Result<Vec<Alarm>> {
    let Some(p) = path() else {
        return Ok(Vec::new());
    };
    match fs::read_to_string(p) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Written to a new file first, so that a power cut leaves the old list.
pub fn save(alarms: &[Alarm]) -> io::Result<()> {
    let p = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME tidak diset"))?;
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = p.with_extension("new");
    let mut file = fs::File::create(&temp)?;
    io::Write::write_all(&mut file, format(alarms).as_bytes())?;
    file.sync_all()?;
    fs::rename(temp, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> Date {
        Date::new(2026, 12, day).unwrap() // the 24th is a Thursday
    }

    fn alarm(days: u8, on_date: Option<Date>) -> Alarm {
        Alarm {
            on: true,
            hour: 6,
            minute: 30,
            days,
            date: on_date,
            label: "Bangun pagi".into(),
        }
    }

    fn at(day: u32, h: u32, m: u32) -> i64 {
        time::timestamp(date(day), h, m)
    }

    #[test]
    fn saved_alarms_are_read_back() {
        let list = vec![
            alarm(0x1f, None),
            alarm(0, Some(date(25))),
            Alarm {
                label: String::new(),
                ..alarm(0, None)
            },
        ];
        assert_eq!(parse(&format(&list)), list);
        assert!(parse("on 25:00 0000000 - x\nrubbish\non 06:00 01 - x\n").is_empty());
    }

    #[test]
    fn finds_the_next_ring() {
        assert_eq!(alarm(0, None).next_after(at(24, 6, 0)), Some(at(24, 6, 30)));
        assert_eq!(alarm(0, None).next_after(at(24, 6, 30)), Some(at(25, 6, 30)));
        // Mondays only: the 28th.
        assert_eq!(alarm(1, None).next_after(at(24, 6, 0)), Some(at(28, 6, 30)));
        assert_eq!(alarm(0, Some(date(23))).next_after(at(24, 6, 0)), None);
    }

    #[test]
    fn rings_once_per_occurrence() {
        let mut list = vec![alarm(0, None), alarm(0x7f, None), alarm(1, None)];
        assert_eq!(take_due(&mut list, at(24, 6, 29), at(24, 6, 30)).len(), 2);
        assert!(!list[0].on && list[1].on && list[2].on);
        assert!(take_due(&mut list, at(24, 6, 30), at(24, 6, 31)).is_empty());
    }

    #[test]
    fn a_long_missed_alarm_stays_silent() {
        let mut list = vec![alarm(0x7f, None)];
        assert!(take_due(&mut list, 0, at(24, 9, 0)).is_empty());
        assert_eq!(take_due(&mut list, 0, at(24, 6, 35)).len(), 1);
    }

    #[test]
    fn rings_across_midnight() {
        let mut list = vec![Alarm {
            hour: 23,
            minute: 59,
            ..alarm(0, Some(date(24)))
        }];
        assert_eq!(take_due(&mut list, at(24, 23, 58), at(25, 0, 1)).len(), 1);
        assert!(!list[0].on);
    }
}
