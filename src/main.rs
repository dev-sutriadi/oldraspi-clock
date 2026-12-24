mod alarm;
mod autostart;
mod draw;
mod icons;
mod sound;
mod time;
mod views;
mod x;

use alarm::{Alarm, MAX_ALARMS, MAX_LABEL};
use draw::{Fonts, Rect, FACE};
use sound::Tone;
use std::os::fd::AsRawFd;
use std::process::{Child, Command};
use time::{Date, Local};
use views::{Cmd, Focus, Form, Tab, Ui, ROWS};
use x::{Res, Surface, X};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, Event},
};

/// How long an alarm sounds when nobody answers.
const RING_SECONDS: i64 = 5 * 60;
const SNOOZE_SECONDS: i64 = 5 * 60;
const DOUBLE_CLICK: u32 = 400;
/// The Control Panel page where date, time and time zone are set (rcontrol 0.3.0 and later).
const TIME_SETTINGS: [&str; 2] = ["rcontrol", "datetime"];
/// First word of the message that a second start sends to the running one.
const ASK_SHOW: u32 = 0;
const ASK_CALENDAR: u32 = 1;

enum Dialog {
    Edit(Form),
    Delete(usize),
}

struct Ringing {
    alarm: Alarm,
    tone: Option<Tone>,
    since: i64,
    missed: bool,
}

/// A window together with its clickable areas and the button held down in it.
struct Pane<T> {
    surface: Surface,
    content: T,
    hits: Vec<(Rect, Cmd)>,
    held: Option<Cmd>,
}

struct App {
    x: X,
    fonts: Fonts,
    main: Pane<()>,
    visible: bool,
    tab: Tab,
    chosen: Date,
    /// The day last seen, so that the calendar can follow midnight.
    today: Date,
    alarms: Vec<Alarm>,
    selected: usize,
    first: usize,
    autostart: bool,
    status: String,
    dialog: Option<Pane<Dialog>>,
    ringing: Option<Pane<Ringing>>,
    /// Alarms waiting for the one that is ringing.
    waiting: Vec<Alarm>,
    snoozed: Vec<(i64, Alarm)>,
    /// Alarms up to this moment have been handled.
    checked: i64,
    click: (u32, Option<Cmd>),
    /// The Control Panel started from here, until it ends.
    settings: Option<Child>,
    running: bool,
}

impl App {
    fn new(x: X, visible: bool) -> Res<Self> {
        let surface = x.window(views::MAIN.0, views::MAIN.1, "Ruztpi Clock", None)?;
        x.conn
            .set_selection_owner(surface.win, x.a._RUZTPI_CLOCK, x11rb::CURRENT_TIME)?;
        if visible {
            x.map(surface.win)?;
        }
        let (alarms, status) = match alarm::load() {
            Ok(a) => (a, String::new()),
            Err(e) => (Vec::new(), format!("Daftar alarm tidak bisa dibaca: {e}")),
        };
        let now = time::now();
        let today = time::local(now).date;
        Ok(App {
            x,
            fonts: Fonts::load(),
            main: Pane {
                surface,
                content: (),
                hits: Vec::new(),
                held: None,
            },
            visible,
            tab: Tab::Clock,
            chosen: today,
            today,
            alarms,
            selected: 0,
            first: 0,
            autostart: autostart::enabled(),
            status,
            dialog: None,
            ringing: None,
            waiting: Vec::new(),
            snoozed: Vec::new(),
            // An alarm of the current minute still rings when the program starts.
            checked: now - 60,
            click: (0, None),
            settings: None,
            running: true,
        })
    }

    fn save(&mut self) {
        self.status = match alarm::save(&self.alarms) {
            Ok(()) => String::new(),
            Err(e) => format!("Alarm tidak tersimpan: {e}"),
        };
    }

    /// Rings what has become due.
    fn tick(&mut self) -> Res<()> {
        self.check_settings();
        let now = time::now();
        let today = time::local(now).date;
        if today != self.today {
            if self.chosen == self.today {
                self.chosen = today;
            }
            self.today = today;
        }
        if now > self.checked {
            let due = alarm::take_due(&mut self.alarms, self.checked, now);
            self.checked = now;
            if !due.is_empty() {
                self.save();
                self.waiting.extend(due);
            }
        } else if self.checked - now > 60 {
            // The clock was set back; a small correction must not repeat an alarm.
            self.checked = now;
        }
        let mut i = 0;
        while i < self.snoozed.len() {
            if self.snoozed[i].0 <= now {
                let (_, a) = self.snoozed.remove(i);
                self.waiting.push(a);
            } else {
                i += 1;
            }
        }
        // A missed alarm makes way for a new one.
        if !self.waiting.is_empty() && self.ringing.as_ref().is_some_and(|r| r.content.missed) {
            self.close_ringing()?;
        }
        if self.ringing.is_none() && !self.waiting.is_empty() {
            let alarm = self.waiting.remove(0);
            let surface = self
                .x
                .window(views::RING.0, views::RING.1, "Alarm - Ruztpi Clock", None)?;
            let (c, a) = (&self.x.conn, &self.x.a);
            use x11rb::wrapper::ConnectionExt as _;
            c.change_property32(
                PropMode::REPLACE,
                surface.win,
                a._NET_WM_STATE,
                AtomEnum::ATOM,
                &[a._NET_WM_STATE_ABOVE],
            )?;
            self.x.map(surface.win)?;
            let content = Ringing {
                alarm,
                tone: Tone::start(),
                since: now,
                missed: false,
            };
            self.ringing = Some(Pane {
                surface,
                content,
                hits: Vec::new(),
                held: None,
            });
        }
        if let Some(Pane { content: r, .. }) = &mut self.ringing {
            if !r.missed && now - r.since >= RING_SECONDS {
                r.missed = true;
                r.tone = None;
            }
        }
        Ok(())
    }

    fn close_ringing(&mut self) -> Res<()> {
        if let Some(r) = self.ringing.take() {
            self.x.conn.destroy_window(r.surface.win)?;
        }
        Ok(())
    }

    fn snooze(&mut self) -> Res<()> {
        if let Some(r) = &self.ringing {
            let at = time::now() + SNOOZE_SECONDS;
            self.snoozed.push((at, r.content.alarm.clone()));
        }
        self.close_ringing()
    }

    fn next_alarm(&self, now: i64) -> Option<String> {
        let listed = self
            .alarms
            .iter()
            .filter(|a| a.on)
            .filter_map(|a| Some((a.next_after(now)?, a)));
        let snoozed = self.snoozed.iter().map(|(t, a)| (*t, a));
        let (at, a) = listed.chain(snoozed).min_by_key(|p| p.0)?;
        let Local {
            date, hour, minute, ..
        } = time::local(at);
        let today = time::local(now).date;
        let day = if date == today {
            "hari ini".to_string()
        } else if date == today.next() {
            "besok".to_string()
        } else {
            format!(
                "{} {} {}",
                time::DAY_SHORT[date.weekday()],
                date.day,
                &time::MONTH_NAMES[date.month as usize - 1][..3]
            )
        };
        Some(format!("{day} {hour:02}:{minute:02} {}", a.label))
    }

    fn draw(&mut self) -> Res<()> {
        if self.visible {
            let now = time::now();
            let local = time::local(now);
            let next = self.next_alarm(now);
            let w = &mut self.main;
            w.hits.clear();
            w.surface
                .canvas
                .fill(Rect::new(0, 0, views::MAIN.0, views::MAIN.1), FACE);
            let mut ui = Ui {
                c: &mut w.surface.canvas,
                f: &mut self.fonts,
                hits: &mut w.hits,
                held: w.held,
            };
            match self.tab {
                Tab::Clock => views::clock(&mut ui, &local, next.as_deref(), &self.status),
                Tab::Calendar => {
                    views::calendar(&mut ui, local.date, self.chosen, &self.alarms, &self.status)
                }
                Tab::Alarms => views::alarms(
                    &mut ui,
                    &views::AlarmList {
                        alarms: &self.alarms,
                        selected: self.selected,
                        first: self.first,
                        autostart: self.autostart,
                        status: &self.status,
                    },
                ),
            }
            self.x.present(&mut w.surface)?;
        }
        if let Some(w) = &mut self.dialog {
            w.hits.clear();
            w.surface
                .canvas
                .fill(Rect::new(0, 0, views::EDIT.0, views::EDIT.1), FACE);
            let mut ui = Ui {
                c: &mut w.surface.canvas,
                f: &mut self.fonts,
                hits: &mut w.hits,
                held: w.held,
            };
            match &w.content {
                Dialog::Edit(form) => views::edit(&mut ui, form),
                Dialog::Delete(i) => {
                    let a = &self.alarms[*i];
                    let question = format!("Hapus alarm {:02}:{:02} {}?", a.hour, a.minute, a.label);
                    views::confirm(&mut ui, &question);
                }
            }
            self.x.present(&mut w.surface)?;
        }
        if let Some(w) = &mut self.ringing {
            w.hits.clear();
            w.surface
                .canvas
                .fill(Rect::new(0, 0, views::RING.0, views::RING.1), FACE);
            let r = &mut w.content;
            let silent = !r.missed && !r.tone.as_mut().is_some_and(Tone::playing);
            let mut ui = Ui {
                c: &mut w.surface.canvas,
                f: &mut self.fonts,
                hits: &mut w.hits,
                held: w.held,
            };
            views::ring(&mut ui, &r.alarm, r.missed, silent);
            self.x.present(&mut w.surface)?;
        }
        self.x.conn.flush()?;
        Ok(())
    }

    fn open_dialog(&mut self, content: Dialog) -> Res<()> {
        let title = match &content {
            Dialog::Edit(f) if f.index.is_none() => "Alarm baru",
            Dialog::Edit(_) => "Ubah alarm",
            Dialog::Delete(_) => "Hapus alarm",
        };
        // The list it belongs to must be on the screen.
        self.show()?;
        let surface = self
            .x
            .window(views::EDIT.0, views::EDIT.1, title, Some(self.main.surface.win))?;
        self.x.map(surface.win)?;
        self.dialog = Some(Pane {
            surface,
            content,
            hits: Vec::new(),
            held: None,
        });
        Ok(())
    }

    fn close_dialog(&mut self) -> Res<()> {
        if let Some(w) = self.dialog.take() {
            self.x.conn.destroy_window(w.surface.win)?;
        }
        Ok(())
    }

    fn add(&mut self, date: Option<Date>) -> Res<()> {
        if self.alarms.len() >= MAX_ALARMS {
            self.status = "Daftar alarm sudah penuh".into();
            return Ok(());
        }
        let now = time::local(time::now());
        // Offer the next full hour, or the morning for a later date.
        let hour = if date.is_some_and(|d| d > now.date) {
            7
        } else {
            (now.hour + 1) % 24
        };
        let alarm = Alarm {
            on: true,
            hour,
            minute: 0,
            days: 0,
            date,
            label: String::new(),
        };
        self.open_dialog(Dialog::Edit(Form {
            index: None,
            alarm,
            focus: Focus::Hour,
            typed: 0,
            error: "",
        }))
    }

    fn edit_selected(&mut self) -> Res<()> {
        let Some(a) = self.alarms.get(self.selected) else {
            return Ok(());
        };
        let mut alarm = a.clone();
        alarm.on = true;
        let form = Form {
            index: Some(self.selected),
            alarm,
            focus: Focus::Hour,
            typed: 0,
            error: "",
        };
        self.open_dialog(Dialog::Edit(form))
    }

    fn delete_selected(&mut self) -> Res<()> {
        if self.selected < self.alarms.len() {
            self.open_dialog(Dialog::Delete(self.selected))?;
        }
        Ok(())
    }

    fn accept(&mut self) -> Res<()> {
        let Some(w) = &mut self.dialog else {
            return Ok(());
        };
        match &mut w.content {
            Dialog::Edit(form) => {
                if form.alarm.next_after(time::now()).is_none() {
                    form.error = "Waktu itu sudah lewat";
                    return Ok(());
                }
                let mut alarm = form.alarm.clone();
                alarm.label = alarm.label.trim().to_string();
                match form.index {
                    Some(i) if i < self.alarms.len() => {
                        self.alarms[i] = alarm;
                        self.selected = i;
                    }
                    _ => {
                        self.alarms.push(alarm);
                        self.selected = self.alarms.len() - 1;
                    }
                }
                self.tab = Tab::Alarms;
            }
            Dialog::Delete(i) => {
                if *i < self.alarms.len() {
                    self.alarms.remove(*i);
                }
            }
        }
        self.scroll_to_selected();
        self.save();
        self.close_dialog()
    }

    fn scroll_to_selected(&mut self) {
        self.selected = self.selected.min(self.alarms.len().saturating_sub(1));
        self.first = self
            .first
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(ROWS))
            .min(self.alarms.len().saturating_sub(ROWS));
    }

    fn toggle(&mut self, i: usize) {
        let Some(a) = self.alarms.get_mut(i) else {
            return;
        };
        if !a.on && a.next_after(time::now()).is_none() {
            self.status = "Tanggalnya sudah lewat; ubah alarm itu dulu".into();
            return;
        }
        a.on = !a.on;
        self.save();
    }

    fn month(&mut self, delta: i32) {
        let months = self.chosen.year * 12 + self.chosen.month as i32 - 1 + delta;
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
        let day = self.chosen.day.min(time::days_in_month(year, month));
        if let Some(d) = Date::new(year, month, day) {
            self.chosen = d;
        }
    }

    fn step_days(&mut self, n: i32) {
        let mut d = self.chosen;
        for _ in 0..n.abs() {
            d = if n > 0 { d.next() } else { d.previous() };
        }
        if let Some(d) = Date::new(d.year, d.month, d.day) {
            self.chosen = d;
        }
    }

    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.dialog.as_mut()?.content {
            Dialog::Edit(f) => Some(f),
            Dialog::Delete(_) => None,
        }
    }

    fn command(&mut self, cmd: Cmd, double: bool) -> Res<()> {
        match cmd {
            Cmd::Show(tab) => {
                if tab != self.tab {
                    self.status.clear();
                }
                self.tab = tab;
            }
            Cmd::SetTime => self.open_time_settings(),
            Cmd::Month(n) => self.month(n),
            Cmd::Today => self.chosen = self.today,
            Cmd::Pick(d) => {
                if Date::new(d.year, d.month, d.day).is_some() {
                    self.chosen = d;
                    if double && d >= self.today {
                        self.add(Some(d))?;
                    }
                }
            }
            Cmd::AlarmOn(d) => self.add(Some(d))?,
            Cmd::Row(i) => {
                self.selected = i;
                if double {
                    self.edit_selected()?;
                }
            }
            Cmd::Toggle(i) => {
                self.selected = i;
                self.toggle(i);
            }
            Cmd::Add => self.add(None)?,
            Cmd::Edit => self.edit_selected()?,
            Cmd::Delete => self.delete_selected()?,
            Cmd::Autostart => {
                self.status = match autostart::set(!self.autostart) {
                    Ok(()) => String::new(),
                    Err(e) => format!("Tidak bisa mengubah ~/.icewm/startup: {e}"),
                };
                self.autostart = autostart::enabled();
            }
            Cmd::Field(focus) => {
                if let Some(f) = self.form() {
                    (f.focus, f.typed) = (focus, 0);
                }
            }
            Cmd::Spin(focus, n) => {
                if let Some(f) = self.form() {
                    (f.focus, f.typed, f.error) = (focus, 0, "");
                    spin(&mut f.alarm, focus, n);
                }
            }
            Cmd::Day(i) => {
                if let Some(f) = self.form() {
                    f.alarm.days ^= 1 << i;
                }
            }
            Cmd::ClearDate => {
                if let Some(f) = self.form() {
                    (f.alarm.date, f.error) = (None, "");
                }
            }
            Cmd::Ok => self.accept()?,
            Cmd::Cancel => self.close_dialog()?,
            Cmd::Snooze => self.snooze()?,
            Cmd::Dismiss => self.close_ringing()?,
        }
        Ok(())
    }

    fn open_time_settings(&mut self) {
        self.status.clear();
        if self.settings.is_some() {
            return;
        }
        match Command::new(TIME_SETTINGS[0]).arg(TIME_SETTINGS[1]).spawn() {
            Ok(child) => self.settings = Some(child),
            Err(_) => self.status = "Control Panel belum terpasang (apk add rcontrol)".into(),
        }
    }

    /// Reaps the Control Panel, and says so when it is too old to have the page.
    fn check_settings(&mut self) {
        let Some(child) = &mut self.settings else { return };
        if let Ok(Some(end)) = child.try_wait() {
            // rcontrol ends with 2 on a page it does not know.
            if end.code() == Some(2) {
                self.status = "Control Panel terlalu lama (apk upgrade rcontrol)".into();
            }
            self.settings = None;
        }
    }

    /// Whether the window is on the screen, as opposed to closed or minimised.
    fn on_screen(&self) -> Res<bool> {
        let state = self
            .x
            .conn
            .get_window_attributes(self.main.surface.win)?
            .reply()?
            .map_state;
        Ok(self.visible && state == MapState::VIEWABLE)
    }

    /// A click on the taskbar clock: opens the calendar, or closes it when it is open.
    fn toggle_calendar(&mut self) -> Res<()> {
        if self.tab == Tab::Calendar && self.on_screen()? {
            return self.close_main();
        }
        self.tab = Tab::Calendar;
        self.chosen = self.today;
        self.status.clear();
        self.show()
    }

    fn show(&mut self) -> Res<()> {
        if !self.visible {
            self.visible = true;
            self.main.surface.expose();
        }
        self.x.map(self.main.surface.win)
    }

    /// Closing the window keeps the program running while an alarm is still to come.
    fn close_main(&mut self) -> Res<()> {
        self.close_dialog()?;
        let now = time::now();
        let pending = self.ringing.is_some()
            || !self.snoozed.is_empty()
            || self.alarms.iter().any(|a| a.on && a.next_after(now).is_some());
        if pending {
            self.visible = false;
            self.x.withdraw(self.main.surface.win)?;
        } else {
            self.running = false;
        }
        Ok(())
    }

    fn key(&mut self, win: Window, symbol: u32, control: bool) -> Res<()> {
        const ENTER: u32 = 0xff0d;
        const ESCAPE: u32 = 0xff1b;
        const TAB: u32 = 0xff09;
        const DELETE: u32 = 0xffff;
        const LEFT: u32 = 0xff51;
        const UP: u32 = 0xff52;
        const RIGHT: u32 = 0xff53;
        const DOWN: u32 = 0xff54;
        const HOME: u32 = 0xff50;
        const PAGE_UP: u32 = 0xff55;
        const PAGE_DOWN: u32 = 0xff56;

        if self.ringing.as_ref().is_some_and(|r| r.surface.win == win) {
            match symbol {
                ESCAPE => self.close_ringing()?,
                0x74 | 0x54 => self.snooze()?,
                _ => {}
            }
            return Ok(());
        }
        if control && (symbol == 0x71 || symbol == 0x51) {
            self.running = false;
            return Ok(());
        }
        if let Some(w) = &mut self.dialog {
            match symbol {
                ESCAPE => return self.close_dialog(),
                ENTER => return self.accept(),
                _ => {}
            }
            if let Dialog::Edit(f) = &mut w.content {
                type_into(f, symbol, control);
            }
            return Ok(());
        }
        match (self.tab, symbol) {
            (_, ESCAPE) => self.close_main()?,
            (_, TAB) => {
                self.tab = match self.tab {
                    Tab::Clock => Tab::Calendar,
                    Tab::Calendar => Tab::Alarms,
                    Tab::Alarms => Tab::Clock,
                }
            }
            (_, 0x31..=0x33) => {
                self.tab = [Tab::Clock, Tab::Calendar, Tab::Alarms][(symbol - 0x31) as usize];
            }
            (Tab::Calendar, LEFT) => self.step_days(-1),
            (Tab::Calendar, RIGHT) => self.step_days(1),
            (Tab::Calendar, UP) => self.step_days(-7),
            (Tab::Calendar, DOWN) => self.step_days(7),
            (Tab::Calendar, PAGE_UP) => self.month(-1),
            (Tab::Calendar, PAGE_DOWN) => self.month(1),
            (Tab::Calendar, HOME) => self.chosen = self.today,
            (Tab::Calendar, ENTER) if self.chosen >= self.today => self.add(Some(self.chosen))?,
            (Tab::Alarms, UP) => {
                self.selected = self.selected.saturating_sub(1);
                self.scroll_to_selected();
            }
            (Tab::Alarms, DOWN) => {
                self.selected += 1;
                self.scroll_to_selected();
            }
            (Tab::Alarms, 0x20) => self.toggle(self.selected),
            (Tab::Alarms, ENTER) => self.edit_selected()?,
            (Tab::Alarms, DELETE) => self.delete_selected()?,
            (Tab::Alarms, 0xff63 | 0x6e) => self.add(None)?,
            _ => {}
        }
        Ok(())
    }

    fn wheel(&mut self, down: bool) {
        let n = if down { 1 } else { -1 };
        if let Some(f) = self.form() {
            if f.focus != Focus::Label {
                f.typed = 0;
                spin(&mut f.alarm, f.focus, -n);
            }
        } else if self.tab == Tab::Calendar {
            self.month(n);
        } else if self.tab == Tab::Alarms {
            let last = self.alarms.len().saturating_sub(ROWS);
            self.first = if down {
                (self.first + 1).min(last)
            } else {
                self.first.saturating_sub(1)
            };
        }
    }

    fn button(&mut self, e: &ButtonPressEvent, press: bool) -> Res<()> {
        if matches!(e.detail, 4 | 5) {
            if press {
                self.wheel(e.detail == 5);
            }
            return Ok(());
        }
        if e.detail != 1 {
            return Ok(());
        }
        let (px, py) = (i32::from(e.event_x), i32::from(e.event_y));
        let at = |hits: &[(Rect, Cmd)]| hits.iter().rev().find(|h| h.0.contains(px, py)).map(|h| h.1);
        let (found, held) = if let Some(w) = self.ringing.as_mut().filter(|w| w.surface.win == e.event) {
            (at(&w.hits), &mut w.held)
        } else if let Some(w) = self.dialog.as_mut().filter(|w| w.surface.win == e.event) {
            (at(&w.hits), &mut w.held)
        } else if e.event == self.main.surface.win {
            // The dialog is modal.
            if let Some(w) = &self.dialog {
                return self.x.map(w.surface.win);
            }
            (at(&self.main.hits), &mut self.main.held)
        } else {
            return Ok(());
        };
        if press {
            *held = found;
            // Tabs, lists and days react at once; buttons when released.
            if let Some(cmd @ (Cmd::Show(_) | Cmd::Pick(_) | Cmd::Row(_) | Cmd::Field(_))) = found {
                let double = self.click.1 == Some(cmd) && e.time.wrapping_sub(self.click.0) < DOUBLE_CLICK;
                self.click = (e.time, if double { None } else { Some(cmd) });
                self.command(cmd, double)?;
            }
        } else if let Some(cmd) = held.take() {
            let immediate = matches!(cmd, Cmd::Show(_) | Cmd::Pick(_) | Cmd::Row(_) | Cmd::Field(_));
            if found == Some(cmd) && !immediate {
                self.command(cmd, false)?;
            }
        }
        Ok(())
    }

    fn event(&mut self, event: Event) -> Res<()> {
        match event {
            Event::Expose(e) => {
                if e.window == self.main.surface.win {
                    self.main.surface.expose();
                } else if let Some(w) = self.dialog.as_mut().filter(|w| w.surface.win == e.window) {
                    w.surface.expose();
                } else if let Some(r) = self.ringing.as_mut().filter(|r| r.surface.win == e.window) {
                    r.surface.expose();
                }
            }
            Event::KeyPress(e) => {
                let symbol = self.x.symbol(&e);
                let control = u16::from(e.state) & u16::from(ModMask::CONTROL) != 0;
                self.key(e.event, symbol, control)?;
            }
            Event::ButtonPress(e) => self.button(&e, true)?,
            Event::ButtonRelease(e) => self.button(&e, false)?,
            Event::MappingNotify(_) => self.x.load_keys()?,
            Event::ClientMessage(e) => {
                if e.type_ == self.x.a._RUZTPI_CLOCK {
                    // Another start of rclock asks for the window.
                    if e.data.as_data32()[0] == ASK_CALENDAR {
                        self.toggle_calendar()?;
                    } else {
                        self.show()?;
                    }
                } else if e.type_ == self.x.a.WM_PROTOCOLS
                    && e.data.as_data32()[0] == self.x.a.WM_DELETE_WINDOW
                {
                    if self.ringing.as_ref().is_some_and(|r| r.surface.win == e.window) {
                        self.close_ringing()?;
                    } else if self.dialog.as_ref().is_some_and(|w| w.surface.win == e.window) {
                        self.close_dialog()?;
                    } else if e.window == self.main.surface.win {
                        self.close_main()?;
                    }
                }
            }
            // Errors about a window that was just destroyed are harmless.
            Event::Error(e) => eprintln!("rclock: X11 error {e:?}"),
            _ => {}
        }
        Ok(())
    }

    fn run(&mut self) -> Res<()> {
        while self.running {
            while let Some(event) = self.x.conn.poll_for_event()? {
                self.event(event)?;
            }
            if !self.running {
                break;
            }
            self.tick()?;
            self.draw()?;
            // Drawing may have queued events; otherwise sleep until input or the next second.
            if let Some(event) = self.x.conn.poll_for_event()? {
                self.event(event)?;
                continue;
            }
            let into = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_millis());
            let mut fd = libc::pollfd {
                fd: self.x.conn.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd; a signal only ends the wait early.
            unsafe { libc::poll(&mut fd, 1, 1005 - into as i32) };
        }
        Ok(())
    }
}

fn spin(a: &mut Alarm, focus: Focus, n: i32) {
    let (value, limit) = match focus {
        Focus::Hour => (&mut a.hour, 24),
        Focus::Minute => (&mut a.minute, 60),
        Focus::Label => return,
    };
    *value = (*value as i32 + n).rem_euclid(limit) as u32;
}

/// A key typed into the alarm dialog.
fn type_into(f: &mut Form, symbol: u32, control: bool) {
    f.error = "";
    if symbol == 0xff09 || symbol == 0xfe20 {
        let order = [Focus::Hour, Focus::Minute, Focus::Label];
        let i = order.iter().position(|&o| o == f.focus).unwrap_or(0);
        (f.focus, f.typed) = (order[(i + if symbol == 0xff09 { 1 } else { 2 }) % 3], 0);
        return;
    }
    if f.focus == Focus::Label {
        match symbol {
            0xff08 => {
                f.alarm.label.pop();
            }
            // Latin-1 and directly encoded Unicode key symbols.
            0x20..=0x7e | 0xa0..=0xff | 0x0100_0100..=0x0110_ffff if !control => {
                let c = char::from_u32(if symbol > 0x0100_0000 {
                    symbol - 0x0100_0000
                } else {
                    symbol
                });
                if let Some(c) = c.filter(|_| f.alarm.label.chars().count() < MAX_LABEL) {
                    f.alarm.label.push(c);
                }
            }
            _ => {}
        }
        return;
    }
    match symbol {
        0xff52 => spin(&mut f.alarm, f.focus, 1),
        0xff54 => spin(&mut f.alarm, f.focus, -1),
        0xff51 => (f.focus, f.typed) = (Focus::Hour, 0),
        0xff53 => (f.focus, f.typed) = (Focus::Minute, 0),
        0x30..=0x39 => {
            let digit = symbol - 0x30;
            let limit = if f.focus == Focus::Hour { 24 } else { 60 };
            // The second digit joins the first; after it, typing moves on.
            let value = if f.typed == 1 {
                let now = if f.focus == Focus::Hour {
                    f.alarm.hour
                } else {
                    f.alarm.minute
                };
                Some(now * 10 + digit).filter(|&v| v < limit)
            } else {
                None
            };
            let done = value.is_some() || digit * 10 >= limit;
            let value = value.unwrap_or(digit);
            match f.focus {
                Focus::Hour => f.alarm.hour = value,
                _ => f.alarm.minute = value,
            }
            f.typed = 1;
            if done {
                f.typed = 0;
                f.focus = if f.focus == Focus::Hour {
                    Focus::Minute
                } else {
                    Focus::Label
                };
            }
        }
        _ => {}
    }
}

const HELP: &str = "Ruztpi Clock: jam, kalender, dan alarm

Pemakaian: rclock [PILIHAN]
  --calendar     buka kalender; panggil lagi untuk menutupnya
  --background   mulai tanpa jendela, hanya menjaga alarm
  --version      tampilkan versi
  --help         tampilkan bantuan ini

Alarm disimpan di ~/.config/rclock/alarms.";

fn main() {
    let mut background = false;
    let mut calendar = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--background" => background = true,
            "--calendar" => calendar = true,
            "--version" => return println!("rclock {}", env!("CARGO_PKG_VERSION")),
            "--help" | "-h" => return println!("{HELP}"),
            other => {
                eprintln!("rclock: pilihan tidak dikenal: {other}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }
    if let Err(e) = start(background, calendar) {
        eprintln!("rclock: {e}");
        std::process::exit(1);
    }
}

fn start(background: bool, calendar: bool) -> Res<()> {
    let x = X::open()?;
    // One instance per display, so that an alarm rings only once.
    let owner = x.conn.get_selection_owner(x.a._RUZTPI_CLOCK)?.reply()?.owner;
    if owner != x11rb::NONE {
        if !background || calendar {
            let what = if calendar { ASK_CALENDAR } else { ASK_SHOW };
            let ask = ClientMessageEvent::new(32, owner, x.a._RUZTPI_CLOCK, [what, 0, 0, 0, 0]);
            x.conn.send_event(false, owner, EventMask::NO_EVENT, ask)?;
            x.conn.get_input_focus()?.reply()?;
        }
        return Ok(());
    }
    let mut app = App::new(x, !background || calendar)?;
    if calendar {
        app.tab = Tab::Calendar;
    }
    app.run()
}
