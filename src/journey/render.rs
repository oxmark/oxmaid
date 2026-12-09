//! User Journey rendering, after Mermaid 12.3's `journeyRenderer.ts`,
//! `svgDraw.js` and `styles.js`.

use super::Journey;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::arial_bbox_width;
use crate::theme::Theme;
use crate::RenderOptions;

const STYLES: &str = r#".label {
    font-family: ${options.fontFamily};
    color: ${options.textColor};
  }
  .mouth {
    stroke: #666;
  }

  line {
    stroke: ${options.textColor}
  }

  .legend {
    fill: ${options.textColor};
    font-family: ${options.fontFamily};
  }

  .label text {
    fill: #333;
  }
  .label {
    color: ${options.textColor}
  }

  .face {
    ${options.faceColor ? `fill: ${options.faceColor}` : 'fill: #FFF8DC'};
    stroke: #999;
  }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon,
  .node path {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    stroke-width: 1px;
  }

  .node .label {
    text-align: center;
  }
  .node.clickable {
    cursor: pointer;
  }

  .arrowheadPath {
    fill: ${options.arrowheadColor};
  }

  .edgePaths .path {
    stroke: ${options.lineColor};
    stroke-width: 1.5px;
  }

  .flowchart-link {
    stroke: ${options.lineColor};
    fill: none;
  }

  .edgeLabel {
    background-color: ${options.edgeLabelBackground};
    rect {
      opacity: 0.5;
    }
    text-align: center;
  }

  .cluster rect {
  }

  .cluster text {
    fill: ${options.titleColor};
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

  .task-type-0, .section-type-0  {
    ${options.fillType0 ? `fill: ${options.fillType0}` : ''};
  }
  .task-type-1, .section-type-1  {
    ${options.fillType0 ? `fill: ${options.fillType1}` : ''};
  }
  .task-type-2, .section-type-2  {
    ${options.fillType0 ? `fill: ${options.fillType2}` : ''};
  }
  .task-type-3, .section-type-3  {
    ${options.fillType0 ? `fill: ${options.fillType3}` : ''};
  }
  .task-type-4, .section-type-4  {
    ${options.fillType0 ? `fill: ${options.fillType4}` : ''};
  }
  .task-type-5, .section-type-5  {
    ${options.fillType0 ? `fill: ${options.fillType5}` : ''};
  }
  .task-type-6, .section-type-6  {
    ${options.fillType0 ? `fill: ${options.fillType6}` : ''};
  }
  .task-type-7, .section-type-7  {
    ${options.fillType0 ? `fill: ${options.fillType7}` : ''};
  }

  .actor-0 {
    ${options.actor0 ? `fill: ${options.actor0}` : ''};
  }
  .actor-1 {
    ${options.actor1 ? `fill: ${options.actor1}` : ''};
  }
  .actor-2 {
    ${options.actor2 ? `fill: ${options.actor2}` : ''};
  }
  .actor-3 {
    ${options.actor3 ? `fill: ${options.actor3}` : ''};
  }
  .actor-4 {
    ${options.actor4 ? `fill: ${options.actor4}` : ''};
  }
  .actor-5 {
    ${options.actor5 ? `fill: ${options.actor5}` : ''};
  }
  ${getIconStyles()}
"#;

/// `getIconStyles()` of Mermaid's `globalStyles.ts`.
const ICON_STYLES: &str = r#"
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
"#;

/// `journey.actorColours` default.
const ACTOR_COLOURS: &[&str] = &[
    "#8FBC8F", "#7CFC00", "#00FFFF", "#20B2AA", "#B0E0E6", "#FFFFE0",
];
/// `journey.sectionFills` default. The renderer reads the array once, when
/// its module loads, so a configured one is never used.
const SECTION_FILLS: &[&str] = &[
    "#191970", "#8B008B", "#4B0082", "#2F4F4F", "#800000", "#8B4513", "#00008B",
];
/// `journey.sectionColours` default, read once like `sectionFills`.
const SECTION_COLOURS: &[&str] = &["#fff"];

/// The journey stylesheet (`styles.js`).
fn diagram_styles(o: &StyleOptions) -> String {
    let theme = o.theme;
    fill(STYLES, o, &mut |expr| {
        if expr == "getIconStyles()" {
            return ICON_STYLES.to_string();
        }
        // `options.<test> ? `fill: ${options.<name>}` : '<else>'`
        let (test, rest) = expr
            .strip_prefix("options.")
            .and_then(|e| e.split_once(" ? "))
            .unwrap_or_else(|| panic!("journey style {expr}"));
        let (then, otherwise) = rest.split_once(" : ").expect("conditional");
        if theme.get(test).truthy() {
            let name = then
                .trim_matches('`')
                .strip_prefix("fill: ${options.")
                .and_then(|n| n.strip_suffix('}'))
                .expect("fill template");
            format!("fill: {}", theme.s(name))
        } else {
            otherwise.trim_matches('\'').to_string()
        }
    })
}

/// A configuration value as JavaScript would turn it into a string.
fn js_string(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Num(n) => js_num(*n),
        Value::Bool(b) => b.to_string(),
        Value::List(l) => l.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Map(_) => "[object Object]".into(),
        Value::Null => "null".into(),
    }
}

/// `Object.keys` order: array-index keys first, ascending, then the others
/// in insertion order.
fn object_key_order(names: Vec<String>) -> Vec<String> {
    let index = |s: &str| -> Option<u32> {
        if s == "0" {
            return Some(0);
        }
        if s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().filter(|&n| n != u32::MAX)
    };
    let (mut ints, others): (Vec<_>, Vec<_>) = names.into_iter().partition(|s| index(s).is_some());
    ints.sort_by_key(|s| index(s));
    ints.extend(others);
    ints
}

struct Conf {
    width: f64,
    height: f64,
    margin_x: f64,
    margin_y: f64,
    left_margin: f64,
    task_margin: f64,
    max_label_width: f64,
    box_text_margin: f64,
    use_max_width: bool,
    actor_colours: Vec<String>,
    /// `taskFontSize` as a style value (`14px`) and as the number the
    /// line offsets are computed with.
    task_font_size: String,
    task_font_size_num: f64,
    task_font_family: String,
    text_placement: String,
    title_color: String,
    title_font_size: String,
    title_font_family: String,
}

impl Conf {
    fn new(raw: Option<&Value>) -> Self {
        let get = |key: &str| raw.and_then(|r| r.path(&format!("journey.{key}")));
        let num = |key: &str, default: f64| get(key).and_then(Value::as_f64).unwrap_or(default);
        let string = |key: &str, default: &str| get(key).map_or(default.to_string(), js_string);
        let actor_colours = match get("actorColours") {
            Some(Value::List(l)) => l.iter().map(js_string).collect(),
            _ => ACTOR_COLOURS.iter().map(|s| s.to_string()).collect(),
        };
        let (task_font_size, task_font_size_num) = match get("taskFontSize") {
            None => ("14px".into(), 14.0),
            Some(Value::Num(n)) => (format!("{}px", js_num(*n)), *n),
            Some(v) => {
                let s = js_string(v);
                let n = s.trim().parse::<f64>().unwrap_or(f64::NAN);
                (s, n)
            }
        };
        Conf {
            width: num("width", 150.0),
            height: num("height", 50.0),
            margin_x: num("diagramMarginX", 50.0),
            margin_y: num("diagramMarginY", 10.0),
            left_margin: num("leftMargin", 150.0),
            task_margin: num("taskMargin", 50.0),
            max_label_width: num("maxLabelWidth", 360.0),
            box_text_margin: num("boxTextMargin", 5.0),
            use_max_width: get("useMaxWidth").and_then(Value::as_bool).unwrap_or(true),
            actor_colours,
            task_font_size,
            task_font_size_num,
            task_font_family: string("taskFontFamily", "\"Open Sans\", sans-serif"),
            text_placement: string("textPlacement", "fo"),
            title_color: string("titleColor", ""),
            title_font_size: string("titleFontSize", "4ex"),
            title_font_family: string(
                "titleFontFamily",
                "\"trebuchet ms\", verdana, arial, sans-serif",
            ),
        }
    }
}

/// `bounds` of the renderer: only `insert` matters, as no sequence item is
/// ever pushed.
#[derive(Default)]
struct Bounds {
    startx: Option<f64>,
    starty: Option<f64>,
    stopx: Option<f64>,
    stopy: Option<f64>,
}

impl Bounds {
    fn insert(&mut self, startx: f64, starty: f64, stopx: f64, stopy: f64) {
        let upd = |slot: &mut Option<f64>, v: f64, f: fn(f64, f64) -> f64| {
            *slot = Some(match *slot {
                None => v,
                Some(old) => f(v, old),
            });
        };
        upd(&mut self.startx, startx.min(stopx), js_min);
        upd(&mut self.starty, starty.min(stopy), js_min);
        upd(&mut self.stopx, startx.max(stopx), js_max);
        upd(&mut self.stopy, starty.max(stopy), js_max);
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

struct Actor {
    name: String,
    color: String,
    position: usize,
}

/// Renders a User Journey chart to SVG, as Mermaid 12.3's journey renderer.
pub fn render(chart: &Journey, options: &RenderOptions) -> String {
    let config = &chart.config;
    let conf = Conf::new(config.raw.as_ref());
    let theme = Theme::resolve(config, "journey");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &diagram_styles(&style_options),
        &user_styles(config),
    );
    // Legend labels are measured in the diagram's font (`#id { font-size }`).
    let font_size = theme
        .s("fontSize")
        .trim_end_matches("px")
        .parse::<f64>()
        .unwrap_or(16.0);
    let measure = |s: &str| arial_bbox_width(s, font_size);

    let mut dom = doc::root(id);
    let diagram = Dom::ROOT;

    // initGraphics
    let defs = dom.append(diagram, "defs");
    let marker = dom.append(defs, "marker");
    dom.attr(marker, "id", format!("{id}-arrowhead"))
        .attr(marker, "refX", "5")
        .attr(marker, "refY", "2")
        .attr(marker, "markerWidth", "6")
        .attr(marker, "markerHeight", "4")
        .attr(marker, "orient", "auto");
    let path = dom.append(marker, "path");
    dom.attr(path, "d", "M 0,0 V 4 L6,2 Z");

    // getActors: the unique people of all tasks, sorted.
    let mut names: Vec<String> = Vec::new();
    for task in &chart.tasks {
        for p in &task.actors {
            if !names.contains(p) {
                names.push(p.clone());
            }
        }
    }
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let n_colours = conf.actor_colours.len();
    let mut actors: Vec<Actor> = names
        .iter()
        .enumerate()
        .map(|(pos, name)| Actor {
            name: name.clone(),
            color: if n_colours == 0 {
                "undefined".into()
            } else {
                conf.actor_colours[pos % n_colours].clone()
            },
            position: pos,
        })
        .collect();
    let order = object_key_order(names);
    actors.sort_by_key(|a| order.iter().position(|n| *n == a.name));

    // drawActorLegend
    let mut max_width: f64 = 0.0;
    let mut y_pos = 60.0;
    for actor in &actors {
        draw_circle(
            &mut dom,
            diagram,
            20.0,
            y_pos,
            &actor.color,
            actor.position,
            None,
        );
        let lines = wrap(&actor.name, conf.max_label_width, &measure);
        for (index, line) in lines.iter().enumerate() {
            let text = replace_breaks(line);
            let x = 40.0;
            let t = dom.append(diagram, "text");
            dom.attr(t, "x", js_num(x))
                .attr(t, "y", js_num(y_pos + 7.0 + index as f64 * 20.0))
                .attr(t, "class", "legend");
            let tspan = dom.append(t, "tspan");
            dom.attr(tspan, "x", js_num(x + conf.box_text_margin * 2.0));
            dom.text(tspan, text.clone());
            let line_width = measure(&text);
            if line_width > max_width && line_width > conf.left_margin - line_width {
                max_width = line_width;
            }
        }
        y_pos += (lines.len() as f64 * 20.0).max(20.0);
    }

    let left_margin = conf.left_margin + max_width;
    let mut bounds = Bounds::default();
    bounds.insert(0.0, 0.0, left_margin, actors.len() as f64 * 50.0);

    // drawTasks
    let section_v_height = conf.height * 2.0 + conf.margin_y;
    let task_pos = section_v_height;
    let mut last_section = "";
    let mut section_number = 0;
    let mut fill_colour = "#CCC";
    let mut colour = "black";
    let mut num = 0;
    let section_of = |i: usize| {
        chart.tasks[i]
            .section
            .and_then(|s| chart.sections.get(s))
            .map_or("", String::as_str)
    };
    for (i, task) in chart.tasks.iter().enumerate() {
        let x = i as f64 * conf.task_margin + i as f64 * conf.width + left_margin;
        let section = section_of(i);
        if last_section != section {
            fill_colour = SECTION_FILLS[section_number % SECTION_FILLS.len()];
            num = section_number % SECTION_FILLS.len();
            colour = SECTION_COLOURS[section_number % SECTION_COLOURS.len()];
            let count = (i..chart.tasks.len())
                .take_while(|&j| section_of(j) == section)
                .count() as f64;
            // drawSection
            let g = dom.append(diagram, "g");
            let width = conf.width * count + conf.margin_x * (count - 1.0);
            let class = format!("journey-section section-type-{num}");
            draw_rect(
                &mut dom,
                g,
                (x, 50.0, width, conf.height),
                fill_colour,
                &class,
            );
            draw_text_candidate(
                &mut dom,
                &conf,
                section,
                g,
                (x, 50.0, width, conf.height),
                &class,
                colour,
            );
            last_section = section;
            section_number += 1;
        }

        // drawTask
        let center = x + conf.width / 2.0;
        let g = dom.append(diagram, "g");
        let line = dom.append(g, "line");
        dom.attr(line, "id", format!("{id}-task{i}"))
            .attr(line, "x1", js_num(center))
            .attr(line, "y1", js_num(task_pos))
            .attr(line, "x2", js_num(center))
            .attr(line, "y2", "450")
            .attr(line, "class", "task-line")
            .attr(line, "stroke-width", "1px")
            .attr(line, "stroke-dasharray", "4 2")
            .attr(line, "stroke", "#666");
        draw_face(&mut dom, g, center, task.score.unwrap_or(f64::NAN));
        let class = format!("task task-type-{num}");
        draw_rect(
            &mut dom,
            g,
            (x, task_pos, conf.width, conf.height),
            fill_colour,
            &class,
        );
        let mut x_pos = x + 14.0;
        for person in &task.actors {
            if let Some(actor) = actors.iter().find(|a| a.name == *person) {
                draw_circle(
                    &mut dom,
                    g,
                    x_pos,
                    task_pos,
                    &actor.color,
                    actor.position,
                    Some(person),
                );
            }
            x_pos += 10.0;
        }
        draw_text_candidate(
            &mut dom,
            &conf,
            &task.label,
            g,
            (x, task_pos, conf.width, conf.height),
            "task",
            colour,
        );
        bounds.insert(x, task_pos, x + conf.margin_x + conf.task_margin, 450.0);
    }

    let title = chart.title.as_deref().unwrap_or_default();
    if !title.is_empty() {
        let t = dom.append(diagram, "text");
        dom.text(t, title.to_string());
        dom.attr(t, "x", js_num(left_margin))
            .attr(t, "font-size", conf.title_font_size.clone())
            .attr(t, "font-weight", "bold")
            .attr(t, "y", "25")
            .attr(t, "fill", conf.title_color.clone())
            .attr(t, "font-family", conf.title_font_family.clone());
    }

    let startx = bounds.startx.unwrap_or(f64::NAN);
    let height =
        bounds.stopy.unwrap_or(f64::NAN) - bounds.starty.unwrap_or(f64::NAN) + 2.0 * conf.margin_y;
    let width = left_margin + bounds.stopx.unwrap_or(f64::NAN) + 2.0 * conf.margin_x;
    doc::configure_size(&mut dom, js_num(height), js_num(width), conf.use_max_width);

    // The activity line.
    let line = dom.append(diagram, "line");
    dom.attr(line, "x1", js_num(left_margin))
        .attr(line, "y1", js_num(conf.height * 4.0))
        .attr(line, "x2", js_num(width - left_margin - 4.0))
        .attr(line, "y2", js_num(conf.height * 4.0))
        .attr(line, "stroke-width", "4")
        .attr(line, "stroke", "black")
        .attr(line, "marker-end", format!("url(#{id}-arrowhead)"));

    let extra = if title.is_empty() { 0.0 } else { 70.0 };
    dom.attr(
        diagram,
        "viewBox",
        format!(
            "{} -25 {} {}",
            js_num(startx),
            js_num(width),
            js_num(height + extra)
        ),
    )
    .attr(diagram, "preserveAspectRatio", "xMinYMin meet")
    .attr(diagram, "height", js_num(height + extra + 25.0));

    doc::finish(
        dom,
        id,
        "journey",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// The legend's line wrapping of `drawActorLegend`: words are added while
/// they fit `max`, and a word wider than `max` is hyphenated.
fn wrap(person: &str, max: f64, measure: &dyn Fn(&str) -> f64) -> Vec<String> {
    if measure(person) <= max {
        return vec![person.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in person.split(' ') {
        let test = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if measure(&test) > max {
            if !current.is_empty() {
                lines.push(current.clone());
            }
            current = word.to_string();
            if measure(word) > max {
                let mut broken = String::new();
                for c in word.chars() {
                    broken.push(c);
                    if measure(&format!("{broken}-")) > max {
                        // `brokenWord.slice(0, -1)` drops one UTF-16 unit.
                        let mut head = broken.clone();
                        head.pop();
                        lines.push(format!("{head}-"));
                        broken = c.to_string();
                    }
                }
                current = broken;
            }
        } else {
            current = test;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// `text.replace(/<\/?br\s*\/?>/gi, ' ')`.
fn replace_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let after_slash = tail.strip_prefix('/').unwrap_or(tail);
        let matched = after_slash
            .get(..2)
            .filter(|s| s.eq_ignore_ascii_case("br"))
            .and_then(|_| {
                let t = after_slash[2..].trim_start_matches(js_ws);
                let t = t.strip_prefix('/').unwrap_or(t);
                t.strip_prefix('>')
            });
        match matched {
            Some(after) => {
                out.push(' ');
                rest = after;
            }
            None => {
                out.push('<');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Splits on `/<br\s*\/?>/gi`.
fn split_breaks(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut from = 0;
    while let Some(i) = text[from..].find('<').map(|i| i + from) {
        let tail = &text[i + 1..];
        let end = tail
            .get(..2)
            .filter(|s| s.eq_ignore_ascii_case("br"))
            .and_then(|_| {
                let t = tail[2..].trim_start_matches(js_ws);
                let t = t.strip_prefix('/').unwrap_or(t);
                t.strip_prefix('>')
            })
            .map(|after| text.len() - after.len());
        match end {
            Some(end) => {
                lines.push(&text[start..i]);
                start = end;
                from = end;
            }
            None => from = i + 1,
        }
    }
    lines.push(&text[start..]);
    lines
}

fn js_ws(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// `svgDraw.drawCircle`.
fn draw_circle(
    dom: &mut Dom,
    parent: NodeId,
    cx: f64,
    cy: f64,
    fill: &str,
    pos: usize,
    title: Option<&str>,
) {
    let c = dom.append(parent, "circle");
    dom.attr(c, "cx", js_num(cx))
        .attr(c, "cy", js_num(cy))
        .attr(c, "class", format!("actor-{pos}"))
        .attr(c, "fill", fill.to_string())
        .attr(c, "stroke", "#000")
        .attr(c, "r", "7");
    if let Some(title) = title {
        let t = dom.append(c, "title");
        dom.text(t, title.to_string());
    }
}

/// `svgDrawCommon.drawRect` with a note rect (`stroke: #666`, `rx`/`ry` 3).
fn draw_rect(
    dom: &mut Dom,
    parent: NodeId,
    (x, y, w, h): (f64, f64, f64, f64),
    fill: &str,
    class: &str,
) {
    let r = dom.append(parent, "rect");
    dom.attr(r, "x", js_num(x))
        .attr(r, "y", js_num(y))
        .attr(r, "fill", fill.to_string())
        .attr(r, "stroke", "#666")
        .attr(r, "width", js_num(w))
        .attr(r, "height", js_num(h))
        .attr(r, "rx", "3")
        .attr(r, "ry", "3")
        .attr(r, "class", class.to_string());
}

/// `svgDraw.drawFace`.
fn draw_face(dom: &mut Dom, parent: NodeId, cx: f64, score: f64) {
    const RADIUS: f64 = 15.0;
    let cy = 300.0 + (5.0 - score) * 30.0;
    let c = dom.append(parent, "circle");
    dom.attr(c, "cx", js_num(cx))
        .attr(c, "cy", js_num(cy))
        .attr(c, "class", "face")
        .attr(c, "r", js_num(RADIUS))
        .attr(c, "stroke-width", "2")
        .attr(c, "overflow", "visible");
    let face = dom.append(parent, "g");
    for dx in [-RADIUS / 3.0, RADIUS / 3.0] {
        let eye = dom.append(face, "circle");
        dom.attr(eye, "cx", js_num(cx + dx))
            .attr(eye, "cy", js_num(cy - RADIUS / 3.0))
            .attr(eye, "r", "1.5")
            .attr(eye, "stroke-width", "2")
            .attr(eye, "fill", "#666")
            .attr(eye, "stroke", "#666");
    }
    // d3.arc() of the smile (angles pi/2 to 3pi/2) and of the frown (3pi/2
    // to 5pi/2), radii 7.5 and 6.818..., as d3 rounds them.
    const SMILE: &str = "M7.5,0A7.5,7.5,0,1,1,-7.5,0L-6.818,0A6.818,6.818,0,1,0,6.818,0Z";
    const FROWN: &str = "M-7.5,0A7.5,7.5,0,1,1,7.5,0L6.818,0A6.818,6.818,0,1,0,-6.818,0Z";
    // A NaN score is neither above nor below 3, so it gets the flat mouth.
    let curve = if score > 3.0 {
        Some((SMILE, 2.0))
    } else if score < 3.0 {
        Some((FROWN, 7.0))
    } else {
        None
    };
    if let Some((d, dy)) = curve {
        let p = dom.append(face, "path");
        dom.attr(p, "class", "mouth").attr(p, "d", d).attr(
            p,
            "transform",
            format!("translate({},{})", js_num(cx), js_num(cy + dy)),
        );
    } else {
        let l = dom.append(face, "line");
        dom.attr(l, "class", "mouth")
            .attr(l, "stroke", "2")
            .attr(l, "x1", js_num(cx - 5.0))
            .attr(l, "y1", js_num(cy + 7.0))
            .attr(l, "x2", js_num(cx + 5.0))
            .attr(l, "y2", js_num(cy + 7.0))
            .attr(l, "class", "mouth")
            .attr(l, "stroke-width", "1px")
            .attr(l, "stroke", "#666");
    }
}

/// `_drawTextCandidateFunc(conf)`: `byFo` (the default), `byText` (`old`)
/// or `byTspan`.
fn draw_text_candidate(
    dom: &mut Dom,
    conf: &Conf,
    content: &str,
    g: NodeId,
    (x, y, width, height): (f64, f64, f64, f64),
    class: &str,
    colour: &str,
) {
    match conf.text_placement.as_str() {
        "fo" => {
            let body = dom.append(g, "switch");
            let f = dom.append(body, "foreignObject");
            dom.attr(f, "x", js_num(x))
                .attr(f, "y", js_num(y))
                .attr(f, "width", js_num(width))
                .attr(f, "height", js_num(height));
            let outer = dom.append(f, "div");
            dom.attr(outer, "class", class.to_string()).attr(
                outer,
                "xmlns",
                "http://www.w3.org/1999/xhtml",
            );
            dom.style(outer, "display", "table")
                .style(outer, "height", "100%")
                .style(outer, "width", "100%");
            let inner = dom.append(outer, "div");
            dom.attr(inner, "class", "label");
            dom.style(inner, "display", "table-cell")
                .style(inner, "text-align", "center")
                .style(inner, "vertical-align", "middle");
            dom.text(inner, content.to_string());
            by_tspan(dom, conf, content, body, (x, y, width, height), class, None);
        }
        "old" => {
            let t = dom.append(g, "text");
            dom.attr(t, "x", js_num(x + width / 2.0))
                .attr(t, "y", js_num(y + height / 2.0 + 5.0));
            dom.style(t, "text-anchor", "middle");
            dom.text(t, content.to_string());
            dom.attr(t, "class", class.to_string());
        }
        _ => by_tspan(
            dom,
            conf,
            content,
            g,
            (x, y, width, height),
            class,
            Some(colour),
        ),
    }
}

fn by_tspan(
    dom: &mut Dom,
    conf: &Conf,
    content: &str,
    g: NodeId,
    (x, y, width, height): (f64, f64, f64, f64),
    class: &str,
    colour: Option<&str>,
) {
    let size = conf.task_font_size_num;
    let lines = split_breaks(content);
    let n = lines.len() as f64;
    for (i, line) in lines.iter().enumerate() {
        let dy = i as f64 * size - (size * (n - 1.0)) / 2.0;
        let t = dom.append(g, "text");
        dom.attr(t, "x", js_num(x + width / 2.0))
            .attr(t, "y", js_num(y));
        if let Some(colour) = colour {
            dom.attr(t, "fill", colour.to_string());
        }
        dom.style(t, "text-anchor", "middle")
            .style(t, "font-size", &conf.task_font_size)
            .style(t, "font-family", &conf.task_font_family);
        let tspan = dom.append(t, "tspan");
        dom.attr(tspan, "x", js_num(x + width / 2.0))
            .attr(tspan, "dy", js_num(dy));
        dom.text(tspan, line.to_string());
        dom.attr(t, "y", js_num(y + height / 2.0))
            .attr(t, "dominant-baseline", "central")
            .attr(t, "alignment-baseline", "central")
            .attr(t, "class", class.to_string());
    }
}
