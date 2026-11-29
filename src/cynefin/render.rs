use super::{Cynefin, Domain};
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::trebuchet_width;
use crate::RenderOptions;
use std::fmt::Write;

const DOMAINS: [Domain; 5] = [
    Domain::Complex,
    Domain::Complicated,
    Domain::Chaotic,
    Domain::Clear,
    Domain::Confusion,
];
const NAMES: [&str; 5] = ["Complex", "Complicated", "Chaotic", "Clear", "Confusion"];
const MODELS: [&str; 4] = [
    "Probe → Sense → Respond",
    "Sense → Analyse → Respond",
    "Act → Sense → Respond",
    "Sense → Categorise → Respond",
];
const PRACTICES: [&str; 5] = [
    "Emergent Practices",
    "Good Practices",
    "Novel Practices",
    "Best Practices",
    "Disorder",
];

struct Style<'a> {
    backgrounds: [&'a str; 5],
    boundary: &'a str,
    cliff: &'a str,
    arrow: &'a str,
    text: &'a str,
    label: &'a str,
    item_size: f64,
    domain_size: f64,
    boundary_width: f64,
    cliff_width: f64,
    arrow_width: f64,
}

/// Draws all five domains, items, and transitions.
pub fn render(chart: &Cynefin, options: &RenderOptions) -> String {
    let cfg = &chart.config;
    let field = |key| cfg.lookup("cynefin", key);
    let number = |key, default| {
        field(key)
            .and_then(Value::as_f64)
            .filter(|v| (0.0..=100_000.0).contains(v))
            .unwrap_or(default)
    };
    let width = number("width", 800.0).max(1.0);
    let height = number("height", 600.0).max(1.0);
    let padding = number("padding", 40.0);
    let amplitude = number("boundaryAmplitude", 8.0);
    let desc = field("showDomainDescriptions")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let responsive = field("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let configured_seed = field("seed")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v != 0.0);
    let seed = configured_seed.map_or_else(
        || {
            options
                .id_prefix
                .encode_utf16()
                .fold(0u32, |a, v| a.wrapping_mul(31).wrapping_add(u32::from(v)))
        },
        |seed| seed.trunc().rem_euclid(4_294_967_296.0) as u32,
    );
    let vars = cfg.raw.as_ref().and_then(|raw| raw.get("themeVariables"));
    let vars_cynefin = vars.and_then(|vars| vars.get("cynefin"));
    let color = |key, default| {
        vars_cynefin
            .and_then(|vars| vars.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let size = |key, default| {
        vars_cynefin
            .and_then(|vars| vars.get(key))
            .and_then(Value::as_f64)
            .filter(|v| (1.0..=1000.0).contains(v))
            .unwrap_or(default)
    };
    let palette = match cfg.theme.as_deref() {
        Some("forest") => (
            ["#C8E6C9", "#DCEDC8", "#FFE0B2", "#FFF9C4", "#D7CCC8"],
            "#008000",
            "#8B4513",
            "#000000",
            "#321b67",
        ),
        Some("dark" | "neo-dark" | "redux-dark" | "redux-dark-color") => (
            ["#1B5E20", "#0D47A1", "#BF360C", "#F57F17", "#4A148C"],
            "#d3d3d3",
            "#FF6B6B",
            "#ccc",
            "#e0dfdf",
        ),
        Some("neutral") => (
            ["#E8F5E9", "#E3F2FD", "#FBE9E7", "#FFF8E1", "#F3E5F5"],
            "#666",
            "#8B0000",
            "#000000",
            "#111111",
        ),
        _ => (
            ["#E8F5E9", "#E3F2FD", "#FBE9E7", "#FFF8E1", "#F3E5F5"],
            "#333333",
            "#8B0000",
            "#333",
            "#131300",
        ),
    };
    let style = Style {
        backgrounds: std::array::from_fn(|i| {
            color(
                [
                    "complexBg",
                    "complicatedBg",
                    "chaoticBg",
                    "clearBg",
                    "confusionBg",
                ][i],
                palette.0[i],
            )
        }),
        boundary: color("boundaryColor", palette.1),
        cliff: color("cliffColor", palette.2),
        arrow: color("arrowColor", palette.1),
        text: color("textColor", palette.3),
        label: color("labelColor", palette.4),
        item_size: size("itemFontSize", 12.0),
        domain_size: size("domainFontSize", 16.0),
        boundary_width: size("boundaryWidth", 2.0),
        cliff_width: size("cliffWidth", 4.0),
        arrow_width: size("arrowWidth", 2.0),
    };
    let font = vars
        .and_then(|v| v.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let id: String = options
        .id_prefix
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let marker = format!("cynefin-arrow-{id}");
    let total_w = width + 2.0 * padding;
    let total_h = height + 2.0 * padding;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" viewBox="0 0 {} {}" role="graphics-document document" aria-roledescription="cynefin" font-family="{}""#,
        esc(&options.id_prefix),
        num(total_w),
        num(total_h),
        esc(font)
    );
    if responsive {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            num(total_w)
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            num(total_w),
            num(total_h)
        );
    }
    svg.push('>');
    if let Some(title) = &chart.acc_title {
        let _ = write!(svg, "<title>{}</title>", esc(title));
    }
    if let Some(desc) = &chart.acc_description {
        let _ = write!(svg, "<desc>{}</desc>", esc(desc));
    }
    let _ = write!(
        svg,
        r#"<g transform="translate({}, {})"><g class="cynefin-backgrounds">"#,
        num(padding),
        num(padding)
    );
    let half_w = width / 2.0;
    let half_h = height / 2.0;
    let left = half_w / 2.0;
    let top = half_h / 2.0;
    let centers = [
        [left, top],
        [3.0 * left, top],
        [left, 3.0 * top],
        [3.0 * left, 3.0 * top],
        [half_w, half_h],
    ];
    for (i, bg) in style.backgrounds.iter().take(4).enumerate() {
        let x = if i % 2 == 0 { 0.0 } else { half_w };
        let y = if i < 2 { 0.0 } else { half_h };
        let _ = write!(
            svg,
            r#"<rect class="cynefinDomain" x="{}" y="{}" width="{}" height="{}" fill="{}" fill-opacity="0.4" stroke="none"/>"#,
            num(x),
            num(y),
            num(half_w),
            num(half_h),
            esc(bg)
        );
    }
    svg.push_str(r#"</g><g class="cynefin-boundaries">"#);
    for vertical in [true, false] {
        let path = wiggle(width, height, amplitude, seed, vertical);
        let _ = write!(
            svg,
            r#"<path class="cynefinBoundary" d="{path}" fill="none" stroke="{}" stroke-width="{}" stroke-dasharray="6 3"/>"#,
            esc(style.boundary),
            num(style.boundary_width)
        );
    }
    let rise = width * 0.03;
    let _ = write!(
        svg,
        r#"<path class="cynefinCliff" d="M{},{} C{},{} {},{} {},{} C{},{} {},{} {},{}" fill="none" stroke="{}" stroke-width="{}"/>"#,
        num(half_w),
        num(half_h),
        num(half_w + rise),
        num(1.2 * half_h),
        num(half_w - 1.5 * rise),
        num(1.55 * half_h),
        num(half_w + 0.5 * rise),
        num(1.75 * half_h),
        num(half_w - rise),
        num(1.85 * half_h),
        num(half_w + 0.3 * rise),
        num(1.95 * half_h),
        num(half_w),
        num(height),
        esc(style.cliff),
        num(style.cliff_width)
    );
    let _ = write!(
        svg,
        r#"</g><ellipse class="cynefinConfusion" cx="{}" cy="{}" rx="{}" ry="{}" fill="{}" fill-opacity="0.5" stroke="{}" stroke-width="1.5" stroke-dasharray="4 2"/>"#,
        num(half_w),
        num(half_h),
        num(width * 0.15),
        num(height * 0.15),
        esc(style.backgrounds[4]),
        esc(style.boundary)
    );
    svg.push_str(r#"<g class="cynefin-labels">"#);
    for (i, [x, y]) in centers.into_iter().enumerate() {
        let y = if desc {
            y - if i == 4 { 10.0 } else { 30.0 }
        } else {
            y
        };
        text(
            &mut svg,
            "cynefinDomainLabel",
            NAMES[i],
            [x, y],
            style.domain_size,
            style.label,
            r#" font-weight="bold""#,
        );
    }
    svg.push_str("</g>");
    if desc {
        svg.push_str(r#"<g class="cynefin-subtitles">"#);
        for (i, [x, y]) in centers.into_iter().enumerate() {
            let size = style.item_size - 1.0;
            if i < 4 {
                text(
                    &mut svg,
                    "cynefinSubtitle",
                    MODELS[i],
                    [x, y - 10.0],
                    size,
                    style.text,
                    r#" font-style="italic""#,
                );
            }
            text(
                &mut svg,
                "cynefinSubtitle",
                PRACTICES[i],
                [x, y + if i == 4 { 8.0 } else { 5.0 }],
                size,
                style.text,
                r#" font-style="italic""#,
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str(r#"<g class="cynefin-items">"#);
    for (i, domain) in DOMAINS.into_iter().enumerate() {
        let Some(items) = chart.domains.get(&domain) else {
            continue;
        };
        let [x, y] = centers[i];
        let y = y + match (i == 4, desc) {
            (true, true) => 22.0,
            (true, false) => 14.0,
            (false, true) => 25.0,
            (false, false) => 15.0,
        };
        let max = if i == 4 { 3 } else { usize::MAX };
        for (row, item) in items.iter().take(max).enumerate() {
            badge(&mut svg, item, [x, y + 30.0 * row as f64], i, &style, false);
        }
        if items.len() > max {
            badge(
                &mut svg,
                &format!("+{} more", items.len() - max),
                [x, y + 30.0 * max as f64],
                i,
                &style,
                true,
            );
        }
    }
    svg.push_str("</g>");
    if !chart.transitions.is_empty() {
        let _ = write!(
            svg,
            r#"<defs><marker id="{marker}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path class="cynefinArrowHead" d="M0 0 L10 5 L0 10 Z" fill="{}"/></marker></defs><g class="cynefin-arrows">"#,
            esc(style.arrow)
        );
        for transition in &chart.transitions {
            if transition.from == transition.to {
                continue;
            }
            let [x1, y1] = centers[transition.from as usize];
            let [x2, y2] = centers[transition.to as usize];
            let dx = x2 - x1;
            let dy = y2 - y1;
            let cx = (x1 + x2) / 2.0 - dy * 0.15;
            let cy = (y1 + y2) / 2.0 + dx * 0.15;
            let _ = write!(
                svg,
                r#"<path class="cynefinArrowLine" d="M{},{} Q{},{} {},{}" fill="none" stroke="{}" stroke-width="{}" marker-end="url(#{marker})"/>"#,
                num(x1),
                num(y1),
                num(cx),
                num(cy),
                num(x2),
                num(y2),
                esc(style.arrow),
                num(style.arrow_width)
            );
            if let Some(label) = &transition.label {
                text(
                    &mut svg,
                    "cynefinArrowLabel",
                    label,
                    [cx, cy - 6.0],
                    style.item_size - 1.0,
                    style.text,
                    "",
                );
            }
        }
        svg.push_str("</g>");
    }
    if let Some(title) = &chart.title {
        text(
            &mut svg,
            "cynefinTitle",
            title,
            [half_w, -padding / 2.0],
            style.domain_size + 2.0,
            style.label,
            r#" font-weight="bold""#,
        );
    }
    svg.push_str("</g></svg>");
    svg
}

fn text(
    svg: &mut String,
    class: &str,
    label: &str,
    [x, y]: [f64; 2],
    size: f64,
    color: &str,
    attrs: &str,
) {
    let baseline = if class == "cynefinArrowLabel" {
        "auto"
    } else {
        "middle"
    };
    let _ = write!(
        svg,
        r#"<text class="{class}" x="{}" y="{}" text-anchor="middle" dominant-baseline="{baseline}" font-size="{}" fill="{}"{attrs}>{}</text>"#,
        num(x),
        num(y),
        num(size),
        esc(color),
        esc(label)
    );
}

fn badge(
    svg: &mut String,
    label: &str,
    [x, y]: [f64; 2],
    domain: usize,
    style: &Style<'_>,
    overflow: bool,
) {
    let width = trebuchet_width(label, style.item_size) + 20.0;
    let class = if overflow {
        "cynefinItemOverflow"
    } else {
        "cynefinItem"
    };
    let opacity = if overflow { "0.6" } else { "0.95" };
    let dash = if overflow {
        r#" stroke-dasharray="3 2""#
    } else {
        ""
    };
    let _ = write!(
        svg,
        r#"<g transform="translate({}, {})"><rect class="{class}" width="{}" height="26" rx="4" ry="4" fill="{}" fill-opacity="{opacity}" stroke="{}"{dash}/>"#,
        num(x - width / 2.0),
        num(y),
        num(width),
        esc(style.backgrounds[domain]),
        esc(style.boundary)
    );
    text(
        svg,
        "cynefinItemText",
        label,
        [width / 2.0, 13.0],
        style.item_size,
        style.text,
        "",
    );
    svg.push_str("</g>");
}

fn wiggle(width: f64, height: f64, amplitude: f64, seed: u32, vertical: bool) -> String {
    let (mid, span, seed, step, control_step, control_offset) = if vertical {
        (width / 2.0, height, seed, 17, 31, 7)
    } else {
        (height / 2.0, width, seed.wrapping_add(100), 23, 37, 11)
    };
    let point = |i: u32| {
        let fixed = span * f64::from(i) / 7.0;
        let wave = mid + (random(seed.wrapping_add(i * step)) * 2.0 - 1.0) * amplitude;
        (fixed, wave)
    };
    let svg_point = |(fixed, wave): (f64, f64)| {
        if vertical {
            format!("{},{}", num(wave), num(fixed))
        } else {
            format!("{},{}", num(fixed), num(wave))
        }
    };
    let mut d = format!("M{}", svg_point(point(0)));
    for i in 0..7 {
        let (start, a) = point(i);
        let (end, b) = point(i + 1);
        let polarity = if i % 2 == 0 { 1.0 } else { -1.0 };
        let offset = amplitude
            * 1.5
            * polarity
            * random(seed.wrapping_add(i * control_step + control_offset));
        let fixed = (start + end) / 2.0;
        let _ = write!(
            d,
            " C{} {} {}",
            svg_point((fixed, a + offset)),
            svg_point((fixed, b - offset)),
            svg_point((end, b))
        );
    }
    d
}

fn random(seed: u32) -> f64 {
    let mut x = seed.wrapping_add(0x6d2b_79f5);
    x = (x ^ (x >> 15)).wrapping_mul(x | 1);
    x ^= x.wrapping_add((x ^ (x >> 7)).wrapping_mul(x | 61));
    f64::from(x ^ (x >> 14)) / 4_294_967_296.0
}
