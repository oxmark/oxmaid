//! The mindmap stylesheet, after Mermaid 12.3's mindmap `styles.ts`. The
//! templates are copied verbatim; `fill_with` answers their expressions.

use crate::styles::{fill_with, StyleOptions};

const SECTION: &str = r#"
    .section-${i - 1} rect, .section-${i - 1} path, .section-${i - 1} circle, .section-${
      i - 1
    } polygon, .section-${i - 1} path  {
      fill: ${options['cScale' + i]};
    }
    .section-${i - 1} text {
     fill: ${options['cScaleLabel' + i]};
    }
     .section-${i - 1} span {
     color: ${options['cScaleLabel' + i]};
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

    .disabled, .disabled circle, .disabled text {
      fill: lightgray;
    }
    .disabled text {
      fill: #efefef;
    }
    [data-look="neo"].mindmap-node.section-${i - 1} rect, [data-look="neo"].mindmap-node.section-${i - 1} path, [data-look="neo"].mindmap-node.section-${i - 1} circle, [data-look="neo"].mindmap-node.section-${i - 1} polygon {
      fill: ${theme === 'redux' || theme === 'redux-dark' || theme === 'neutral' ? options.mainBkg : options['cScale' + i]};
      stroke: ${theme === 'redux' || theme === 'redux-dark' ? options.nodeBorder : options['cScale' + i]};
      stroke-width: ${options.strokeWidth ?? 2}px;
    }
    [data-look="neo"].section-edge-${i - 1}{
      stroke: ${theme?.includes('redux') || theme === 'neo-dark' ? options.nodeBorder : options['cScale' + i]};
    }
    [data-look="neo"].mindmap-node.section-${i - 1} text, [data-look="neo"].mindmap-node.section-${i - 1} span {
     fill: ${neoLabel};
     color: ${neoLabel};
    }
    "#;

const GRADIENT: &str = r#"
    [data-look="neo"].mindmap-node.section-${i - 1} rect, [data-look="neo"].mindmap-node.section-${i - 1} path, [data-look="neo"].mindmap-node.section-${i - 1} circle, [data-look="neo"].mindmap-node.section-${i - 1} polygon {
      stroke: url(${svgId}-gradient);
      fill: ${mainBkg};
    }
    .section-${i - 1} line {
      stroke-width: 0;
    }"#;

const STYLES: &str = r#"
  .edge {
    stroke-width: 3;
  }
  ${genSections(options)}
  .section-root rect, .section-root path, .section-root circle, .section-root polygon  {
    fill: ${options.git0};
  }
  .section-root text {
    fill: ${options.gitBranchLabel0};
  }
  .section-root span {
    color: ${theme?.includes('redux') ? options.nodeBorder : options.gitBranchLabel0};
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
  .mindmap-node-label {
    dy: 1em;
    alignment-baseline: middle;
    text-anchor: middle;
    dominant-baseline: middle;
    text-align: center;
  }
  [data-look="neo"].mindmap-node  {
    filter: ${scopedDropShadow};
  }
  [data-look="neo"].mindmap-node.section-root rect, [data-look="neo"].mindmap-node.section-root path, [data-look="neo"].mindmap-node.section-root circle, [data-look="neo"].mindmap-node.section-root polygon  {
    fill: ${theme?.includes('redux') ? options.mainBkg : options.git0};
  }
  [data-look="neo"].mindmap-node.section-root .text-inner-tspan, [data-look="neo"].mindmap-node.section-root span {
    fill: ${neoRootLabel};
    color: ${neoRootLabel};
  }
  ${options.useGradient && svgId && options.mainBkg ? genGradient(options.THEME_COLOR_LIMIT, svgId, options.mainBkg) : ''}
"#;

/// The number of section rules: `i < options.THEME_COLOR_LIMIT`.
fn limit(o: &StyleOptions) -> usize {
    let v = o.theme.get("THEME_COLOR_LIMIT");
    if v.is_nullish() {
        0
    } else {
        let n = v.to_num();
        if n.is_finite() && n > 0.0 {
            n.ceil() as usize
        } else {
            0
        }
    }
}

fn sections(o: &StyleOptions) -> String {
    let theme = o.theme.name.as_str();
    let look = o.look;
    let mut out = String::new();
    for i in 0..limit(o) {
        let i_js = i as i64;
        let neo_label = if theme == "redux" || theme == "redux-dark" {
            o.s("nodeBorder")
        } else {
            o.s(&format!(
                "cScaleLabel{}",
                if theme == "neutral" { 1 } else { i }
            ))
        };
        let sw = if look == "neo" {
            (10 - (i_js - 1) * 2).max(2)
        } else {
            17 - 3 * i_js
        };
        out.push_str(&fill_with(SECTION, &mut |expr| match expr {
            "i - 1" => (i_js - 1).to_string(),
            "options['cScale' + i]" => o.s(&format!("cScale{i}")),
            "options['cScaleLabel' + i]" => o.s(&format!("cScaleLabel{i}")),
            "options['cScaleInv' + i]" => o.s(&format!("cScaleInv{i}")),
            "sw" => sw.to_string(),
            "theme === 'redux' || theme === 'redux-dark' || theme === 'neutral' ? options.mainBkg : options['cScale' + i]" => {
                if matches!(theme, "redux" | "redux-dark" | "neutral") {
                    o.s("mainBkg")
                } else {
                    o.s(&format!("cScale{i}"))
                }
            }
            "theme === 'redux' || theme === 'redux-dark' ? options.nodeBorder : options['cScale' + i]" => {
                if matches!(theme, "redux" | "redux-dark") {
                    o.s("nodeBorder")
                } else {
                    o.s(&format!("cScale{i}"))
                }
            }
            "options.strokeWidth ?? 2" => match o.theme.get("strokeWidth") {
                v if v.is_nullish() => "2".into(),
                v => v.to_js_string(),
            },
            "theme?.includes('redux') || theme === 'neo-dark' ? options.nodeBorder : options['cScale' + i]" => {
                if theme.contains("redux") || theme == "neo-dark" {
                    o.s("nodeBorder")
                } else {
                    o.s(&format!("cScale{i}"))
                }
            }
            "neoLabel" => neo_label.clone(),
            e => panic!("unhandled mindmap style expression {e}"),
        }));
    }
    out
}

/// The diagram's own rules (`getStyles` of `styles.ts`).
pub(super) fn diagram_styles(o: &StyleOptions) -> String {
    let theme = o.theme.name.as_str();
    let svg_id = o.svg_id;
    let redux = theme.contains("redux");
    let neo_root_label = if redux {
        o.s("nodeBorder")
    } else {
        o.s(if theme == "neutral" {
            "cScaleLabel1"
        } else {
            "cScaleLabel0"
        })
    };
    let shadow = o.theme.get("dropShadow");
    let scoped_shadow = if shadow.truthy() {
        shadow.to_js_string().replacen(
            "url(#drop-shadow)",
            &format!("url({svg_id}-drop-shadow)"),
            1,
        )
    } else {
        "none".to_string()
    };
    fill_with(STYLES, &mut |expr| match expr {
        "genSections(options)" => sections(o),
        "options.git0" => o.s("git0"),
        "options.gitBranchLabel0" => o.s("gitBranchLabel0"),
        "theme?.includes('redux') ? options.nodeBorder : options.gitBranchLabel0" => {
            o.s(if redux {
                "nodeBorder"
            } else {
                "gitBranchLabel0"
            })
        }
        "scopedDropShadow" => scoped_shadow.clone(),
        "theme?.includes('redux') ? options.mainBkg : options.git0" => {
            o.s(if redux { "mainBkg" } else { "git0" })
        }
        "neoRootLabel" => neo_root_label.clone(),
        e if e.starts_with("options.useGradient") => {
            let main_bkg = o.theme.get("mainBkg");
            if o.theme.get("useGradient").truthy() && main_bkg.truthy() {
                let mut out = String::new();
                for i in 0..limit(o) {
                    out.push_str(&fill_with(GRADIENT, &mut |e| match e {
                        "i - 1" => (i as i64 - 1).to_string(),
                        "svgId" => svg_id.to_string(),
                        "mainBkg" => main_bkg.to_js_string(),
                        e => panic!("unhandled mindmap style expression {e}"),
                    }));
                }
                out
            } else {
                String::new()
            }
        }
        e => panic!("unhandled mindmap style expression {e}"),
    })
}
