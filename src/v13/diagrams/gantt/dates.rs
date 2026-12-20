//! Ports `src/dates/dates.ts`: the dayjs subset v12's gantt used, over a JavaScript `Date`.
//!
//! Mermaid 13 works in the host's local time zone; oxmaid works in UTC (as the conformance
//! oracle runs with `TZ=UTC`), so every local getter and setter of [`JsDate`] is its UTC one
//! and every time zone offset is 0.

use std::fmt::Write;

pub(crate) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub(crate) const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub(crate) const MS_PER_DAY: f64 = 86_400_000.0;
const WEEK: f64 = 7.0 * MS_PER_DAY;

/// `TimeClip`.
fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > 8.64e15 {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

/// `ToIntegerOrInfinity` of a number.
fn to_int(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.trunc()
    }
}

/// Days since the epoch of `y-m-d` (proleptic Gregorian, `m` 1-12).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// `(year, month 1-12, day)` of a day number.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}

/// `MakeDay(year, month, date)` (month 0-based, may overflow).
fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !year.is_finite() || !month.is_finite() || !date.is_finite() {
        return f64::NAN;
    }
    let (y, m, dt) = (to_int(year), to_int(month), to_int(date));
    let ym = y + (m / 12.0).floor();
    if ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0);
    let day = days_from_civil(ym as i64, mn as i64 + 1, 1) as f64;
    day + dt - 1.0
}

/// `MakeTime`.
fn make_time(h: f64, m: f64, s: f64, ms: f64) -> f64 {
    if !h.is_finite() || !m.is_finite() || !s.is_finite() || !ms.is_finite() {
        return f64::NAN;
    }
    to_int(h) * 3_600_000.0 + to_int(m) * 60_000.0 + to_int(s) * 1000.0 + to_int(ms)
}

/// `MakeDate`.
fn make_date(day: f64, time: f64) -> f64 {
    if !day.is_finite() || !time.is_finite() {
        return f64::NAN;
    }
    let tv = day * MS_PER_DAY + time;
    if tv.is_finite() {
        tv
    } else {
        f64::NAN
    }
}

/// A JavaScript `Date`: its time value (NaN when invalid), read in UTC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct JsDate(pub f64);

/// The fields of a valid date.
#[derive(Debug, Clone, Copy)]
struct Fields {
    year: f64,
    month: f64,
    date: f64,
    hours: f64,
    minutes: f64,
    seconds: f64,
    ms: f64,
}

impl JsDate {
    /// `new Date(t)`.
    pub(crate) fn new(t: f64) -> Self {
        JsDate(time_clip(t))
    }

    /// `new Date(y, m, d, h, mi, s, ms)`: a year 0-99 is 1900 + year.
    pub(crate) fn local(y: f64, m: f64, d: f64, h: f64, mi: f64, s: f64, ms: f64) -> Self {
        let mut y = y;
        if !y.is_nan() {
            let yi = to_int(y);
            if (0.0..=99.0).contains(&yi) {
                y = 1900.0 + yi;
            }
        }
        JsDate(time_clip(make_date(
            make_day(y, m, d),
            make_time(h, mi, s, ms),
        )))
    }

    /// `Date.UTC(...)`: as [`JsDate::local`] in UTC.
    pub(crate) fn utc(y: f64, m: f64, d: f64, h: f64, mi: f64, s: f64, ms: f64) -> f64 {
        JsDate::local(y, m, d, h, mi, s, ms).0
    }

    pub(crate) fn time(self) -> f64 {
        self.0
    }

    pub(crate) fn valid(self) -> bool {
        !self.0.is_nan()
    }

    fn fields(self) -> Option<Fields> {
        if self.0.is_nan() {
            return None;
        }
        let t = self.0 as i64;
        let day = t.div_euclid(86_400_000);
        let ms = t.rem_euclid(86_400_000);
        let (y, m, d) = civil_from_days(day);
        Some(Fields {
            year: y as f64,
            month: (m - 1) as f64,
            date: d as f64,
            hours: (ms / 3_600_000) as f64,
            minutes: (ms / 60_000 % 60) as f64,
            seconds: (ms / 1000 % 60) as f64,
            ms: (ms % 1000) as f64,
        })
    }

    pub(crate) fn full_year(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.year)
    }
    pub(crate) fn month(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.month)
    }
    pub(crate) fn date(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.date)
    }
    pub(crate) fn hours(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.hours)
    }
    pub(crate) fn minutes(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.minutes)
    }
    pub(crate) fn seconds(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.seconds)
    }
    pub(crate) fn milliseconds(self) -> f64 {
        self.fields().map_or(f64::NAN, |f| f.ms)
    }
    /// `getDay()`.
    pub(crate) fn day(self) -> f64 {
        if self.0.is_nan() {
            return f64::NAN;
        }
        ((self.0 / MS_PER_DAY).floor() + 4.0).rem_euclid(7.0)
    }

    pub(crate) fn set_time(&mut self, t: f64) {
        self.0 = time_clip(t);
    }

    /// `setDate(d)`.
    pub(crate) fn set_date(&mut self, d: f64) {
        let Some(f) = self.fields() else { return };
        self.0 = time_clip(make_date(
            make_day(f.year, f.month, d),
            make_time(f.hours, f.minutes, f.seconds, f.ms),
        ));
    }

    /// `setMonth(m)` / `setMonth(m, d)`.
    pub(crate) fn set_month(&mut self, m: f64, d: Option<f64>) {
        let Some(f) = self.fields() else { return };
        self.0 = time_clip(make_date(
            make_day(f.year, m, d.unwrap_or(f.date)),
            make_time(f.hours, f.minutes, f.seconds, f.ms),
        ));
    }

    /// `setFullYear(y)`: an invalid date counts as +0.
    pub(crate) fn set_full_year(&mut self, y: f64) {
        let f = JsDate(if self.0.is_nan() { 0.0 } else { self.0 })
            .fields()
            .unwrap_or(Fields {
                year: 1970.0,
                month: 0.0,
                date: 1.0,
                hours: 0.0,
                minutes: 0.0,
                seconds: 0.0,
                ms: 0.0,
            });
        self.0 = time_clip(make_date(
            make_day(y, f.month, f.date),
            make_time(f.hours, f.minutes, f.seconds, f.ms),
        ));
    }

    /// `setHours(h, m, s, ms)`.
    pub(crate) fn set_hours(&mut self, h: f64, m: f64, s: f64, ms: f64) {
        let Some(f) = self.fields() else { return };
        self.0 = time_clip(make_date(
            make_day(f.year, f.month, f.date),
            make_time(h, m, s, ms),
        ));
    }
}

#[allow(dead_code)]
pub(crate) fn is_valid(d: JsDate) -> bool {
    d.valid()
}

/// `String(n)` of a whole number.
fn int_str(v: f64) -> String {
    crate::v13::core::svg::escape::js_number(v)
}

fn pad(value: f64, length: usize) -> String {
    let s = int_str(value);
    let n = s.encode_utf16().count();
    if n >= length {
        s
    } else {
        "0".repeat(length - n) + &s
    }
}

fn ordinal(n: f64) -> String {
    let s = ["th", "st", "nd", "rd"];
    let v = n % 100.0;
    let a = (v - 20.0) % 10.0;
    let pick = |x: f64| -> Option<&str> {
        if (0.0..4.0).contains(&x) && x.fract() == 0.0 {
            Some(s[x as usize])
        } else {
            None
        }
    };
    let suffix = pick(a).or_else(|| pick(v)).unwrap_or("th");
    format!("{}{}", int_str(n), suffix)
}

/// `isoWeekday`.
pub(crate) fn iso_weekday(d: JsDate) -> f64 {
    let w = d.day();
    if w == 0.0 || w.is_nan() {
        7.0
    } else {
        w
    }
}

/// `addDays`.
pub(crate) fn add_days(d: JsDate, days: f64) -> JsDate {
    let mut next = d;
    next.set_date(next.date() + days);
    next
}

fn days_in_month(d: JsDate) -> f64 {
    let mut last = JsDate::local(d.full_year(), d.month() + 1.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    last.set_hours(23.0, 59.0, 59.0, 999.0);
    last.date()
}

fn set_calendar(d: JsDate, apply: impl FnOnce(&mut JsDate)) -> JsDate {
    let mut next = d;
    next.set_date(1.0);
    apply(&mut next);
    let dim = days_in_month(next);
    next.set_date(js_min(d.date(), dim));
    next
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Unit` of a duration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Unit {
    Ms,
    S,
    M,
    H,
    D,
    W,
    Mo,
    Y,
}

/// `Math.round`.
pub(crate) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// `add`.
pub(crate) fn add(d: JsDate, amount: f64, unit: Unit) -> JsDate {
    match unit {
        Unit::Mo => {
            let m = d.month();
            set_calendar(d, |x| x.set_month(m + amount, None))
        }
        Unit::Y => {
            let y = d.full_year();
            set_calendar(d, |x| x.set_full_year(y + amount))
        }
        Unit::D => add_days(d, js_round(amount)),
        Unit::W => add_days(d, js_round(7.0 * amount)),
        Unit::H => JsDate::new(d.0 + amount * 3_600_000.0),
        Unit::M => JsDate::new(d.0 + amount * 60_000.0),
        Unit::S => JsDate::new(d.0 + amount * 1000.0),
        Unit::Ms => JsDate::new(d.0 + amount),
    }
}

fn week_thursday(d: JsDate) -> JsDate {
    add_days(d, 4.0 - iso_weekday(d))
}

fn iso_week(d: JsDate) -> f64 {
    let thursday = week_thursday(d);
    let jan1 = JsDate::local(thursday.full_year(), 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    let weekday = iso_weekday(jan1);
    let first = add_days(jan1, 4.0 - weekday + if weekday > 4.0 { 7.0 } else { 0.0 });
    let weeks = (thursday.0 - first.0) / WEEK;
    let w = if weeks < 0.0 {
        let c = weeks.ceil();
        if c == 0.0 || c.is_nan() {
            0.0
        } else {
            c
        }
    } else {
        weeks.floor()
    };
    w + 1.0
}

const DEFAULT_FORMAT: &str = "YYYY-MM-DDTHH:mm:ssZ";

/// One piece of a format: its text and whether it is a `[literal]`.
fn format_parts(template: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut open = template.find('[');
    while let Some(o) = open {
        let Some(c) = template[o + 1..].find(']').map(|c| c + o + 1) else {
            break;
        };
        if c > o + 1 {
            if start < o {
                out.push((&template[start..o], false));
            }
            out.push((&template[o..=c], true));
            start = c + 1;
        }
        open = template[c + 1..].find('[').map(|x| x + c + 1);
    }
    if start < template.len() {
        out.push((&template[start..], false));
    }
    out
}

/// `RE_ADVANCED` at `s`: the token's length.
fn advanced_at(s: &str) -> Option<usize> {
    const ALTS: [&str; 13] = [
        "Q", "wo", "ww", "w", "WW", "W", "zzz", "z", "gggg", "GGGG", "Do", "X", "x",
    ];
    for a in ALTS {
        if s.starts_with(a) {
            return Some(a.len());
        }
    }
    if s.starts_with("kk") {
        return Some(2);
    }
    if s.starts_with('k') || s.starts_with('S') {
        return Some(1);
    }
    None
}

/// `RE_FORMAT` at `s`: the token's length.
fn basic_at(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let run = |c: u8, max: usize| b.iter().take(max).take_while(|&&x| x == c).count();
    if s.starts_with("YYYY") {
        return Some(4);
    }
    if s.starts_with("YY") {
        return Some(2);
    }
    for (c, max) in [(b'M', 4), (b'D', 2), (b'd', 4), (b'H', 2), (b'h', 2)] {
        let n = run(c, max);
        if n > 0 {
            return Some(n);
        }
    }
    if s.starts_with('a') || s.starts_with('A') {
        return Some(1);
    }
    for (c, max) in [(b'm', 2), (b's', 2), (b'Z', 2)] {
        let n = run(c, max);
        if n > 0 {
            return Some(n);
        }
    }
    if s.starts_with("SSS") {
        return Some(3);
    }
    None
}

/// `text.replace(re, f)` with a token scanner.
fn replace_tokens(
    text: &str,
    at: impl Fn(&str) -> Option<usize>,
    mut f: impl FnMut(&str) -> String,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = at(&text[i..]) {
            out.push_str(&f(&text[i..i + n]));
            i += n;
        } else {
            let c = text[i..].chars().next().unwrap_or(' ');
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

fn tokens_in(text: &str, at: impl Fn(&str) -> Option<usize>) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = at(&text[i..]) {
            out.push(&text[i..i + n]);
            i += n;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

fn advanced(token: &str, d: JsDate) -> Option<String> {
    Some(match token {
        "Q" => int_str(((d.month() + 1.0) / 3.0).ceil()),
        "Do" => format!("[{}]", ordinal(d.date())),
        "GGGG" => int_str(week_thursday(d).full_year()),
        "W" => int_str(iso_week(d)),
        "WW" => pad(iso_week(d), 2),
        "k" => int_str(if d.hours() == 0.0 { 24.0 } else { d.hours() }),
        "kk" => pad(if d.hours() == 0.0 { 24.0 } else { d.hours() }, 2),
        "X" => int_str((d.0 / 1000.0).floor()),
        "x" => int_str(d.0),
        _ => return None,
    })
}

fn hours12(d: JsDate) -> f64 {
    let h = d.hours() % 12.0;
    if h == 0.0 {
        12.0
    } else {
        h
    }
}

fn basic(token: &str, d: JsDate) -> Option<String> {
    let s = |v: &str| v.to_string();
    Some(match token {
        "YY" => {
            let y = int_str(d.full_year());
            let n = y.chars().count();
            y.chars().skip(n.saturating_sub(2)).collect()
        }
        "YYYY" => pad(d.full_year(), 4),
        "M" => int_str(d.month() + 1.0),
        "MM" => pad(d.month() + 1.0, 2),
        "MMM" => s(&MONTHS[d.month() as usize][..3]),
        "MMMM" => s(MONTHS[d.month() as usize]),
        "D" => int_str(d.date()),
        "DD" => pad(d.date(), 2),
        "d" => int_str(d.day()),
        "dd" => s(&WEEKDAYS[d.day() as usize][..2]),
        "ddd" => s(&WEEKDAYS[d.day() as usize][..3]),
        "dddd" => s(WEEKDAYS[d.day() as usize]),
        "H" => int_str(d.hours()),
        "HH" => pad(d.hours(), 2),
        "h" => int_str(hours12(d)),
        "hh" => pad(hours12(d), 2),
        "a" => s(if d.hours() < 12.0 { "am" } else { "pm" }),
        "A" => s(if d.hours() < 12.0 { "AM" } else { "PM" }),
        "m" => int_str(d.minutes()),
        "mm" => pad(d.minutes(), 2),
        "s" => int_str(d.seconds()),
        "ss" => pad(d.seconds(), 2),
        "SSS" => pad(d.milliseconds(), 3),
        "Z" => s("+00:00"),
        "ZZ" => s("+0000"),
        _ => return None,
    })
}

/// `format`: `None` for the tokens dayjs fails on.
pub(crate) fn format(d: JsDate, template: &str) -> Option<String> {
    if !d.valid() {
        return Some("Invalid Date".into());
    }
    let s = if template.is_empty() {
        DEFAULT_FORMAT
    } else {
        template
    };
    if s == "YYYY-MM-DD" {
        return Some(iso_date(d));
    }
    let mut adv = String::new();
    for (text, literal) in format_parts(s) {
        if literal {
            adv.push_str(text);
            continue;
        }
        if tokens_in(text, advanced_at)
            .iter()
            .any(|t| matches!(*t, "gggg" | "wo" | "w" | "ww" | "z" | "zzz"))
        {
            return None;
        }
        adv.push_str(&replace_tokens(text, advanced_at, |t| {
            advanced(t, d).unwrap_or_else(|| t.to_string())
        }));
    }
    let mut out = String::new();
    for (text, literal) in format_parts(&adv) {
        if literal {
            out.push_str(&text[1..text.len() - 1]);
        } else {
            out.push_str(&replace_tokens(text, basic_at, |t| {
                basic(t, d).unwrap_or_else(|| t.to_string())
            }));
        }
    }
    Some(out)
}

/// `isoDate`.
pub(crate) fn iso_date(d: JsDate) -> String {
    let year = d.full_year();
    let month = d.month() + 1.0;
    let day = d.date();
    let mut out = if (1000.0..=9999.0).contains(&year) {
        int_str(year)
    } else {
        pad(year, 4)
    };
    out.push_str(if month < 10.0 { "-0" } else { "-" });
    out.push_str(&int_str(month));
    out.push_str(if day < 10.0 { "-0" } else { "-" });
    out.push_str(&int_str(day));
    out
}

// ---- strict parsing ----------------------------------------------------------------------

#[derive(Default)]
struct ParsedFields {
    year: Option<f64>,
    month: Option<f64>,
    day: Option<f64>,
    day_given: bool,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: Option<f64>,
    milliseconds: Option<f64>,
    week: Option<f64>,
    offset: Option<f64>,
    afternoon: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Re {
    D1,
    D2,
    D3,
    D4,
    D1to2,
    Signed,
    Offset,
    Word,
}

#[derive(Clone, Copy)]
enum Read {
    Afternoon(bool),
    Quarter,
    Ms(f64),
    Seconds,
    Minutes,
    Hours,
    Day,
    Do,
    Week,
    Month,
    MonthName(bool),
    Year,
    Year2,
    Offset,
}

enum Step {
    Lit(String),
    Reader(Re, Read),
}

fn reader(token: &str) -> Option<(Re, Read)> {
    Some(match token {
        "A" => (Re::Word, Read::Afternoon(true)),
        "a" => (Re::Word, Read::Afternoon(false)),
        "Q" => (Re::D1, Read::Quarter),
        "S" => (Re::D1, Read::Ms(100.0)),
        "SS" => (Re::D2, Read::Ms(10.0)),
        "SSS" => (Re::D3, Read::Ms(1.0)),
        "s" | "ss" => (Re::D1to2, Read::Seconds),
        "m" | "mm" => (Re::D1to2, Read::Minutes),
        "H" | "h" | "HH" | "hh" => (Re::D1to2, Read::Hours),
        "D" => (Re::D1to2, Read::Day),
        "DD" => (Re::D2, Read::Day),
        "Do" => (Re::Word, Read::Do),
        "w" => (Re::D1to2, Read::Week),
        "ww" => (Re::D2, Read::Week),
        "M" => (Re::D1to2, Read::Month),
        "MM" => (Re::D2, Read::Month),
        "MMM" => (Re::Word, Read::MonthName(true)),
        "MMMM" => (Re::Word, Read::MonthName(false)),
        "Y" => (Re::Signed, Read::Year),
        "YY" => (Re::D2, Read::Year2),
        "YYYY" => (Re::D4, Read::Year),
        "Z" | "ZZ" => (Re::Offset, Read::Offset),
        _ => return None,
    })
}

/// JavaScript `\s`.
fn is_js_space(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

/// `RE_TOKENS` at `s`: the token's length (in bytes).
fn token_at(s: &str) -> Option<usize> {
    if let Some(rest) = s.strip_prefix('[') {
        // `\[[^[]*\]`: the first `]` with no `[` before it.
        for (i, c) in rest.char_indices() {
            if c == '[' {
                break;
            }
            if c == ']' {
                return Some(i + 2);
            }
        }
    }
    let sep = |c: char| "-_:/.,()".contains(c) || is_js_space(c);
    let mut n = 0;
    for c in s.chars() {
        if !sep(c) {
            break;
        }
        n += c.len_utf8();
    }
    if n > 0 {
        return Some(n);
    }
    let b = s.as_bytes();
    let run = |c: u8, max: usize| b.iter().take(max).take_while(|&&x| x == c).count();
    match b.first()? {
        b'A' | b'a' | b'Q' | b'z' => Some(1),
        b'Y' => Some(if s.starts_with("YYYY") {
            4
        } else {
            run(b'Y', 2)
        }),
        b'w' => Some(run(b'w', 2)),
        b'M' => Some(run(b'M', 4)),
        b'D' => Some(if s.starts_with("Do") { 2 } else { run(b'D', 2) }),
        b'h' => Some(run(b'h', 2)),
        b'H' => Some(run(b'H', 2)),
        b'm' => Some(run(b'm', 2)),
        b's' => Some(run(b's', 2)),
        b'S' => Some(run(b'S', 3)),
        b'Z' => Some(run(b'Z', 2)),
        _ => None,
    }
}

fn compile(template: &str) -> Option<Vec<Step>> {
    for (text, literal) in format_parts(template) {
        if !literal && text.contains(['L', 'l']) {
            return None;
        }
    }
    let tokens = tokens_in(template, token_at);
    if tokens.is_empty() {
        return None;
    }
    Some(
        tokens
            .into_iter()
            .map(|t| match reader(t) {
                Some((re, read)) => Step::Reader(re, read),
                None => {
                    let t = t.strip_prefix('[').unwrap_or(t);
                    let t = t.strip_suffix(']').unwrap_or(t);
                    Step::Lit(t.to_string())
                }
            })
            .collect(),
    )
}

/// The first match of `re` in `s`: `(start, end)` in chars.
fn find(re: Re, s: &[char]) -> Option<(usize, usize)> {
    let digit = |i: usize| s.get(i).is_some_and(char::is_ascii_digit);
    let n = s.len();
    for i in 0..n {
        let hit = match re {
            Re::D1 => digit(i).then_some(i + 1),
            Re::D2 => (digit(i) && digit(i + 1)).then_some(i + 2),
            Re::D3 => (digit(i) && digit(i + 1) && digit(i + 2)).then_some(i + 3),
            Re::D4 => (digit(i) && digit(i + 1) && digit(i + 2) && digit(i + 3)).then_some(i + 4),
            Re::D1to2 => digit(i).then(|| if digit(i + 1) { i + 2 } else { i + 1 }),
            Re::Signed => {
                let j = if matches!(s[i], '+' | '-') { i + 1 } else { i };
                let mut k = j;
                while digit(k) {
                    k += 1;
                }
                (k > j).then_some(k)
            }
            Re::Offset => {
                if matches!(s[i], '+' | '-') && digit(i + 1) && digit(i + 2) {
                    let mut k = i + 3;
                    if s.get(k) == Some(&':') {
                        k += 1;
                    }
                    if digit(k) && digit(k + 1) {
                        k += 2;
                    }
                    Some(k)
                } else if s[i] == 'Z' {
                    Some(i + 1)
                } else {
                    None
                }
            }
            Re::Word => {
                let mut j = i;
                while digit(j) {
                    j += 1;
                }
                let word =
                    |c: char| !("-_:/,()".contains(c) || is_js_space(c) || c.is_ascii_digit());
                let mut k = j;
                while k < n && word(s[k]) {
                    k += 1;
                }
                (k > j).then_some(k)
            }
        };
        if let Some(e) = hit {
            return Some((i, e));
        }
    }
    None
}

/// `+input` of a run of digits (and a sign).
fn num(input: &str) -> f64 {
    input.parse::<f64>().unwrap_or(f64::NAN)
}

fn read(f: &mut ParsedFields, read: Read, input: &str) -> bool {
    match read {
        Read::Afternoon(upper) => {
            f.afternoon = Some(input == if upper { "PM" } else { "pm" });
        }
        Read::Quarter => f.month = Some((num(input) - 1.0) * 3.0 + 1.0),
        Read::Ms(k) => f.milliseconds = Some(num(input) * k),
        Read::Seconds => f.seconds = Some(num(input)),
        Read::Minutes => f.minutes = Some(num(input)),
        Read::Hours => f.hours = Some(num(input)),
        Read::Day => f.day = Some(num(input)),
        Read::Week => f.week = Some(num(input)),
        Read::Month => f.month = Some(num(input)),
        Read::Year => f.year = Some(num(input.strip_prefix('+').unwrap_or(input))),
        Read::Year2 => {
            let v = num(input);
            f.year = Some(v + if v > 68.0 { 1900.0 } else { 2000.0 });
        }
        Read::Do => {
            let digits: String = input
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            if digits.is_empty() {
                return false;
            }
            f.day = Some(num(&digits));
            f.day_given = true;
            for i in 1..=31 {
                if ordinal(f64::from(i)) == input {
                    f.day = Some(f64::from(i));
                }
            }
        }
        Read::MonthName(short) => {
            let index = MONTHS
                .iter()
                .position(|m| if short { &m[..3] == input } else { *m == input });
            let Some(i) = index else { return false };
            let index = i as f64 + 1.0;
            f.month = Some(if index % 12.0 == 0.0 {
                index
            } else {
                index % 12.0
            });
        }
        Read::Offset => {
            if input == "Z" {
                f.offset = Some(0.0);
                return true;
            }
            // `([+-]|\d\d)` matches.
            let cs: Vec<char> = input.chars().collect();
            let mut parts: Vec<String> = Vec::new();
            let mut i = 0;
            while i < cs.len() {
                if matches!(cs[i], '+' | '-') {
                    parts.push(cs[i].to_string());
                    i += 1;
                } else if cs[i].is_ascii_digit() && cs.get(i + 1).is_some_and(char::is_ascii_digit)
                {
                    parts.push(cs[i..i + 2].iter().collect());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let p1 = parts.get(1).map_or(f64::NAN, |s| num(s));
            let p2 = parts.get(2).map_or(0.0, |s| num(s));
            let p2 = if p2.is_nan() || p2 == 0.0 { 0.0 } else { p2 };
            let minutes = p1 * 60.0 + p2;
            f.offset = Some(if minutes == 0.0 {
                0.0
            } else if parts.first().map(String::as_str) == Some("+") {
                -minutes
            } else {
                minutes
            });
        }
    }
    true
}

fn truthy(v: Option<f64>) -> bool {
    v.is_some_and(|x| x != 0.0 && !x.is_nan())
}

fn resolve(mut f: ParsedFields, now: JsDate) -> Option<JsDate> {
    if let (Some(pm), Some(h)) = (f.afternoon, f.hours) {
        if pm {
            if h < 12.0 {
                f.hours = Some(h + 12.0);
            }
        } else if h == 12.0 {
            f.hours = Some(0.0);
        }
    }
    let mut day = 1.0;
    if f.day_given || truthy(f.day) {
        day = f.day.unwrap_or(f64::NAN);
    } else if !truthy(f.year) && !truthy(f.month) {
        day = now.date();
    }
    let year = if truthy(f.year) {
        f.year.unwrap_or(0.0)
    } else {
        now.full_year()
    };
    let mut month = 0.0;
    if !(truthy(f.year) && !truthy(f.month)) {
        month = match f.month {
            Some(m) if m > 0.0 => m - 1.0,
            _ => now.month(),
        };
    }
    let hours = f.hours.unwrap_or(0.0);
    let minutes = f.minutes.unwrap_or(0.0);
    let seconds = f.seconds.unwrap_or(0.0);
    let ms = f.milliseconds.unwrap_or(0.0);
    if let Some(off) = f.offset {
        return Some(JsDate::new(JsDate::utc(
            year,
            month,
            day,
            hours,
            minutes,
            seconds,
            ms + off * 60_000.0,
        )));
    }
    if truthy(f.week) {
        return None;
    }
    Some(JsDate::local(year, month, day, hours, minutes, seconds, ms))
}

/// `Number(input)`.
pub(crate) fn js_to_number(input: &str) -> f64 {
    let t = crate::v13::core::svg::style::js_trim(input);
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.to_ascii_lowercase();
    for (p, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(d) = lower.strip_prefix(p) {
            if d.is_empty() || !d.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return d.chars().fold(0.0, |acc, c| {
                acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body == "Infinity" {
        return if t.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let ok = !body.is_empty()
        && body
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))
        && !body.starts_with(['e', 'E'])
        && body != ".";
    if !ok {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

fn loose(input: &str, template: &str, now: JsDate) -> Option<JsDate> {
    if template == "x" || template == "X" {
        let k = if template == "X" { 1000.0 } else { 1.0 };
        return Some(JsDate::new(k * js_to_number(input)));
    }
    let steps = compile(template)?;
    let mut f = ParsedFields::default();
    let mut rest: Vec<char> = input.chars().collect();
    let mut start = 0usize;
    for step in steps {
        match step {
            Step::Lit(s) => start += s.encode_utf16().count(),
            Step::Reader(re, rd) => {
                let from = start.min(rest.len());
                let (a, b) = find(re, &rest[from..])?;
                let m: String = rest[from + a..from + b].iter().collect();
                if !read(&mut f, rd, &m) {
                    return None;
                }
                // `rest.replace(match, '')`: the first occurrence anywhere.
                let needle: Vec<char> = m.chars().collect();
                if let Some(p) = rest
                    .windows(needle.len().max(1))
                    .position(|w| w == needle.as_slice())
                {
                    if !needle.is_empty() {
                        rest.drain(p..p + needle.len());
                    }
                }
            }
        }
    }
    resolve(f, now)
}

/// `parseStrict`.
pub(crate) fn parse_strict(input: &str, template: &str, now: JsDate) -> Option<JsDate> {
    let date = loose(input, template, now)?;
    (date.valid() && format(date, template).as_deref() == Some(input)).then_some(date)
}

/// `parseDuration`: `None` for `[NaN, 'ms']`.
pub(crate) fn parse_duration(s: &str) -> Option<(f64, Unit)> {
    let t = crate::v13::core::svg::style::js_trim(s);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let mut i = digits;
    if t.as_bytes().get(i) == Some(&b'.') {
        let frac = t[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
        if frac == 0 {
            return None;
        }
        i += 1 + frac;
    }
    let unit = match &t[i..] {
        "ms" => Unit::Ms,
        "M" => Unit::Mo,
        "d" => Unit::D,
        "h" => Unit::H,
        "m" => Unit::M,
        "s" => Unit::S,
        "w" => Unit::W,
        "y" => Unit::Y,
        _ => return None,
    };
    Some((t[..i].parse().ok()?, unit))
}

/// `readStartDate`.
pub(crate) fn read_start_date(input: &str, template: &str, now: JsDate) -> Option<JsDate> {
    let s = crate::v13::core::svg::style::js_trim(input);
    let fmt = crate::v13::core::svg::style::js_trim(template);
    if (fmt == "x" || fmt == "X") && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        return Some(JsDate::new(js_to_number(s)));
    }
    if let Some(d) = parse_strict(s, fmt, now) {
        return Some(d);
    }
    let fallback = JsDate(date_parse(s));
    let year = fallback.full_year();
    (fallback.valid() && (-10000.0..=10000.0).contains(&year)).then_some(fallback)
}

/// `readEndDate`.
pub(crate) fn read_end_date(input: &str, template: &str, now: JsDate) -> Option<JsDate> {
    parse_strict(
        crate::v13::core::svg::style::js_trim(input),
        crate::v13::core::svg::style::js_trim(template),
        now,
    )
}

// ---- `new Date(string)` ------------------------------------------------------------------

/// `Date.parse(s)` as V8 reads it, in UTC: the ISO format, then the common legacy forms
/// (`2019-9-1`, `2019/09/01`, `9/1/2019`, `Sep 1 2019`, each with an optional `HH:mm[:ss]`).
/// Anything else is NaN.
pub(crate) fn date_parse(s: &str) -> f64 {
    iso_parse(s).unwrap_or_else(|| legacy_parse(s).unwrap_or(f64::NAN))
}

fn digits_at(b: &[u8], i: usize, n: usize) -> Option<f64> {
    let part = b.get(i..i + n)?;
    part.iter().all(u8::is_ascii_digit).then(|| {
        part.iter()
            .fold(0.0, |a, &d| a * 10.0 + f64::from(d - b'0'))
    })
}

/// The ES date time string format.
fn iso_parse(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i;
    let year = match b.first()? {
        b'+' | b'-' => {
            let y = digits_at(b, 1, 6)?;
            if b[0] == b'-' && y == 0.0 {
                return None;
            }
            i = 7;
            if b[0] == b'-' {
                -y
            } else {
                y
            }
        }
        _ => {
            i = 4;
            digits_at(b, 0, 4)?
        }
    };
    let (mut month, mut day) = (1.0, 1.0);
    if b.get(i) == Some(&b'-') {
        month = digits_at(b, i + 1, 2)?;
        i += 3;
        if b.get(i) == Some(&b'-') {
            day = digits_at(b, i + 1, 2)?;
            i += 3;
        }
    }
    let (mut h, mut mi, mut sec, mut ms) = (0.0, 0.0, 0.0, 0.0);
    let mut date_only = true;
    if matches!(b.get(i), Some(b'T' | b't')) {
        date_only = false;
        h = digits_at(b, i + 1, 2)?;
        if b.get(i + 3) != Some(&b':') {
            return None;
        }
        mi = digits_at(b, i + 4, 2)?;
        i += 6;
        if b.get(i) == Some(&b':') {
            sec = digits_at(b, i + 1, 2)?;
            i += 3;
            if b.get(i) == Some(&b'.') {
                let n = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
                if n == 0 {
                    return None;
                }
                let frac = &s[i + 1..i + 1 + n.min(3)];
                ms = frac.parse::<f64>().ok()? * 10f64.powi(3 - frac.len() as i32);
                i += 1 + n;
            }
        }
    }
    let mut offset = 0.0;
    if i < b.len() {
        if date_only {
            return None;
        }
        match b[i] {
            b'Z' | b'z' if i + 1 == b.len() => {}
            b'+' | b'-' => {
                let oh = digits_at(b, i + 1, 2)?;
                if b.get(i + 3) != Some(&b':') {
                    return None;
                }
                let om = digits_at(b, i + 4, 2)?;
                if i + 6 != b.len() || oh > 23.0 || om > 59.0 {
                    return None;
                }
                let v = oh * 60.0 + om;
                offset = if b[i] == b'+' { -v } else { v };
            }
            _ => return None,
        }
    }
    let days_in = |y: f64, m: f64| -> f64 {
        let d = JsDate::new(JsDate::utc(y, m, 0.0, 0.0, 0.0, 0.0, 0.0));
        d.date()
    };
    if !(1.0..=12.0).contains(&month)
        || day < 1.0
        || day > days_in(year, month)
        || h > 24.0
        || mi > 59.0
        || sec > 59.0
        || (h == 24.0 && (mi > 0.0 || sec > 0.0 || ms > 0.0))
    {
        return None;
    }
    let day_num = make_day(year, month - 1.0, day);
    let t = make_date(day_num, make_time(h, mi, sec, ms)) + offset * 60_000.0;
    let t = time_clip(t);
    (!t.is_nan()).then_some(t)
}

/// V8's legacy fallback for numeric dates (UTC as local time): one to three numbers split by
/// `-`, `/` or blanks, year first when the first is 0, over 31 or three digits long (else
/// month, day, year; 2001 and the 1st fill in), two-digit years in 1950-2049, then an
/// optional `HH:mm[:ss]`. Anything else is NaN.
fn legacy_parse(s: &str) -> Option<f64> {
    let mut nums: Vec<(f64, usize)> = Vec::new();
    let mut time: Option<(f64, f64, f64)> = None;
    for word in s
        .split(|c: char| c.is_ascii_whitespace())
        .filter(|w| !w.is_empty())
    {
        if word.contains(':') {
            if time.is_some() {
                return None;
            }
            let v: Option<Vec<f64>> = word
                .split(':')
                .map(|p| {
                    (!p.is_empty() && p.len() <= 2 && p.bytes().all(|c| c.is_ascii_digit()))
                        .then(|| p.parse::<f64>().ok())
                        .flatten()
                })
                .collect();
            let v = v?;
            if !(2..=3).contains(&v.len()) || v[0] > 24.0 || v[1] > 59.0 {
                return None;
            }
            let sec = v.get(2).copied().unwrap_or(0.0);
            if sec > 59.0 {
                return None;
            }
            time = Some((v[0], v[1], sec));
            continue;
        }
        for p in word.split(['-', '/']) {
            if p.is_empty() || p.len() > 6 || !p.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            nums.push((p.parse::<f64>().ok()?, p.len()));
        }
    }
    if nums.is_empty() || nums.len() > 3 {
        return None;
    }
    let (first, first_len) = nums[0];
    let year_first = first == 0.0 || first > 31.0 || first_len >= 3;
    let get = |i: usize| nums.get(i).copied();
    let ((y, y_len), m, d) = if year_first {
        (
            nums[0],
            get(1).map_or(1.0, |v| v.0),
            get(2).map_or(1.0, |v| v.0),
        )
    } else {
        (
            get(2).unwrap_or((2001.0, 4)),
            first,
            get(1).map_or(1.0, |v| v.0),
        )
    };
    let y = if y_len <= 2 {
        if y < 50.0 {
            y + 2000.0
        } else {
            y + 1900.0
        }
    } else {
        y
    };
    if !(1.0..=12.0).contains(&m) || !(1.0..=31.0).contains(&d) {
        return None;
    }
    let (h, mi, sec) = time.unwrap_or((0.0, 0.0, 0.0));
    let t = JsDate::utc(y, m - 1.0, d, h, mi, sec, 0.0);
    (!t.is_nan()).then_some(t)
}

/// `Date.prototype.toString`-free debugging aid: the ISO text of a time value.
#[allow(dead_code)]
pub(crate) fn iso_string(t: f64) -> String {
    let d = JsDate(t);
    let mut s = iso_date(d);
    let _ = write!(
        s,
        "T{}:{}:{}.{}Z",
        pad(d.hours(), 2),
        pad(d.minutes(), 2),
        pad(d.seconds(), 2),
        pad(d.milliseconds(), 3)
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_parsing_round_trips() {
        let now = JsDate::new(1_767_225_600_000.0);
        let d = parse_strict("2014-01-06", "YYYY-MM-DD", now).unwrap();
        assert_eq!(iso_string(d.0), "2014-01-06T00:00:00.000Z");
        assert!(parse_strict("2014-1-6", "YYYY-MM-DD", now).is_none());
        let d = parse_strict("2014-01-06 10:30:00", "YYYY-MM-DD HH:mm:ss", now).unwrap();
        assert_eq!(iso_string(d.0), "2014-01-06T10:30:00.000Z");
        let d = parse_strict("15", "ss", now).unwrap();
        assert_eq!(iso_string(d.0), "2026-01-01T00:00:15.000Z");
        assert_eq!(
            date_parse("2019-09-1"),
            JsDate::utc(2019.0, 8.0, 1.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(format(d, "YYYY [Q]Q Do").unwrap(), "2026 Q1 1st");
        let utc = |y, m, d| JsDate::utc(y, m, d, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(date_parse("0"), utc(2000.0, 0.0, 1.0));
        assert_eq!(date_parse("12"), utc(2001.0, 11.0, 1.0));
        assert!(date_parse("13").is_nan());
        assert_eq!(date_parse("50-3"), utc(1950.0, 2.0, 1.0));
        assert_eq!(date_parse("1-2-3"), utc(2003.0, 0.0, 2.0));
        assert_eq!(date_parse("2019-02-30"), utc(2019.0, 2.0, 2.0));
        assert!(date_parse("1-2019").is_nan());
    }

    #[test]
    fn calendar_arithmetic() {
        let d = JsDate::new(JsDate::utc(2024.0, 0.0, 31.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(
            iso_string(add(d, 1.0, Unit::Mo).0),
            "2024-02-29T00:00:00.000Z"
        );
        assert_eq!(
            iso_string(add(d, 1.5, Unit::D).0),
            "2024-02-02T00:00:00.000Z"
        );
    }
}
