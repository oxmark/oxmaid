//! Mermaid 12.3's flowchart `getStyles` (`flowchart/styles.ts`): the
//! template is kept verbatim; `genColor` and `fade` are ported below.

use crate::color;
use crate::styles::{fill, StyleOptions};
use crate::theme::V;

const TEMPLATE: &str = r#####"${genColor(options)}
  .label {
    font-family: ${options.fontFamily};
    color: ${options.nodeTextColor || options.textColor};
  }
  .cluster-label text {
    fill: ${options.titleColor};
  }
  .cluster-label span {
    color: ${options.titleColor};
  }
  .cluster-label span p {
    background-color: transparent;
  }

  .label text,span {
    fill: ${options.nodeTextColor || options.textColor};
    color: ${options.nodeTextColor || options.textColor};
  }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon,
  .node path {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    stroke-width: ${options.strokeWidth ?? 1}px;
  }
  .rough-node .label text , .node .label text, .image-shape .label, .icon-shape .label {
    text-anchor: middle;
  }

  .node .katex path {
    fill: #000;
    stroke: #000;
    stroke-width: 1px;
  }

  .rough-node .label,.node .label, .image-shape .label, .icon-shape .label {
    text-align: center;
  }
  .node.clickable {
    cursor: pointer;
  }


  .root .anchor path {
    fill: ${options.lineColor} !important;
    stroke-width: 0;
    stroke: ${options.lineColor};
  }

  .arrowheadPath {
    fill: ${options.arrowheadColor};
  }

  .edgePaths .path {
    stroke: ${options.lineColor};
    stroke-width: ${options.strokeWidth ?? 2}px;
  }

  .flowchart-link {
    stroke: ${options.lineColor};
    fill: none;
  }

  .edgeLabel {
    background-color: ${options.edgeLabelBackground};
    p {
      background-color: ${options.edgeLabelBackground};
    }
    rect {
      opacity: 0.5;
      background-color: ${options.edgeLabelBackground};
      fill: ${options.edgeLabelBackground};
    }
    text-align: center;
  }

  /* For html labels only */
  .labelBkg {
    background-color: ${fade(options.edgeLabelBackground, 0.5)};
    // background-color:
  }

  .cluster rect {
    fill: ${options.clusterBkg};
    stroke: ${options.clusterBorder};
    stroke-width: 1px;
  }

  .cluster text {
    fill: ${options.titleColor};
  }

  .cluster span {
    color: ${options.titleColor};
  }
  /* .cluster div {
    color: ${options.titleColor};
  } */

  /* Collapsed subgraph node (@{ view: collapsed }) */
  .node .collapsed-indicator {
    fill: ${options.clusterBorder};
    stroke: none;
    opacity: 0.6;
  }

  .node .collapsed-separator {
    stroke: ${options.clusterBorder};
    stroke-width: 0.75px;
  }

  div.mermaidTooltip {
    position: absolute;
    text-align: center;
    max-width: 200px;
    padding: 2px;
    font-family: ${options.fontFamily};
    font-size: 12px;
    background: ${options.tertiaryColor};
    border: 1px solid ${options.border2};
    border-radius: 2px;
    pointer-events: none;
    z-index: 100;
  }

  .flowchartTitleText {
    text-anchor: middle;
    font-size: 18px;
    fill: ${options.textColor};
  }

  rect.text {
    fill: none;
    stroke-width: 0;
  }

  .icon-shape, .image-shape {
    background-color: ${options.edgeLabelBackground};
    p {
      background-color: ${options.edgeLabelBackground};
      padding: 2px;
    }
    .label rect {
      opacity: 0.5;
      background-color: ${options.edgeLabelBackground};
      fill: ${options.edgeLabelBackground};
    }
    text-align: center;
  }
  ${getIconStyles()}
"#####;

/// `getIconStyles()` from `diagrams/globalStyles.ts`.
const ICON_STYLES: &str = "
  /* Font Awesome icon styling - consolidated */
  .label-icon {
    display: inline-block;
    height: 1em;
    overflow: visible;
    vertical-align: -0.125em;
  }
  
  .node .label-icon path {
    fill: currentColor;
    stroke: revert;
    stroke-width: revert;
  }
";

/// Themes that carry a categorical palette (`COLOR_THEMES`).
pub(super) fn is_color_theme(o: &StyleOptions) -> bool {
    matches!(o.theme.name.as_str(), "redux-color" | "redux-dark-color")
        && palette(&o.get("borderColorArray")).is_some()
}

fn palette(v: &V) -> Option<Vec<String>> {
    match v {
        V::Arr(a) if !a.is_empty() => Some(a.iter().map(V::to_js_string).collect()),
        _ => None,
    }
}

/// `safeLook`.
fn safe_look(look: &str) -> &str {
    if !look.is_empty()
        && look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        look
    } else {
        "classic"
    }
}

/// `genColor`: the per-subgraph palette rules of the color themes.
fn gen_color(o: &StyleOptions) -> String {
    if !is_color_theme(o) {
        return String::new();
    }
    let border = palette(&o.get("borderColorArray")).unwrap_or_default();
    let bkg = palette(&o.get("bkgColorArray"));
    let look = safe_look(o.look);
    let mut sections = String::new();
    for i in 0..border.len() {
        let border_color = &border[i % border.len()];
        let fill = bkg
            .as_ref()
            .map(|b| format!("fill: {};", b[i % b.len()]))
            .unwrap_or_default();
        let slot = format!("[data-look=\"{look}\"][data-color-id=\"color-{i}\"]");
        let collapsed = |suffix: &str| format!("{slot}.node {suffix}, {slot}.rough-node {suffix}");
        let lane = |suffix: &str| {
            format!(
                "{slot}.swimlane.cluster .swimlane-title{suffix}, {slot}.swimlane.cluster .swimlane-body{suffix}"
            )
        };
        sections.push_str(&format!(
            "\n\n    {slot}.cluster:not(.swimlane) rect {{\n      stroke: {border_color};\n      {fill}\n    }}\n\n    {slot}.cluster:not(.swimlane) path {{\n      stroke: {border_color};\n      {fill}\n    }}\n\n    {slot}.swimlane.cluster rect.swimlane-title,\n    {slot}.swimlane.cluster rect.swimlane-body {{\n      stroke: {border_color};\n      {fill}\n    }}\n\n    {} {{\n      stroke: {border_color};\n    }}\n",
            lane(" path:nth-of-type(2)")
        ));
        if let Some(b) = &bkg {
            sections.push_str(&format!(
                "\n    {} {{\n      stroke: {};\n    }}\n",
                lane(" path:first-of-type"),
                b[i % b.len()]
            ));
        }
        sections.push_str(&format!(
            "\n    {},\n    {} {{\n      stroke: {border_color};\n      {fill}\n    }}\n\n    {} {{\n      fill: {border_color};\n    }}\n\n    {} {{\n      stroke: {border_color};\n    }}\n    ",
            collapsed(".collapsed-group"),
            collapsed(".collapsed-group path"),
            collapsed(".collapsed-indicator"),
            collapsed(".collapsed-separator")
        ));
    }
    sections
}

/// `fade(color, opacity)`.
fn fade(c: &str, opacity: f64) -> String {
    color::rgba(
        color::channel(c, 'r'),
        color::channel(c, 'g'),
        color::channel(c, 'b'),
        opacity,
    )
}

/// The flowchart's diagram styles, before stylis.
pub(super) fn diagram_styles(o: &StyleOptions) -> String {
    let or = |a: &str, b: &str| {
        let v = o.get(a);
        if v.truthy() {
            v.to_js_string()
        } else {
            o.s(b)
        }
    };
    let width = |d: &str| match o.get("strokeWidth") {
        v if v.is_nullish() => d.to_string(),
        v => v.to_js_string(),
    };
    fill(TEMPLATE, o, &mut |e| match e {
        "genColor(options)" => gen_color(o),
        "options.nodeTextColor || options.textColor" => or("nodeTextColor", "textColor"),
        "options.strokeWidth ?? 1" => width("1"),
        "options.strokeWidth ?? 2" => width("2"),
        "fade(options.edgeLabelBackground, 0.5)" => fade(&o.s("edgeLabelBackground"), 0.5),
        "getIconStyles()" => ICON_STYLES.to_string(),
        e => panic!("unhandled flowchart style expression {e}"),
    })
}
