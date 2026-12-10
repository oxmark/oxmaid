use std::fmt::{self, Display, Write};

pub(super) const DAY: i64 = 86_400_000;
pub(super) const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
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
const TOKENS: [&str; 30] = [
    "YYYY", "MMMM", "DDDD", "MMM", "DDD", "SSS", "YY", "MM", "DD", "Do", "HH", "hh", "mm", "ss",
    "SS", "ZZ", "Q", "M", "D", "H", "h", "m", "s", "S", "A", "a", "Z", "X", "x", "Y",
];

/// A date and time measured in milliseconds from the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime(i64);

impl DateTime {
    pub const fn unix_millis(self) -> i64 {
        self.0
    }

    pub(super) fn from_millis(millis: i64) -> Option<Self> {
        (days(-10_000, 1, 1) * DAY..days(10_001, 1, 1) * DAY)
            .contains(&millis)
            .then_some(Self(millis))
    }

    pub(super) fn now() -> Self {
        Self(now_millis())
    }

    pub(super) fn midnight(self) -> Self {
        Self(self.0.div_euclid(DAY) * DAY)
    }
    pub(super) fn weekday(self) -> u8 {
        (self.0.div_euclid(DAY) + 4).rem_euclid(7) as u8
    }
    pub(super) fn shift(self, millis: i64) -> Option<Self> {
        Self::from_millis(self.0.checked_add(millis)?)
    }

    pub(super) fn parts(self) -> Parts {
        let z = self.0.div_euclid(DAY) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = mp + if mp < 10 { 3 } else { -9 };
        let time = self.0.rem_euclid(DAY);
        Parts {
            year: y + i64::from(month <= 2),
            month,
            day,
            hour: time / 3_600_000,
            minute: time / 60_000 % 60,
            second: time / 1000 % 60,
            millis: time % 1000,
        }
    }

    pub(super) fn shift_months(self, months: i64) -> Option<Self> {
        let mut p = self.parts();
        let index = (p.year * 12 + p.month - 1).checked_add(months)?;
        p.year = index.div_euclid(12);
        p.month = index.rem_euclid(12) + 1;
        p.day = p.day.min(month_len(p.year, p.month));
        p.to_date()
    }

    pub(super) fn parse(input: &str, format: &str, today: Self, start: bool) -> Option<Self> {
        if format == "x" || format == "X" {
            let value: f64 = input.parse().ok()?;
            let scale = if format == "X" && !(start && input.bytes().all(|b| b.is_ascii_digit())) {
                1000.0
            } else {
                1.0
            };
            return Self::from_millis((value.is_finite()).then_some((value * scale) as i64)?);
        }
        let mut rest = input;
        let current = today.parts();
        let mut p = Parts {
            year: current.year,
            month: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        };
        let mut year = false;
        let mut ordinal = 0;
        let mut am_pm = None;
        let mut offset = 0;
        let mut ok = true;
        for_format(format, |piece, token| {
            if !ok {
                return;
            }
            let parsed = (|| -> Option<()> {
                if !token {
                    rest = rest.strip_prefix(piece)?;
                    return Some(());
                }
                match piece {
                    "YYYY" => {
                        p.year = digits(&mut rest, 4, 4)?;
                        year = true;
                    }
                    "YY" => {
                        let y = digits(&mut rest, 2, 2)?;
                        p.year = if y <= 68 { 2000 + y } else { 1900 + y };
                        year = true;
                    }
                    "Y" => {
                        p.year = digits(&mut rest, 1, 6)?;
                        year = true;
                    }
                    "Q" => {
                        let q = digits(&mut rest, 1, 1)?;
                        if !(1..=4).contains(&q) {
                            return None;
                        }
                        p.month = (q - 1) * 3 + 1;
                    }
                    "M" | "MM" => {
                        p.month = digits(&mut rest, piece.len(), 2)?;
                        if p.month == 0 {
                            return None;
                        }
                    }
                    "MMM" | "MMMM" => {
                        let (i, name) = MONTHS
                            .iter()
                            .enumerate()
                            .map(|(i, name)| (i, if piece == "MMM" { &name[..3] } else { *name }))
                            .find(|(_, name)| {
                                rest.get(..name.len())
                                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
                            })?;
                        rest = &rest[name.len()..];
                        p.month = i as i64 + 1;
                    }
                    "D" | "DD" | "Do" => {
                        p.day = digits(&mut rest, if piece == "DD" { 2 } else { 1 }, 2)?;
                        if p.day == 0 {
                            return None;
                        }
                        if piece == "Do" {
                            rest = rest.strip_prefix(ordinal_suffix(p.day))?;
                        }
                    }
                    "DDD" | "DDDD" => {
                        ordinal = digits(&mut rest, if piece == "DDDD" { 3 } else { 1 }, 3)?;
                        if ordinal == 0 || ordinal > 366 {
                            return None;
                        }
                    }
                    "H" | "HH" | "h" | "hh" => {
                        p.hour = digits(&mut rest, piece.len(), 2)?;
                        if piece.starts_with('h') && !(1..=12).contains(&p.hour) {
                            return None;
                        }
                    }
                    "m" | "mm" => p.minute = digits(&mut rest, piece.len(), 2)?,
                    "s" | "ss" => p.second = digits(&mut rest, piece.len(), 2)?,
                    "S" | "SS" | "SSS" => {
                        p.millis = digits(&mut rest, piece.len(), piece.len())?
                            * 10i64.pow(3 - piece.len() as u32)
                    }
                    "a" | "A" => {
                        let suffix = rest.get(..2)?;
                        am_pm = if suffix.eq_ignore_ascii_case("am") {
                            Some(false)
                        } else if suffix.eq_ignore_ascii_case("pm") {
                            Some(true)
                        } else {
                            return None;
                        };
                        rest = &rest[2..];
                    }
                    "Z" | "ZZ" => offset = parse_offset(&mut rest)?,
                    _ => return None,
                }
                Some(())
            })();
            ok = parsed.is_some();
        });
        if !ok || !rest.is_empty() {
            return None;
        }
        if let Some(pm) = am_pm {
            p.hour = p.hour % 12 + if pm { 12 } else { 0 };
        }
        if ordinal > 0 {
            if ordinal > if month_len(p.year, 2) == 29 { 366 } else { 365 } {
                return None;
            }
            p.month = 1;
            p.day = 1;
            return p.to_date()?.shift((ordinal - 1) * DAY - offset);
        }
        let month = p.month != 0;
        if p.month == 0 {
            p.month = if year { 1 } else { current.month };
        }
        if p.day == 0 {
            p.day = if year || month { 1 } else { current.day };
        }
        p.to_date()?.shift(-offset)
    }

    pub(super) fn add_duration(self, text: &str) -> Option<Self> {
        let idx = text
            .bytes()
            .position(|b| !(b.is_ascii_digit() || b == b'.'))?;
        let (amount, unit) = text.split_at(idx);
        if !amount.starts_with(|c: char| c.is_ascii_digit()) || amount.ends_with('.') {
            return None;
        }
        let value: f64 = amount.parse().ok()?;
        if !value.is_finite() {
            return None;
        }
        let amount = match unit {
            "y" => {
                let year = self.parts().year;
                let target = (year as f64 + value).trunc() as i64;
                return self.shift_months(target.checked_sub(year)?.checked_mul(12)?);
            }
            "M" => return Self::shift_months(self, value as i64),
            "w" => (value * 7.0).round() * DAY as f64,
            "d" => value.round() * DAY as f64,
            "h" => value * 3_600_000.0,
            "m" => value * 60_000.0,
            "s" => value * 1000.0,
            "ms" => value,
            _ => return None,
        };
        self.shift(amount as i64)
    }

    pub(super) fn input_label(self, format: &str) -> String {
        let p = self.parts();
        let mut out = String::new();
        for_format(format, |piece, token| {
            if !token {
                out.push_str(piece);
                return;
            }
            match piece {
                "YYYY" => {
                    let _ = write!(out, "{:04}", p.year);
                }
                "YY" => {
                    let _ = write!(out, "{:02}", p.year.rem_euclid(100));
                }
                "Y" => {
                    let _ = write!(out, "{}", p.year);
                }
                "Q" => {
                    let _ = write!(out, "{}", (p.month - 1) / 3 + 1);
                }
                "M" | "MM" => {
                    let _ = write!(out, "{:0width$}", p.month, width = piece.len());
                }
                "MMM" => out.push_str(&MONTHS[p.month as usize - 1][..3]),
                "MMMM" => out.push_str(MONTHS[p.month as usize - 1]),
                "D" | "DD" => {
                    let _ = write!(out, "{:0width$}", p.day, width = piece.len());
                }
                "Do" => {
                    let _ = write!(out, "{}{}", p.day, ordinal_suffix(p.day));
                }
                "DDD" | "DDDD" => {
                    let _ = write!(
                        out,
                        "{:0width$}",
                        p.ordinal(),
                        width = if piece == "DDDD" { 3 } else { 1 }
                    );
                }
                "H" | "HH" => {
                    let _ = write!(out, "{:0width$}", p.hour, width = piece.len());
                }
                "h" | "hh" => {
                    let _ = write!(out, "{:0width$}", p.hour12(), width = piece.len());
                }
                "m" | "mm" => {
                    let _ = write!(out, "{:0width$}", p.minute, width = piece.len());
                }
                "s" | "ss" => {
                    let _ = write!(out, "{:0width$}", p.second, width = piece.len());
                }
                "S" | "SS" | "SSS" => {
                    let _ = write!(
                        out,
                        "{:0width$}",
                        p.millis / 10i64.pow(3 - piece.len() as u32),
                        width = piece.len()
                    );
                }
                "a" => out.push_str(if p.hour >= 12 { "pm" } else { "am" }),
                "A" => out.push_str(if p.hour >= 12 { "PM" } else { "AM" }),
                "Z" => out.push_str("+00:00"),
                "ZZ" => out.push_str("+0000"),
                "X" => {
                    let _ = write!(out, "{}", self.0.div_euclid(1000));
                }
                "x" => {
                    let _ = write!(out, "{}", self.0);
                }
                _ => out.push_str(piece),
            }
        });
        out
    }

    pub(super) fn axis_label(self, pattern: &str) -> String {
        let p = self.parts();
        let mut out = String::new();
        let mut chars = pattern.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            let Some(c) = chars.next() else {
                break;
            };
            let (code, padding) = match c {
                '-' => (chars.next().unwrap_or('-'), Some((0, ' '))),
                '_' => (chars.next().unwrap_or('_'), Some((usize::MAX, ' '))),
                '0' => (chars.next().unwrap_or('0'), Some((usize::MAX, '0'))),
                _ => (c, None),
            };
            let weekday = WEEKDAYS[self.weekday() as usize];
            let month = MONTHS[p.month as usize - 1];
            let digit = |out: &mut String, value: i64, width: usize, fill: char| {
                let (pad, fill) = padding.unwrap_or((usize::MAX, fill));
                let width = width.min(pad);
                if fill == '0' {
                    let _ = write!(out, "{value:0width$}");
                } else {
                    let _ = write!(out, "{value:>width$}");
                }
            };
            match code {
                'a' => out.push_str(&weekday[..3]),
                'A' => out.push_str(weekday),
                'b' => out.push_str(&month[..3]),
                'B' => out.push_str(month),
                'c' => out.push_str(&self.axis_label("%-m/%-d/%Y, %-I:%M:%S %p")),
                'x' => out.push_str(&self.axis_label("%-m/%-d/%Y")),
                'X' => out.push_str(&self.axis_label("%-I:%M:%S %p")),
                'd' => digit(&mut out, p.day, 2, '0'),
                'e' => digit(&mut out, p.day, 2, ' '),
                'H' => digit(&mut out, p.hour, 2, '0'),
                'I' => digit(&mut out, p.hour12(), 2, '0'),
                'j' => digit(&mut out, p.ordinal(), 3, '0'),
                'm' => digit(&mut out, p.month, 2, '0'),
                'M' => digit(&mut out, p.minute, 2, '0'),
                'L' => digit(&mut out, p.millis, 3, '0'),
                'p' => out.push_str(if p.hour >= 12 { "PM" } else { "AM" }),
                'q' => digit(&mut out, (p.month - 1) / 3 + 1, 1, '0'),
                'S' => digit(&mut out, p.second, 2, '0'),
                'w' => digit(&mut out, i64::from(self.weekday()), 1, '0'),
                'U' | 'W' => {
                    let weekday = (i64::from(self.weekday()) + if code == 'W' { 6 } else { 0 }) % 7;
                    digit(&mut out, (p.ordinal() + 6 - weekday) / 7, 2, '0');
                }
                'y' => digit(&mut out, p.year.rem_euclid(100), 2, '0'),
                'Y' => digit(&mut out, p.year, 4, '0'),
                'Z' => out.push_str("+0000"),
                'Q' => digit(&mut out, self.0, 1, '0'),
                's' => digit(&mut out, self.0.div_euclid(1000), 1, '0'),
                '%' => out.push('%'),
                other => out.push(other),
            }
        }
        out
    }
}

impl Display for DateTime {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.input_label("YYYY-MM-DD[T]HH:mm:ss.SSS[Z]"))
    }
}

pub(super) struct Parts {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millis: i64,
}
impl Parts {
    fn ordinal(&self) -> i64 {
        days(self.year, self.month, self.day) - days(self.year, 1, 1) + 1
    }
    fn hour12(&self) -> i64 {
        (self.hour + 11) % 12 + 1
    }
    fn to_date(&self) -> Option<DateTime> {
        if !(-10_000..=10_000).contains(&self.year)
            || !(1..=12).contains(&self.month)
            || !(1..=month_len(self.year, self.month)).contains(&self.day)
            || !(0..=23).contains(&self.hour)
            || !(0..=59).contains(&self.minute)
            || !(0..=59).contains(&self.second)
        {
            return None;
        }
        DateTime::from_millis(
            days(self.year, self.month, self.day) * DAY
                + self.hour * 3_600_000
                + self.minute * 60_000
                + self.second * 1000
                + self.millis,
        )
    }
}

pub(super) fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn month_len(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 31,
    }
}

fn ordinal_suffix(day: i64) -> &'static str {
    if (11..=13).contains(&(day % 100)) {
        "th"
    } else {
        match day % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    }
}

fn for_format(mut format: &str, mut part: impl FnMut(&str, bool)) {
    while !format.is_empty() {
        if let Some((literal, rest)) = format.strip_prefix('[').and_then(|s| s.split_once(']')) {
            part(literal, false);
            format = rest;
        } else if let Some(token) = TOKENS.iter().find(|&&token| format.starts_with(token)) {
            part(token, true);
            format = &format[token.len()..];
        } else {
            let len = format.chars().next().map_or(0, char::len_utf8);
            part(&format[..len], false);
            format = &format[len..];
        }
    }
}

fn digits(input: &mut &str, min: usize, max: usize) -> Option<i64> {
    let len = input
        .bytes()
        .take(max)
        .take_while(u8::is_ascii_digit)
        .count();
    if len < min {
        return None;
    }
    let value = input[..len].parse().ok()?;
    *input = &input[len..];
    Some(value)
}

fn parse_offset(input: &mut &str) -> Option<i64> {
    if let Some(rest) = input.strip_prefix('Z') {
        *input = rest;
        return Some(0);
    }
    let (sign, rest) = if let Some(rest) = input.strip_prefix('+') {
        (1, rest)
    } else {
        (-1, input.strip_prefix('-')?)
    };
    *input = rest;
    let hours = digits(input, 2, 2)?;
    *input = input.strip_prefix(':').unwrap_or(input);
    let minutes = digits(input, 2, 2)?;
    (hours <= 23 && minutes <= 59).then_some(sign * (hours * 60 + minutes) * 60_000)
}

/// Milliseconds since the Unix epoch. `SystemTime::now` panics on
/// wasm32-unknown-unknown, which has no clock: there the time comes from
/// JavaScript with the `js-date` feature, and is the epoch without it.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "js-date"))]
fn now_millis() -> i64 {
    js_sys::Date::now() as i64
}

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(feature = "js-date")
))]
fn now_millis() -> i64 {
    0
}
