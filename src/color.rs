//! A port of khroma 2.1, the color library Mermaid 12.3 derives its theme
//! colors with. Results are strings formatted exactly as khroma formats them
//! (`#rrggbb`, `rgb(...)`, `hsl(...)`...), since they end up verbatim in the
//! stylesheets Mermaid writes.
//!
//! The whole API is kept, ready for the diagrams still to be ported.
#![allow(dead_code)]

use crate::dom::js_num;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    All,
    Rgb,
    Hsl,
}

/// khroma's `Channels`: lazily converted RGB/HSL channels plus alpha.
#[derive(Clone)]
struct Channels {
    r: Option<f64>,
    g: Option<f64>,
    b: Option<f64>,
    h: Option<f64>,
    s: Option<f64>,
    l: Option<f64>,
    a: f64,
    kind: Kind,
    changed: bool,
    color: Option<String>,
}

#[derive(Clone, Copy)]
enum C {
    R,
    G,
    B,
    H,
    S,
    L,
    A,
}

fn clamp(c: C, v: f64) -> f64 {
    let range = |lo: f64, hi: f64| {
        if v >= hi {
            hi
        } else if v < lo {
            lo
        } else {
            v
        }
    };
    match c {
        C::R | C::G | C::B => range(0.0, 255.0),
        C::H => v % 360.0,
        C::S | C::L => range(0.0, 100.0),
        C::A => range(0.0, 1.0),
    }
}

fn hue2rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn hsl2rgb(h: f64, s: f64, l: f64, c: C) -> f64 {
    if s == 0.0 || s.is_nan() {
        return l * 2.55;
    }
    let (h, s, l) = (h / 360.0, s / 100.0, l / 100.0);
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        (l + s) - (l * s)
    };
    let p = 2.0 * l - q;
    match c {
        C::R => hue2rgb(p, q, h + 1.0 / 3.0) * 255.0,
        C::G => hue2rgb(p, q, h) * 255.0,
        _ => hue2rgb(p, q, h - 1.0 / 3.0) * 255.0,
    }
}

fn rgb2hsl(r: f64, g: f64, b: f64, c: C) -> f64 {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if let C::L = c {
        return l * 100.0;
    }
    if max == min {
        return 0.0;
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    if let C::S = c {
        return s * 100.0;
    }
    if max == r {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) * 60.0
    } else if max == g {
        ((b - r) / d + 2.0) * 60.0
    } else {
        ((r - g) / d + 4.0) * 60.0
    }
}

/// JavaScript's `Math.round`: halves round up, also for negative numbers.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// khroma's `lang.round`: ten decimals.
fn round10(v: f64) -> f64 {
    js_round(v * 10_000_000_000.0) / 10_000_000_000.0
}

impl Channels {
    fn new(r: Option<f64>, g: Option<f64>, b: Option<f64>, a: f64) -> Self {
        Channels {
            r,
            g,
            b,
            h: None,
            s: None,
            l: None,
            a,
            kind: Kind::All,
            changed: false,
            color: None,
        }
    }

    fn ensure_hsl(&mut self) {
        let (r, g, b) = (
            self.r.unwrap_or(f64::NAN),
            self.g.unwrap_or(f64::NAN),
            self.b.unwrap_or(f64::NAN),
        );
        if self.h.is_none() {
            self.h = Some(rgb2hsl(r, g, b, C::H));
        }
        if self.s.is_none() {
            self.s = Some(rgb2hsl(r, g, b, C::S));
        }
        if self.l.is_none() {
            self.l = Some(rgb2hsl(r, g, b, C::L));
        }
    }

    fn ensure_rgb(&mut self) {
        let (h, s, l) = (
            self.h.unwrap_or(f64::NAN),
            self.s.unwrap_or(f64::NAN),
            self.l.unwrap_or(f64::NAN),
        );
        if self.r.is_none() {
            self.r = Some(hsl2rgb(h, s, l, C::R));
        }
        if self.g.is_none() {
            self.g = Some(hsl2rgb(h, s, l, C::G));
        }
        if self.b.is_none() {
            self.b = Some(hsl2rgb(h, s, l, C::B));
        }
    }

    fn get(&mut self, c: C) -> f64 {
        match c {
            C::A => self.a,
            C::R | C::G | C::B => {
                let v = match c {
                    C::R => self.r,
                    C::G => self.g,
                    _ => self.b,
                };
                if self.kind != Kind::Hsl {
                    if let Some(v) = v {
                        return v;
                    }
                }
                self.ensure_hsl();
                hsl2rgb(self.h.unwrap(), self.s.unwrap(), self.l.unwrap(), c)
            }
            C::H | C::S | C::L => {
                let v = match c {
                    C::H => self.h,
                    C::S => self.s,
                    _ => self.l,
                };
                if self.kind != Kind::Rgb {
                    if let Some(v) = v {
                        return v;
                    }
                }
                self.ensure_rgb();
                rgb2hsl(self.r.unwrap(), self.g.unwrap(), self.b.unwrap(), c)
            }
        }
    }

    fn set(&mut self, c: C, v: f64) {
        let kind = match c {
            C::R | C::G | C::B => Kind::Rgb,
            C::H | C::S | C::L => Kind::Hsl,
            C::A => self.kind,
        };
        // khroma throws when both RGB and HSL channels change; Mermaid never
        // does that, so the last kind simply wins here.
        self.kind = kind;
        self.changed = true;
        match c {
            C::R => self.r = Some(v),
            C::G => self.g = Some(v),
            C::B => self.b = Some(v),
            C::H => self.h = Some(v),
            C::S => self.s = Some(v),
            C::L => self.l = Some(v),
            C::A => self.a = v,
        }
    }

    fn stringify(&mut self) -> String {
        if !self.changed {
            if let Some(color) = &self.color {
                return color.clone();
            }
        }
        if self.kind == Kind::Hsl || self.r.is_none() {
            let (h, s, l, a) = (self.get(C::H), self.get(C::S), self.get(C::L), self.a);
            let (h, s, l) = (js_num(round10(h)), js_num(round10(s)), js_num(round10(l)));
            return if a < 1.0 {
                format!("hsla({h}, {s}%, {l}%, {})", js_num(a))
            } else {
                format!("hsl({h}, {s}%, {l}%)")
            };
        }
        let (r, g, b, a) = (self.get(C::R), self.get(C::G), self.get(C::B), self.a);
        let int = |v: f64| v.fract() == 0.0 && v.is_finite();
        if a < 1.0 || !int(r) || !int(g) || !int(b) {
            let (r, g, b) = (js_num(round10(r)), js_num(round10(g)), js_num(round10(b)));
            if a < 1.0 {
                format!("rgba({r}, {g}, {b}, {})", js_num(round10(a)))
            } else {
                format!("rgb({r}, {g}, {b})")
            }
        } else {
            format!(
                "#{:02x}{:02x}{:02x}",
                js_round(r) as u8,
                js_round(g) as u8,
                js_round(b) as u8
            )
        }
    }
}

fn parse_hex(color: &str, original: &str) -> Option<Channels> {
    let hex = color.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dec = u32::from_str_radix(hex, 16).ok()?;
    let len = hex.len();
    let has_alpha = len % 4 == 0;
    let full = len > 4;
    let (mult, bits, mask) = if full { (1.0, 8, 255) } else { (17.0, 4, 15) };
    let off: i32 = if has_alpha { 0 } else { -1 };
    let ch = |k: i32| f64::from((dec >> (bits * (off + k)) as u32) & mask) * mult;
    let a = if has_alpha {
        f64::from(dec & mask) * mult / 255.0
    } else {
        1.0
    };
    let mut c = Channels::new(Some(ch(3)), Some(ch(2)), Some(ch(1)), a);
    c.color = Some(original.to_string());
    Some(c)
}

/// Reads one CSS number as khroma's regexes accept it. `exp_sign` allows a
/// negative exponent (HSL only). Returns the number and the rest.
fn number(s: &str, exp_sign: bool) -> Option<(f64, &str)> {
    let b = s.as_bytes();
    let mut i = 0;
    if b.first() == Some(&b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > int_start {
        if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return None;
    }
    if b.get(i) == Some(&b'e') {
        let mut j = i + 1;
        if exp_sign && b.get(j) == Some(&b'-') {
            j += 1;
        }
        let d = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > d {
            i = j;
        }
    }
    Some((s[..i].parse().ok()?, &s[i..]))
}

/// `\s*?(?:,|\s)\s*?` between channels.
fn separator(s: &str) -> Option<&str> {
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix(',') {
        Some(rest.trim_start())
    } else if t.len() < s.len() {
        Some(t)
    } else {
        None
    }
}

/// The optional alpha part: `(?:\s*?(?:,|\/)\s*?\+?<number>(%)?)?\s*?\)$`.
fn alpha_tail(s: &str, exp_sign: bool) -> Option<Option<f64>> {
    let t = s.trim_start();
    if t == ")" {
        return Some(None);
    }
    let t = t
        .strip_prefix(',')
        .or_else(|| t.strip_prefix('/'))?
        .trim_start();
    let t = t.strip_prefix('+').unwrap_or(t);
    let (n, rest) = number(t, exp_sign)?;
    let (n, rest) = match rest.strip_prefix('%') {
        Some(r) => (n / 100.0, r),
        None => (n, rest),
    };
    (rest.trim_start() == ")").then_some(Some(clamp(C::A, n)))
}

fn parse_rgb(color: &str) -> Option<Channels> {
    let lower = color.to_ascii_lowercase();
    let body = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))?;
    let mut rest = body.trim_start();
    let mut v = [0.0; 3];
    for (k, slot) in v.iter_mut().enumerate() {
        let (n, r) = number(rest, false)?;
        let (n, r) = match r.strip_prefix('%') {
            Some(r) => (n * 2.55, r),
            None => (n, r),
        };
        *slot = clamp(C::R, n);
        rest = if k < 2 { separator(r)? } else { r };
    }
    let a = alpha_tail(rest, false)?.unwrap_or(1.0);
    let mut c = Channels::new(Some(v[0]), Some(v[1]), Some(v[2]), a);
    c.color = Some(color.to_string());
    Some(c)
}

fn parse_hsl(color: &str) -> Option<Channels> {
    let lower = color.to_ascii_lowercase();
    let body = lower
        .strip_prefix("hsla(")
        .or_else(|| lower.strip_prefix("hsl("))?;
    let rest = body.trim_start();
    let (h, r) = number(rest, true)?;
    let (h, r) = if let Some(r) = r.strip_prefix("deg") {
        (h, r)
    } else if let Some(r) = r.strip_prefix("grad") {
        (h * 0.9, r)
    } else if let Some(r) = r.strip_prefix("rad") {
        (h * 180.0 / std::f64::consts::PI, r)
    } else if let Some(r) = r.strip_prefix("turn") {
        (h * 360.0, r)
    } else {
        (h, r)
    };
    let r = separator(r)?;
    let (s, r) = number(r, true)?;
    let r = separator(r.strip_prefix('%')?)?;
    let (l, r) = number(r, true)?;
    let r = r.strip_prefix('%')?;
    let a = alpha_tail(r, true)?.unwrap_or(1.0);
    let mut c = Channels::new(None, None, None, a);
    c.h = Some(clamp(C::H, h));
    c.s = Some(clamp(C::S, s));
    c.l = Some(clamp(C::L, l));
    c.color = Some(color.to_string());
    Some(c)
}

fn parse(color: &str) -> Option<Channels> {
    if color.starts_with('#') {
        return parse_hex(color, color);
    }
    if let Some(c) = parse_rgb(color).or_else(|| parse_hsl(color)) {
        return Some(c);
    }
    let lower = color.to_ascii_lowercase();
    let hex = KEYWORDS.iter().find(|(k, _)| *k == lower)?.1;
    parse_hex(hex, hex)
}

/// Whether khroma can read `color`.
pub(crate) fn is_valid(color: &str) -> bool {
    parse(color).is_some()
}

fn change(color: &str, changes: &[(C, f64)]) -> String {
    let Some(mut ch) = parse(color) else {
        return color.to_string();
    };
    for &(c, v) in changes {
        ch.set(c, clamp(c, v));
    }
    ch.stringify()
}

/// khroma's `adjust`: adds each delta (`'r'`, `'g'`, `'b'`, `'h'`, `'s'`, `'l'`
/// or `'a'`) to the channel, in order. Zero deltas are skipped, as in khroma.
pub(crate) fn adjust_channels(color: &str, deltas: &[(char, f64)]) -> String {
    let Some(mut ch) = parse(color) else {
        return color.to_string();
    };
    let mut changes = Vec::new();
    for &(name, d) in deltas {
        if d == 0.0 || d.is_nan() {
            continue;
        }
        let c = match name {
            'r' => C::R,
            'g' => C::G,
            'b' => C::B,
            'h' => C::H,
            's' => C::S,
            'l' => C::L,
            'a' => C::A,
            _ => continue,
        };
        changes.push((c, ch.get(c) + d));
    }
    change(color, &changes)
}

/// khroma's `adjust` on hue, saturation and lightness.
pub(crate) fn adjust(color: &str, h: f64, s: f64, l: f64) -> String {
    adjust_channels(color, &[('h', h), ('s', s), ('l', l)])
}

fn adjust_channel(color: &str, c: C, amount: f64) -> String {
    let Some(mut ch) = parse(color) else {
        return color.to_string();
    };
    let current = ch.get(c);
    let next = clamp(c, current + amount);
    if current != next {
        ch.set(c, next);
    }
    ch.stringify()
}

pub(crate) fn darken(color: &str, amount: f64) -> String {
    adjust_channel(color, C::L, -amount)
}

pub(crate) fn lighten(color: &str, amount: f64) -> String {
    adjust_channel(color, C::L, amount)
}

pub(crate) fn saturate(color: &str, amount: f64) -> String {
    adjust_channel(color, C::S, amount)
}

pub(crate) fn desaturate(color: &str, amount: f64) -> String {
    adjust_channel(color, C::S, -amount)
}

/// khroma's `rgba(color, alpha)`: the color with its alpha replaced.
pub(crate) fn with_alpha(color: &str, a: f64) -> String {
    change(color, &[(C::A, a)])
}

/// khroma's numeric `rgba(r, g, b, a)`.
pub(crate) fn rgba(r: f64, g: f64, b: f64, a: f64) -> String {
    Channels::new(
        Some(clamp(C::R, r)),
        Some(clamp(C::G, g)),
        Some(clamp(C::B, b)),
        clamp(C::A, a),
    )
    .stringify()
}

fn mix_channels(c1: &mut Channels, color2: &str, weight: f64) -> String {
    let (r1, g1, b1, a1) = (c1.get(C::R), c1.get(C::G), c1.get(C::B), c1.get(C::A));
    let Some(mut c2) = parse(color2) else {
        return color2.to_string();
    };
    let (r2, g2, b2, a2) = (c2.get(C::R), c2.get(C::G), c2.get(C::B), c2.get(C::A));
    let scale = weight / 100.0;
    let norm = scale * 2.0 - 1.0;
    let delta = a1 - a2;
    let combined = if norm * delta == -1.0 {
        norm
    } else {
        (norm + delta) / (1.0 + norm * delta)
    };
    let w1 = (combined + 1.0) / 2.0;
    let w2 = 1.0 - w1;
    rgba(
        r1 * w1 + r2 * w2,
        g1 * w1 + g2 * w2,
        b1 * w1 + b2 * w2,
        a1 * scale + a2 * (1.0 - scale),
    )
}

/// khroma's `mix`.
pub(crate) fn mix(color1: &str, color2: &str, weight: f64) -> String {
    let Some(mut c1) = parse(color1) else {
        return color1.to_string();
    };
    mix_channels(&mut c1, color2, weight)
}

/// khroma's `invert` (full weight).
pub(crate) fn invert(color: &str) -> String {
    let Some(mut ch) = parse(color) else {
        return color.to_string();
    };
    let (r, g, b) = (ch.get(C::R), ch.get(C::G), ch.get(C::B));
    ch.set(C::R, 255.0 - r);
    ch.set(C::G, 255.0 - g);
    ch.set(C::B, 255.0 - b);
    mix_channels(&mut ch, color, 100.0)
}

fn to_linear(c: f64) -> f64 {
    let n = c / 255.0;
    if c > 0.03928 {
        ((n + 0.055) / 1.055).powf(2.4)
    } else {
        n / 12.92
    }
}

/// khroma's `luminance`.
pub(crate) fn luminance(color: &str) -> f64 {
    let Some(mut ch) = parse(color) else {
        return 0.0;
    };
    let (r, g, b) = (ch.get(C::R), ch.get(C::G), ch.get(C::B));
    round10(0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b))
}

pub(crate) fn is_dark(color: &str) -> bool {
    luminance(color) < 0.5
}

/// khroma's channel getters (`red`, `hue`, `lightness`...), rounded.
pub(crate) fn channel(color: &str, name: char) -> f64 {
    let Some(mut ch) = parse(color) else {
        return f64::NAN;
    };
    let c = match name {
        'r' => C::R,
        'g' => C::G,
        'b' => C::B,
        'h' => C::H,
        's' => C::S,
        'l' => C::L,
        _ => C::A,
    };
    round10(ch.get(c))
}

/// khroma's `toHex`: `#rrggbb` (or `#rrggbbaa`).
pub(crate) fn to_hex(color: &str) -> String {
    let Some(mut ch) = parse(color) else {
        return color.to_string();
    };
    let (r, g, b, a) = (ch.get(C::R), ch.get(C::G), ch.get(C::B), ch.a);
    let h = |v: f64| format!("{:02x}", js_round(v) as u8);
    if a < 1.0 {
        format!("#{}{}{}{}", h(r), h(g), h(b), h(a * 255.0))
    } else {
        format!("#{}{}{}", h(r), h(g), h(b))
    }
}

const KEYWORDS: &[(&str, &str)] = &[
    ("aliceblue", "#f0f8ff"),
    ("antiquewhite", "#faebd7"),
    ("aqua", "#00ffff"),
    ("aquamarine", "#7fffd4"),
    ("azure", "#f0ffff"),
    ("beige", "#f5f5dc"),
    ("bisque", "#ffe4c4"),
    ("black", "#000000"),
    ("blanchedalmond", "#ffebcd"),
    ("blue", "#0000ff"),
    ("blueviolet", "#8a2be2"),
    ("brown", "#a52a2a"),
    ("burlywood", "#deb887"),
    ("cadetblue", "#5f9ea0"),
    ("chartreuse", "#7fff00"),
    ("chocolate", "#d2691e"),
    ("coral", "#ff7f50"),
    ("cornflowerblue", "#6495ed"),
    ("cornsilk", "#fff8dc"),
    ("crimson", "#dc143c"),
    ("cyanaqua", "#00ffff"),
    ("darkblue", "#00008b"),
    ("darkcyan", "#008b8b"),
    ("darkgoldenrod", "#b8860b"),
    ("darkgray", "#a9a9a9"),
    ("darkgreen", "#006400"),
    ("darkgrey", "#a9a9a9"),
    ("darkkhaki", "#bdb76b"),
    ("darkmagenta", "#8b008b"),
    ("darkolivegreen", "#556b2f"),
    ("darkorange", "#ff8c00"),
    ("darkorchid", "#9932cc"),
    ("darkred", "#8b0000"),
    ("darksalmon", "#e9967a"),
    ("darkseagreen", "#8fbc8f"),
    ("darkslateblue", "#483d8b"),
    ("darkslategray", "#2f4f4f"),
    ("darkslategrey", "#2f4f4f"),
    ("darkturquoise", "#00ced1"),
    ("darkviolet", "#9400d3"),
    ("deeppink", "#ff1493"),
    ("deepskyblue", "#00bfff"),
    ("dimgray", "#696969"),
    ("dimgrey", "#696969"),
    ("dodgerblue", "#1e90ff"),
    ("firebrick", "#b22222"),
    ("floralwhite", "#fffaf0"),
    ("forestgreen", "#228b22"),
    ("fuchsia", "#ff00ff"),
    ("gainsboro", "#dcdcdc"),
    ("ghostwhite", "#f8f8ff"),
    ("gold", "#ffd700"),
    ("goldenrod", "#daa520"),
    ("gray", "#808080"),
    ("green", "#008000"),
    ("greenyellow", "#adff2f"),
    ("grey", "#808080"),
    ("honeydew", "#f0fff0"),
    ("hotpink", "#ff69b4"),
    ("indianred", "#cd5c5c"),
    ("indigo", "#4b0082"),
    ("ivory", "#fffff0"),
    ("khaki", "#f0e68c"),
    ("lavender", "#e6e6fa"),
    ("lavenderblush", "#fff0f5"),
    ("lawngreen", "#7cfc00"),
    ("lemonchiffon", "#fffacd"),
    ("lightblue", "#add8e6"),
    ("lightcoral", "#f08080"),
    ("lightcyan", "#e0ffff"),
    ("lightgoldenrodyellow", "#fafad2"),
    ("lightgray", "#d3d3d3"),
    ("lightgreen", "#90ee90"),
    ("lightgrey", "#d3d3d3"),
    ("lightpink", "#ffb6c1"),
    ("lightsalmon", "#ffa07a"),
    ("lightseagreen", "#20b2aa"),
    ("lightskyblue", "#87cefa"),
    ("lightslategray", "#778899"),
    ("lightslategrey", "#778899"),
    ("lightsteelblue", "#b0c4de"),
    ("lightyellow", "#ffffe0"),
    ("lime", "#00ff00"),
    ("limegreen", "#32cd32"),
    ("linen", "#faf0e6"),
    ("magenta", "#ff00ff"),
    ("maroon", "#800000"),
    ("mediumaquamarine", "#66cdaa"),
    ("mediumblue", "#0000cd"),
    ("mediumorchid", "#ba55d3"),
    ("mediumpurple", "#9370db"),
    ("mediumseagreen", "#3cb371"),
    ("mediumslateblue", "#7b68ee"),
    ("mediumspringgreen", "#00fa9a"),
    ("mediumturquoise", "#48d1cc"),
    ("mediumvioletred", "#c71585"),
    ("midnightblue", "#191970"),
    ("mintcream", "#f5fffa"),
    ("mistyrose", "#ffe4e1"),
    ("moccasin", "#ffe4b5"),
    ("navajowhite", "#ffdead"),
    ("navy", "#000080"),
    ("oldlace", "#fdf5e6"),
    ("olive", "#808000"),
    ("olivedrab", "#6b8e23"),
    ("orange", "#ffa500"),
    ("orangered", "#ff4500"),
    ("orchid", "#da70d6"),
    ("palegoldenrod", "#eee8aa"),
    ("palegreen", "#98fb98"),
    ("paleturquoise", "#afeeee"),
    ("palevioletred", "#db7093"),
    ("papayawhip", "#ffefd5"),
    ("peachpuff", "#ffdab9"),
    ("peru", "#cd853f"),
    ("pink", "#ffc0cb"),
    ("plum", "#dda0dd"),
    ("powderblue", "#b0e0e6"),
    ("purple", "#800080"),
    ("rebeccapurple", "#663399"),
    ("red", "#ff0000"),
    ("rosybrown", "#bc8f8f"),
    ("royalblue", "#4169e1"),
    ("saddlebrown", "#8b4513"),
    ("salmon", "#fa8072"),
    ("sandybrown", "#f4a460"),
    ("seagreen", "#2e8b57"),
    ("seashell", "#fff5ee"),
    ("sienna", "#a0522d"),
    ("silver", "#c0c0c0"),
    ("skyblue", "#87ceeb"),
    ("slateblue", "#6a5acd"),
    ("slategray", "#708090"),
    ("slategrey", "#708090"),
    ("snow", "#fffafa"),
    ("springgreen", "#00ff7f"),
    ("tan", "#d2b48c"),
    ("teal", "#008080"),
    ("thistle", "#d8bfd8"),
    ("transparent", "#00000000"),
    ("turquoise", "#40e0d0"),
    ("violet", "#ee82ee"),
    ("wheat", "#f5deb3"),
    ("white", "#ffffff"),
    ("whitesmoke", "#f5f5f5"),
    ("yellow", "#ffff00"),
    ("yellowgreen", "#9acd32"),
];

/// The 8-bit RGB channels and alpha a browser stores for a CSS `hsl()`,
/// `rgb()` or named color (hex colors are handled by the caller).
pub(crate) fn css_rgba(v: &str) -> Option<(u8, u8, u8, f64)> {
    let mut ch = if v.starts_with('#') {
        return None;
    } else {
        parse_rgb(v).or_else(|| parse_hsl(v)).or_else(|| {
            let lower = v.to_ascii_lowercase();
            let hex = KEYWORDS.iter().find(|(k, _)| *k == lower)?.1;
            parse_hex(hex, hex)
        })?
    };
    let byte = |x: f64| js_round(x.clamp(0.0, 255.0)) as u8;
    let (r, g, b) = (ch.get(C::R), ch.get(C::G), ch.get(C::B));
    Some((byte(r), byte(g), byte(b), ch.a))
}
