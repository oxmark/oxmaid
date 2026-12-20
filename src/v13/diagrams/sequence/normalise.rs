//! Value conversion as v12's `SequenceDB` did it: `src/parser/normalise.ts` (`parseMessage`,
//! `messageText`, `parseBoxData`, `isCssColor`, `participantData`) and `src/parser/colors.ts`.
//! The actor menu texts (`menuData`) feed only the interactions plugin and are not read.

use super::ParticipantKind;
use crate::v13::core::config::value::Value;
use crate::v13::core::preprocess::is_space;
use crate::v13::core::preprocess::yaml::parse_yaml;
use crate::v13::core::svg::style::js_trim;

/// Text and its `wrap:`/`nowrap:` prefix; `wrap` `None` follows the config.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wrapped {
    pub text: String,
    pub wrap: Option<bool>,
}

/// v12 `extractWrap` on trimmed text.
pub(crate) fn parse_message(s: &str) -> Wrapped {
    let t = js_trim(s);
    let body = t.strip_prefix(':').unwrap_or(t);
    if let Some(rest) = body.strip_prefix("wrap:") {
        return Wrapped {
            text: js_trim(rest).to_string(),
            wrap: Some(true),
        };
    }
    if let Some(rest) = body.strip_prefix("nowrap:") {
        return Wrapped {
            text: js_trim(rest).to_string(),
            wrap: Some(false),
        };
    }
    Wrapped {
        text: t.to_string(),
        wrap: None,
    }
}

/// A message or note text: the `:` token's text (trim, drop the `:`, parse).
pub(crate) fn message_text(txt: &str) -> Wrapped {
    let t = js_trim(txt);
    let mut chars = t.chars();
    chars.next();
    parse_message(chars.as_str())
}

/// The CSS named colours (`colors.ts`).
const NAMES: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "snow",
    "springgreen",
    "tan",
    "teal",
    "thistle",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

/// CSS system colours, lower case.
const SYSTEM_COLORS: &[&str] = &[
    "accentcolor",
    "accentcolortext",
    "activetext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "linktext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "visitedtext",
    "activeborder",
    "activecaption",
    "appworkspace",
    "background",
    "buttonhighlight",
    "buttonshadow",
    "captiontext",
    "inactiveborder",
    "inactivecaption",
    "inactivecaptiontext",
    "infobackground",
    "infotext",
    "menu",
    "menutext",
    "scrollbar",
    "threeddarkshadow",
    "threedface",
    "threedhighlight",
    "threedlightshadow",
    "threedshadow",
    "window",
    "windowframe",
    "windowtext",
];

const KEYWORDS: &[&str] = &[
    "transparent",
    "currentcolor",
    "inherit",
    "initial",
    "unset",
    "revert",
];

/// `isNamedColor`: `grey` spellings count as `gray`.
fn is_named_color(word: &str) -> bool {
    let w = word.replace("grey", "gray");
    NAMES.contains(&w.as_str())
}

/// `^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$`, case-insensitive.
fn is_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > d0 {
        if b.get(i) == Some(&b'.') {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        if b.get(i) != Some(&b'.') {
            return false;
        }
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == f {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return false;
        }
    }
    i == b.len()
}

fn is_percent(s: &str) -> bool {
    s.strip_suffix('%').is_some_and(is_number)
}

/// `^(.*?)(deg|grad|rad|turn)$`, case-insensitive, then a number; else a number.
fn is_angle(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    for unit in ["deg", "grad", "rad", "turn"] {
        if let Some(head) = lower.strip_suffix(unit) {
            // The lazy group takes the shortest head: `grad` before `rad`.
            return is_number(head);
        }
    }
    is_number(s)
}

fn js_split_ws(s: &str) -> Vec<&str> {
    // `s.split(/\s+/)` of a trimmed string.
    if s.is_empty() {
        return vec![""];
    }
    s.split(is_space).filter(|x| !x.is_empty()).collect()
}

/// The arguments of `rgb()`/`hsl()` as CSS Color 4 accepts them.
fn color_args(rgb: bool, body: &str) -> bool {
    let s = js_trim(body);
    if s.contains(',') {
        let a: Vec<&str> = s.split(',').map(js_trim).collect();
        if a.len() != 3 && a.len() != 4 {
            return false;
        }
        let alpha = a.get(3).is_none_or(|x| is_number(x) || is_percent(x));
        if !rgb {
            return alpha && is_angle(a[0]) && is_percent(a[1]) && is_percent(a[2]);
        }
        let all_numbers = a[..3].iter().all(|x| is_number(x));
        return alpha && (all_numbers || a[..3].iter().all(|x| is_percent(x)));
    }
    let parts: Vec<&str> = s.split('/').collect();
    if parts.len() > 2 {
        return false;
    }
    let main = js_trim(parts[0]);
    let a = js_split_ws(main);
    if a.len() != 3 {
        return false;
    }
    let value = |x: &str| x.eq_ignore_ascii_case("none") || is_number(x) || is_percent(x);
    let alpha_ok = parts.get(1).is_none_or(|x| value(js_trim(x)));
    if !rgb {
        return alpha_ok
            && (a[0].eq_ignore_ascii_case("none") || is_angle(a[0]))
            && a[1..].iter().all(|x| value(x));
    }
    alpha_ok && a.iter().all(|x| value(x))
}

/// `isCssColor`: what `CSS.supports('color', c)` answers for a box line's colour.
pub(crate) fn is_css_color(c: &str) -> bool {
    let lower = c.to_lowercase();
    if KEYWORDS.contains(&lower.as_str()) || SYSTEM_COLORS.contains(&lower.as_str()) {
        return true;
    }
    for (name, rgb) in [
        ("rgba(", true),
        ("rgb(", true),
        ("hsla(", false),
        ("hsl(", false),
    ] {
        if let Some(rest) = lower.strip_prefix(name) {
            if let Some(body) = rest.strip_suffix(')') {
                return color_args(rgb, body);
            }
        }
    }
    !lower.is_empty() && lower.bytes().all(|b| b.is_ascii_lowercase()) && is_named_color(&lower)
}

/// `BoxData`.
pub(crate) struct BoxData {
    pub text: Option<String>,
    /// `None` is transparent.
    pub color: Option<String>,
    pub wrap: Option<bool>,
}

/// v12 `parseBoxData`: the colour first, the title after it.
pub(crate) fn parse_box_data(s: &str) -> BoxData {
    let mut color = "transparent".to_string();
    let mut title: Option<String> = None;
    let line = !s.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    if line {
        let b = s.as_bytes();
        let mut split = None;
        let fname = ["rgba", "rgb", "hsla", "hsl"]
            .into_iter()
            .find(|f| s.starts_with(f));
        if let Some(f) = fname {
            let mut j = f.len();
            while j < s.len() && s[j..].chars().next().is_some_and(is_space) {
                j += s[j..].chars().next().map_or(1, char::len_utf8);
            }
            if let Some(close) = s.rfind(')') {
                if b.get(j) == Some(&b'(') && close > j {
                    split = Some(close + 1);
                }
            }
        }
        let split = split.unwrap_or_else(|| {
            b.iter()
                .position(|&c| !(c.is_ascii_alphanumeric() || c == b'_'))
                .unwrap_or(b.len())
        });
        let head = &s[..split];
        let tail = &s[split..];
        if !head.is_empty() {
            color = js_trim(head).to_string();
        }
        if !tail.is_empty() {
            title = Some(js_trim(tail).to_string());
        }
    }
    if !is_css_color(&color) {
        color = "transparent".to_string();
        title = Some(js_trim(s).to_string());
    }
    let color = (color != "transparent").then_some(color);
    let Some(title) = title else {
        return BoxData {
            text: None,
            color,
            wrap: None,
        };
    };
    let Wrapped { text, wrap } = parse_message(&title);
    BoxData {
        text: (!text.is_empty()).then_some(text),
        color,
        wrap,
    }
}

/// The `@{ … }` data's `type` and `alias`.
pub(crate) struct ParticipantData {
    pub kind: Option<ParticipantKind>,
    pub alias: Option<String>,
}

/// `participantData`: the data read as YAML, wrapped in braces when it is one line. `Err`
/// when it is not valid YAML.
pub(crate) fn participant_data(text: &str) -> Result<ParticipantData, ()> {
    let src = if text.contains('\n') {
        format!("{text}\n")
    } else {
        format!("{{\n{text}\n}}")
    };
    let value = parse_yaml(&src, 0, src.len(), "").map_err(|_| ())?;
    let mut out = ParticipantData {
        kind: None,
        alias: None,
    };
    let Value::Obj(map) = value else {
        return Ok(out);
    };
    match map.get("type") {
        Some(Value::Str(t)) => {
            out.kind = Some(ParticipantKind::from_name(t).unwrap_or(ParticipantKind::Participant));
        }
        None | Some(Value::Null) => {}
        Some(_) => out.kind = Some(ParticipantKind::Participant),
    }
    if let Some(Value::Str(a)) = map.get("alias") {
        if !a.is_empty() {
            out.alias = Some(a.clone());
        }
    }
    Ok(out)
}
