//! Ports `src/dates/axis.ts`: d3-time's intervals, d3's automatic ticks and d3-time-format's
//! specifiers, in UTC (see [`super::dates`]).

use super::dates::{JsDate, MONTHS, WEEKDAYS};
use crate::jsmath::pow;

const SECOND: f64 = 1000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WEEK: f64 = 7.0 * DAY;
const MONTH: f64 = 30.0 * DAY;
const MONTH_ESTIMATE: f64 = (365.0 / 12.0) * DAY;
const YEAR: f64 = 365.0 * DAY;

/// A d3 time unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TickUnit {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

fn start_of_day(d: &mut JsDate) {
    d.set_hours(0.0, 0.0, 0.0, 0.0);
}

/// A unit's interval (`every(unit, step)`).
#[derive(Debug, Clone, Copy)]
struct Calendar {
    unit: TickUnit,
    step: f64,
    week_start: f64,
    /// `epoch` floored, for weeks with a step.
    epoch: f64,
}

impl Calendar {
    fn cycle(&self) -> f64 {
        match self.unit {
            TickUnit::Second | TickUnit::Minute => 60.0,
            TickUnit::Hour => 24.0,
            TickUnit::Day => 31.0,
            TickUnit::Month => 12.0,
            _ => f64::INFINITY,
        }
    }

    fn ms(&self) -> f64 {
        match self.unit {
            TickUnit::Millisecond => 1.0,
            TickUnit::Second => SECOND,
            TickUnit::Minute => MINUTE,
            TickUnit::Hour => HOUR,
            TickUnit::Day => DAY,
            TickUnit::Week => WEEK,
            TickUnit::Month => MONTH_ESTIMATE,
            TickUnit::Year => YEAR,
        }
    }

    fn field(&self, d: JsDate) -> Option<f64> {
        Some(match self.unit {
            TickUnit::Second => d.seconds(),
            TickUnit::Minute => d.minutes(),
            TickUnit::Hour => d.hours(),
            TickUnit::Day => d.date() - 1.0,
            TickUnit::Month => d.month(),
            _ => return None,
        })
    }

    fn base_floor(&self, d: &mut JsDate) {
        match self.unit {
            TickUnit::Millisecond => {}
            TickUnit::Second => d.set_time(d.time() - d.milliseconds()),
            TickUnit::Minute => d.set_time(d.time() - d.milliseconds() - d.seconds() * SECOND),
            TickUnit::Hour => d.set_time(
                d.time() - d.milliseconds() - d.seconds() * SECOND - d.minutes() * MINUTE,
            ),
            TickUnit::Day => start_of_day(d),
            TickUnit::Week => {
                d.set_date(d.date() - (d.day() + 7.0 - self.week_start) % 7.0);
                start_of_day(d);
            }
            TickUnit::Month => {
                d.set_date(1.0);
                start_of_day(d);
            }
            TickUnit::Year => {
                d.set_month(0.0, Some(1.0));
                start_of_day(d);
            }
        }
    }

    fn base_offset(&self, d: &mut JsDate, step: f64) {
        match self.unit {
            TickUnit::Millisecond => d.set_time(d.time() + step),
            TickUnit::Second => d.set_time(d.time() + step * SECOND),
            TickUnit::Minute => d.set_time(d.time() + step * MINUTE),
            TickUnit::Hour => d.set_time(d.time() + step * HOUR),
            TickUnit::Day => d.set_date(d.date() + step),
            TickUnit::Week => d.set_date(d.date() + step * 7.0),
            TickUnit::Month => d.set_month(d.month() + step, None),
            TickUnit::Year => d.set_full_year(d.full_year() + step),
        }
    }

    fn test(&self, d: JsDate) -> bool {
        self.field(d).is_some_and(|f| f % self.step == 0.0)
    }

    fn floor(&self, d: &mut JsDate) {
        if self.step <= 1.0 {
            return self.base_floor(d);
        }
        match self.unit {
            TickUnit::Millisecond => d.set_time((d.time() / self.step).floor() * self.step),
            TickUnit::Year => {
                d.set_full_year((d.full_year() / self.step).floor() * self.step);
                self.base_floor(d);
            }
            TickUnit::Week => {
                self.base_floor(d);
                let back = js_mod(span(JsDate(self.epoch), *d, WEEK), self.step);
                self.base_offset(d, -back);
            }
            _ => {
                self.base_floor(d);
                while d.time().is_finite() && !self.test(*d) {
                    d.set_time(d.time() - 1.0);
                    self.base_floor(d);
                }
            }
        }
    }

    fn offset(&self, d: &mut JsDate, n: f64) {
        if self.step <= 1.0 {
            return self.base_offset(d, n);
        }
        match self.unit {
            TickUnit::Millisecond => d.set_time(d.time() + n * self.step),
            TickUnit::Year => d.set_full_year(d.full_year() + n * self.step),
            TickUnit::Week => self.base_offset(d, n * self.step),
            _ => {
                let mut i = 0.0;
                while i < n && d.time().is_finite() {
                    loop {
                        self.base_offset(d, 1.0);
                        if !(d.time().is_finite() && !self.test(*d)) {
                            break;
                        }
                    }
                    i += 1.0;
                }
            }
        }
    }
}

/// `Math.max(v, 1)`: NaN stays NaN.
fn js_max1(v: f64) -> f64 {
    if v.is_nan() {
        v
    } else {
        v.max(1.0)
    }
}

fn span(start: JsDate, end: JsDate, unit: f64) -> f64 {
    ((end.time() - start.time()) / unit).floor()
}

fn js_mod(a: f64, b: f64) -> f64 {
    ((a % b) + b) % b
}

fn every(unit: TickUnit, step: f64, week_start: f64) -> Calendar {
    let mut c = Calendar {
        unit,
        step,
        week_start,
        epoch: 0.0,
    };
    if unit == TickUnit::Week && step > 1.0 {
        let mut e = JsDate::new(0.0);
        let base = Calendar { step: 1.0, ..c };
        base.base_floor(&mut e);
        c.epoch = e.time();
    }
    c
}

fn range(cal: &Calendar, start: f64, stop: f64, limit: usize) -> Option<Vec<f64>> {
    let mut d = JsDate::new(start - 1.0);
    cal.floor(&mut d);
    cal.offset(&mut d, 1.0);
    cal.floor(&mut d);
    let mut out = Vec::new();
    let mut previous = f64::NEG_INFINITY;
    while d.time() <= stop && d.time() > previous {
        if out.len() >= limit {
            return None;
        }
        previous = d.time();
        out.push(previous);
        cal.offset(&mut d, 1.0);
        cal.floor(&mut d);
    }
    Some(out)
}

/// `Math.log10` (V8: fdlibm's `log10`); exact at powers of ten, as `f64::log10` is.
fn log10(x: f64) -> f64 {
    x.log10()
}

fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let step = (stop - start) / count.max(0.0);
    let power = log10(step).floor();
    let error = step / pow(10.0, power);
    let factor = if error >= 50f64.sqrt() {
        10.0
    } else if error >= 10f64.sqrt() {
        5.0
    } else if error >= std::f64::consts::SQRT_2 {
        2.0
    } else {
        1.0
    };
    pow(10.0, power) * factor
}

const AUTO: [(TickUnit, f64, f64); 18] = [
    (TickUnit::Second, 1.0, SECOND),
    (TickUnit::Second, 5.0, 5.0 * SECOND),
    (TickUnit::Second, 15.0, 15.0 * SECOND),
    (TickUnit::Second, 30.0, 30.0 * SECOND),
    (TickUnit::Minute, 1.0, MINUTE),
    (TickUnit::Minute, 5.0, 5.0 * MINUTE),
    (TickUnit::Minute, 15.0, 15.0 * MINUTE),
    (TickUnit::Minute, 30.0, 30.0 * MINUTE),
    (TickUnit::Hour, 1.0, HOUR),
    (TickUnit::Hour, 3.0, 3.0 * HOUR),
    (TickUnit::Hour, 6.0, 6.0 * HOUR),
    (TickUnit::Hour, 12.0, 12.0 * HOUR),
    (TickUnit::Day, 1.0, DAY),
    (TickUnit::Day, 2.0, 2.0 * DAY),
    (TickUnit::Week, 1.0, WEEK),
    (TickUnit::Month, 1.0, MONTH),
    (TickUnit::Month, 3.0, 3.0 * MONTH),
    (TickUnit::Year, 1.0, YEAR),
];

/// `autoTicks`.
pub(crate) fn auto_ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    let target = (stop - start) / count;
    let mut i = 0;
    while i < AUTO.len() && AUTO[i].2 <= target {
        i += 1;
    }
    let cal = if i == AUTO.len() {
        every(
            TickUnit::Year,
            js_max1(tick_step(start / YEAR, stop / YEAR, count)),
            0.0,
        )
    } else if i == 0 {
        every(
            TickUnit::Millisecond,
            js_max1(tick_step(start, stop, count)),
            0.0,
        )
    } else {
        let k = if target / AUTO[i - 1].2 < AUTO[i].2 / target {
            i - 1
        } else {
            i
        };
        every(AUTO[k].0, AUTO[k].1, 0.0)
    };
    // `Math.max(1, NaN)` is NaN: no ticks for a step d3 cannot work out.
    if cal.step.is_nan() {
        return Vec::new();
    }
    range(&cal, start, stop, 4 * count as usize + 8).unwrap_or_default()
}

const WEEK_STARTS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// `RE_INTERVAL`: `(step, unit)`.
pub(crate) fn parse_interval(interval: &str) -> Option<(f64, TickUnit)> {
    let digits = interval.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || interval.starts_with('0') {
        return None;
    }
    let unit = match &interval[digits..] {
        "millisecond" => TickUnit::Millisecond,
        "second" => TickUnit::Second,
        "minute" => TickUnit::Minute,
        "hour" => TickUnit::Hour,
        "day" => TickUnit::Day,
        "week" => TickUnit::Week,
        "month" => TickUnit::Month,
        _ => return None,
    };
    Some((interval[..digits].parse().ok()?, unit))
}

/// `intervalTicks`.
pub(crate) fn interval_ticks(
    step: f64,
    unit: TickUnit,
    weekday: &str,
    start: f64,
    stop: f64,
    limit: usize,
) -> Option<Vec<f64>> {
    let week_start = WEEK_STARTS
        .iter()
        .position(|d| *d == weekday)
        .map_or(0.0, |i| i as f64);
    let cal = every(unit, step, week_start);
    if (stop - start) / (step.min(cal.cycle()) * cal.ms()) > limit as f64 {
        return None;
    }
    range(&cal, start, stop, limit)
}

fn pad(value: f64, fill: &str, width: usize) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let digits = crate::v13::core::svg::escape::js_number(if value < 0.0 { -value } else { value });
    let n = digits.len();
    let body = if n < width {
        fill.repeat(width - n) + &digits
    } else {
        digits
    };
    format!("{sign}{body}")
}

fn floored(date: JsDate, cal: &Calendar) -> JsDate {
    let mut d = date;
    cal.floor(&mut d);
    d
}

fn base(unit: TickUnit) -> Calendar {
    every(unit, 1.0, 0.0)
}

fn week_of_year(date: JsDate, week_start: f64) -> f64 {
    let week = every(TickUnit::Week, 1.0, week_start);
    let year_start = floored(date, &base(TickUnit::Year));
    span(
        floored(JsDate::new(year_start.time() - 1.0), &week),
        floored(date, &week),
        WEEK,
    )
}

fn iso_thursday(date: JsDate) -> JsDate {
    let thursday = every(TickUnit::Week, 1.0, 4.0);
    let day = date.day();
    let late = day >= 4.0 || day == 0.0;
    let mut d = floored(
        if late {
            date
        } else {
            JsDate::new(date.time() - 1.0)
        },
        &thursday,
    );
    if !late {
        thursday.offset(&mut d, 1.0);
        thursday.floor(&mut d);
    }
    d
}

fn iso_week_number(d: JsDate) -> f64 {
    let thursday = iso_thursday(d);
    let year_start = floored(thursday, &base(TickUnit::Year));
    let first = floored(year_start, &every(TickUnit::Week, 1.0, 4.0));
    span(first, thursday, WEEK) + if year_start.day() == 4.0 { 1.0 } else { 0.0 }
}

fn int(v: f64) -> String {
    crate::v13::core::svg::escape::js_number(v)
}

fn directive(c: char, d: JsDate, p: &str) -> String {
    let wd = |d: JsDate| WEEKDAYS.get(d.day() as usize).copied().unwrap_or("");
    let mo = |d: JsDate| MONTHS.get(d.month() as usize).copied().unwrap_or("");
    match c {
        'a' => wd(d).chars().take(3).collect(),
        'A' => wd(d).to_string(),
        'b' => mo(d).chars().take(3).collect(),
        'B' => mo(d).to_string(),
        'c' => time_format("%x, %X", d),
        'd' | 'e' => pad(d.date(), p, 2),
        'f' => pad(d.milliseconds(), p, 3) + "000",
        'g' => pad(iso_thursday(d).full_year() % 100.0, p, 2),
        'G' => pad(iso_thursday(d).full_year() % 10000.0, p, 4),
        'H' => pad(d.hours(), p, 2),
        'I' => pad(
            if d.hours() % 12.0 == 0.0 {
                12.0
            } else {
                d.hours() % 12.0
            },
            p,
            2,
        ),
        'j' => pad(
            1.0 + span(
                floored(d, &base(TickUnit::Year)),
                floored(d, &base(TickUnit::Day)),
                DAY,
            ),
            p,
            3,
        ),
        'L' => pad(d.milliseconds(), p, 3),
        'm' => pad(d.month() + 1.0, p, 2),
        'M' => pad(d.minutes(), p, 2),
        'p' => (if d.hours() >= 12.0 { "PM" } else { "AM" }).to_string(),
        'q' => int(1.0 + (d.month() / 3.0).floor()),
        'Q' => int(d.time()),
        's' => int((d.time() / 1000.0).floor()),
        'S' => pad(d.seconds(), p, 2),
        'u' => int(if d.day() == 0.0 { 7.0 } else { d.day() }),
        'U' => pad(week_of_year(d, 0.0), p, 2),
        'V' => pad(iso_week_number(d), p, 2),
        'w' => int(d.day()),
        'W' => pad(week_of_year(d, 1.0), p, 2),
        'x' => time_format("%-m/%-d/%Y", d),
        'X' => time_format("%-I:%M:%S %p", d),
        'y' => pad(d.full_year() % 100.0, p, 2),
        'Y' => pad(d.full_year() % 10000.0, p, 4),
        'Z' => "+0000".to_string(),
        '%' => "%".to_string(),
        other => other.to_string(),
    }
}

/// `timeFormat(specifier, date)`.
pub(crate) fn time_format(specifier: &str, d: JsDate) -> String {
    let mut out = String::new();
    let mut chars = specifier.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let mut c = chars.next();
        let fill = match c {
            Some('-') => Some(""),
            Some('_') => Some(" "),
            Some('0') => Some("0"),
            _ => None,
        };
        let fill = match fill {
            Some(f) => {
                c = chars.next();
                f
            }
            None => {
                if c == Some('e') {
                    " "
                } else {
                    "0"
                }
            }
        };
        // `charAt` past the end is `''`, which no directive takes: written as is.
        if let Some(c) = c {
            out.push_str(&directive(c, d, fill));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_ticks() {
        let d = JsDate::new(JsDate::utc(2014.0, 0.0, 7.0, 9.0, 5.0, 0.0, 0.0));
        assert_eq!(
            time_format("%d/%m %H:%M %a %j %U %V", d),
            "07/01 09:05 Tue 007 01 02"
        );
        let start = JsDate::utc(2014.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0);
        let stop = JsDate::utc(2014.0, 0.0, 24.0, 0.0, 0.0, 0.0, 0.0);
        let ticks = auto_ticks(start, stop, 10.0);
        assert_eq!(ticks.len(), 9);
        assert_eq!(ticks[0], JsDate::utc(2014.0, 0.0, 7.0, 0.0, 0.0, 0.0, 0.0));
    }
}
