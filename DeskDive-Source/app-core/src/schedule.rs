//! Tasks at a set time. Ported from Schedule.cs. The window looks at the clock, so this works while
//! DeskPilot is open and the screen is not locked.
use serde_json::{Map, Value, json};

pub const MOST: usize = 20;
/// Minutes after its time in which a task still starts.
pub const LATE: u32 = 30;
/// Seconds between the notice at the pill and the start.
pub const NOTICE: u64 = 10;
const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub task: String,
    /// "HH:MM", 24 hours.
    pub time: String,
    /// Monday first.
    pub days: [bool; 7],
    pub on: bool,
    /// The day it was started, skipped or missed last: "2026-12-27".
    pub last: String,
}

/// The time on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// "2026-12-27".
    pub day: String,
    /// Since midnight.
    pub minutes: u32,
}

impl Moment {
    /// From "2026-12-27" and "14:05:09".
    pub fn new(day: &str, time: &str) -> Option<Self> {
        weekday(day)?;
        let minutes = clock(time.get(..5)?)?;
        Some(Self { day: day.into(), minutes })
    }
}

/// Monday is 0.
pub fn weekday(day: &str) -> Option<usize> {
    let mut parts = day.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days since 1970-01-01, which was a Thursday.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some((days + 3).rem_euclid(7) as usize)
}

/// "8", "8:30", "8:30 pm" or "20:30", as minutes since midnight.
pub fn clock(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase().replace('.', "");
    let digits = text.find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(text.len());
    let (time, half) = text.split_at(digits);
    let (h, m) = time.split_once(':').unwrap_or((time, "00"));
    if !(1..=2).contains(&h.len()) || m.len() != 2 {
        return None;
    }
    let (mut h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let evening = match half.trim() {
        "" => None,
        "a" | "am" => Some(false),
        "p" | "pm" => Some(true),
        _ => return None,
    };
    if let Some(evening) = evening {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if evening { 12 } else { 0 };
    }
    (h < 24 && m < 60).then_some(h * 60 + m)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due {
    No,
    Now,
    /// Its time today has passed without a chance to start.
    Missed,
}

impl Planned {
    pub fn due(&self, now: &Moment) -> Due {
        let today = weekday(&now.day).is_some_and(|d| self.days[d]);
        let Some(at) = clock(&self.time).filter(|_| self.on && today && self.last != now.day) else {
            return Due::No;
        };
        match now.minutes.checked_sub(at) {
            None => Due::No,
            Some(past) if past <= LATE => Due::Now,
            Some(_) => Due::Missed,
        }
    }

    pub fn done(&mut self, now: &Moment) {
        self.last.clone_from(&now.day);
    }

    /// "Every weekday at 8:00 AM".
    pub fn when(&self) -> String {
        let days = match self.days {
            [true, true, true, true, true, true, true] => "Every day".into(),
            [true, true, true, true, true, false, false] => "Every weekday".into(),
            [false, false, false, false, false, true, true] => "Weekends".into(),
            days => {
                let names: Vec<_> = NAMES.iter().zip(days).filter(|(_, on)| *on).map(|(n, _)| *n).collect();
                names.join(", ")
            }
        };
        let at = clock(&self.time).unwrap_or(0);
        let (h, half) = (at / 60, if at < 720 { "AM" } else { "PM" });
        format!("{days} at {}:{:02} {half}", if h % 12 == 0 { 12 } else { h % 12 }, at % 60)
    }

    /// What a person typed, or what is wrong with it.
    pub fn new(task: &str, time: &str, days: [bool; 7], now: &Moment) -> Result<Self, &'static str> {
        let task = task.trim();
        if task.is_empty() {
            return Err("Type what DeskPilot should do.");
        }
        if task.chars().count() > 16_000 {
            return Err("That task is too long.");
        }
        let at = clock(time).ok_or("Type a time like 8:00 am or 17:30.")?;
        if !days.contains(&true) {
            return Err("Tick at least one day.");
        }
        let time = format!("{:02}:{:02}", at / 60, at % 60);
        let mut new = Self { task: task.into(), time, days, on: true, last: String::new() };
        // Not at once when its time today has just passed.
        if new.due(now) != Due::No {
            new.done(now);
        }
        Ok(new)
    }

    fn pack(&self) -> Value {
        let days: String = self.days.iter().map(|on| if *on { '1' } else { '0' }).collect();
        json!({"task": self.task, "time": self.time, "days": days, "on": self.on, "last": self.last})
    }
}

pub fn read(data: &Map<String, Value>) -> Vec<Planned> {
    let all = data.get("schedules").and_then(Value::as_array).into_iter().flatten();
    all.filter_map(|one| {
        let text = |key: &str| one.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let (task, time, marks) = (text("task"), text("time"), text("days"));
        let good = !task.is_empty()
            && marks.len() == 7
            && marks.bytes().all(|b| matches!(b, b'0' | b'1'))
            && clock(&time).is_some();
        let mut days = [false; 7];
        for (day, mark) in days.iter_mut().zip(marks.bytes()) {
            *day = mark == b'1';
        }
        let on = one.get("on").and_then(Value::as_bool).unwrap_or(true);
        good.then(|| Planned { task, time, days, on, last: text("last") })
    })
    .take(MOST)
    .collect()
}

pub fn write(data: &mut Map<String, Value>, all: &[Planned]) {
    data.insert("schedules".into(), all.iter().map(Planned::pack).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEEKDAYS: [bool; 7] = [true, true, true, true, true, false, false];

    fn at(day: &str, time: &str) -> Moment {
        Moment::new(day, time).unwrap()
    }

    #[test]
    fn times_are_read_as_people_write_them() {
        for (text, minutes) in [
            ("8", 480), ("8:30", 510), ("8:30 pm", 1230), ("20:30", 1230), ("12 am", 0), ("12:05 p.m.", 725), (" 7:00AM ", 420), ("0:00", 0),
        ] {
            assert_eq!(clock(text), Some(minutes), "{text}");
        }
        for text in ["", "24:00", "8:60", "13 pm", "0 am", "8:3", "123", "noon", "8:30 x", "8:30:10"] {
            assert_eq!(clock(text), None, "{text}");
        }
    }

    #[test]
    fn the_day_of_the_week_is_right() {
        for (day, n) in [("2026-12-27", 6), ("2026-12-28", 0), ("2024-02-29", 3), ("2000-01-01", 5), ("1970-01-01", 3)] {
            assert_eq!(weekday(day), Some(n), "{day}");
        }
        assert_eq!(weekday("today"), None);
        assert_eq!(weekday("2026-13-01"), None);
    }

    #[test]
    fn a_task_starts_once_on_its_days() {
        // Made on a Sunday for weekdays at eight.
        let mut p = Planned::new(" Check mail ", "8 am", WEEKDAYS, &at("2026-12-27", "10:00:00")).unwrap();
        assert_eq!((p.task.as_str(), p.time.as_str(), p.last.as_str()), ("Check mail", "08:00", ""));
        assert_eq!(p.when(), "Every weekday at 8:00 AM");
        assert_eq!(p.due(&at("2026-12-27", "08:00:00")), Due::No);
        assert_eq!(p.due(&at("2026-12-28", "07:59:59")), Due::No);
        assert_eq!(p.due(&at("2026-12-28", "08:00:00")), Due::Now);
        assert_eq!(p.due(&at("2026-12-28", "08:30:59")), Due::Now);
        assert_eq!(p.due(&at("2026-12-28", "08:31:00")), Due::Missed);
        p.done(&at("2026-12-28", "08:00:00"));
        assert_eq!(p.due(&at("2026-12-28", "08:00:10")), Due::No);
        assert_eq!(p.due(&at("2026-12-29", "08:00:00")), Due::Now);
        p.on = false;
        assert_eq!(p.due(&at("2026-12-29", "08:00:00")), Due::No);
    }

    #[test]
    fn a_time_that_has_just_passed_waits_for_the_next_day() {
        let now = at("2026-12-28", "08:10:00");
        let p = Planned::new("x", "8:00", WEEKDAYS, &now).unwrap();
        assert_eq!(p.due(&now), Due::No);
        assert_eq!(p.due(&at("2026-12-29", "08:00:00")), Due::Now);
    }

    #[test]
    fn what_is_missing_is_said() {
        let now = at("2026-12-28", "08:10:00");
        assert!(Planned::new(" ", "8:00", WEEKDAYS, &now).unwrap_err().contains("what DeskPilot"));
        assert!(Planned::new("x", "soon", WEEKDAYS, &now).unwrap_err().contains("time"));
        assert!(Planned::new("x", "8:00", [false; 7], &now).unwrap_err().contains("day"));
    }

    #[test]
    fn the_file_is_the_same_as_on_windows() {
        let text = r#"{"other":1,"schedules":[
            {"task":"Mail","time":"17:30","days":"0000011","on":false,"last":"2026-12-26"},
            {"task":"","time":"17:30","days":"0000011"},
            {"task":"No days","time":"17:30","days":"11"},
            {"task":"No time","time":"late","days":"1111111"},
            {"task":"On by itself","time":"08:00","days":"1010000"}]}"#;
        let Value::Object(mut data) = serde_json::from_str(text).unwrap() else { panic!() };
        let all = read(&data);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].when(), "Weekends at 5:30 PM");
        assert!(!all[0].on && all[1].on);
        assert_eq!(all[1].when(), "Mon, Wed at 8:00 AM");
        write(&mut data, &all);
        assert_eq!(read(&data), all);
        assert_eq!(data["schedules"][0]["days"], "0000011");
        assert_eq!(data["other"], 1);
    }
}
