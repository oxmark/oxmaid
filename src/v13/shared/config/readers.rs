//! `shared/src/config/readers.ts`: readers of config values a diagram cannot trust the type
//! of (a directive can set any of them).

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::escape::js_min;
use crate::v13::core::svg::style::js_trim;
use crate::v13::plugins::jsnum::string_to_number;

/// `NUMERIC`: a whole decimal number, spaces around it allowed (`"20"`, `" 2.5 "`, not
/// `"20px"`).
pub(crate) fn is_numeric(s: &str) -> bool {
    let t = js_trim(s).as_bytes();
    let mut i = usize::from(matches!(t.first(), Some(b'+' | b'-')));
    let int = t[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if t.get(i) == Some(&b'.') {
        frac = t[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if int == 0 && frac == 0 {
            return false;
        }
        i += 1 + frac;
    }
    if int == 0 && frac == 0 {
        return false;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(t.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let e = t[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if e == 0 {
            return false;
        }
        i = j + e;
    }
    i == t.len()
}

/// `Number(value)` of a config value (`undefined`: NaN).
pub(crate) fn js_to_number(value: Option<&Value>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) => string_to_number(s),
        Some(Value::Arr(a)) => match a.as_slice() {
            [] => 0.0,
            [one] => match one {
                Value::Null => 0.0,
                Value::Arr(_) => js_to_number(Some(one)),
                Value::Obj(_) => f64::NAN,
                v => string_to_number(&v.js_string().unwrap_or_default()),
            },
            _ => f64::NAN,
        },
        Some(Value::Obj(_)) => f64::NAN,
    }
}

/// `numericValue`: a whole numeric string as its number; `None` for any other value (which is
/// kept as it is).
pub(crate) fn numeric_value(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Num(n)) => Some(*n),
        Some(Value::Str(s)) if is_numeric(s) => Some(string_to_number(s)),
        _ => None,
    }
}

/// `rawConfigNumber`: a number, or a string as `Number` reads it (a blank one only with
/// `blank`), else NaN.
pub(crate) fn raw_config_number(value: Option<&Value>, blank: bool) -> f64 {
    match value {
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) if blank || !js_trim(s).is_empty() => string_to_number(s),
        _ => f64::NAN,
    }
}

/// `configNumber`: [`raw_config_number`] when finite and at least `min`, capped at `max`.
pub(crate) fn config_number(value: Option<&Value>, min: f64, max: f64, blank: bool) -> Option<f64> {
    let n = raw_config_number(value, blank);
    (n.is_finite() && n >= min).then(|| js_min(n, max))
}

/// `configRanges(name, code, section)(key, fallback, { min, max })`: a number key of the
/// section, finite and in range, else `fallback`.
pub(crate) fn config_range(
    section: Option<&Map>,
    key: &str,
    fallback: f64,
    min: f64,
    max: f64,
) -> f64 {
    let Some(v) = section.and_then(|s| s.get(key)) else {
        return fallback;
    };
    let n = raw_config_number(Some(v), false);
    if n.is_finite() && n >= min && n <= max {
        n
    } else {
        fallback
    }
}

/// `fontWeightOf`: `bold` and `bolder` are `bold`, no positive number `normal`.
pub(crate) fn font_weight_of(value: Option<&Value>, bold: f64, normal: f64) -> f64 {
    if let Some(Value::Str(s)) = value {
        if s == "bold" || s == "bolder" {
            return bold;
        }
    }
    let n = js_to_number(value);
    if n.is_finite() && n > 0.0 {
        n
    } else {
        normal
    }
}

/// `UseMaxWidthPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UseMaxWidthPolicy {
    /// Scales unless it is `false`.
    NotFalse,
    /// Scales when unset or truthy (v12's `configureSvgSize`).
    Truthy,
    /// A boolean, else `fallback`.
    Boolean,
}

/// `useMaxWidth`.
pub(crate) fn use_max_width(
    value: Option<&Value>,
    policy: UseMaxWidthPolicy,
    fallback: bool,
) -> bool {
    match policy {
        UseMaxWidthPolicy::NotFalse => value != Some(&Value::Bool(false)),
        UseMaxWidthPolicy::Truthy => value.is_none_or(Value::truthy),
        UseMaxWidthPolicy::Boolean => match value {
            Some(Value::Bool(b)) => *b,
            _ => fallback,
        },
    }
}

/// `lengthReader(code)(value, fallback, path, min)`: a finite number at least `min`, nothing
/// else (not even a numeric string), else `fallback`.
pub(crate) fn read_length(value: Option<&Value>, fallback: f64, min: f64) -> f64 {
    match value {
        Some(Value::Num(n)) if n.is_finite() && *n >= min => *n,
        _ => fallback,
    }
}

/// `configLengths(name, code, section, defaults)(key)`: a number, or a whole numeric string as
/// its number, from 0 up to 10000; anything else that is set reads as `default` (the section's
/// schema default, when it is a number). `None` when unset.
pub(crate) fn config_length(section: Option<&Map>, key: &str, default: Option<f64>) -> Option<f64> {
    let value = section.and_then(|s| s.get(key))?;
    match numeric_value(Some(value)) {
        Some(n) if (0.0..1e4).contains(&n) => Some(n),
        _ => default,
    }
}
