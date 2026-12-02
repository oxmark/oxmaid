//! The timeline stylesheet, after Mermaid 12.3's timeline `styles.js`. The
//! templates are copied verbatim; `fill_with` answers their expressions.

use crate::dom::js_num;
use crate::styles::{fill_with, StyleOptions};
use crate::theme::V;

const REDUX_SECTION: &str = r#"
    .section-${i - 1} rect,
    .section-${i - 1} path,
    .section-${i - 1} circle {
      fill: ${isDarkTheme && isColorTheme ? options.mainBkg : color};
      stroke: ${stroke};
      stroke-width: ${options.strokeWidth};
      filter: ${scopedDropShadow};
    }

    .section-${i - 1} text {
      fill: ${options.nodeBorder};
      font-weight: ${options.fontWeight}
    }

    .node-icon-${i - 1} {
      font-size: 40px;
      color: ${options['cScaleLabel' + i]};
    }

    .section-edge-${i - 1} {
      stroke: ${options['cScale' + i]};
    }

    .edge-depth-${i - 1} {
      stroke-width: ${sw};
    }

    .section-${i - 1} line {
      stroke: ${options['cScaleInv' + i]};
      stroke-width: 3;
    }

    .lineWrapper line {
      stroke: ${options.nodeBorder};
      stroke-width:${options.strokeWidth}
    }

    .disabled,
    .disabled circle,
    .disabled text {
      fill: ${options.tertiaryColor ?? 'lightgray'};
    }

    .disabled text {
      fill: ${options.clusterBorder ?? '#efefef'};
    }
    "#;

const SECTION: &str = r#"
    .section-${i - 1} rect, .section-${i - 1} path, .section-${i - 1} circle, .section-${
      i - 1
    } path  {
      fill: ${options['cScale' + i]};
    }
    .section-${i - 1} text {
     fill: ${options['cScaleLabel' + i]};
    }
    .node-icon-${i - 1} {
      font-size: 40px;
      color: ${options['cScaleLabel' + i]};
    }
    .section-edge-${i - 1}{
      stroke: ${options['cScale' + i]};
    }
    .edge-depth-${i - 1}{
      stroke-width: ${sw};
    }
    .section-${i - 1} line {
      stroke: ${options['cScaleInv' + i]} ;
      stroke-width: 3;
    }

    .lineWrapper line{
      stroke: ${options['cScaleLabel' + i]} ;
    }

    .disabled, .disabled circle, .disabled text {
      fill: ${options.tertiaryColor ?? 'lightgray'};
    }
    .disabled text {
      fill: ${options.clusterBorder ?? '#efefef'};
    }
    "#;

const GRADIENT_SECTION: &str = r#"
      .section-${i - 1}[data-look="neo"] rect,
      .section-${i - 1}[data-look="neo"] path,
      .section-${i - 1}[data-look="neo"] circle {
        fill: ${options.mainBkg};
        stroke: url(#${rawSvgId}-gradient);
        stroke-width: 2;
      }
      .section-${i - 1}[data-look="neo"] line {
        stroke: url(#${rawSvgId}-gradient);
        stroke-width: 2;
      }"#;

const STYLES: &str = r#"
  .edge {
    stroke-width: 3;
  }
  ${isReduxTheme ? genReduxSections(options) : genSections(options)}
  ${gradientSections}
  .section-root rect, .section-root path, .section-root circle  {
    fill: ${options.git0};
  }
  .section-root text {
    fill: ${options.gitBranchLabel0};
  }
  .icon-container {
    height:100%;
    display: flex;
    justify-content: center;
    align-items: center;
  }
  .edge {
    fill: none;
  }
  .eventWrapper  {
   filter: brightness(120%);
  }
"#;

/// `colorSlotCount(THEME_COLOR_LIMIT)` of `colorThemeGate.ts`.
pub(super) fn color_slot_count(limit: &V) -> usize {
    match limit {
        V::Num(n) if n.fract() == 0.0 && *n > 0.0 && *n <= 64.0 => *n as usize,
        _ => 12,
    }
}

/// The diagram's own rules (`getStyles` of `styles.js`).
pub(super) fn diagram_styles(o: &StyleOptions) -> String {
    let theme = o.theme;
    let name = theme.name.as_str();
    let is_redux = name.contains("redux");
    let raw_svg_id = o.svg_id.trim_start_matches('#').to_string();
    let opt = |k: &str| o.s(k);
    let nullish = |k: &str, default: &str| match theme.get(k) {
        v if v.is_nullish() => default.to_string(),
        v => v.to_js_string(),
    };
    let common = |e: &str, i: usize| -> Option<String> {
        let idx = |p: &str| theme.s(&format!("{p}{i}"));
        Some(match e {
            "i - 1" => js_num(i as f64 - 1.0),
            "sw" => js_num(17.0 - 3.0 * i as f64),
            "options['cScale' + i]" => idx("cScale"),
            "options['cScaleLabel' + i]" => idx("cScaleLabel"),
            "options['cScaleInv' + i]" => idx("cScaleInv"),
            "options.tertiaryColor ?? 'lightgray'" => nullish("tertiaryColor", "lightgray"),
            "options.clusterBorder ?? '#efefef'" => nullish("clusterBorder", "#efefef"),
            _ => return None,
        })
    };
    let limit = color_slot_count(&theme.get("THEME_COLOR_LIMIT"));

    let sections = if is_redux {
        let is_dark = name.contains("dark");
        let palette = theme.get("borderColorArray");
        let palette = match &palette {
            V::Arr(a) if !a.is_empty() => Some(a.clone()),
            _ => None,
        };
        let is_color = matches!(name, "redux-color" | "redux-dark-color") && palette.is_some();
        let shadow = if raw_svg_id.is_empty() {
            nullish("dropShadow", "none")
        } else {
            format!("url(#{raw_svg_id}-drop-shadow)")
        };
        let mut out = String::new();
        for i in 0..limit {
            let slot = if is_color {
                let p = palette.as_ref().unwrap();
                Some(p[i % p.len()].clone()).filter(|v| !v.is_nullish())
            } else {
                None
            };
            let color = slot
                .as_ref()
                .map_or_else(|| opt("mainBkg"), V::to_js_string);
            let stroke = slot
                .as_ref()
                .map_or_else(|| opt("nodeBorder"), V::to_js_string);
            out.push_str(&fill_with(REDUX_SECTION, &mut |e| {
                if let Some(s) = common(e, i) {
                    return s;
                }
                match e {
                    "isDarkTheme && isColorTheme ? options.mainBkg : color" => {
                        if is_dark && is_color {
                            opt("mainBkg")
                        } else {
                            color.clone()
                        }
                    }
                    "stroke" => stroke.clone(),
                    "scopedDropShadow" => shadow.clone(),
                    e => opt(e.trim_start_matches("options.")),
                }
            }));
        }
        out
    } else {
        let mut out = String::new();
        for i in 0..limit {
            out.push_str(&fill_with(SECTION, &mut |e| {
                common(e, i).unwrap_or_else(|| panic!("timeline style {e}"))
            }));
        }
        out
    };

    let mut gradient = String::new();
    if theme.get("useGradient").truthy()
        && !raw_svg_id.is_empty()
        && theme.get("THEME_COLOR_LIMIT").truthy()
        && name != "neutral"
    {
        for i in 0..limit {
            gradient.push_str(&fill_with(GRADIENT_SECTION, &mut |e| match e {
                "i - 1" => js_num(i as f64 - 1.0),
                "rawSvgId" => raw_svg_id.clone(),
                e => opt(e.trim_start_matches("options.")),
            }));
        }
    }

    fill_with(STYLES, &mut |e| match e {
        "isReduxTheme ? genReduxSections(options) : genSections(options)" => sections.clone(),
        "gradientSections" => gradient.clone(),
        e => opt(e.trim_start_matches("options.")),
    })
}
