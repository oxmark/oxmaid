//! `SVGPathElement.getTotalLength()` as Chromium computes it, in single
//! precision: Blink normalizes a path to absolute `M`, `L`, `C` and `Z`
//! (quadratic curves become cubic ones), then measures each curve by
//! splitting it in halves until its control polygon is as long as its chord,
//! within a tolerance relative to the curve's size.

type P = (f32, f32);

fn distance(a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dx * dx + dy * dy).sqrt()
}

fn mid(a: P, b: P) -> P {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn dot(a: P) -> f64 {
    f64::from(a.0 * a.0 + a.1 * a.1)
}

/// Blink's `CurveLength` for a cubic Bézier curve.
fn cubic_length(curve: [P; 4]) -> f32 {
    const DEPTH_LIMIT: u16 = 20;
    const TOLERANCE_SQUARED: f64 = 1e-16;
    let scale = (dot(curve[0]) + dot(curve[1]) + dot(curve[2]) + dot(curve[3])) / 16.0;
    if scale < TOLERANCE_SQUARED {
        return 0.0;
    }
    let mut stack = vec![(curve, 0u16)];
    let (mut c, mut depth) = (curve, 0u16);
    let mut total = 0f32;
    loop {
        let length = distance(c[0], c[1]) + distance(c[1], c[2]) + distance(c[2], c[3]);
        let discrepancy = f64::from(length - distance(c[0], c[3]));
        if discrepancy * discrepancy / scale > TOLERANCE_SQUARED && depth < DEPTH_LIMIT {
            let between = mid(c[1], c[2]);
            let l1 = mid(c[0], c[1]);
            let l2 = mid(l1, between);
            let r2 = mid(c[2], c[3]);
            let r1 = mid(r2, between);
            let m = mid(l2, r1);
            stack.push(([m, r1, r2, c[3]], depth + 1));
            c = [c[0], l1, l2, m];
            depth += 1;
        } else {
            total += length;
            let Some((next, d)) = stack.pop() else { break };
            if stack.is_empty() {
                break;
            }
            c = next;
            depth = d;
        }
    }
    total
}

/// Total length of an SVG path made of absolute `M`, `L`, `H`, `V`, `Q`,
/// `C` and `Z` commands.
pub(crate) fn total_length(d: &str) -> f32 {
    let mut nums: Vec<f32> = Vec::new();
    let mut total = 0f32;
    let mut cur: P = (0.0, 0.0);
    let mut start: P = (0.0, 0.0);
    let mut cmd = 'M';
    let mut it = d.char_indices().peekable();
    let mut segments: Vec<(char, Vec<f32>)> = Vec::new();
    while let Some(&(i, c)) = it.peek() {
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            if !nums.is_empty() || matches!(cmd, 'Z' | 'z') {
                segments.push((cmd, std::mem::take(&mut nums)));
            }
            cmd = c;
            it.next();
        } else if c.is_ascii_digit() || c == '-' || c == '.' || c == '+' {
            let mut end = i;
            let mut seen_e = false;
            let mut first = true;
            let mut seen_dot = false;
            while let Some(&(j, ch)) = it.peek() {
                let ok = ch.is_ascii_digit()
                    || (ch == '.' && !seen_dot && !seen_e)
                    || ((ch == '-' || ch == '+') && (first || d[..j].ends_with(['e', 'E'])))
                    || ((ch == 'e' || ch == 'E') && !seen_e);
                if !ok {
                    break;
                }
                seen_dot |= ch == '.';
                seen_e |= ch == 'e' || ch == 'E';
                first = false;
                end = j + ch.len_utf8();
                it.next();
            }
            nums.push(d[i..end].parse::<f64>().unwrap_or(0.0) as f32);
        } else {
            it.next();
        }
    }
    segments.push((cmd, nums));
    for (cmd, args) in segments {
        let arity = match cmd {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'Q' => 4,
            'C' => 6,
            _ => 0,
        };
        if arity == 0 {
            if matches!(cmd, 'Z' | 'z') {
                total += distance(cur, start);
                cur = start;
            }
            continue;
        }
        for (k, a) in args.chunks_exact(arity).enumerate() {
            match cmd {
                'M' if k == 0 => {
                    cur = (a[0], a[1]);
                    start = cur;
                }
                'M' | 'L' => {
                    let p = (a[0], a[1]);
                    total += distance(cur, p);
                    cur = p;
                }
                'H' => {
                    let p = (a[0], cur.1);
                    total += distance(cur, p);
                    cur = p;
                }
                'V' => {
                    let p = (cur.0, a[0]);
                    total += distance(cur, p);
                    cur = p;
                }
                'Q' => {
                    let (c, e) = ((a[0], a[1]), (a[2], a[3]));
                    let third = 1.0f32 / 3.0;
                    let blend = |p: P| ((p.0 + 2.0 * c.0) * third, (p.1 + 2.0 * c.1) * third);
                    total += cubic_length([cur, blend(cur), blend(e), e]);
                    cur = e;
                }
                _ => {
                    let e = (a[4], a[5]);
                    total += cubic_length([cur, (a[0], a[1]), (a[2], a[3]), e]);
                    cur = e;
                }
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::total_length;

    #[test]
    fn matches_chromium() {
        let cases = [
            ("M247,57L247,69.92893218813452Q247,77 239.92893218813452,77L95.07106781186548,77Q88,77 88,84.07106781186548L88,93", 189.67166137695312),
            ("M0,0Q10,0 10,10", 16.232254028320312),
            ("M0,0Q100,0 100,100", 162.3225555419922),
            ("M0,0C10,0 10,10 20,10", 23.110309600830078),
            ("M0,0Q7.0710678,0 7.0710678,7.0710678", 11.477943420410156),
        ];
        for (d, want) in cases {
            assert_eq!(f64::from(total_length(d)), want, "{d}");
        }
    }
}
