//! Mermaid 12.3's architecture renderer (`architectureRenderer.ts` and
//! `svgDraw.ts`): services, junctions, edges and groups drawn at the
//! positions of the cytoscape/fcose layout, then `setupGraphViewbox` with
//! the bounding box Chromium's `getBBox()` reports.

use super::{icons, layout, Architecture, Direction, Icon};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::arial_bbox_metrics;
use crate::theme::Theme;
use crate::RenderOptions;

/// `architectureStyles.ts`.
const STYLES: &str = r#"
  .edge {
    stroke-width: ${options.archEdgeWidth};
    stroke: ${options.archEdgeColor};
    fill: none;
  }

  .arrow {
    fill: ${options.archEdgeArrowColor};
  }

  .node-bkg {
    fill: none;
    stroke: ${options.archGroupBorderColor};
    stroke-width: ${options.archGroupBorderWidth};
    stroke-dasharray: 8;
  }
  .node-icon-text {
    display: flex;
    align-items: center;
  }

  .node-icon-text > div {
    color: #fff;
    margin: 1px;
    height: fit-content;
    text-align: center;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
  }
"#;

/// The prefix `replaceIDs` makes from the clock and `Math.random()`; any
/// fixed value stands in for it.
const ICONIFY_PREFIX: &str = "IconifyId19c1f0a2b3c4d5e6";

/// Font size of the label text, from the `#id` rule of the stylesheet.
const TEXT_SIZE: f64 = 16.0;

/// Renders an architecture diagram like Mermaid 12.3.
pub fn render(chart: &Architecture, options: &RenderOptions) -> String {
    let config = &chart.config;
    let setting = |key: &str| {
        config
            .raw
            .as_ref()
            .and_then(|r| r.path(&format!("architecture.{key}")))
    };
    let num = |key: &str, default: f64| setting(key).and_then(Value::as_f64).unwrap_or(default);
    let settings = layout::Settings {
        padding: num("padding", 40.0),
        icon_size: num("iconSize", 80.0),
        font_size: num("fontSize", 16.0),
        ideal_edge_length_multiplier: num("idealEdgeLengthMultiplier", 1.5),
        edge_elasticity: num("edgeElasticity", 0.45),
        num_iter: num("numIter", 2500.0),
        seed: num("seed", 1.0),
    };
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let theme = Theme::resolve(config, "architecture");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &fill(STYLES, &style_options, &mut |_| String::new()),
        &user_styles(config),
    );

    let mut dom = doc::root(id);
    let mut r = Renderer {
        dom: &mut dom,
        id,
        settings,
        icon_ids: 0,
    };
    r.draw(chart, use_max_width);
    doc::finish(
        dom,
        id,
        "architecture",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

struct Renderer<'a> {
    dom: &'a mut Dom,
    id: &'a str,
    settings: layout::Settings,
    /// `replaceIDs`'s counter.
    icon_ids: usize,
}

impl Renderer<'_> {
    fn draw(&mut self, chart: &Architecture, use_max_width: bool) {
        let s = self.settings;
        let icon_size = s.icon_size;
        let edges_el = self.dom.append(Dom::ROOT, "g");
        self.dom.attr(edges_el, "class", "architecture-edges");
        let services_el = self.dom.append(Dom::ROOT, "g");
        self.dom.attr(services_el, "class", "architecture-services");
        let groups_el = self.dom.append(Dom::ROOT, "g");
        self.dom.attr(groups_el, "class", "architecture-groups");

        // drawServices
        let mut services = Vec::new();
        for service in &chart.services {
            let el = self.dom.append(services_el, "g");
            let mut bbox = BBox::default();
            if let Some(title) = service.title.as_deref().filter(|t| !t.is_empty()) {
                let label = self.dom.append(el, "g");
                let text = self.create_text(label, title, icon_size * 1.5);
                self.label_attrs(label, "middle", "middle");
                let (tx, ty) = (icon_size / 2.0, icon_size);
                self.dom.attr(
                    label,
                    "transform",
                    format!("translate({}, {})", js_num(tx), js_num(ty)),
                );
                bbox.add(
                    text.bbox(Baseline::Middle, Anchor::Middle)
                        .translate(tx, ty),
                );
            }
            let bkg = self.dom.append(el, "g");
            match &service.icon {
                Some(Icon::Named(name)) => {
                    let markup = self.icon_svg(name, icon_size);
                    self.dom.append_raw(bkg, format!("<g>{markup}</g>"));
                    bbox.add(Rect::new(0.0, 0.0, icon_size, icon_size));
                }
                Some(Icon::Text(text)) => {
                    let markup = self.icon_svg("blank", icon_size);
                    self.dom.append_raw(bkg, format!("<g>{markup}</g>"));
                    let container = self.dom.append(bkg, "g");
                    let fo = self.dom.append(container, "foreignObject");
                    self.dom
                        .num(fo, "width", icon_size)
                        .num(fo, "height", icon_size);
                    let outer = self.dom.append(fo, "div");
                    self.dom
                        .attr(outer, "class", "node-icon-text")
                        .attr(outer, "style", format!("height: {}px;", js_num(icon_size)))
                        .attr(outer, "xmlns", "http://www.w3.org/1999/xhtml");
                    let inner = self.dom.append(outer, "div");
                    // `.html(sanitizeText(iconText))`.
                    let html = crate::purify::sanitize(text);
                    if html.contains('<') {
                        self.dom.append_raw(inner, html);
                    } else {
                        self.dom.text(inner, html);
                    }
                    let clamp = ((icon_size - 2.0) / TEXT_SIZE).floor();
                    self.dom.attr(
                        inner,
                        "style",
                        format!("-webkit-line-clamp: {};", js_num(clamp)),
                    );
                    bbox.add(Rect::new(0.0, 0.0, icon_size, icon_size));
                }
                None => {
                    let path = self.dom.append(bkg, "path");
                    self.dom
                        .attr(path, "class", "node-bkg")
                        .attr(path, "id", format!("{}-node-{}", self.id, service.id))
                        .attr(
                            path,
                            "d",
                            format!(
                                "M0,{s} V5 Q0,0 5,0 H{} Q{s},0 {s},5 V{s} Z",
                                js_num(icon_size - 5.0),
                                s = js_num(icon_size)
                            ),
                        );
                    bbox.add(Rect::new(0.0, 0.0, icon_size, icon_size));
                }
            }
            self.dom
                .attr(el, "id", format!("{}-service-{}", self.id, service.id))
                .attr(el, "class", "architecture-service");
            services.push((service.id.clone(), el, bbox));
        }
        // drawJunctions
        for junction in &chart.junctions {
            let el = self.dom.append(services_el, "g");
            let bkg = self.dom.append(el, "g");
            let rect = self.dom.append(bkg, "rect");
            self.dom
                .attr(rect, "id", format!("{}-node-{}", self.id, junction.id))
                .attr(rect, "fill-opacity", "0")
                .num(rect, "width", icon_size)
                .num(rect, "height", icon_size);
            self.dom.attr(el, "class", "architecture-junction");
            services.push((
                junction.id.clone(),
                el,
                BBox(Some(Rect::new(0.0, 0.0, icon_size, icon_size))),
            ));
        }

        let placed = layout::run(chart, &s);

        // drawEdges
        let mut edges_bbox = BBox::default();
        let half_icon = icon_size / 2.0;
        let arrow_size = icon_size / 6.0;
        let half_arrow = arrow_size / 2.0;
        let is_junction = |id: &str| chart.junctions.iter().any(|j| j.id == id);
        for (edge, geometry) in chart.edges.iter().zip(&placed.edges) {
            let (mut start_x, mut start_y) = geometry.start;
            let (mid_x, mid_y) = geometry.mid;
            let (mut end_x, mut end_y) = geometry.end;
            let (sd, td) = (edge.from.direction, edge.to.direction);
            let group_shift = s.padding + 4.0;
            if edge.from.group {
                if sd.horizontal() {
                    start_x += if sd == Direction::Left {
                        -group_shift
                    } else {
                        group_shift
                    };
                } else {
                    start_y += if sd == Direction::Top {
                        -group_shift
                    } else {
                        group_shift + 18.0
                    };
                }
            }
            if edge.to.group {
                if td.horizontal() {
                    end_x += if td == Direction::Left {
                        -group_shift
                    } else {
                        group_shift
                    };
                } else {
                    end_y += if td == Direction::Top {
                        -group_shift
                    } else {
                        group_shift + 18.0
                    };
                }
            }
            if !edge.from.group && is_junction(&edge.from.node) {
                if sd.horizontal() {
                    start_x += if sd == Direction::Left {
                        half_icon
                    } else {
                        -half_icon
                    };
                } else {
                    start_y += if sd == Direction::Top {
                        half_icon
                    } else {
                        -half_icon
                    };
                }
            }
            if !edge.to.group && is_junction(&edge.to.node) {
                if td.horizontal() {
                    end_x += if td == Direction::Left {
                        half_icon
                    } else {
                        -half_icon
                    };
                } else {
                    end_y += if td == Direction::Top {
                        half_icon
                    } else {
                        -half_icon
                    };
                }
            }
            let g = self.dom.append(edges_el, "g");
            let mut g_bbox = BBox::default();
            let path = self.dom.append(g, "path");
            self.dom
                .attr(
                    path,
                    "d",
                    format!(
                        "M {},{} L {},{} L{},{}",
                        js_num(start_x),
                        js_num(start_y),
                        js_num(mid_x),
                        js_num(mid_y),
                        js_num(end_x),
                        js_num(end_y)
                    ),
                )
                .attr(path, "class", "edge")
                .attr(
                    path,
                    "id",
                    format!("{}-L_{}_{}_0", self.id, edge.from.node, edge.to.node),
                );
            g_bbox.add(Rect::bounds(&[
                (start_x, start_y),
                (mid_x, mid_y),
                (end_x, end_y),
            ]));
            for (port, x, y) in [(&edge.from, start_x, start_y), (&edge.to, end_x, end_y)] {
                if !port.arrow {
                    continue;
                }
                let dir = port.direction;
                let shift = |orig: f64| match dir {
                    Direction::Left | Direction::Top => orig - arrow_size + 2.0,
                    Direction::Right | Direction::Bottom => orig - 2.0,
                };
                let x_shift = if dir.horizontal() {
                    shift(x)
                } else {
                    x - half_arrow
                };
                let y_shift = if !dir.horizontal() {
                    shift(y)
                } else {
                    y - half_arrow
                };
                let a = arrow_size;
                let points = match dir {
                    Direction::Left => [(a, a / 2.0), (0.0, a), (0.0, 0.0)],
                    Direction::Right => [(0.0, a / 2.0), (a, 0.0), (a, a)],
                    Direction::Top => [(0.0, 0.0), (a, 0.0), (a / 2.0, a)],
                    Direction::Bottom => [(a / 2.0, 0.0), (a, a), (0.0, a)],
                };
                let polygon = self.dom.append(g, "polygon");
                self.dom
                    .attr(
                        polygon,
                        "points",
                        points
                            .iter()
                            .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
                            .collect::<Vec<_>>()
                            .join(" "),
                    )
                    .attr(
                        polygon,
                        "transform",
                        format!("translate({},{})", js_num(x_shift), js_num(y_shift)),
                    )
                    .attr(polygon, "class", "arrow");
                g_bbox.add(Rect::bounds(&points).translate(x_shift, y_shift));
            }
            if let Some(title) = edge.title.as_deref().filter(|t| !t.is_empty()) {
                let xy = sd.horizontal() != td.horizontal();
                let width = if xy {
                    (start_x - end_x).abs() / 2.0
                } else if sd.horizontal() {
                    (start_x - end_x).abs()
                } else {
                    (start_y - end_y).abs() / 1.5
                };
                let label = self.dom.append(g, "g");
                let text = self.create_text(label, title, width);
                self.label_attrs(label, "middle", "middle");
                if !xy && sd.horizontal() {
                    self.dom.attr(
                        label,
                        "transform",
                        format!("translate({}, {})", js_num(mid_x), js_num(mid_y)),
                    );
                    g_bbox.add(
                        text.bbox(Baseline::Middle, Anchor::Middle)
                            .translate(mid_x, mid_y),
                    );
                } else if !xy {
                    self.dom.attr(
                        label,
                        "transform",
                        format!(
                            "translate({}, {}) rotate(-90)",
                            js_num(mid_x),
                            js_num(mid_y)
                        ),
                    );
                    let m = Matrix::translate(mid_x, mid_y).mul(&Matrix::rotate(-90.0));
                    g_bbox.add(m.map(text.bbox(Baseline::Middle, Anchor::Middle)));
                } else {
                    let (fx, fy) = xy_factors(sd, td);
                    let original = text.bbox(Baseline::Middle, Anchor::Middle);
                    let angle = -fx * fy * 45.0;
                    self.dom.attr(label, "dominant-baseline", "auto");
                    let auto = text.bbox(Baseline::Auto, Anchor::Middle);
                    let rotated = Matrix::rotate(angle).map(auto);
                    let orig_h = f64::from(original.h);
                    let (new_w, new_h) = (f64::from(rotated.w), f64::from(rotated.h));
                    let t1 = (mid_x, mid_y - orig_h / 2.0);
                    let t2 = (fx * new_w / 2.0, fy * new_h / 2.0);
                    self.dom.attr(
                        label,
                        "transform",
                        format!(
                            "translate({}, {})\n                translate({}, {})\n                rotate({}, 0, {})",
                            js_num(t1.0),
                            js_num(t1.1),
                            js_num(t2.0),
                            js_num(t2.1),
                            js_num(angle),
                            js_num(orig_h / 2.0)
                        ),
                    );
                    let m = Matrix::translate(t1.0, t1.1)
                        .mul(&Matrix::translate(t2.0, t2.1))
                        .mul(&Matrix::translate(0.0, orig_h / 2.0))
                        .mul(&Matrix::rotate(angle))
                        .mul(&Matrix::translate(0.0, -orig_h / 2.0));
                    g_bbox.add(m.map(auto));
                }
            }
            edges_bbox.add_box(g_bbox);
        }

        // drawGroups
        let mut groups_bbox = BBox::default();
        let group_icon_size = s.padding * 0.75;
        for (group, bb) in chart.groups.iter().zip(&placed.groups) {
            let (w, h, x1, y1) = (bb.w(), bb.h(), bb.x1, bb.y1);
            let rect = self.dom.append(groups_el, "rect");
            self.dom
                .attr(rect, "id", format!("{}-group-{}", self.id, group.id))
                .num(rect, "x", x1 + half_icon)
                .num(rect, "y", y1 + half_icon)
                .num(rect, "width", w)
                .num(rect, "height", h)
                .attr(rect, "class", "node-bkg");
            groups_bbox.add(Rect::new(x1 + half_icon, y1 + half_icon, w, h));
            let container = self.dom.append(groups_el, "g");
            let mut c_bbox = BBox::default();
            let (mut sx1, mut sy1) = (x1, y1);
            if let Some(icon) = &group.icon {
                let bkg = self.dom.append(container, "g");
                let markup = self.icon_svg(icon, group_icon_size);
                self.dom.append_raw(bkg, format!("<g>{markup}</g>"));
                let (tx, ty) = (sx1 + half_icon + 1.0, sy1 + half_icon + 1.0);
                self.dom.attr(
                    bkg,
                    "transform",
                    format!("translate({}, {})", js_num(tx), js_num(ty)),
                );
                c_bbox.add(Rect::new(0.0, 0.0, group_icon_size, group_icon_size).translate(tx, ty));
                sx1 += group_icon_size;
                sy1 += s.font_size / 2.0 - 1.0 - 2.0;
            }
            if let Some(title) = group.title.as_deref().filter(|t| !t.is_empty()) {
                let label = self.dom.append(container, "g");
                let text = self.create_text(label, title, w);
                self.label_attrs(label, "start", "start");
                let (tx, ty) = (sx1 + half_icon + 4.0, sy1 + half_icon + 2.0);
                self.dom.attr(
                    label,
                    "transform",
                    format!("translate({}, {})", js_num(tx), js_num(ty)),
                );
                c_bbox.add(text.bbox(Baseline::Auto, Anchor::Start).translate(tx, ty));
            }
            groups_bbox.add_box(c_bbox);
        }

        // positionNodes
        let mut services_bbox = BBox::default();
        for (id, el, bbox) in services {
            let (x, y) = placed.nodes.get(&id).copied().unwrap_or((0.0, 0.0));
            self.dom.attr(
                el,
                "transform",
                format!("translate({},{})", js_num(x), js_num(y)),
            );
            if let Some(b) = bbox.0 {
                services_bbox.add(b.translate(x, y));
            }
        }

        // setupGraphViewbox
        let mut root = BBox::default();
        root.add_box(edges_bbox);
        root.add_box(services_bbox);
        root.add_box(groups_bbox);
        let b = root.0.unwrap_or_default();
        let padding = s.padding;
        let (bx, by, bw, bh) = (
            f64::from(b.x),
            f64::from(b.y),
            f64::from(b.w),
            f64::from(b.h),
        );
        let width = bw + padding * 2.0;
        let height = bh + padding * 2.0;
        doc::configure_size(self.dom, js_num(height), js_num(width), use_max_width);
        self.dom.attr(
            Dom::ROOT,
            "viewBox",
            format!(
                "{} {} {} {}",
                js_num(bx - padding),
                js_num(by - padding),
                js_num(bw + 2.0 * padding),
                js_num(bh + 2.0 * padding)
            ),
        );
    }

    fn label_attrs(&mut self, label: NodeId, baseline: &'static str, anchor: &'static str) {
        self.dom
            .attr(label, "dy", "1em")
            .attr(label, "alignment-baseline", "middle")
            .attr(label, "dominant-baseline", baseline)
            .attr(label, "text-anchor", anchor);
    }

    /// `getIconSVG` with the architecture pack as fallback prefix.
    fn icon_svg(&mut self, name: &str, size: f64) -> String {
        let (prefix, icon) = match name.split_once(':') {
            Some((p, i)) => (p, i),
            None => ("mermaid-architecture", name),
        };
        let body = if prefix == "mermaid-architecture" {
            icons::body(icon)
        } else {
            None
        };
        let body = match body {
            Some(body) => {
                let mut out = String::new();
                let mut rest = body;
                while let Some(i) = rest.find("{ID}") {
                    out.push_str(&rest[..i]);
                    out.push_str(ICONIFY_PREFIX);
                    out.push_str(&self.icon_ids.to_string());
                    self.icon_ids += 1;
                    rest = &rest[i + 4..];
                }
                out.push_str(rest);
                out
            }
            None => icons::UNKNOWN.to_string(),
        };
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 80 80">{body}</svg>"#,
            s = js_num(size)
        )
    }

    /// `createText` with `useHtmlLabels: false`: the label group, its
    /// background rect and the text with one tspan per wrapped line.
    fn create_text(&mut self, el: NodeId, text: &str, width: f64) -> Text {
        let lines = wrap(markdown_lines(text), width);
        let group = self.dom.append(el, "g");
        let bkg = self.dom.append(group, "rect");
        self.dom
            .attr(bkg, "class", "background")
            .attr(bkg, "style", "stroke: none");
        let text_el = self.dom.append(group, "text");
        self.dom.attr(text_el, "y", "-10.1");
        for (i, line) in lines.iter().enumerate() {
            let tspan = self.dom.append(text_el, "tspan");
            self.dom
                .attr(tspan, "class", "text-outer-tspan row")
                .attr(tspan, "x", "0")
                .attr(tspan, "y", format!("{}em", js_num(i as f64 * 1.1 - 0.1)))
                .attr(tspan, "dy", "1.1em");
            for (j, word) in line.iter().enumerate() {
                let inner = self.dom.append(tspan, "tspan");
                self.dom
                    .attr(inner, "font-style", "normal")
                    .attr(inner, "class", "text-inner-tspan")
                    .attr(inner, "font-weight", "normal");
                let content = if j == 0 {
                    word.clone()
                } else {
                    format!(" {word}")
                };
                self.dom.text(inner, content);
            }
        }
        self.dom.attr(text_el, "style", "");
        Text { lines }
    }
}

/// `getArchitectureDirectionXYFactors`.
fn xy_factors(a: Direction, b: Direction) -> (f64, f64) {
    use Direction::*;
    match (a, b) {
        (Left, Top) | (Top, Left) => (1.0, 1.0),
        (Bottom, Left) | (Left, Bottom) => (1.0, -1.0),
        (Bottom, Right) | (Right, Bottom) => (-1.0, -1.0),
        _ => (-1.0, 1.0),
    }
}

/// `markdownToLines` for plain labels: `<br>` and newlines break lines,
/// spaces separate words.
fn markdown_lines(text: &str) -> Vec<Vec<String>> {
    let mut s = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<br") {
        let after = &rest[i + 3..];
        let trimmed = after.trim_start();
        let close = trimmed
            .strip_prefix("/>")
            .or_else(|| trimmed.strip_prefix('>'));
        match close {
            Some(tail) => {
                s.push_str(&rest[..i]);
                s.push('\n');
                rest = tail;
            }
            None => {
                s.push_str(&rest[..i + 3]);
                rest = after;
            }
        }
    }
    s.push_str(rest);
    let s = crate::source::decode_entity_markers(&s);
    let mut lines: Vec<&str> = s.split('\n').collect();
    while lines.len() > 1 && lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.split(' ')
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect()
        })
        .collect()
}

/// `getComputedTextLength()` of a line.
fn line_length(words: &[String]) -> f64 {
    arial_bbox_metrics(&words.join(" "), TEXT_SIZE).2
}

/// The line splitting of `createFormattedText` (`splitLineToFitWidth`).
fn wrap(lines: Vec<Vec<String>>, width: f64) -> Vec<Vec<String>> {
    let fits = |line: &[String]| line_length(line) <= width;
    let mut out = Vec::new();
    for line in lines {
        if fits(&line) {
            out.push(line);
            continue;
        }
        let mut words: std::collections::VecDeque<String> = line.into();
        let mut current: Vec<String> = Vec::new();
        while let Some(next) = words.pop_front() {
            let mut with = current.clone();
            with.push(next.clone());
            if fits(&with) {
                current = with;
                continue;
            }
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
                words.push_front(next);
            } else if !next.is_empty() {
                let chars: Vec<char> = next.chars().collect();
                let mut used = String::new();
                let mut n = 0;
                while n < chars.len() {
                    let mut candidate = used.clone();
                    candidate.push(chars[n]);
                    if fits(&[candidate.clone()]) {
                        used = candidate;
                        n += 1;
                    } else {
                        break;
                    }
                }
                if used.is_empty() {
                    used.push(chars[0]);
                    n = 1;
                }
                out.push(vec![used]);
                let rest: String = chars[n..].iter().collect();
                if !rest.is_empty() {
                    words.push_front(rest);
                }
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

struct Text {
    lines: Vec<Vec<String>>,
}

#[derive(Clone, Copy)]
enum Baseline {
    Middle,
    Auto,
}

#[derive(Clone, Copy)]
enum Anchor {
    Middle,
    Start,
}

/// Glyphs of Liberation Sans whose box reaches below the line box.
const DESCENDING: &str = "()Q[]_gjpqy{|}¦µ¸Çç ýþÿ";
/// Glyphs whose box reaches above it.
const ASCENDING: &str = "ÃÑÕ";

impl Text {
    /// The text's `getBBox()` in Chromium at 16px Liberation Sans.
    fn bbox(&self, baseline: Baseline, anchor: Anchor) -> Rect {
        let mut bbox = BBox::default();
        for (i, line) in self.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let content = line.join(" ");
            let (left, right, advance) = arial_bbox_metrics(&content, TEXT_SIZE);
            let start = match anchor {
                Anchor::Middle => -crate::text::layout_units(advance) / 2.0,
                Anchor::Start => 0.0,
            };
            let (top, normal) = match baseline {
                Baseline::Middle => (6.21875, 17.015625),
                Baseline::Auto => (2.0, 17.0),
            };
            let mut top = top + 17.6 * i as f64;
            let mut bottom = top + normal;
            if content.chars().any(|c| DESCENDING.contains(c) && c != ' ') {
                bottom = top + 18.0;
            }
            if content.chars().any(|c| ASCENDING.contains(c)) {
                top -= 1.0;
            }
            bbox.add(Rect::new(start + left, top, right - left, bottom - top));
        }
        bbox.0.unwrap_or_default()
    }
}

/// A Chromium `gfx::RectF`.
#[derive(Clone, Copy, Default, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        }
    }

    /// Bounds of a path or polygon, from its points as floats.
    fn bounds(points: &[(f64, f64)]) -> Self {
        let (mut x1, mut y1) = (f32::INFINITY, f32::INFINITY);
        let (mut x2, mut y2) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(x, y) in points {
            let (x, y) = (x as f32, y as f32);
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x);
            y2 = y2.max(y);
        }
        Self {
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        }
    }

    fn translate(self, tx: f64, ty: f64) -> Self {
        Self {
            x: self.x + tx as f32,
            y: self.y + ty as f32,
            ..self
        }
    }
}

/// An object bounding box being built: `None` until a child is added.
#[derive(Default, Clone, Copy)]
struct BBox(Option<Rect>);

impl BBox {
    /// `UnionEvenIfEmpty`.
    fn add(&mut self, r: Rect) {
        self.0 = Some(match self.0 {
            None => r,
            Some(a) => {
                let x = a.x.min(r.x);
                let y = a.y.min(r.y);
                let right = (a.x + a.w).max(r.x + r.w);
                let bottom = (a.y + a.h).max(r.y + r.h);
                Rect {
                    x,
                    y,
                    w: right - x,
                    h: bottom - y,
                }
            }
        });
    }

    fn add_box(&mut self, b: BBox) {
        if let Some(r) = b.0 {
            self.add(r);
        }
    }
}

/// An affine transform `[a b c d e f]`.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    fn translate(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    fn rotate(deg: f64) -> Self {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Self([c, s, -s, c, 0.0, 0.0])
    }

    fn mul(&self, o: &Matrix) -> Matrix {
        let [a, b, c, d, e, f] = self.0;
        let [oa, ob, oc, od, oe, of] = o.0;
        Matrix([
            a * oa + c * ob,
            b * oa + d * ob,
            a * oc + c * od,
            b * oc + d * od,
            a * oe + c * of + e,
            b * oe + d * of + f,
        ])
    }

    /// `MapRect`: the bounding box of the mapped corners.
    fn map(&self, r: Rect) -> Rect {
        let [a, b, c, d, e, f] = self.0;
        let (x, y, w, h) = (
            f64::from(r.x),
            f64::from(r.y),
            f64::from(r.w),
            f64::from(r.h),
        );
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        let pts: Vec<(f64, f64)> = corners
            .iter()
            .map(|&(px, py)| (a * px + c * py + e, b * px + d * py + f))
            .collect();
        Rect::bounds(&pts)
    }
}
