//! `treemap.valueFormat`. Ports `src/format/{index,d3-format}.ts` of
//! `@mermaid-js/diagram-treemap`: d3-format 3.1.2's `format` in its default locale, with the two
//! `$` forms on top, and the JavaScript number-to-string methods it calls (`toExponential`,
//! `toFixed`, `toPrecision`, `toString(radix)`), exact as V8's.

use crate::v13::core::svg::escape::{js_number, js_round};

/// The exact decimal digits of a finite `x > 0` (no trailing zeros) and the exponent of the
/// first one.
fn exact_digits(x: f64) -> (Vec<u8>, i32) {
    let s = format!("{x:.800e}");
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    while digits.len() > 1 && digits.last() == Some(&b'0') {
        digits.pop();
    }
    (digits, exp.parse().unwrap_or(0))
}

/// `x > 0` rounded to `n >= 1` significant digits, a tie away from zero: the digits and the
/// exponent of the first.
fn round_significant(x: f64, n: usize) -> (Vec<u8>, i32) {
    let (mut d, mut e) = exact_digits(x);
    if d.len() <= n {
        d.resize(n, b'0');
        return (d, e);
    }
    let up = d[n] >= b'5';
    d.truncate(n);
    if up {
        let mut i = n;
        loop {
            if i == 0 {
                d.insert(0, b'1');
                d.truncate(n);
                e += 1;
                break;
            }
            i -= 1;
            if d[i] == b'9' {
                d[i] = b'0';
            } else {
                d[i] += 1;
                break;
            }
        }
    }
    (d, e)
}

fn text(d: &[u8]) -> String {
    String::from_utf8_lossy(d).into_owned()
}

fn exponent_text(e: i32) -> String {
    format!("e{}{}", if e < 0 { '-' } else { '+' }, e.abs())
}

/// `x.toExponential(f)`, or `x.toExponential()` with `None`.
pub(super) fn to_exponential(x: f64, f: Option<usize>) -> String {
    if !x.is_finite() {
        return js_number(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    let (d, e) = if a == 0.0 {
        (vec![b'0'; f.unwrap_or(0) + 1], 0)
    } else {
        match f {
            Some(f) => round_significant(a, f + 1),
            None => {
                // The shortest digits that read back as `a`.
                let s = format!("{a:e}");
                let (m, exp) = s.split_once('e').unwrap_or((&s, "0"));
                (
                    m.bytes().filter(u8::is_ascii_digit).collect(),
                    exp.parse().unwrap_or(0),
                )
            }
        }
    };
    let mut out = String::from(sign);
    out.push(d[0] as char);
    if d.len() > 1 {
        out.push('.');
        out.push_str(&text(&d[1..]));
    }
    out.push_str(&exponent_text(e));
    out
}

/// `x.toFixed(f)`.
pub(super) fn to_fixed(x: f64, f: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return js_number(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    if a == 0.0 {
        return format!("{sign}{}", fixed_body(b"0", 0, f));
    }
    let (d, e) = exact_digits(a);
    // Digits kept: those down to 10^-f.
    let keep = e + 1 + f as i32;
    if keep < 0 {
        return format!("{sign}{}", fixed_body(b"0", 0, f));
    }
    let (d, e) = if keep == 0 {
        // Below 10^-f: a half or more rounds up to one unit.
        if d[0] >= b'5' {
            (vec![b'1'], -(f as i32))
        } else {
            (vec![b'0'], 0)
        }
    } else {
        round_significant(a, keep as usize)
    };
    format!("{sign}{}", fixed_body(&d, e, f))
}

/// Digits `d` (first at 10^e) written with `f` decimals.
fn fixed_body(d: &[u8], e: i32, f: usize) -> String {
    let mut int = String::new();
    let mut frac = String::new();
    let digit = |k: i32| -> u8 {
        let i = e - k;
        if i >= 0 && (i as usize) < d.len() {
            d[i as usize]
        } else {
            b'0'
        }
    };
    let top = e.max(0);
    for k in (0..=top).rev() {
        int.push(digit(k) as char);
    }
    for k in 1..=f as i32 {
        frac.push(digit(-k) as char);
    }
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if f == 0 {
        int.to_string()
    } else {
        format!("{int}.{frac}")
    }
}

/// `x.toPrecision(p)`.
pub(super) fn to_precision(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return js_number(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    let (d, e) = if a == 0.0 {
        (vec![b'0'; p], 0)
    } else {
        round_significant(a, p)
    };
    let body = if e < -6 || e >= p as i32 {
        let mut s = String::new();
        s.push(d[0] as char);
        if p > 1 {
            s.push('.');
            s.push_str(&text(&d[1..]));
        }
        s.push_str(&exponent_text(e));
        s
    } else if e >= 0 {
        let i = e as usize + 1;
        if i >= p {
            text(&d)
        } else {
            format!("{}.{}", text(&d[..i]), text(&d[i..]))
        }
    } else {
        format!("0.{}{}", "0".repeat((-e - 1) as usize), text(&d))
    };
    format!("{sign}{body}")
}

/// `x.toString(radix)` of an integer `x >= 0`.
fn to_radix(x: f64, radix: u32) -> String {
    if !x.is_finite() {
        return js_number(x);
    }
    if x == 0.0 {
        return "0".into();
    }
    let r = f64::from(radix);
    let mut v = x;
    let mut out = Vec::new();
    while v >= 1.0 {
        let d = v % r;
        out.push(char::from_digit(d as u32, radix).unwrap_or('0'));
        v = (v - d) / r;
    }
    out.iter().rev().collect()
}

const MINUS: &str = "\u{2212}";
const PREFIXES: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "\u{b5}", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y",
];

/// `formatDecimalParts`.
fn decimal_parts(x: f64, p: Option<usize>) -> Option<(String, i32)> {
    if !x.is_finite() || x == 0.0 {
        return None;
    }
    let s = match p {
        Some(p) if p > 0 => to_exponential(x, Some(p - 1)),
        _ => to_exponential(x, None),
    };
    let (coefficient, exp) = s.split_once('e')?;
    let c = if coefficient.len() > 1 {
        format!("{}{}", &coefficient[..1], &coefficient[2..])
    } else {
        coefficient.to_string()
    };
    Some((c, exp.parse().ok()?))
}

fn format_decimal(x: f64) -> String {
    let r = js_round(x);
    if r.abs() >= 1e21 {
        // `toLocaleString('en')` without its commas: the shortest digits, then zeros.
        let (d, e) = {
            let s = format!("{:e}", r.abs());
            let (m, exp) = s.split_once('e').unwrap_or((&s, "0"));
            let d: String = m.chars().filter(char::is_ascii_digit).collect();
            (d, exp.parse::<i32>().unwrap_or(0))
        };
        let zeros = (e + 1 - d.len() as i32).max(0) as usize;
        let sign = if r < 0.0 { "-" } else { "" };
        return format!("{sign}{d}{}", "0".repeat(zeros));
    }
    js_number(r)
}

fn format_rounded(x: f64, p: usize) -> String {
    let Some((c, e)) = decimal_parts(x, Some(p)) else {
        return js_number(x);
    };
    if e < 0 {
        return format!("0.{}{c}", "0".repeat((-e - 1) as usize));
    }
    let e = e as usize;
    if c.len() > e + 1 {
        format!("{}.{}", &c[..e + 1], &c[e + 1..])
    } else {
        format!("{c}{}", "0".repeat(e + 1 - c.len()))
    }
}

/// `formatPrefixAuto`: the digits, and the SI exponent.
fn format_prefix_auto(x: f64, p: usize) -> (String, Option<i32>) {
    let Some((c, e)) = decimal_parts(x, Some(p)) else {
        return (to_precision(x, p), None);
    };
    let prefix = (e.div_euclid(3)).clamp(-8, 8) * 3;
    let i = e - prefix + 1;
    let n = c.len() as i32;
    let text = if i == n {
        c
    } else if i > n {
        format!("{c}{}", "0".repeat((i - n) as usize))
    } else if i > 0 {
        format!("{}.{}", &c[..i as usize], &c[i as usize..])
    } else {
        let more = decimal_parts(x, Some((p as i32 + i - 1).max(0) as usize))
            .map(|d| d.0)
            .unwrap_or_default();
        format!("0.{}{more}", "0".repeat((-i) as usize))
    };
    (text, Some(prefix))
}

/// `formatTypes[type](x, p)`.
fn format_type(t: char, x: f64, p: usize) -> (String, Option<i32>) {
    let plain = |s: String| (s, None);
    match t {
        '%' => plain(to_fixed(x * 100.0, p)),
        'b' => plain(to_radix(js_round(x), 2)),
        'c' => plain(js_number(x)),
        'd' => plain(format_decimal(x)),
        'e' => plain(to_exponential(x, Some(p))),
        'f' => plain(to_fixed(x, p)),
        'g' => plain(to_precision(x, p)),
        'o' => plain(to_radix(js_round(x), 8)),
        'p' => plain(format_rounded(x * 100.0, p)),
        'r' => plain(format_rounded(x, p)),
        's' => format_prefix_auto(x, p),
        'X' => plain(to_radix(js_round(x), 16).to_uppercase()),
        'x' => plain(to_radix(js_round(x), 16)),
        _ => plain(js_number(x)),
    }
}

fn known_type(t: char) -> bool {
    matches!(
        t,
        '%' | 'b' | 'c' | 'd' | 'e' | 'f' | 'g' | 'o' | 'p' | 'r' | 's' | 'X' | 'x'
    )
}

/// `formatTrim`.
fn format_trim(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut i0: isize = -1;
    let mut i1: isize = 0;
    for (i, &c) in b.iter().enumerate().skip(1) {
        let i = i as isize;
        match c {
            '.' => {
                i0 = i;
                i1 = i;
            }
            '0' => {
                if i0 == 0 {
                    i0 = i;
                }
                i1 = i;
            }
            _ => {
                // `!+s.charAt(i)`: anything but 1-9 ends the scan.
                if !matches!(c, '1'..='9') {
                    break;
                }
                if i0 > 0 {
                    i0 = 0;
                }
            }
        }
    }
    if i0 > 0 {
        let mut out: String = b[..i0 as usize].iter().collect();
        out.extend(&b[(i1 + 1) as usize..]);
        out
    } else {
        s.to_string()
    }
}

/// `formatGroup` with groups of three and `,`.
fn group(value: &str, width: f64) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut i = chars.len();
    let mut t: Vec<String> = Vec::new();
    let mut g = 3usize;
    let mut length = 0usize;
    while i > 0 && g > 0 {
        if (length + g + 1) as f64 > width {
            g = ((width - length as f64).max(1.0)) as usize;
        }
        let start = i.saturating_sub(g);
        t.push(chars[start..i].iter().collect());
        i = start;
        length += g + 1;
        if length as f64 > width {
            break;
        }
        g = 3;
    }
    t.reverse();
    t.join(",")
}

/// A parsed specifier.
#[derive(Clone)]
struct Spec {
    fill: char,
    align: char,
    sign: char,
    symbol: Option<char>,
    zero: bool,
    width: Option<f64>,
    comma: bool,
    precision: Option<usize>,
    trim: bool,
    kind: char,
}

/// `formatSpecifier`: `[[fill]align][sign][symbol][0][width][,][.precision][~][type]`.
fn parse(spec: &str) -> Option<Spec> {
    let c: Vec<char> = spec.chars().collect();
    let mut i = 0;
    let is_align = |ch: char| matches!(ch, '<' | '>' | '=' | '^');
    let (mut fill, mut align) = (' ', '>');
    if c.len() >= 2
        && is_align(c[1])
        && c[0] != '\n'
        && c[0] != '\r'
        && c[0] != '\u{2028}'
        && c[0] != '\u{2029}'
    {
        fill = c[0];
        align = c[1];
        i = 2;
    } else if !c.is_empty() && is_align(c[0]) {
        align = c[0];
        i = 1;
    }
    let mut sign = '-';
    if i < c.len() && matches!(c[i], '+' | '-' | '(' | ' ') {
        sign = c[i];
        i += 1;
    }
    let mut symbol = None;
    if i < c.len() && matches!(c[i], '$' | '#') {
        symbol = Some(c[i]);
        i += 1;
    }
    let mut zero = false;
    if i < c.len() && c[i] == '0' {
        zero = true;
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < c.len() && c[*i].is_ascii_digit() {
            *i += 1;
        }
        c[s..*i].iter().collect::<String>()
    };
    let w = digits(&mut i);
    let width = (!w.is_empty()).then(|| w.parse::<f64>().unwrap_or(f64::INFINITY));
    let mut comma = false;
    if i < c.len() && c[i] == ',' {
        comma = true;
        i += 1;
    }
    let mut precision = None;
    if i < c.len() && c[i] == '.' {
        i += 1;
        let p = digits(&mut i);
        if p.is_empty() {
            return None;
        }
        precision = Some(p.parse::<usize>().unwrap_or(usize::MAX));
    }
    let mut trim = false;
    if i < c.len() && c[i] == '~' {
        trim = true;
        i += 1;
    }
    let mut kind = '\0';
    if i < c.len() && c[i].is_ascii_alphabetic() || (i < c.len() && c[i] == '%') {
        kind = c[i];
        i += 1;
    }
    if i != c.len() {
        return None;
    }
    let mut s = Spec {
        fill,
        align,
        sign,
        symbol,
        zero,
        width,
        comma,
        precision,
        trim,
        kind,
    };
    if s.kind == 'n' {
        s.comma = true;
        s.kind = 'g';
    } else if !known_type(s.kind) {
        s.precision = Some(s.precision.unwrap_or(12));
        s.trim = true;
        s.kind = 'g';
    }
    if s.zero || (s.fill == '0' && s.align == '=') {
        s.zero = true;
        s.fill = '0';
        s.align = '=';
    }
    Some(s)
}

/// A compiled `d3.format(specifier)`.
pub(super) struct D3Format {
    spec: Spec,
    p: usize,
    prefix: String,
    suffix: String,
    has_decimal: bool,
}

impl D3Format {
    /// `format(specifier)`, or `None` where d3 throws.
    pub(super) fn new(specifier: &str) -> Option<D3Format> {
        let spec = parse(specifier)?;
        let p = match spec.precision {
            None => 6,
            Some(p) if matches!(spec.kind, 'g' | 'p' | 'r' | 's') => p.clamp(1, 21),
            Some(p) => p.min(20),
        };
        let prefix = if spec.symbol == Some('$') {
            "$".to_string()
        } else if spec.symbol == Some('#') && matches!(spec.kind, 'b' | 'o' | 'x' | 'X') {
            format!("0{}", spec.kind.to_ascii_lowercase())
        } else {
            String::new()
        };
        let suffix = if spec.symbol != Some('$') && matches!(spec.kind, '%' | 'p') {
            "%".to_string()
        } else {
            String::new()
        };
        let has_decimal = matches!(spec.kind, 'd' | 'e' | 'f' | 'g' | 'p' | 'r' | 's' | '%');
        Some(D3Format {
            spec,
            p,
            prefix,
            suffix,
            has_decimal,
        })
    }

    pub(super) fn format(&self, x: f64) -> String {
        let spec = &self.spec;
        if spec.kind == 'c' {
            return self.padded(
                &self.prefix,
                "",
                &format!("{}{}", js_number(x), self.suffix),
            );
        }
        let mut negative = x < 0.0 || (x == 0.0 && x.is_sign_negative());
        let (mut value, prefix_exp) = if x.is_nan() {
            ("NaN".to_string(), None)
        } else {
            format_type(spec.kind, x.abs(), self.p)
        };
        if spec.trim {
            value = format_trim(&value);
        }
        if negative && js_number_of_digits(&value) == Some(0.0) && spec.sign != '+' {
            negative = false;
        }
        let si = match prefix_exp {
            Some(e)
                if spec.kind == 's' && js_number_of_digits(&value).is_some_and(|v| !v.is_nan()) =>
            {
                PREFIXES[(8 + e / 3) as usize]
            }
            _ => "",
        };
        let mut value_suffix = format!(
            "{si}{}{}",
            self.suffix,
            if negative && spec.sign == '(' {
                ")"
            } else {
                ""
            }
        );
        if self.has_decimal {
            if let Some(i) = value.find(|c: char| !c.is_ascii_digit()) {
                let rest = if value[i..].starts_with('.') {
                    format!(".{}", &value[i + 1..])
                } else {
                    value[i..].to_string()
                };
                value_suffix = format!("{rest}{value_suffix}");
                value.truncate(i);
            }
        }
        let sign = if negative {
            if spec.sign == '(' {
                "(".to_string()
            } else {
                MINUS.to_string()
            }
        } else if spec.sign == '-' || spec.sign == '(' {
            String::new()
        } else {
            spec.sign.to_string()
        };
        self.padded(&format!("{sign}{}", self.prefix), &value, &value_suffix)
    }

    fn padded(&self, prefix: &str, digits: &str, suffix: &str) -> String {
        let spec = &self.spec;
        let len = |s: &str| s.encode_utf16().count();
        let mut value = if spec.comma && !spec.zero {
            group(digits, f64::INFINITY)
        } else {
            digits.to_string()
        };
        let length = len(prefix) + len(&value) + len(suffix);
        let mut padding = match spec.width {
            Some(w) if (length as f64) < w => spec
                .fill
                .to_string()
                .repeat((w as usize).saturating_sub(length)),
            _ => String::new(),
        };
        if spec.comma && spec.zero {
            let width = if padding.is_empty() {
                f64::INFINITY
            } else {
                spec.width.unwrap_or(0.0) - len(suffix) as f64
            };
            value = group(&format!("{padding}{value}"), width);
            padding.clear();
        }
        match spec.align {
            '<' => format!("{prefix}{value}{suffix}{padding}"),
            '=' => format!("{prefix}{padding}{value}{suffix}"),
            '^' => {
                let pc: Vec<char> = padding.chars().collect();
                let half = pc.len() >> 1;
                let a: String = pc[..half].iter().collect();
                let b: String = pc[half..].iter().collect();
                format!("{a}{prefix}{value}{suffix}{b}")
            }
            _ => format!("{padding}{prefix}{value}{suffix}"),
        }
    }
}

/// `+value` of a formatted digit string: its number, or `None` for text `+` reads as NaN.
fn js_number_of_digits(s: &str) -> Option<f64> {
    let v = crate::v13::diagrams::chart_kit::js_number_of(s);
    Some(v)
}

/// The formatter for `treemap.valueFormat` (`treemapValueFormat`).
pub(super) enum ValueFormat {
    Comma(D3Format),
    Dollar(D3Format),
}

impl ValueFormat {
    pub(super) fn new(value_format: &str) -> ValueFormat {
        let comma = || D3Format::new(",").expect("`,` is a valid specifier");
        if value_format.is_empty() || value_format == "," {
            return ValueFormat::Comma(comma());
        }
        if value_format == "$0,0" {
            return ValueFormat::Dollar(comma());
        }
        if let Some(rest) = value_format.strip_prefix('$') {
            return D3Format::new(rest)
                .map_or_else(|| ValueFormat::Comma(comma()), ValueFormat::Dollar);
        }
        D3Format::new(value_format).map_or_else(|| ValueFormat::Comma(comma()), ValueFormat::Comma)
    }

    pub(super) fn format(&self, value: f64) -> String {
        match self {
            ValueFormat::Comma(f) => f.format(value),
            ValueFormat::Dollar(f) => format!("${}", f.format(value)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(spec: &str, v: f64) -> String {
        D3Format::new(spec).unwrap().format(v)
    }

    #[test]
    fn formats_as_d3() {
        assert_eq!(f(",", 1234567.0), "1,234,567");
        assert_eq!(f(",", 0.5), "0.5");
        assert_eq!(f(".2f", 2.345), "2.35");
        assert_eq!(f(".1%", 0.123), "12.3%");
        assert_eq!(f(",.2f", 1234.5), "1,234.50");
        assert_eq!(f(".2s", 1500.0), "1.5k");
        assert_eq!(f("~s", 1500.0), "1.5k");
        assert_eq!(f("e", 1234.0), "1.234000e+3");
        assert_eq!(f("x", 255.0), "ff");
        assert_eq!(f("#x", 255.0), "0xff");
        assert_eq!(f("+.0f", 2.5), "+3");
        assert_eq!(f("08.2f", -3.5), "\u{2212}0003.50");
        assert_eq!(f("", 0.1), "0.1");
        assert_eq!(f(",", -1234.0), "\u{2212}1,234");
        assert!(D3Format::new("abc").is_none());
    }

    #[test]
    fn js_number_methods() {
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(0.0004, 3), "0.000");
        assert_eq!(to_fixed(0.0005, 3), "0.001");
        assert_eq!(to_exponential(123456.0, Some(2)), "1.23e+5");
        assert_eq!(to_exponential(0.00015, None), "1.5e-4");
        assert_eq!(to_precision(123.456, 4), "123.5");
        assert_eq!(to_precision(0.000001234, 2), "0.0000012");
        assert_eq!(to_precision(1e21, 3), "1.00e+21");
        assert_eq!(to_precision(99.99, 2), "1.0e+2");
    }
}
