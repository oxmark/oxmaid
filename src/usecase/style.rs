//! The use case stylesheet: Mermaid 12.3's `usecase/styles.ts`, filled from
//! the theme variables and compiled with the shared base rules.

use crate::config::{DiagramConfig, Value};
use crate::styles::{fill, fill_with, stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};

/// `getStyles` of `usecase/styles.ts`, comments left out. The two blocks
/// that are only emitted outside the hand-drawn look are `${neoActor}` and
/// `${neoElement}`.
const STYLES: &str = r#"
  ${genColor(options)}
  & .usecase-actor {
    color: ${options.actorTextColor ?? options.primaryTextColor};
  }

  & .usecase-actor-shape,
  & .usecase-actor-hollow,
  & .usecase-actor-awesome,
  & .usecase-actor-icon {
    fill: ${role.actorBkg};
    stroke: ${role.actorBorder};
    stroke-width: 2px;
  }
${neoActor}
  & .usecase-actor .nodeLabel,
  & .actor-label {
    color: ${options.actorTextColor ?? options.primaryTextColor};
    fill: ${options.actorTextColor ?? options.primaryTextColor};
    font-family: var(--mermaid-usecase-actor-font-family, ${options.fontFamily});
    font-size: var(--mermaid-usecase-actor-font-size, 14px);
    font-weight: var(--mermaid-usecase-actor-font-weight, normal);
  }

  & .usecase-element ellipse,
  & .usecase-element rect,
  & .usecase-business ellipse,
  & .usecase-business rect {
    fill: ${role.bkg};
    stroke: ${role.border};
    stroke-width: 2px;
  }
${neoElement}
  & .usecase-element .nodeLabel,
  & .usecase-label {
    color: ${options.primaryTextColor};
    fill: ${options.primaryTextColor};
    font-family: var(--mermaid-usecase-font-family, ${options.fontFamily});
    font-size: var(--mermaid-usecase-font-size, 12px);
    font-weight: var(--mermaid-usecase-font-weight, normal);
  }

  & .usecase-stereotype,
  & .usecase-business-marker {
    color: ${options.primaryTextColor};
    fill: ${options.primaryTextColor};
    stroke: ${role.border};
  }

  & .system-boundary rect.boundary-body,
  & .system-boundary rect.boundary-tab,
  & .system-boundary-package-tab {
    fill: ${role.boundaryBkg};
    stroke: ${role.boundaryBorder};
    stroke-width: 1px;
  }

  & .system-boundary-title text {
    fill: ${options.titleColor ?? options.primaryTextColor};
  }

  & .system-boundary-title span {
    color: ${options.titleColor ?? options.primaryTextColor};
  }

  & .usecase-note {
    fill: ${options.noteBkgColor};
    stroke: ${options.noteBorderColor};
    color: ${options.noteTextColor};
  }

  & .usecase-note .nodeLabel {
    color: ${options.noteTextColor};
    fill: ${options.noteTextColor};
  }

  & .usecase-json-table,
  & .usecase-json-table rect,
  & .usecase-json-cell {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder ?? options.primaryColor};
  }

  & .usecase-json-title,
  & .usecase-json-key,
  & .usecase-json-value {
    color: ${options.primaryTextColor};
    fill: ${options.primaryTextColor};
  }

  & .relationship {
    fill: none;
    stroke: ${options.lineColor};
  }

  & .relationship-include,
  & .relationship-extend,
  & .relationship-note {
    stroke-dasharray: 3;
  }

  & .relationship-include {
    stroke: ${role.includeLine};
  }

  & .relationship-extend {
    stroke: ${role.extendLine};
  }

  & .relationship.edge-animation-fast,
  & .relationship.edge-animation-slow {
    stroke-linecap: round;
  }

  & .edgeLabel,
  & .edgeLabel p {
    background-color: ${options.edgeLabelBackground};
  }

  & .labelBkg {
    background-color: ${options.edgeLabelBackground};
    padding: 0 2px;
  }

  & .edgeLabel .label rect {
    fill: ${options.edgeLabelBackground};
  }

  & .relationship-label,
  & .edgeLabel {
    color: ${options.primaryTextColor};
    fill: ${options.primaryTextColor};
    font-family: ${options.fontFamily};
    font-size: 10px;
    font-weight: normal;
  }

  & .marker,
  & .marker.point,
  & .marker.circle,
  & .marker.cross {
    fill: ${options.lineColor};
    stroke: ${options.lineColor};
  }

  & .marker.extension {
    fill: ${options.mainBkg};
    stroke: ${options.lineColor};
  }
"#;

const NEO_ACTOR: &str = r#"
  & .node.usecase-actor .usecase-actor-glyph path,
  & .node.usecase-actor .usecase-actor-glyph circle {
    stroke: ${role.actorBorder};
  }
"#;

const NEO_ELEMENT: &str = r#"
  & [data-look="${look}"].node.usecase-element ellipse,
  & [data-look="${look}"].node.usecase-element rect {
    fill: ${role.bkg};
    stroke: ${role.border};
  }

  & [data-look="${look}"].node.usecase-element .usecase-business-marker {
    stroke: ${role.border};
  }
"#;

const BOUNDARY_SLOT: &str = r#"

    & ${slot}.system-boundary rect.boundary-body,
    & ${slot}.system-boundary rect.boundary-tab,
    & ${slot}.system-boundary .boundary-body path,
    & ${slot}.system-boundary .boundary-tab path {
      stroke: ${borderColor};
      ${fill}
    }
    "#;

const ROTATE_SLOT: &str = r#"

    & ${slot}.usecase-element ellipse,
    & ${slot}.usecase-element rect {
      stroke: ${borderColor};
      ${fill}
    }

    & ${slot}.usecase-element .usecase-business-marker {
      stroke: ${borderColor};
    }

    & ${slot}.usecase-actor .usecase-actor-shape,
    & ${slot}.usecase-actor .usecase-actor-hollow,
    & ${slot}.usecase-actor .usecase-actor-awesome,
    & ${slot}.usecase-actor .usecase-actor-icon {
      stroke: ${borderColor};
      ${fill}
    }
${neoGlyph}
    "#;

const ROTATE_NEO_GLYPH: &str = r#"
    & ${slot}.usecase-actor .usecase-actor-glyph path,
    & ${slot}.usecase-actor .usecase-actor-glyph circle {
      stroke: ${borderColor};
    }
"#;

/// The palette of `redux-color` and `redux-dark-color`, or nothing for the
/// other themes (`isColorTheme`).
pub(super) fn palette(theme: &Theme) -> Vec<String> {
    if !matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
        return Vec::new();
    }
    match theme.get("borderColorArray") {
        V::Arr(items) => items.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    }
}

/// `a ?? b ?? …` over theme variables.
fn first(theme: &Theme, names: &[&str]) -> String {
    for name in names {
        let v = theme.get(name);
        if !v.is_nullish() {
            return v.to_js_string();
        }
    }
    "undefined".into()
}

fn role(theme: &Theme, name: &str) -> String {
    let chain: &[&str] = match name {
        "actorBkg" => &["usecaseActorBkg", "actorBkg", "mainBkg"],
        "actorBorder" => &["usecaseActorBorder", "actorBorder", "primaryColor"],
        "bkg" => &["usecaseBkg", "mainBkg"],
        "border" => &["usecaseBorder", "nodeBorder", "primaryColor"],
        "boundaryBkg" => &["usecaseBoundaryBkg", "clusterBkg"],
        "boundaryBorder" => &["usecaseBoundaryBorder", "clusterBorder"],
        "includeLine" => &["usecaseIncludeLine", "lineColor"],
        "extendLine" => &["usecaseExtendLine", "lineColor"],
        _ => &[],
    };
    first(theme, chain)
}

fn gen_color(theme: &Theme, look: &str, rotate: bool) -> String {
    let borders = palette(theme);
    if borders.is_empty() {
        return String::new();
    }
    let fills: Vec<String> = match theme.get("bkgColorArray") {
        V::Arr(items) => items.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    };
    let hand_drawn = look == "handDrawn";
    let mut out = String::new();
    for (i, border) in borders.iter().enumerate() {
        let fill = if fills.is_empty() {
            String::new()
        } else {
            format!("fill: {};", fills[i % fills.len()])
        };
        let slot = format!(r#"[data-look="{look}"][data-color-id="color-{i}"]"#);
        let put = |tpl: &str| {
            fill_with(tpl, &mut |expr| match expr {
                "slot" => slot.clone(),
                "borderColor" => border.clone(),
                "fill" => fill.clone(),
                "neoGlyph" if hand_drawn => String::new(),
                "neoGlyph" => fill_with(ROTATE_NEO_GLYPH, &mut |e| match e {
                    "slot" => slot.clone(),
                    _ => border.clone(),
                }),
                _ => String::new(),
            })
        };
        out.push_str(&put(BOUNDARY_SLOT));
        if rotate {
            out.push_str(&put(ROTATE_SLOT));
        }
    }
    out
}

/// The compiled `<style>` content.
pub(super) fn css(theme: &Theme, look: &str, config: &DiagramConfig, svg_id: &str) -> String {
    let rotate = config
        .lookup("usecase", "colorScheme")
        .and_then(Value::as_str)
        == Some("rotate");
    let look = if look
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !look.is_empty()
    {
        look
    } else {
        "classic"
    };
    let hand_drawn = look == "handDrawn";
    let o = StyleOptions {
        theme,
        look,
        svg_id,
    };
    let resolve_role =
        |expr: &str| -> Option<String> { expr.strip_prefix("role.").map(|name| role(theme, name)) };
    let diagram = fill(STYLES, &o, &mut |expr| {
        if let Some(v) = resolve_role(expr) {
            return v;
        }
        match expr {
            "genColor(options)" => gen_color(theme, look, rotate),
            "neoActor" if hand_drawn => String::new(),
            "neoElement" if hand_drawn => String::new(),
            "neoActor" | "neoElement" => {
                let tpl = if expr == "neoActor" {
                    NEO_ACTOR
                } else {
                    NEO_ELEMENT
                };
                fill_with(tpl, &mut |e| match e {
                    "look" => look.to_string(),
                    e => resolve_role(e).unwrap_or_default(),
                })
            }
            e if e.contains("??") => {
                let names: Vec<&str> = e
                    .split("??")
                    .map(|p| p.trim().trim_start_matches("options."))
                    .collect();
                first(theme, &names)
            }
            e => panic!("unhandled usecase style expression {e}"),
        }
    });
    stylesheet(&o, &diagram, &user_styles(config))
}
