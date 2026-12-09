//! Mermaid 12.3's Cynefin renderer (`cynefinRenderer.ts`,
//! `cynefinBoundaries.ts`) and stylesheet (`styles.ts`).

use super::{Cynefin, Domain};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::text::arial_bbox_width;
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// `styles.ts`, as Mermaid writes it.
const STYLES: &str = r#"
	.cynefinDomain {
		stroke: none;
	}
	.cynefinDomainLabel {
		font-size: ${t.domainFontSize}px;
		font-weight: bold;
		fill: ${t.labelColor};
	}
	.cynefinSubtitle {
		font-size: ${t.itemFontSize - 1}px;
		fill: ${t.textColor};
		font-style: italic;
	}
	.cynefinItem {
		fill-opacity: 0.95;
		stroke: ${t.boundaryColor};
		stroke-width: 1;
	}
	.cynefinItemText {
		font-size: ${t.itemFontSize}px;
		fill: ${t.textColor};
	}
	.cynefinItemOverflow {
		fill-opacity: 0.6;
		stroke: ${t.boundaryColor};
		stroke-width: 1;
		stroke-dasharray: 3 2;
	}
	.cynefinBoundary {
		stroke: ${t.boundaryColor};
		stroke-width: ${t.boundaryWidth};
		stroke-dasharray: 6 3;
	}
	.cynefinCliff {
		stroke: ${t.cliffColor};
		stroke-width: ${t.cliffWidth};
	}
	.cynefinConfusion {
		stroke: ${t.boundaryColor};
		stroke-width: 1.5;
		stroke-dasharray: 4 2;
	}
	.cynefinArrowLine {
		stroke: ${t.arrowColor};
		stroke-width: ${t.arrowWidth};
		fill: none;
	}
	.cynefinArrowHead {
		fill: ${t.arrowColor};
		stroke: none;
	}
	.cynefinArrowLabel {
		font-size: ${t.itemFontSize - 1}px;
		fill: ${t.textColor};
	}
	.cynefinTitle {
		font-size: ${t.domainFontSize + 2}px;
		font-weight: bold;
		fill: ${t.labelColor};
	}
	"#;

const QUADRANTS: [Domain; 4] = [
    Domain::Complex,
    Domain::Complicated,
    Domain::Chaotic,
    Domain::Clear,
];
const ALL_DOMAINS: [Domain; 5] = [
    Domain::Complex,
    Domain::Complicated,
    Domain::Chaotic,
    Domain::Clear,
    Domain::Confusion,
];
const MAX_CONFUSION_ITEMS: usize = 3;
const ITEM_HEIGHT: f64 = 26.0;
const ITEM_PADDING_X: f64 = 10.0;

impl Domain {
    fn label(self) -> &'static str {
        match self {
            Domain::Complex => "Complex",
            Domain::Complicated => "Complicated",
            Domain::Chaotic => "Chaotic",
            Domain::Clear => "Clear",
            Domain::Confusion => "Confusion",
        }
    }

    /// `DOMAIN_META`: the decision model and the practice type.
    fn meta(self) -> (&'static str, &'static str) {
        match self {
            Domain::Complex => (
                "Probe \u{2192} Sense \u{2192} Respond",
                "Emergent Practices",
            ),
            Domain::Complicated => ("Sense \u{2192} Analyse \u{2192} Respond", "Good Practices"),
            Domain::Clear => (
                "Sense \u{2192} Categorise \u{2192} Respond",
                "Best Practices",
            ),
            Domain::Chaotic => ("Act \u{2192} Sense \u{2192} Respond", "Novel Practices"),
            Domain::Confusion => ("", "Disorder"),
        }
    }

    fn bg_key(self) -> &'static str {
        match self {
            Domain::Complex => "complexBg",
            Domain::Complicated => "complicatedBg",
            Domain::Chaotic => "chaoticBg",
            Domain::Clear => "clearBg",
            Domain::Confusion => "confusionBg",
        }
    }
}

/// `getDomainLayouts`.
#[derive(Clone, Copy)]
struct Layout {
    cx: f64,
    cy: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn layout(domain: Domain, width: f64, height: f64) -> Layout {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let l = |cx, cy, x, y, w, h| Layout { cx, cy, x, y, w, h };
    match domain {
        Domain::Complex => l(hw / 2.0, hh / 2.0, 0.0, 0.0, hw, hh),
        Domain::Complicated => l(hw + hw / 2.0, hh / 2.0, hw, 0.0, hw, hh),
        Domain::Chaotic => l(hw / 2.0, hh + hh / 2.0, 0.0, hh, hw, hh),
        Domain::Clear => l(hw + hw / 2.0, hh + hh / 2.0, hw, hh, hw, hh),
        Domain::Confusion => l(hw, hh, hw * 0.7, hh * 0.7, hw * 0.6, hh * 0.6),
    }
}

/// The resolved `themeVariables.cynefin` block: the diagram's theme merged
/// over the default theme's (`cleanAndMerge(getThemeVariables(), ...)`), so
/// themes without a Cynefin block fall back to the default one.
struct CynefinTheme {
    current: V,
    fallback: V,
}

impl CynefinTheme {
    fn get(&self, key: &str) -> V {
        match self.current.get(key) {
            V::Undef => self.fallback.get(key),
            v => v,
        }
    }

    fn s(&self, key: &str) -> String {
        self.get(key).to_js_string()
    }
}

/// Renders a Cynefin diagram to SVG, as Mermaid 12.3's Cynefin renderer.
pub fn render(chart: &Cynefin, options: &RenderOptions) -> String {
    let cfg = &chart.config;
    let raw = cfg.raw.as_ref();
    let field = |key: &str| raw.and_then(|r| r.path(&format!("cynefin.{key}")));
    let number = |key: &str, default: f64| field(key).and_then(Value::as_f64).unwrap_or(default);
    let width = number("width", 800.0);
    let height = number("height", 600.0);
    let padding = number("padding", 40.0);
    let amplitude = number("boundaryAmplitude", 8.0);
    let show_descriptions = field("showDomainDescriptions")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let use_max_width = field("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let id = options.id_prefix.as_str();
    let seed = match field("seed") {
        Some(Value::Num(n)) if n.is_finite() && *n != 0.0 => *n,
        _ => f64::from(hash_string(id)),
    };

    let theme = Theme::resolve(cfg, "cynefin");
    let fallback = Theme::compute("default", None)
        .map(|t| t.get("cynefin"))
        .unwrap_or(V::Undef);
    let t = CynefinTheme {
        current: theme.get("cynefin"),
        fallback,
    };
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: cfg.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let diagram_css = fill_with(STYLES, &mut |expr| {
        let expr = expr.strip_prefix("t.").unwrap_or(expr);
        if let Some(key) = expr.strip_suffix(" - 1") {
            js_num(t.get(key).to_num() - 1.0)
        } else if let Some(key) = expr.strip_suffix(" + 2") {
            match t.get(key) {
                V::Num(n) => js_num(n + 2.0),
                V::Bool(_) | V::Null | V::Undef => js_num(t.get(key).to_num() + 2.0),
                v => format!("{}2", v.to_js_string()),
            }
        } else {
            t.s(expr)
        }
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(cfg));
    let bg = |domain: Domain| t.s(domain.bg_key());

    let total_width = width + padding * 2.0;
    let total_height = height + padding * 2.0;
    let mut dom = doc::root(id);
    doc::configure_size(
        &mut dom,
        js_num(total_height),
        js_num(total_width),
        use_max_width,
    );
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(total_width), js_num(total_height)),
    );
    if let Some(title) = chart.acc_title.as_deref().filter(|s| !s.is_empty()) {
        let n = dom.append(Dom::ROOT, "title");
        dom.text(n, title.to_string());
    }
    if let Some(desc) = chart.acc_description.as_deref().filter(|s| !s.is_empty()) {
        let n = dom.append(Dom::ROOT, "desc");
        dom.text(n, desc.to_string());
    }
    let root = dom.append(Dom::ROOT, "g");
    dom.attr(
        root,
        "transform",
        format!("translate({}, {})", js_num(padding), js_num(padding)),
    );

    // 1. Domain background rectangles.
    let backgrounds = dom.append(root, "g");
    dom.attr(backgrounds, "class", "cynefin-backgrounds");
    for domain in QUADRANTS {
        let l = layout(domain, width, height);
        let r = dom.append(backgrounds, "rect");
        dom.attr(r, "class", "cynefinDomain")
            .num(r, "x", l.x)
            .num(r, "y", l.y)
            .num(r, "width", l.w)
            .num(r, "height", l.h)
            .attr(r, "fill", bg(domain))
            .attr(r, "fill-opacity", "0.4")
            .attr(r, "stroke", "none");
    }

    // 2-3. Wavy boundaries and the cliff.
    let boundaries = dom.append(root, "g");
    dom.attr(boundaries, "class", "cynefin-boundaries");
    for (class, d) in [
        ("cynefinBoundary", fold_path(width, height, seed, amplitude)),
        (
            "cynefinBoundary",
            horizontal_boundary(width, height, seed + 100.0, amplitude),
        ),
        ("cynefinCliff", cliff_path(width, height)),
    ] {
        let p = dom.append(boundaries, "path");
        dom.attr(p, "class", class)
            .attr(p, "d", d)
            .attr(p, "fill", "none");
    }

    // 4. Confusion ellipse.
    let p = dom.append(root, "path");
    dom.attr(p, "class", "cynefinConfusion")
        .attr(
            p,
            "d",
            confusion_path(width / 2.0, height / 2.0, width * 0.15, height * 0.15),
        )
        .attr(p, "fill", bg(Domain::Confusion))
        .attr(p, "fill-opacity", "0.5");

    let text = |dom: &mut Dom, parent, class: &'static str, x: f64, y: f64, s: &str| {
        let n = dom.append(parent, "text");
        dom.attr(n, "class", class)
            .num(n, "x", x)
            .num(n, "y", y)
            .attr(n, "text-anchor", "middle")
            .attr(n, "dominant-baseline", "middle")
            .text(n, s.to_string());
    };

    // 5. Domain name labels.
    let labels = dom.append(root, "g");
    dom.attr(labels, "class", "cynefin-labels");
    for domain in QUADRANTS {
        let l = layout(domain, width, height);
        let y = if show_descriptions { l.cy - 30.0 } else { l.cy };
        text(
            &mut dom,
            labels,
            "cynefinDomainLabel",
            l.cx,
            y,
            domain.label(),
        );
    }
    let y = if show_descriptions {
        height / 2.0 - 10.0
    } else {
        height / 2.0
    };
    text(
        &mut dom,
        labels,
        "cynefinDomainLabel",
        width / 2.0,
        y,
        "Confusion",
    );

    // 6. Domain description subtitles.
    if show_descriptions {
        let subtitles = dom.append(root, "g");
        dom.attr(subtitles, "class", "cynefin-subtitles");
        for domain in QUADRANTS {
            let l = layout(domain, width, height);
            let (model, practice) = domain.meta();
            text(
                &mut dom,
                subtitles,
                "cynefinSubtitle",
                l.cx,
                l.cy - 10.0,
                model,
            );
            text(
                &mut dom,
                subtitles,
                "cynefinSubtitle",
                l.cx,
                l.cy + 5.0,
                practice,
            );
        }
        text(
            &mut dom,
            subtitles,
            "cynefinSubtitle",
            width / 2.0,
            height / 2.0 + 8.0,
            Domain::Confusion.meta().1,
        );
    }

    // 7. Items as text badges.
    let items_group = dom.append(root, "g");
    dom.attr(items_group, "class", "cynefin-items");
    let item_font_size = t.get("itemFontSize").to_num();
    for domain in ALL_DOMAINS {
        let Some(items) = chart.domains.get(&domain).filter(|i| !i.is_empty()) else {
            continue;
        };
        let l = layout(domain, width, height);
        let is_confusion = domain == Domain::Confusion;
        let (shown, overflow) = if is_confusion && items.len() > MAX_CONFUSION_ITEMS {
            (
                &items[..MAX_CONFUSION_ITEMS],
                items.len() - MAX_CONFUSION_ITEMS,
            )
        } else {
            (&items[..], 0)
        };
        let start_y = if is_confusion {
            l.cy + if show_descriptions { 22.0 } else { 14.0 }
        } else {
            l.cy + if show_descriptions { 25.0 } else { 15.0 }
        };
        let fill = bg(domain);
        let badge = |dom: &mut Dom, label: &str, y: f64, overflow: bool| {
            let g = dom.append(items_group, "g");
            let te = dom.append(g, "text");
            dom.attr(te, "class", "cynefinItemText")
                .num(te, "x", 0.0)
                .num(te, "y", ITEM_HEIGHT / 2.0)
                .attr(te, "text-anchor", "middle")
                .attr(te, "dominant-baseline", "central")
                .text(te, label.to_string());
            let measured = arial_bbox_width(label, item_font_size);
            let measured = if measured > 0.0 {
                measured
            } else {
                (label.encode_utf16().count() * 7) as f64
            };
            let badge_width = measured + ITEM_PADDING_X * 2.0;
            let item_x = l.cx - badge_width / 2.0;
            dom.attr(
                g,
                "transform",
                format!("translate({}, {})", js_num(item_x), js_num(y)),
            );
            let r = dom.prepend(g, "rect");
            dom.attr(
                r,
                "class",
                if overflow {
                    "cynefinItemOverflow"
                } else {
                    "cynefinItem"
                },
            )
            .num(r, "x", 0.0)
            .num(r, "y", 0.0)
            .num(r, "width", badge_width)
            .num(r, "height", ITEM_HEIGHT)
            .num(r, "rx", 4.0)
            .num(r, "ry", 4.0)
            .attr(r, "fill", fill.clone())
            .attr(r, "fill-opacity", if overflow { "0.6" } else { "0.95" });
            dom.num(te, "x", badge_width / 2.0)
                .num(te, "y", ITEM_HEIGHT / 2.0);
        };
        for (idx, item) in shown.iter().enumerate() {
            let y = start_y + idx as f64 * (ITEM_HEIGHT + 4.0);
            badge(&mut dom, item, y, false);
        }
        if overflow > 0 {
            let y = start_y + shown.len() as f64 * (ITEM_HEIGHT + 4.0);
            badge(&mut dom, &format!("+{overflow} more"), y, true);
        }
    }

    // 8. Transition arrows between domain centers.
    if !chart.transitions.is_empty() {
        let defs = dom.append(Dom::ROOT, "defs");
        let marker_id = format!("cynefin-arrow-{id}");
        let marker = dom.append(defs, "marker");
        dom.attr(marker, "id", marker_id.clone())
            .attr(marker, "viewBox", "0 0 10 10")
            .attr(marker, "refX", "9")
            .attr(marker, "refY", "5")
            .attr(marker, "markerWidth", "6")
            .attr(marker, "markerHeight", "6")
            .attr(marker, "orient", "auto-start-reverse");
        let head = dom.append(marker, "path");
        dom.attr(head, "d", "M 0 0 L 10 5 L 0 10 z")
            .attr(head, "class", "cynefinArrowHead");
        let arrows = dom.append(root, "g");
        dom.attr(arrows, "class", "cynefin-arrows");
        for transition in &chart.transitions {
            if transition.from == transition.to {
                continue;
            }
            let from = layout(transition.from, width, height);
            let to = layout(transition.to, width, height);
            let (x1, y1, x2, y2) = (from.cx, from.cy, to.cx, to.cy);
            let mx = (x1 + x2) / 2.0;
            let my = (y1 + y2) / 2.0;
            let dx = x2 - x1;
            let dy = y2 - y1;
            let len = (dx * dx + dy * dy).sqrt();
            let offset = len * 0.15;
            let nx = -dy / len;
            let ny = dx / len;
            let cpx = mx + nx * offset;
            let cpy = my + ny * offset;
            let p = dom.append(arrows, "path");
            dom.attr(p, "class", "cynefinArrowLine")
                .attr(
                    p,
                    "d",
                    format!(
                        "M{},{} Q{},{} {},{}",
                        js_num(x1),
                        js_num(y1),
                        js_num(cpx),
                        js_num(cpy),
                        js_num(x2),
                        js_num(y2)
                    ),
                )
                .attr(p, "fill", "none")
                .attr(p, "marker-end", format!("url(#{marker_id})"));
            if let Some(label) = transition.label.as_deref().filter(|l| !l.is_empty()) {
                let n = dom.append(arrows, "text");
                dom.attr(n, "class", "cynefinArrowLabel")
                    .num(n, "x", cpx)
                    .num(n, "y", cpy - 6.0)
                    .attr(n, "text-anchor", "middle")
                    .attr(n, "dominant-baseline", "auto")
                    .text(n, label.to_string());
            }
        }
    }

    if let Some(title) = chart.title.as_deref().filter(|s| !s.is_empty()) {
        text(
            &mut dom,
            root,
            "cynefinTitle",
            width / 2.0,
            -padding / 2.0,
            title,
        );
    }

    doc::finish(
        dom,
        id,
        "cynefin",
        chart.acc_title.as_deref(),
        chart.acc_description.as_deref(),
        css,
    )
}

/// JavaScript `ToInt32`.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
}

/// `seededRandom` (mulberry32).
fn seeded_random(seed: f64) -> f64 {
    let mut t = (to_int32(seed) as u32).wrapping_add(0x6d2b_79f5);
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    f64::from(t ^ (t >> 14)) / 4_294_967_296.0
}

/// `hashString`.
fn hash_string(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |hash, ch| {
        hash.wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(ch))
    })
}

/// `generateFoldPath`.
fn fold_path(width: f64, height: f64, seed: f64, amplitude: f64) -> String {
    let cx = width / 2.0;
    let seg_height = height / 7.0;
    let points: Vec<(f64, f64)> = (0..=7)
        .map(|i| {
            let jitter = seeded_random(seed + f64::from(i) * 17.0) * amplitude * 2.0 - amplitude;
            (cx + jitter, f64::from(i) * seg_height)
        })
        .collect();
    let mut d = format!("M{},{}", js_num(points[0].0), js_num(points[0].1));
    for i in 0..7 {
        let (p0, p1) = (points[i], points[i + 1]);
        let mid_y = (p0.1 + p1.1) / 2.0;
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let offset = amplitude * 1.5 * dir * seeded_random(seed + i as f64 * 31.0 + 7.0);
        d += &format!(
            " C{},{} {},{} {},{}",
            js_num(p0.0 + offset),
            js_num(mid_y),
            js_num(p1.0 - offset),
            js_num(mid_y),
            js_num(p1.0),
            js_num(p1.1)
        );
    }
    d
}

/// `generateHorizontalBoundary`.
fn horizontal_boundary(width: f64, height: f64, seed: f64, amplitude: f64) -> String {
    let cy = height / 2.0;
    let seg_width = width / 7.0;
    let points: Vec<(f64, f64)> = (0..=7)
        .map(|i| {
            let jitter = seeded_random(seed + f64::from(i) * 23.0) * amplitude * 2.0 - amplitude;
            (f64::from(i) * seg_width, cy + jitter)
        })
        .collect();
    let mut d = format!("M{},{}", js_num(points[0].0), js_num(points[0].1));
    for i in 0..7 {
        let (p0, p1) = (points[i], points[i + 1]);
        let mid_x = (p0.0 + p1.0) / 2.0;
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let offset = amplitude * 1.5 * dir * seeded_random(seed + i as f64 * 37.0 + 11.0);
        d += &format!(
            " C{},{} {},{} {},{}",
            js_num(mid_x),
            js_num(p0.1 + offset),
            js_num(mid_x),
            js_num(p1.1 - offset),
            js_num(p1.0),
            js_num(p1.1)
        );
    }
    d
}

/// `generateCliffPath`.
fn cliff_path(width: f64, height: f64) -> String {
    let cx = width / 2.0;
    let top = height * 0.5;
    let bottom = height;
    let a = width * 0.03;
    let at = |f: f64| js_num(top + (bottom - top) * f);
    [
        format!("M{},{}", js_num(cx), js_num(top)),
        format!("C{},{}", js_num(cx + a), at(0.2)),
        format!("{},{}", js_num(cx - a * 1.5), at(0.55)),
        format!("{},{}", js_num(cx + a * 0.5), at(0.75)),
        format!("C{},{}", js_num(cx - a), at(0.85)),
        format!("{},{}", js_num(cx + a * 0.3), at(0.95)),
        format!("{},{}", js_num(cx), js_num(bottom)),
    ]
    .join(" ")
}

/// `generateConfusionPath`.
fn confusion_path(cx: f64, cy: f64, rx: f64, ry: f64) -> String {
    format!(
        "M{},{} A{},{} 0 1,1 {},{} A{},{} 0 1,1 {},{} Z",
        js_num(cx - rx),
        js_num(cy),
        js_num(rx),
        js_num(ry),
        js_num(cx + rx),
        js_num(cy),
        js_num(rx),
        js_num(ry),
        js_num(cx - rx),
        js_num(cy)
    )
}
