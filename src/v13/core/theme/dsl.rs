//! The theme derivation DSL: `packages/core/src/theme/dsl.ts`. A rule is a small expression
//! over theme variables and colour literals (`mix(a, b, 15%)`, `contrast(bg, a, b)`, …).

/// A rule function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fn {
    Mix,
    Lighten,
    Darken,
    LightenHsl,
    DarkenHsl,
    Alpha,
    Contrast,
    Invert,
    Adjust,
    AdjustHue,
    IfSet,
    Literal,
    Inline,
    Slot,
}

impl Fn {
    fn of(word: &str) -> Option<(Fn, usize)> {
        Some(match word {
            "mix" => (Fn::Mix, 3),
            "lighten" => (Fn::Lighten, 2),
            "darken" => (Fn::Darken, 2),
            "lightenHsl" => (Fn::LightenHsl, 2),
            "darkenHsl" => (Fn::DarkenHsl, 2),
            "alpha" => (Fn::Alpha, 2),
            "contrast" => (Fn::Contrast, 3),
            "invert" => (Fn::Invert, 1),
            "adjust" => (Fn::Adjust, 4),
            "adjustHue" => (Fn::AdjustHue, 2),
            "ifSet" => (Fn::IfSet, 2),
            "literal" => (Fn::Literal, 1),
            "inline" => (Fn::Inline, 1),
            "slot" => (Fn::Slot, 3),
            _ => return None,
        })
    }
}

/// A parsed rule.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Ref(String),
    Lit(String),
    Pct(f64),
    Num(f64),
    Call(Fn, Vec<Expr>),
}

enum Tok<'a> {
    Word(&'a str),
    Hex(&'a str),
    Pct(f64),
    Sym(u8),
    Num(f64),
}

/// `RE_TOKEN` at `at`: the token and where it ends.
fn token(s: &str, at: usize) -> Option<(Tok<'_>, usize)> {
    let b = s.as_bytes();
    let mut i = at;
    while i < b.len() && crate::v13::core::svg::style::is_js_space(char::from(b[i])) {
        i += 1;
    }
    // Non-ASCII white space is rare in rules; they are static.
    let c = *b.get(i)?;
    if c.is_ascii_alphabetic() {
        let mut j = i + 1;
        while j < b.len()
            && j - i < 64
            && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'-')
        {
            j += 1;
        }
        return Some((Tok::Word(&s[i..j]), j));
    }
    if c == b'#' {
        let mut j = i + 1;
        while j < b.len() && j - i - 1 < 8 && b[j].is_ascii_hexdigit() {
            j += 1;
        }
        if j - i - 1 >= 3 {
            return Some((Tok::Hex(&s[i..j]), j));
        }
        return None;
    }
    // `\d{1,3}(?:\.\d{1,4})?` with an optional sign (numbers only).
    let number = |from: usize| -> Option<usize> {
        let mut j = from;
        while j < b.len() && b[j].is_ascii_digit() && j - from < 3 {
            j += 1;
        }
        if j == from {
            return None;
        }
        if j < b.len() && b[j] == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
            let f0 = j + 1;
            let mut k = f0;
            while k < b.len() && b[k].is_ascii_digit() && k - f0 < 4 {
                k += 1;
            }
            j = k;
        }
        Some(j)
    };
    if c.is_ascii_digit() {
        if let Some(j) = number(i) {
            if b.get(j) == Some(&b'%') {
                return Some((Tok::Pct(s[i..j].parse().ok()?), j + 1));
            }
        }
    }
    if matches!(c, b'(' | b')' | b',') {
        return Some((Tok::Sym(c), i + 1));
    }
    let from = if matches!(c, b'+' | b'-') { i + 1 } else { i };
    let j = number(from)?;
    Some((Tok::Num(s[i..j].parse().ok()?), j))
}

/// `parseRule`; `None` for what is not a rule.
pub(crate) fn parse_rule(source: &str) -> Option<Expr> {
    let mut at = 0;
    let e = expr(source, &mut at, 0)?;
    source[at..].trim().is_empty().then_some(e)
}

fn expr(s: &str, at: &mut usize, depth: usize) -> Option<Expr> {
    if depth > 8 {
        return None;
    }
    let (t, end) = token(s, *at)?;
    *at = end;
    match t {
        Tok::Pct(v) => Some(Expr::Pct(v)),
        Tok::Num(v) => Some(Expr::Num(v)),
        Tok::Hex(h) => Some(Expr::Lit(h.to_string())),
        Tok::Sym(_) => None,
        Tok::Word(word) => {
            let open = matches!(token(s, *at), Some((Tok::Sym(b'('), _)));
            if !open {
                return Some(Expr::Ref(word.to_string()));
            }
            let (f, arity) = Fn::of(word)?;
            *at = token(s, *at)?.1;
            let mut args = Vec::new();
            loop {
                args.push(expr(s, at, depth + 1)?);
                let (t, end) = token(s, *at)?;
                *at = end;
                match t {
                    Tok::Sym(b')') => break,
                    Tok::Sym(b',') => {}
                    _ => return None,
                }
            }
            let ok = args.len() == arity || (f == Fn::Inline && args.len() == 2);
            ok.then_some(Expr::Call(f, args))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules() {
        assert_eq!(
            parse_rule("mix(background, #e879f9, 42%)"),
            Some(Expr::Call(
                Fn::Mix,
                vec![
                    Expr::Ref("background".into()),
                    Expr::Lit("#e879f9".into()),
                    Expr::Pct(42.0)
                ]
            ))
        );
        assert_eq!(
            parse_rule("adjustHue(primaryColor, -120)").map(|_| ()),
            Some(())
        );
        assert_eq!(parse_rule("mix(a, b"), None);
    }
}
