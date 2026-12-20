//! Icon reference normalisation (D297) and the missing-icon warning's text (D291):
//! `packages/shared/src/svg/icons.ts`.

/// `normalizeIconName`: `<pack>:<name>` from either form D297 accepts, else `None`.
pub(crate) fn normalize_icon_name(raw: &str) -> Option<String> {
    let text = crate::v13::core::svg::style::js_trim(raw);
    let space = |c: char| crate::v13::core::svg::style::is_js_space(c);
    // `^[^\s:]+:[^\s:]+$`
    if let Some((pack, name)) = text.split_once(':') {
        if !pack.is_empty()
            && !name.is_empty()
            && !pack.contains(space)
            && !name.contains(space)
            && !name.contains(':')
        {
            return Some(text.to_string());
        }
    }
    // `^(\S+)[ \t]+([^\s-]+)-(\S+)$`
    let first_end = text.find(space)?;
    let pack = &text[..first_end];
    let rest = &text[first_end..];
    let rest_trimmed = rest.trim_start_matches([' ', '\t']);
    if rest_trimmed.len() == rest.len() {
        return None;
    }
    // The gap is only spaces and tabs; the class is one word.
    if rest_trimmed.is_empty() || rest_trimmed.contains(space) {
        return None;
    }
    let dash = rest_trimmed.find('-')?;
    let (prefix, name) = (&rest_trimmed[..dash], &rest_trimmed[dash + 1..]);
    if prefix.is_empty() || name.is_empty() {
        return None;
    }
    let font_awesome = matches!(pack, "fa" | "fab" | "fad" | "fak" | "fal" | "far" | "fas");
    (prefix == pack || (prefix == "fa" && font_awesome)).then(|| format!("{pack}:{name}"))
}

const LISTED: usize = 8;
const LONGEST: usize = 60;

/// `formatMissingIcons`: up to 8 quoted references (each at most 60 UTF-16 units) and a count
/// of the rest.
pub(crate) fn format_missing_icons(missing: &[&str]) -> String {
    let quoted: Vec<String> = missing
        .iter()
        .take(LISTED)
        .map(|r| {
            let t = crate::v13::core::svg::style::js_trim(r);
            let mut units = 0;
            let mut end = t.len();
            for (i, c) in t.char_indices() {
                if units + c.len_utf16() > LONGEST {
                    end = i;
                    break;
                }
                units += c.len_utf16();
            }
            json_string(&t[..end])
        })
        .collect();
    let more = if missing.len() > LISTED {
        format!(" and {} more", missing.len() - LISTED)
    } else {
        String::new()
    };
    format!("{}{more}", quoted.join(", "))
}

/// `JSON.stringify` of a string.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_references() {
        assert_eq!(normalize_icon_name("mdi:fire").as_deref(), Some("mdi:fire"));
        assert_eq!(
            normalize_icon_name(" mdi mdi-fire").as_deref(),
            Some("mdi:fire")
        );
        assert_eq!(
            normalize_icon_name("fab fa-github").as_deref(),
            Some("fab:github")
        );
        assert_eq!(
            normalize_icon_name("fa fa-book").as_deref(),
            Some("fa:book")
        );
        assert_eq!(normalize_icon_name("fa-book"), None);
        assert_eq!(normalize_icon_name("star"), None);
        assert_eq!(normalize_icon_name("mdi fa-book"), None);
        assert_eq!(normalize_icon_name("a:b:c"), None);
    }
}
