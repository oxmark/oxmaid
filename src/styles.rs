//! Mermaid 12.3's `getStyles` (`styles.ts`): the stylesheet every diagram
//! starts with, around its own rules, compiled with stylis.
//!
//! Diagram style templates are kept as Mermaid writes them; `fill` replaces
//! each `${...}` placeholder. Plain `options.name` placeholders read the theme
//! variable; any other expression is answered by the caller.

use crate::css;
use crate::theme::{Theme, V};

/// The options object Mermaid hands to style templates: the theme
/// variables, plus `theme`, `look` and `svgId`.
pub(crate) struct StyleOptions<'a> {
    pub(crate) theme: &'a Theme,
    pub(crate) look: &'a str,
    /// `#id` of the SVG.
    pub(crate) svg_id: &'a str,
}

impl StyleOptions<'_> {
    /// `options.<name>` as a template interpolates it.
    pub(crate) fn s(&self, name: &str) -> String {
        match name {
            "theme" => self.theme.name.clone(),
            "look" => self.look.to_string(),
            "svgId" => self.svg_id.to_string(),
            _ => self.theme.s(name),
        }
    }

    pub(crate) fn get(&self, name: &str) -> V {
        match name {
            "theme" | "look" | "svgId" => V::str(&self.s(name)),
            _ => self.theme.get(name),
        }
    }
}

/// Replaces each `${expr}` of a template. `options.name` (and
/// `options.a.b`) read the options; other expressions go to `other`.
pub(crate) fn fill(tpl: &str, o: &StyleOptions, other: &mut dyn FnMut(&str) -> String) -> String {
    fill_with(tpl, &mut |expr| {
        let simple = expr.strip_prefix("options.").filter(|p| {
            p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        });
        match simple {
            Some(path) => match path.split_once('.') {
                Some((k, sub)) => o.get(k).get(sub).to_js_string(),
                None => o.s(path),
            },
            None => other(expr),
        }
    })
}

/// Replaces each `${expr}` of a template with `resolve(expr)`.
pub(crate) fn fill_with(tpl: &str, resolve: &mut dyn FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(tpl.len() + 256);
    let mut rest = tpl;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let body = &rest[i + 2..];
        let mut depth = 0;
        let mut end = body.len();
        for (j, c) in body.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth == 0 => {
                    end = j;
                    break;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        out.push_str(&resolve(body[..end].trim()));
        rest = &body[(end + 1).min(body.len())..];
    }
    out.push_str(rest);
    out
}

const BASE: &str = r#####"& {
    font-family: ${options.fontFamily};
    font-size: ${options.fontSize};
    fill: ${options.textColor}
  }
  @keyframes edge-animation-frame {
    from {
      stroke-dashoffset: 0;
    }
  }
  @keyframes dash {
    to {
      stroke-dashoffset: 0;
    }
  }
  & .edge-animation-slow {
    stroke-dasharray: 9,5 !important;
    stroke-dashoffset: 900;
    animation: dash 50s linear infinite;
    stroke-linecap: round;
  }
  & .edge-animation-fast {
    stroke-dasharray: 9,5 !important;
    stroke-dashoffset: 900;
    animation: dash 20s linear infinite;
    stroke-linecap: round;
  }
  /* Classes common for multiple diagrams */

  & .error-icon {
    fill: ${options.errorBkgColor};
  }
  & .error-text {
    fill: ${options.errorTextColor};
    stroke: ${options.errorTextColor};
  }

  & .edge-thickness-normal {
    stroke-width: ${(options.strokeWidth ?? 1) as number}px;
  }
  & .edge-thickness-thick {
    stroke-width: 3.5px
  }
  & .edge-pattern-solid {
    stroke-dasharray: 0;
  }
  & .edge-thickness-invisible {
    stroke-width: 0;
    fill: none;
  }
  & .edge-pattern-dashed{
    stroke-dasharray: 3;
  }
  .edge-pattern-dotted {
    stroke-dasharray: 2;
  }

  & .marker {
    fill: ${options.lineColor};
    stroke: ${options.lineColor};
  }
  & .marker.cross {
    stroke: ${options.lineColor};
  }

  & svg {
    font-family: ${options.fontFamily};
    font-size: ${options.fontSize};
  }
   & p {
    margin: 0
   }

  ${diagramStyles}
  .node .neo-node {
    stroke: ${options.nodeBorder};
  }

  [data-look="neo"].node rect, [data-look="neo"].cluster rect, [data-look="neo"].node polygon {
    stroke: ${options.useGradient ? 'url(' + svgId + '-gradient)' : options.nodeBorder};
    filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${svgId}-drop-shadow)`) : 'none'};
  }
  [data-look="neo"].swimlane.cluster rect {
    filter: none;
  }


  [data-look="neo"].node path {
    stroke: ${options.useGradient ? 'url(' + svgId + '-gradient)' : options.nodeBorder};
    stroke-width: ${(options.strokeWidth ?? 1) as number}px;
  }

  [data-look="neo"].node .outer-path {
    filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${svgId}-drop-shadow)`) : 'none'};
  }

  [data-look="neo"].node .neo-line path {
    stroke: ${options.nodeBorder};
    filter: none;
  }

  [data-look="neo"].node circle{
    stroke: ${options.useGradient ? 'url(' + svgId + '-gradient)' : options.nodeBorder};
    filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${svgId}-drop-shadow)`) : 'none'};
  }

  [data-look="neo"].node circle .state-start{
    fill: #000000;
  }

  [data-look="neo"].icon-shape .icon {
    fill: ${options.useGradient ? 'url(' + svgId + '-gradient)' : options.nodeBorder};
    filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${svgId}-drop-shadow)`) : 'none'};
  }

    [data-look="neo"].icon-shape .icon-neo path {
    stroke: ${options.useGradient ? 'url(' + svgId + '-gradient)' : options.nodeBorder};
    filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${svgId}-drop-shadow)`) : 'none'};
  }

  ${userStyles}
"#####;

/// The compiled `<style>` content of a diagram: Mermaid's base rules around
/// `diagram` (the diagram's own template, already filled) and `user` (class
/// definitions and `themeCSS`).
pub(crate) fn stylesheet(o: &StyleOptions, diagram: &str, user: &str) -> String {
    let id = o.svg_id;
    let theme = o.theme;
    let shadow = || match theme.get("dropShadow") {
        v if v.truthy() => {
            v.to_js_string()
                .replacen("url(#drop-shadow)", &format!("url({id}-drop-shadow)"), 1)
        }
        _ => "none".into(),
    };
    let gradient = || {
        if theme.get("useGradient").truthy() {
            format!("url({id}-gradient)")
        } else {
            theme.s("nodeBorder")
        }
    };
    let src = fill(BASE, o, &mut |expr| match expr {
        "(options.strokeWidth ?? 1) as number" => match theme.get("strokeWidth") {
            v if v.is_nullish() => "1".into(),
            v => v.to_js_string(),
        },
        "diagramStyles" => diagram.to_string(),
        "userStyles" => user.to_string(),
        e if e.starts_with("options.useGradient") => gradient(),
        e if e.starts_with("options.dropShadow") => shadow(),
        e => panic!("unhandled style expression {e}"),
    });
    css::compile(id, &src)
}

/// The default `fontFamily` of Mermaid's configuration.
pub(crate) const DEFAULT_FONT_FAMILY: &str = "\"trebuchet ms\", verdana, arial, sans-serif";

/// Mermaid's `createCssStyles` without class definitions: `themeCSS`, then
/// the `--mermaid-font-family` custom property, as CSSOM serializes them.
pub(crate) fn user_styles(config: &crate::config::DiagramConfig) -> String {
    use crate::config::Value;
    let raw = config.raw.as_ref();
    let mut out = String::new();
    if let Some(css) = raw.and_then(|r| r.get("themeCSS")).and_then(Value::as_str) {
        out.push_str(&cssom_colors(css));
        out.push('\n');
    }
    let font = match raw.and_then(|r| r.get("fontFamily")) {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Num(n)) => crate::dom::js_num(*n),
        _ => DEFAULT_FONT_FAMILY.to_string(),
    };
    out.push_str(&format!(
        ":root {{ --mermaid-font-family: {}; }}",
        font.trim()
    ));
    out
}

/// The opaque hex colors of declaration values written as Chromium's CSSOM
/// serializes them (`#fff` becomes `rgb(255, 255, 255)`): Mermaid parses
/// `themeCSS` into a `CSSStyleSheet` and reads its rules' `cssText` back.
fn cssom_colors(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let (mut depth, mut in_value) = (0usize, false);
    let mut chars = css.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '{' => (depth, in_value) = (depth + 1, false),
            '}' => (depth, in_value) = (depth.saturating_sub(1), false),
            ':' if depth > 0 => in_value = true,
            ';' => in_value = false,
            '#' if in_value && !out.ends_with(|p: char| p.is_ascii_alphanumeric()) => {
                let hex: String = css[i + 1..]
                    .chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect();
                let digits: Vec<u8> = hex
                    .chars()
                    .filter_map(|d| d.to_digit(16).map(|d| d as u8))
                    .collect();
                let rgb = match (digits.len() == hex.len(), hex.len()) {
                    (true, 3) => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17]),
                    (true, 6) => Some([
                        digits[0] * 16 + digits[1],
                        digits[2] * 16 + digits[3],
                        digits[4] * 16 + digits[5],
                    ]),
                    _ => None,
                };
                if let Some([r, g, b]) = rgb {
                    out.push_str(&format!("rgb({r}, {g}, {b})"));
                    for _ in 0..hex.len() {
                        chars.next();
                    }
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn theme_css_colors_serialize_like_cssom() {
        assert_eq!(
            super::cssom_colors(".a { fill: #fff !important; } #b .c { stroke: #12aB3c; color: red }"),
            ".a { fill: rgb(255, 255, 255) !important; } #b .c { stroke: rgb(18, 171, 60); color: red }"
        );
    }
}
