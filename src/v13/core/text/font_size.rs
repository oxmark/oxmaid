//! `fontSizePx`: a checked `font-size` in px, as the browser draws it:
//! `packages/core/src/text/font-size.ts`.

fn px_per(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "rem" => 16.0,
        _ => return None,
    })
}

fn relative(unit: &str) -> Option<f64> {
    Some(match unit {
        "em" => 1.0,
        "ex" | "ch" => 0.5,
        "%" => 0.01,
        _ => return None,
    })
}

/// `RE_FONT_SIZE`: `^(\d+(?:\.\d+)?|\.\d+)([a-z%]*)$` (case already lowered).
fn split(v: &str) -> Option<(f64, &str)> {
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j == i + 1 {
            // A dot with no digits after it is not part of the number.
            if int == 0 {
                return None;
            }
        } else {
            i = j;
        }
    } else if int == 0 {
        return None;
    }
    let unit = &v[i..];
    if !unit.bytes().all(|c| c.is_ascii_lowercase() || c == b'%') {
        return None;
    }
    let n = if v.starts_with('.') {
        format!("0{}", &v[..i]).parse().ok()?
    } else {
        v[..i].parse().ok()?
    };
    Some((n, unit))
}

/// `fontSizePx(value, base)` of a string value.
pub(crate) fn font_size_px(value: &str, base: f64) -> Option<f64> {
    let v = crate::v13::core::svg::style::js_trim(value).to_lowercase();
    match v.as_str() {
        "smaller" => return Some(base / 1.2),
        "larger" => return Some(base * 1.2),
        "xx-small" => return Some(9.0),
        "x-small" => return Some(10.0),
        "small" => return Some(13.0),
        "medium" => return Some(16.0),
        "large" => return Some(18.0),
        "x-large" => return Some(24.0),
        "xx-large" => return Some(32.0),
        _ => {}
    }
    let (n, unit) = split(&v)?;
    if let Some(k) = px_per(unit) {
        return Some(n * k);
    }
    relative(unit).map(|k| n * k * base)
}

/// `fontSizePx(value, base)` of a number value.
pub(crate) fn font_size_px_num(value: f64, base: f64) -> Option<f64> {
    font_size_px(&crate::v13::core::svg::js_number(value), base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_units() {
        assert_eq!(font_size_px("18px", 16.0), Some(18.0));
        assert_eq!(font_size_px(" 1.5EM", 12.0), Some(18.0));
        assert_eq!(font_size_px("12pt", 16.0), Some(12.0 * (4.0 / 3.0)));
        assert_eq!(font_size_px("large", 16.0), Some(18.0));
        assert_eq!(font_size_px("2vw", 16.0), None);
        assert_eq!(font_size_px(".5em", 16.0), Some(8.0));
        assert_eq!(font_size_px("5.", 16.0), None);
    }
}
