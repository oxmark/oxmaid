//! `emoji.ts`: ZenUML's emoji shortcodes (`[rocket]`).

use std::borrow::Cow;

use crate::v13::core::svg::style::js_trim;

/// `EMOJI`, sorted by name.
#[rustfmt::skip]
static EMOJI: [(&str, &str); 93] = [
    ("airplane", "✈️"),
    ("api", "🔌"),
    ("arrow_down", "⬇️"),
    ("arrow_left", "⬅️"),
    ("arrow_right", "➡️"),
    ("arrow_up", "⬆️"),
    ("bank", "🏦"),
    ("bell", "🔔"),
    ("black_circle", "⚫"),
    ("blue_circle", "🔵"),
    ("bookmark", "🔖"),
    ("boom", "💥"),
    ("bug", "🐛"),
    ("bulb", "💡"),
    ("bus", "🚌"),
    ("cache", "⚡"),
    ("car", "🚗"),
    ("cart", "🛒"),
    ("cd", "💿"),
    ("chart", "📊"),
    ("chart_with_downwards_trend", "📉"),
    ("chart_with_upwards_trend", "📈"),
    ("check", "✅"),
    ("clipboard", "📋"),
    ("clock", "🕐"),
    ("cloud", "☁️"),
    ("coffee", "☕"),
    ("computer", "💻"),
    ("confetti_ball", "🎊"),
    ("construction", "🚧"),
    ("container", "📦"),
    ("cylinder", "🪨"),
    ("database", "🗄️"),
    ("dollar", "💵"),
    ("email", "📧"),
    ("exclamation", "❗"),
    ("eyes", "👀"),
    ("factory", "🏭"),
    ("file_folder", "📁"),
    ("fire", "🔥"),
    ("floppy_disk", "💾"),
    ("gateway", "🚪"),
    ("gear", "⚙️"),
    ("globe", "🌐"),
    ("green_circle", "🟢"),
    ("hammer", "🔨"),
    ("heart", "❤️"),
    ("heavy_check_mark", "✔️"),
    ("heavy_multiplication_x", "✖️"),
    ("hospital", "🏥"),
    ("hourglass", "⏳"),
    ("inbox_tray", "📥"),
    ("iphone", "📱"),
    ("key", "🔑"),
    ("link", "🔗"),
    ("lock", "🔒"),
    ("megaphone", "📣"),
    ("network", "🌐"),
    ("outbox_tray", "📤"),
    ("package", "📦"),
    ("pizza", "🍕"),
    ("processor", "🔄"),
    ("question", "❓"),
    ("queue", "📬"),
    ("receipt", "🧾"),
    ("recycle", "♻️"),
    ("red", "🔴"),
    ("red_circle", "🔴"),
    ("robot", "🤖"),
    ("rocket", "🚀"),
    ("satellite", "🛰️"),
    ("server", "🖥️"),
    ("service", "⚙️"),
    ("shield", "🛡️"),
    ("ship", "🚢"),
    ("sparkles", "✨"),
    ("speech_balloon", "💬"),
    ("star", "⭐"),
    ("stopwatch", "⏱️"),
    ("store", "🏪"),
    ("sun", "☀️"),
    ("tada", "🎉"),
    ("thought_balloon", "💭"),
    ("thumbsdown", "👎"),
    ("thumbsup", "👍"),
    ("unlock", "🔓"),
    ("warning", "⚠️"),
    ("wave", "👋"),
    ("white_circle", "⚪"),
    ("worker", "👷"),
    ("wrench", "🔧"),
    ("x", "❌"),
    ("zap", "⚡"),
];

fn known(name: &str) -> Option<&'static str> {
    let i = EMOJI.binary_search_by_key(&name, |e| e.0).ok()?;
    Some(EMOJI[i].1)
}

/// `emojiGlyph`: the glyph of a shortcode, or the shortcode when it is not known.
pub(super) fn glyph(name: &str) -> &str {
    known(name).unwrap_or(name)
}

/// `resolveEmoji`: `text` with each `[name]` or `[a, b]` that names a known shortcode (or a
/// `:name:` one) replaced by the glyphs. Other bracket text stays as written.
pub(super) fn resolve(text: &str) -> Cow<'_, str> {
    let Some(first) = text.find('[') else {
        return Cow::Borrowed(text);
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..first]);
    let mut rest = &text[first..];
    while !rest.is_empty() {
        // `rest` starts with `[`; no `[` is inside a shortcode.
        let end = rest[1..]
            .find(['[', ']', '\n'])
            .map_or(rest.len(), |i| i + 1);
        let before = out.len();
        let mut next = end;
        if rest[end..].starts_with(']') && end > 1 {
            next = end + 1;
            for value in rest[1..end].split(',').map(js_trim) {
                let colons = value
                    .strip_prefix(':')
                    .and_then(|v| v.strip_suffix(':'))
                    .filter(|v| !v.is_empty() && !v.contains(['\r', '\u{2028}', '\u{2029}']));
                if let Some(name) = colons {
                    out.push_str(glyph(name));
                } else if value != "red" {
                    // Red is a text style too: its bare name stays.
                    out.push_str(known(value).unwrap_or(""));
                }
            }
        }
        if out.len() == before {
            out.push_str(&rest[..next]);
        }
        rest = &rest[next..];
        let gap = rest.find('[').unwrap_or(rest.len());
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcodes_become_glyphs() {
        assert!(EMOJI.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(resolve("no bracket"), "no bracket");
        assert_eq!(resolve("[rocket] go"), "🚀 go");
        assert_eq!(resolve("a[fire, nope, bug]b"), "a🔥🐛b");
        assert_eq!(
            resolve("[nope] [red] [:red:] [:nope:]"),
            "[nope] [red] 🔴 nope"
        );
        assert_eq!(resolve("[a[key]] [ [] é["), "[a🔑] [ [] é[");
    }
}
