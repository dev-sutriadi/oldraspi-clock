//! What the windows show. Drawing a button also registers where it can be clicked.

use crate::alarm::Alarm;
use crate::draw::*;
use crate::time::{self, Date, Local};
use std::f32::consts::TAU;

pub const MAIN: (i32, i32) = (380, 340);
pub const EDIT: (i32, i32) = (336, 232);
pub const RING: (i32, i32) = (320, 160);
pub const ROWS: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Clock,
    Calendar,
    Alarms,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Show(Tab),
    Month(i32),
    Today,
    Pick(Date),
    AlarmOn(Date),
    Row(usize),
    Toggle(usize),
    Add,
    Edit,
    Delete,
    Autostart,
    SetTime,
    Field(Focus),
    Spin(Focus, i32),
    Day(usize),
    ClearDate,
    Ok,
    Cancel,
    Snooze,
    Dismiss,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Hour,
    Minute,
    Label,
}

/// Canvas, fonts and the clickable areas of one window.
pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub f: &'a mut Fonts,
    pub hits: &'a mut Vec<(Rect, Cmd)>,
    pub held: Option<Cmd>,
}

impl Ui<'_> {
    fn button(&mut self, r: Rect, label: &str, cmd: Cmd, enabled: bool) {
        self.c.fill(r, FACE);
        let down = enabled && self.held == Some(cmd);
        if down {
            self.c.pressed(r);
        } else {
            self.c.raised(r);
        }
        let d = i32::from(down);
        let inner = Rect::new(r.x + d, r.y + d, r.w, r.h);
        self.f
            .center(self.c, inner, label, PLAIN, if enabled { DARK } else { SHADOW });
        if enabled {
            self.hits.push((r, cmd));
        }
    }

    fn check(&mut self, x: i32, y: i32, on: bool) -> Rect {
        let r = Rect::new(x, y, 13, 13);
        self.c.field(r, LIGHT);
        if on {
            for (dx, dy) in [(3, 5), (4, 6), (5, 7), (6, 6), (7, 5), (8, 4), (9, 3)] {
                self.c.fill(Rect::new(x + dx, y + dy, 1, 3), DARK);
            }
        }
        r
    }

    fn text(&mut self, x: i32, y: i32, s: &str, style: Style, color: u32) {
        self.f.text(self.c, x, y, s, style, color);
    }

    fn center(&mut self, r: Rect, s: &str, style: Style, color: u32) {
        self.f.center(self.c, r, s, style, color);
    }

    fn tabs(&mut self, tab: Tab) {
        let names = [
            (Tab::Clock, "Jam"),
            (Tab::Calendar, "Kalender"),
            (Tab::Alarms, "Alarm"),
        ];
        self.c.raised(Rect::new(4, 28, MAIN.0 - 8, MAIN.1 - 32));
        for (i, (t, name)) in names.into_iter().enumerate() {
            let on = t == tab;
            let grow = if on { 2 } else { 0 };
            let r = Rect::new(8 + i as i32 * 90, 6 - grow, 90, 23 + grow);
            self.c.raised(Rect::new(r.x, r.y, r.w, r.h + 4));
            self.c.fill(Rect::new(r.x + 1, r.y + r.h, r.w - 2, 4), FACE);
            // The chosen tab joins the panel; the others stand on its edge.
            if !on {
                self.c.fill(Rect::new(r.x, 28, r.w, 1), LIGHT);
            }
            self.center(r, name, if on { BOLD } else { PLAIN }, DARK);
            self.hits.push((r, Cmd::Show(t)));
        }
    }
}

fn face(c: &mut Canvas, f: &mut Fonts, at: (f32, f32), radius: f32, now: &Local) {
    let spot = |turn: f32, len: f32| {
        let a = turn * TAU;
        (at.0 + a.sin() * len, at.1 - a.cos() * len)
    };
    c.line(at, at, radius * 2.0 + 10.0, BERRY_DARK);
    c.line(at, at, radius * 2.0 + 2.0, BERRY);
    c.line(at, at, radius * 2.0 - 8.0, LIGHT);
    for i in 0..60 {
        let turn = i as f32 / 60.0;
        let (len, width) = if i % 5 == 0 { (9.0, 2.4) } else { (3.0, 1.0) };
        c.line(
            spot(turn, radius - 8.0 - len),
            spot(turn, radius - 8.0),
            width,
            DARK,
        );
    }
    for n in [12, 3, 6, 9] {
        let p = spot(n as f32 / 12.0, radius - 28.0);
        let r = Rect::new(p.0 as i32 - 12, p.1 as i32 - 9, 24, 18);
        f.center(c, r, &n.to_string(), Style(15, true), BERRY_DARK);
    }
    let minute = now.minute as f32 + now.second as f32 / 60.0;
    let hour = (now.hour % 12) as f32 + minute / 60.0;
    c.line(at, spot(hour / 12.0, radius * 0.5), 6.0, DARK);
    c.line(at, spot(minute / 60.0, radius * 0.75), 4.0, DARK);
    let second = now.second as f32 / 60.0;
    c.line(spot(second + 0.5, 14.0), spot(second, radius * 0.82), 1.6, BERRY);
    c.line(at, at, 9.0, BERRY);
}

pub fn clock(ui: &mut Ui, now: &Local, next: Option<&str>, status: &str) {
    ui.tabs(Tab::Clock);
    face(ui.c, ui.f, (190.0, 130.0), 90.0, now);
    let digits = format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second);
    ui.center(Rect::new(0, 226, MAIN.0, 36), &digits, Style(30, true), DARK);
    ui.center(
        Rect::new(0, 264, MAIN.0, 18),
        &now.date.long(),
        Style(14, true),
        HILITE,
    );
    let (note, color) = if !status.is_empty() {
        (ui.f.fit(status, PLAIN, MAIN.0 - 24), BERRY)
    } else if now.date.year < 2025 {
        (
            "Jam sistem belum disetel (sambungkan jaringan)".to_string(),
            BERRY,
        )
    } else {
        (format!("Zona waktu: {}", now.zone), DARK)
    };
    ui.center(Rect::new(0, 286, MAIN.0, 16), &note, PLAIN, color);
    let next = next.map_or("Tidak ada alarm aktif".to_string(), |n| {
        format!("Alarm berikutnya: {n}")
    });
    let next = ui.f.fit(&next, PLAIN, MAIN.0 - 24);
    ui.center(Rect::new(0, 308, MAIN.0, 16), &next, PLAIN, DARK);
    ui.button(Rect::new(290, 36, 78, 24), "Atur waktu", Cmd::SetTime, true);
}

/// The first of the 42 days of a month sheet: the Monday on or before the 1st.
pub fn sheet_start(year: i32, month: u32) -> Date {
    let mut d = Date { year, month, day: 1 };
    for _ in 0..d.weekday() {
        d = d.previous();
    }
    d
}

pub fn calendar(ui: &mut Ui, today: Date, chosen: Date, alarms: &[Alarm], status: &str) {
    ui.tabs(Tab::Calendar);
    ui.button(
        Rect::new(12, 36, 30, 24),
        "«",
        Cmd::Month(-12),
        chosen.year > time::MIN_YEAR,
    );
    ui.button(
        Rect::new(44, 36, 30, 24),
        "‹",
        Cmd::Month(-1),
        chosen.year > time::MIN_YEAR,
    );
    ui.button(
        Rect::new(306, 36, 30, 24),
        "›",
        Cmd::Month(1),
        chosen.year < time::MAX_YEAR,
    );
    ui.button(
        Rect::new(338, 36, 30, 24),
        "»",
        Cmd::Month(12),
        chosen.year < time::MAX_YEAR,
    );
    let title = format!("{} {}", time::MONTH_NAMES[chosen.month as usize - 1], chosen.year);
    ui.center(Rect::new(80, 36, 220, 24), &title, Style(16, true), DARK);
    ui.c.field(Rect::new(13, 66, 354, 226), LIGHT);
    for (i, name) in time::DAY_SHORT.iter().enumerate() {
        let r = Rect::new(15 + i as i32 * 50, 68, 50, 20);
        ui.c.fill(r, FACE);
        ui.center(r, name, BOLD, if i == 6 { BERRY } else { DARK });
    }
    let mut d = sheet_start(chosen.year, chosen.month);
    for i in 0..42 {
        let r = Rect::new(15 + i % 7 * 50, 89 + i / 7 * 33, 50, 33);
        let inside = d.month == chosen.month;
        if d == today {
            ui.c.fill(r, HILITE);
        }
        let color = match (d == today, inside, i % 7 == 6) {
            (true, ..) => LIGHT,
            (_, false, _) => SHADOW,
            (_, _, true) => BERRY,
            _ => DARK,
        };
        ui.center(
            r,
            &d.day.to_string(),
            if inside { Style(14, true) } else { Style(14, false) },
            color,
        );
        // A berry marks a day with an alarm of its own.
        if alarms.iter().any(|a| a.on && a.date == Some(d)) {
            let at = (r.x as f32 + 41.0, r.y as f32 + 8.0);
            ui.c.line(at, at, 7.0, if d == today { LIGHT } else { BERRY });
        }
        if d == chosen {
            ui.c.frame(r, BERRY_DARK);
            ui.c.focus(
                Rect::new(r.x + 2, r.y + 2, r.w - 4, r.h - 4),
                if d == today { LIGHT } else { DARK },
            );
        }
        ui.hits.push((r, Cmd::Pick(d)));
        d = d.next();
    }
    ui.button(Rect::new(12, 300, 80, 26), "Hari ini", Cmd::Today, true);
    let label = format!("Alarm tanggal {}...", chosen.day);
    ui.button(
        Rect::new(236, 300, 132, 26),
        &label,
        Cmd::AlarmOn(chosen),
        chosen >= today,
    );
    ui.button(Rect::new(122, 300, 84, 26), "Atur waktu", Cmd::SetTime, true);
    if !status.is_empty() {
        // Over the lower edge of the sheet, where it cannot be missed.
        ui.c.fill(Rect::new(15, 270, 350, 20), FACE);
        let status = ui.f.fit(status, PLAIN, 340);
        ui.center(Rect::new(15, 270, 350, 20), &status, PLAIN, BERRY);
    }
}

pub struct AlarmList<'a> {
    pub alarms: &'a [Alarm],
    pub selected: usize,
    pub first: usize,
    pub autostart: bool,
    pub status: &'a str,
}

pub fn alarms(ui: &mut Ui, v: &AlarmList) {
    ui.tabs(Tab::Alarms);
    ui.c.field(Rect::new(12, 36, 356, ROWS as i32 * 28 + 4), LIGHT);
    for (row, (i, a)) in v.alarms.iter().enumerate().skip(v.first).take(ROWS).enumerate() {
        let r = Rect::new(14, 38 + row as i32 * 28, 352, 28);
        let chosen = i == v.selected;
        if chosen {
            ui.c.fill(r, HILITE);
        }
        let color = if chosen {
            LIGHT
        } else if a.on {
            DARK
        } else {
            SHADOW
        };
        ui.hits.push((r, Cmd::Row(i)));
        let box_at = ui.check(r.x + 6, r.y + 7, a.on);
        ui.hits
            .push((Rect::new(box_at.x - 4, r.y, box_at.w + 8, r.h), Cmd::Toggle(i)));
        ui.text(
            r.x + 28,
            r.y + 5,
            &format!("{:02}:{:02}", a.hour, a.minute),
            Style(16, true),
            color,
        );
        let when = ui.f.fit(&a.when(), PLAIN, 150);
        let right = r.x + r.w - 6 - ui.f.width(&when, PLAIN);
        let label = ui.f.fit(&a.label, PLAIN, right - (r.x + 88) - 8);
        ui.text(r.x + 88, r.y + 7, &label, PLAIN, color);
        ui.text(right, r.y + 7, &when, PLAIN, color);
    }
    if v.alarms.is_empty() {
        ui.center(
            Rect::new(12, 36, 356, 200),
            "Belum ada alarm. Pilih Tambah.",
            PLAIN,
            SHADOW,
        );
    }
    if v.alarms.len() > ROWS {
        let at = format!(
            "{}-{} dari {}",
            v.first + 1,
            (v.first + ROWS).min(v.alarms.len()),
            v.alarms.len()
        );
        ui.text(290, 244, &at, PLAIN, SHADOW);
    }
    let some = !v.alarms.is_empty();
    ui.button(Rect::new(12, 240, 80, 26), "Tambah", Cmd::Add, true);
    ui.button(Rect::new(96, 240, 80, 26), "Ubah", Cmd::Edit, some);
    ui.button(Rect::new(180, 240, 80, 26), "Hapus", Cmd::Delete, some);
    let r = ui.check(14, 276, v.autostart);
    ui.text(r.x + 20, r.y - 1, "Jalankan saat login (IceWM)", PLAIN, DARK);
    ui.hits.push((Rect::new(14, 272, 230, 20), Cmd::Autostart));
    if v.status.is_empty() {
        ui.text(
            14,
            298,
            "Jendela ditutup: alarm aktif tetap berjalan di latar.",
            PLAIN,
            BERRY_DARK,
        );
        ui.text(
            14,
            314,
            "Ctrl+Q menghentikan program dan alarmnya.",
            PLAIN,
            BERRY_DARK,
        );
    } else {
        let status = ui.f.fit(v.status, PLAIN, MAIN.0 - 28);
        ui.text(14, 306, &status, PLAIN, BERRY);
    }
}

/// The values being edited.
pub struct Form {
    /// Position in the list, or None for a new alarm.
    pub index: Option<usize>,
    pub alarm: Alarm,
    pub focus: Focus,
    /// Digits typed into the focused number so far.
    pub typed: u32,
    pub error: &'static str,
}

pub fn edit(ui: &mut Ui, form: &Form) {
    let a = &form.alarm;
    ui.text(16, 34, "Jam", PLAIN, DARK);
    let numbers = [(Focus::Hour, a.hour, 80), (Focus::Minute, a.minute, 178)];
    for (focus, value, x) in numbers {
        let r = Rect::new(x, 16, 56, 48);
        let on = form.focus == focus;
        ui.c.field(r, LIGHT);
        if on {
            ui.c.fill(Rect::new(r.x + 4, r.y + 6, r.w - 8, r.h - 12), HILITE);
        }
        ui.center(
            r,
            &format!("{value:02}"),
            Style(28, true),
            if on { LIGHT } else { DARK },
        );
        ui.hits.push((r, Cmd::Field(focus)));
        ui.button(Rect::new(x + 58, 16, 22, 23), "+", Cmd::Spin(focus, 1), true);
        ui.button(Rect::new(x + 58, 41, 22, 23), "-", Cmd::Spin(focus, -1), true);
    }
    ui.text(166, 26, ":", Style(24, true), DARK);
    ui.text(16, 84, "Nama", PLAIN, DARK);
    let r = Rect::new(80, 80, 240, 22);
    ui.c.field(r, LIGHT);
    // Show the end of a long name, where the typing happens.
    let mut shown: &str = &a.label;
    while ui.f.width(shown, PLAIN) > r.w - 12 {
        let mut rest = shown.chars();
        rest.next();
        shown = rest.as_str();
    }
    ui.text(r.x + 5, r.y + 4, shown, PLAIN, DARK);
    if form.focus == Focus::Label {
        let x = r.x + 5 + ui.f.width(shown, PLAIN);
        ui.c.fill(Rect::new(x, r.y + 4, 1, 14), DARK);
    }
    ui.hits.push((r, Cmd::Field(Focus::Label)));
    if let Some(d) = a.date {
        ui.text(16, 120, "Tanggal", PLAIN, DARK);
        ui.text(80, 120, &d.long(), BOLD, HILITE);
        ui.button(Rect::new(80, 142, 130, 24), "Hapus tanggal", Cmd::ClearDate, true);
    } else {
        ui.text(16, 112, "Ulangi pada (kosong = sekali saja)", PLAIN, DARK);
        for (i, name) in time::DAY_SHORT.iter().enumerate() {
            let r = Rect::new(16 + i as i32 * 44, 132, 42, 34);
            let on = a.days & 1 << i != 0;
            ui.c.fill(r, if on { HILITE } else { FACE });
            if on {
                ui.c.pressed(r);
            } else {
                ui.c.raised(r);
            }
            ui.center(
                r,
                name,
                if on { BOLD } else { PLAIN },
                if on { LIGHT } else { DARK },
            );
            ui.hits.push((r, Cmd::Day(i)));
        }
    }
    ui.center(Rect::new(0, 172, EDIT.0, 16), form.error, PLAIN, BERRY);
    ui.button(Rect::new(72, 196, 90, 26), "OK", Cmd::Ok, true);
    ui.button(Rect::new(174, 196, 90, 26), "Batal", Cmd::Cancel, true);
}

pub fn confirm(ui: &mut Ui, question: &str) {
    let text = ui.f.fit(question, PLAIN, EDIT.0 - 24);
    ui.center(Rect::new(0, 70, EDIT.0, 20), &text, PLAIN, DARK);
    ui.button(Rect::new(72, 130, 90, 26), "Hapus", Cmd::Ok, true);
    ui.button(Rect::new(174, 130, 90, 26), "Batal", Cmd::Cancel, true);
}

pub fn ring(ui: &mut Ui, alarm: &Alarm, missed: bool, silent: bool) {
    let time = format!("{:02}:{:02}", alarm.hour, alarm.minute);
    ui.c.fill(
        Rect::new(0, 0, RING.0, 60),
        if missed { BERRY_DARK } else { BERRY },
    );
    ui.center(Rect::new(0, 4, RING.0, 52), &time, Style(40, true), LIGHT);
    let label = if alarm.label.is_empty() {
        "Alarm"
    } else {
        &alarm.label
    };
    let label = ui.f.fit(label, Style(15, true), RING.0 - 20);
    ui.center(Rect::new(0, 68, RING.0, 22), &label, Style(15, true), DARK);
    let note = if missed {
        "Terlewat: tidak dimatikan selama 5 menit"
    } else if silent {
        "Suara tidak bisa diputar (periksa aplay)"
    } else {
        "Esc: matikan, T: tunda"
    };
    ui.center(Rect::new(0, 92, RING.0, 16), note, PLAIN, BERRY_DARK);
    ui.button(Rect::new(40, 118, 116, 30), "Tunda 5 menit", Cmd::Snooze, true);
    ui.button(Rect::new(164, 118, 116, 30), "Matikan", Cmd::Dismiss, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_sheet_starts_on_a_monday() {
        assert_eq!(
            sheet_start(2026, 12),
            Date {
                year: 2026,
                month: 11,
                day: 30
            }
        );
        assert_eq!(
            sheet_start(2027, 2),
            Date {
                year: 2027,
                month: 2,
                day: 1
            }
        );
    }
}
