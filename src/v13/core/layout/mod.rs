//! Ports `packages/core/src/layout/` of Mermaid 13.0.0: the layout engines
//! (pure functions from a [`types::LayoutGraph`] to a [`types::LayoutModel`])
//! and the helpers they share.
//!
//! See `README.md` in this folder for the engine API and which diagram types
//! call which engine.

#![allow(dead_code)] // The diagram ports that call these engines land separately.

pub(crate) mod box_exit;
pub(crate) mod check;
pub(crate) mod compass;
pub(crate) mod hops;
pub(crate) mod layered;
pub(crate) mod rect;
pub(crate) mod swimlane;
pub(crate) mod title;
pub(crate) mod title_ladder;
pub(crate) mod title_room;
pub(crate) mod tree;
pub(crate) mod types;
pub(crate) mod units;
pub(crate) mod validate;

#[cfg(test)]
pub(crate) mod replay;

/// `String(n)`: a number as JavaScript prints it.
pub(crate) fn js_number(v: f64) -> String {
    crate::dom::js_num(v)
}

/// `Math.round`: rounds half-way cases up (towards +∞).
pub(crate) fn js_round(v: f64) -> f64 {
    if !v.is_finite() || v.fract() == 0.0 {
        return v;
    }
    let r = (v + 0.5).floor();
    // `x + 0.5` can round up for the largest doubles below a half.
    if r - v > 0.5 {
        r - 1.0
    } else if r == 0.0 && v < 0.0 {
        -0.0
    } else {
        r
    }
}

/// `Number.prototype.toFixed(3)`: half-way cases of the exact binary value
/// round away from zero.
pub(crate) fn to_fixed3(v: f64) -> String {
    if !v.is_finite() {
        return js_number(v);
    }
    if v.abs() >= 1e21 {
        return js_number(v);
    }
    if v == 0.0 {
        return "0.000".into();
    }
    // The exact decimal expansion decides the rounding: a double has at most
    // 1074 fractional digits, and the first four after the point are enough
    // once we know whether the rest is all zeros.
    let exact = format!("{:.1100}", v.abs());
    let (int_part, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let up = frac.as_bytes().get(3).is_some_and(|&b| b >= b'5');
    let mut digits: Vec<u8> = int_part.bytes().chain(frac.bytes().take(3)).collect();
    if up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] == b'9' {
                digits[i] = b'0';
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let n = digits.len();
    let body = format!(
        "{}.{}",
        std::str::from_utf8(&digits[..n - 3]).unwrap_or("0"),
        std::str::from_utf8(&digits[n - 3..]).unwrap_or("000")
    );
    if v < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}
