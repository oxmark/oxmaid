use super::date::{days, DateTime, DAY};

#[derive(Clone, Copy)]
enum Unit {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

#[derive(Clone, Copy)]
struct Interval(Unit, i64);

impl Interval {
    fn parse(text: &str) -> Option<Self> {
        let i = text.bytes().position(|b| !b.is_ascii_digit())?;
        let count: i64 = text[..i].parse().ok()?;
        if count == 0 || text.starts_with('0') {
            return None;
        }
        let unit = match &text[i..] {
            "millisecond" => Unit::Millisecond,
            "second" => Unit::Second,
            "minute" => Unit::Minute,
            "hour" => Unit::Hour,
            "day" => Unit::Day,
            "week" => Unit::Week,
            "month" => Unit::Month,
            _ => return None,
        };
        Some(Self(unit, count))
    }

    fn approximate_ms(self) -> i64 {
        self.1.saturating_mul(match self.0 {
            Unit::Millisecond => 1,
            Unit::Second => 1000,
            Unit::Minute => 60_000,
            Unit::Hour => 3_600_000,
            Unit::Day => DAY,
            Unit::Week => 7 * DAY,
            Unit::Month => 30 * DAY,
            Unit::Year => 365 * DAY,
        })
    }

    fn default_for(span: i64) -> Self {
        use Unit::*;
        let intervals = [
            Self(Second, 1),
            Self(Second, 5),
            Self(Second, 15),
            Self(Second, 30),
            Self(Minute, 1),
            Self(Minute, 5),
            Self(Minute, 15),
            Self(Minute, 30),
            Self(Hour, 1),
            Self(Hour, 3),
            Self(Hour, 6),
            Self(Hour, 12),
            Self(Day, 1),
            Self(Day, 2),
            Self(Week, 1),
            Self(Month, 1),
            Self(Month, 3),
            Self(Year, 1),
        ];
        let target = span as f64 / 10.0;
        if target < 1000.0 {
            return Self(Millisecond, nice_step(target));
        }
        let first_year = 365.0 * DAY as f64;
        if target > first_year {
            return Self(Year, nice_step(target / first_year));
        }
        intervals
            .into_iter()
            .min_by(|a, b| {
                let error = |i: Self| (i.approximate_ms() as f64 / target).ln().abs();
                error(*a).total_cmp(&error(*b))
            })
            .unwrap_or(Self(Day, 1))
    }

    fn floor(self, date: DateTime, weekday: u8) -> Option<DateTime> {
        let millis = date.unix_millis();
        let p = date.parts();
        let base = match self.0 {
            Unit::Millisecond => millis.div_euclid(self.1) * self.1,
            Unit::Second => (millis.div_euclid(1000) - p.second % self.1) * 1000,
            Unit::Minute => (millis.div_euclid(60_000) - p.minute % self.1) * 60_000,
            Unit::Hour => (millis.div_euclid(3_600_000) - p.hour % self.1) * 3_600_000,
            Unit::Day => days(p.year, p.month, p.day - (p.day - 1) % self.1) * DAY,
            Unit::Week => {
                let origin = (i64::from(weekday) - 4) * DAY;
                let every = (7 * DAY).checked_mul(self.1)?;
                (millis - origin)
                    .div_euclid(every)
                    .checked_mul(every)?
                    .checked_add(origin)?
            }
            Unit::Month => days(p.year, p.month - (p.month - 1) % self.1, 1) * DAY,
            Unit::Year => days(p.year - p.year.rem_euclid(self.1), 1, 1) * DAY,
        };
        DateTime::from_millis(base)
    }

    fn next(self, date: DateTime) -> Option<DateTime> {
        let p = date.parts();
        match self.0 {
            Unit::Millisecond | Unit::Week => date.shift(self.approximate_ms()),
            Unit::Second => date.shift(self.1.min(60 - p.second) * 1000),
            Unit::Minute => date.shift(self.1.min(60 - p.minute) * 60_000),
            Unit::Hour => date.shift(self.1.min(24 - p.hour) * 3_600_000),
            Unit::Day => {
                let next_month = date.shift_months(1)?.parts();
                let boundary = days(next_month.year, next_month.month, 1) * DAY;
                date.shift(
                    self.1
                        .saturating_mul(DAY)
                        .min(boundary - date.unix_millis()),
                )
            }
            Unit::Month => date.shift_months(self.1.min(13 - p.month)),
            Unit::Year => date.shift_months(self.1.checked_mul(12)?),
        }
    }
}

pub(super) fn get(start: DateTime, end: DateTime, interval: &str, weekday: u8) -> Vec<DateTime> {
    if start == end {
        return vec![start];
    }
    let (low, high) = (start.min(end), start.max(end));
    let span = high.unix_millis() - low.unix_millis();
    let custom = Interval::parse(interval).filter(|i| span / i.approximate_ms() <= 10_000);
    let weekday = if custom.is_some() { weekday } else { 0 };
    let interval = custom.unwrap_or_else(|| Interval::default_for(span));
    let mut cursor = interval.floor(low, weekday);
    let mut dates = Vec::new();
    while let Some(date) = cursor.filter(|d| *d <= high) {
        if date >= low {
            dates.push(date);
        }
        if dates.len() > 10_000 {
            return if custom.is_some() {
                get(start, end, "", weekday)
            } else {
                Vec::new()
            };
        }
        cursor = interval.next(date).filter(|&d| d > date);
    }
    if start > end {
        dates.reverse();
    }
    dates
}

fn nice_step(target: f64) -> i64 {
    if target < 1.0 {
        return 1;
    }
    let magnitude = 10_f64.powf(target.log10().floor());
    let ratio = target / magnitude;
    let factor = if ratio >= 50.0_f64.sqrt() {
        10.0
    } else if ratio >= 10.0_f64.sqrt() {
        5.0
    } else if ratio >= 2.0_f64.sqrt() {
        2.0
    } else {
        1.0
    };
    (magnitude * factor) as i64
}
