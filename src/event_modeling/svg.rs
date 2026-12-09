//! Mermaid 12.3's Event Modeling renderer (`eventmodeling/db.ts` and
//! `eventmodeling/renderer.ts`), ported step by step.

use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::text::{has_breaks, layout_units, split_breaks};
use crate::theme::{Theme, V};
use crate::RenderOptions;

use super::bold::BOLD_EXTENT;
use super::{EntityType, EventModeling, Frame, FrameKind};

const SWIMLANE_MIN_HEIGHT: f64 = 70.0;
const SWIMLANE_PADDING: f64 = 15.0;
const SWIMLANE_GAP: f64 = 10.0;
const BOX_PADDING: f64 = 10.0;
const BOX_OVERLAP: f64 = 90.0;
const BOX_MIN_WIDTH: f64 = 80.0;
const BOX_MAX_WIDTH: f64 = 450.0;
const BOX_MIN_HEIGHT: f64 = 80.0;
const BOX_MAX_HEIGHT: f64 = 750.0;
const CONTENT_START_X: f64 = 250.0;
const TEXT_MAX_WIDTH: f64 = 430.0;
const BOX_TEXT_PADDING: f64 = 10.0;
const FONT_SIZE: f64 = 16.0;

struct Swimlane {
    index: i64,
    label: String,
    r: f64,
    y: f64,
    height: f64,
    max_height: f64,
}

struct BoxNode {
    x: f64,
    r: f64,
    width: f64,
    height: f64,
    /// Index into the swimlane arena.
    lane: usize,
    fill: String,
    stroke: String,
    text: String,
    name: String,
}

struct State {
    boxes: Vec<BoxNode>,
    /// Arena of swimlanes; `keys` maps a lane index to its arena slot, in
    /// insertion order like the JavaScript object (integer keys sort first,
    /// but only the sorted array is ever rendered).
    lanes: Vec<Swimlane>,
    keys: Vec<(i64, usize)>,
    relations: Vec<(usize, usize)>,
    max_r: f64,
    previous_lane: Option<i64>,
}

impl State {
    fn lane(&self, index: i64) -> Option<usize> {
        self.keys.iter().find(|(k, _)| *k == index).map(|(_, s)| *s)
    }

    fn sorted(&self) -> Vec<usize> {
        let mut slots: Vec<usize> = self.keys.iter().map(|(_, s)| *s).collect();
        slots.sort_by_key(|&s| self.lanes[s].index);
        slots
    }
}

/// `getBBox()` of one line of SVG text in bold Arial (`sans-serif` and the
/// unavailable Trebuchet MS both resolve to it): the advances (kerning
/// included) rounded up to layout units, widened by each glyph's ink rounded
/// out to whole pixels; the height is the font's rounded ascent and descent,
/// widened the same way. White space collapses as in SVG text.
fn line_bbox(line: &str) -> (f64, f64) {
    use crate::font_metrics as m;
    let px = FONT_SIZE / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut top = -(1854.0 * px).round();
    let mut bottom = (434.0 * px).round();
    let mut prev: Option<char> = None;
    let collapsed = collapse(line);
    if collapsed.is_empty() {
        return (0.0, 0.0);
    }
    for c in collapsed.chars() {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = m::BOLD_KERN.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(m::BOLD_KERN[i].2);
                }
            }
        }
        let i = code
            .checked_sub(m::FIRST)
            .map(|i| i as usize)
            .filter(|&i| i < m::BOLD_ADVANCE.len());
        let (advance, (x0, x1, y0, y1)) = match i {
            Some(i) => (f64::from(m::BOLD_ADVANCE[i]), BOLD_EXTENT[i]),
            None if (0x200B..=0x200D).contains(&code) || code == 0xFEFF => (0.0, (0, 0, 0, 0)),
            None if code >= 0x2E80 => (2048.0, (0, 0, 0, 0)),
            None => (1139.0, (0, 0, 0, 0)),
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (f64::from(x0) * px).floor());
            right = right.max(o + (f64::from(x1) * px).ceil());
        }
        if y0 != 0 || y1 != 0 {
            top = top.min((-f64::from(y1) * px).floor());
            bottom = bottom.max((-f64::from(y0) * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    (layout_units(units * px).max(right) - left, bottom - top)
}

/// SVG white space handling: runs collapse to one space, ends are trimmed.
fn collapse(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut space = false;
    for c in line.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

/// Mermaid's `calculateTextDimensions` (width and height) for the box text.
fn text_dimensions(text: &str) -> (f64, f64) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let (mut width, mut height) = (0.0_f64, 0.0);
    for line in split_breaks(text) {
        let line = if line.is_empty() { "\u{200b}" } else { line };
        let (w, h) = line_bbox(line);
        width = width.max(w).round();
        height += h.round();
    }
    (width, height)
}

fn text_width(text: &str) -> f64 {
    text_dimensions(text).0
}

/// Mermaid's `breakString`.
fn break_string(word: &str) -> (Vec<String>, String) {
    let chars: Vec<char> = word.chars().collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    for (i, c) in chars.iter().enumerate() {
        let mut next = current.clone();
        next.push(*c);
        if text_width(&next) >= TEXT_MAX_WIDTH {
            if i + 1 == chars.len() {
                lines.push(next);
            } else {
                lines.push(format!("{next}-"));
            }
            current.clear();
        } else {
            current = next;
        }
    }
    (lines, current)
}

/// Mermaid's `wrapLabel` with the box text font.
fn wrap_label(label: &str) -> String {
    if label.is_empty() || has_breaks(label) {
        return label.to_string();
    }
    let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
    let mut completed: Vec<String> = Vec::new();
    let mut next_line = String::new();
    for (i, word) in words.iter().enumerate() {
        let word_length = text_width(&format!("{word} "));
        let next_length = text_width(&next_line);
        if word_length > TEXT_MAX_WIDTH {
            let (hyphenated, remaining) = break_string(word);
            completed.push(std::mem::take(&mut next_line));
            completed.extend(hyphenated);
            next_line = remaining;
        } else if next_length + word_length >= TEXT_MAX_WIDTH {
            completed.push(std::mem::replace(&mut next_line, (*word).to_string()));
        } else if next_line.is_empty() {
            next_line = (*word).to_string();
        } else {
            next_line = format!("{next_line} {word}");
        }
        if i + 1 == words.len() {
            completed.push(next_line.clone());
        }
    }
    completed.retain(|l| !l.is_empty());
    completed.join("<br/>")
}

/// `sanitizeText` with the default `strict` security level.
fn sanitize_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    // `removeScript` is a first DOMPurify pass.
    crate::purify::sanitize(&crate::purify::sanitize(text))
}

/// JavaScript's `substring(start, end)` on a string of UTF-16 units,
/// approximated with characters.
fn substring(s: &str, start: i64, end: Option<i64>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len() as i64;
    let clamp = |v: i64| v.clamp(0, len) as usize;
    let (a, b) = (clamp(start), clamp(end.unwrap_or(len)));
    let (a, b) = if a > b { (b, a) } else { (a, b) };
    chars[a..b].iter().collect()
}

fn char_index(s: &str, byte: Option<usize>) -> i64 {
    byte.map_or(-1, |b| s[..b].chars().count() as i64)
}

/// The rendered data payload: braces stripped as Mermaid does, sanitized,
/// wrapped and with non-breaking spaces.
fn format_data(value: &str, block: bool) -> String {
    let start = if block {
        char_index(value, value.find("{\n")) + 2
    } else {
        char_index(value, value.find('{')) + 1
    };
    let s = substring(value, start, None);
    let end = char_index(&s, s.rfind('}')) - 1;
    let s = substring(&s, 0, Some(end));
    let s = sanitize_text(&s);
    let mut s = wrap_label(&s).replace(' ', "&nbsp;");
    if block {
        s.push_str("<br/>");
    }
    s
}

/// `calculateTextProps`: the box HTML and its measured size.
fn text_props(frame: &Frame, diagram: &EventModeling) -> (String, f64, f64) {
    let name = sanitize_text(extract_name(&frame.entity));
    let mut content = format!("<b>{}</b>", wrap_label(&name));
    let mut data = frame
        .inline_data
        .as_ref()
        .filter(|d| !d.value.is_empty())
        .map(|d| format_data(&d.value, false));
    if let Some(reference) = &frame.data_reference {
        if let Some(entity) = diagram.data.iter().find(|d| &d.id == reference) {
            data = Some(format_data(&entity.data.value, true));
        }
    }
    if let Some(data) = &data {
        content.push_str(&format!(
            "<br/><br/><code style=\"text-align: left; display: block;max-width:{}px\">{data}</code>",
            js_num(TEXT_MAX_WIDTH)
        ));
    }
    let (width, height) = text_dimensions(&content);
    let width = if data.is_some() { width / 3.0 } else { width };
    (content, width, height)
}

fn split_identifier(id: &str) -> (Option<&str>, &str) {
    let parts: Vec<&str> = id.split('.').collect();
    if parts.len() == 2 {
        (Some(parts[0]), parts[1])
    } else {
        (None, id)
    }
}

fn extract_name(id: &str) -> &str {
    split_identifier(id).1
}

/// `findNextAvailableIndex`.
fn next_index(state: &State, min: i64, max: i64) -> i64 {
    state
        .keys
        .iter()
        .map(|(k, _)| *k)
        .filter(|&k| k > min && k < max)
        .fold(min, i64::max)
        + 1
}

/// `calculateSwimlaneProps`. Mermaid never records a swimlane's namespace,
/// so every qualified frame opens a new lane.
fn swimlane_props(frame: &Frame, state: &State) -> (i64, String) {
    let namespace = split_identifier(&frame.entity).0;
    let (base, label, prefix) = match frame.entity_type {
        EntityType::Ui | EntityType::Processor => (0, "UI/Automation", "UI/A: "),
        EntityType::Command | EntityType::ReadModel => (100, "Command/Read Model", "C/RM: "),
        EntityType::Event => (200, "Events", "Stream: "),
    };
    match namespace {
        Some(ns) if !ns.is_empty() => {
            (next_index(state, base, base + 100), format!("{prefix}{ns}"))
        }
        _ => (base, label.to_string()),
    }
}

/// `calculateEntityVisualProps`: (fill, stroke).
fn visual(theme: &Theme, kind: EntityType) -> (String, String) {
    let (fill, stroke, df, ds) = match kind {
        EntityType::Ui => ("emUiFill", "emUiStroke", "white", "#dbdada"),
        EntityType::Processor => ("emProcessorFill", "emProcessorStroke", "#edb3f6", "#b88cbf"),
        EntityType::ReadModel => ("emReadModelFill", "emReadModelStroke", "#d3f1a2", "#a3b732"),
        EntityType::Command => ("emCommandFill", "emCommandStroke", "#bcd6fe", "#679ac3"),
        EntityType::Event => ("emEventFill", "emEventStroke", "#ffb778", "#c19a0f"),
    };
    (var(theme, fill, df), var(theme, stroke, ds))
}

/// `themeVariables[name] ?? fallback`.
fn var(theme: &Theme, name: &str, fallback: &str) -> String {
    match theme.get(name) {
        v if v.is_nullish() => fallback.to_string(),
        v => v.to_js_string(),
    }
}

/// `evolveFramePositioned`.
fn position_frame(
    state: &mut State,
    frame: &Frame,
    visual: (String, String),
    text: (String, f64, f64),
) {
    let (index, label) = swimlane_props(frame, state);
    let slot = match state.lane(index) {
        Some(slot) => slot,
        None => {
            state.lanes.push(Swimlane {
                index,
                label,
                r: 0.0,
                y: index as f64 * SWIMLANE_MIN_HEIGHT + SWIMLANE_GAP,
                height: SWIMLANE_MIN_HEIGHT,
                max_height: SWIMLANE_MIN_HEIGHT,
            });
            state.lanes.len() - 1
        }
    };
    let decided_width = text.1 + 2.0 * BOX_TEXT_PADDING;
    let decided_height = text.2 + 2.0 * BOX_TEXT_PADDING;
    let width = BOX_MIN_WIDTH.max(BOX_MAX_WIDTH.min(decided_width)) + 2.0 * BOX_PADDING;
    let height = BOX_MIN_HEIGHT.max(BOX_MAX_HEIGHT.min(decided_height)) + 2.0 * BOX_PADDING;

    // calculateX
    let previous = state.previous_lane.and_then(|p| state.lane(p));
    let lane = &state.lanes[slot];
    let x = match previous {
        None => CONTENT_START_X,
        Some(p) if state.lanes[p].index == lane.index && lane.r != 0.0 && !lane.r.is_nan() => {
            lane.r + BOX_PADDING
        }
        Some(_) => match state.boxes.last() {
            None => CONTENT_START_X,
            Some(last) => last.r - BOX_OVERLAP + BOX_PADDING,
        },
    };
    let r = x + width + BOX_PADDING;
    let max_r = state
        .keys
        .iter()
        .map(|(_, s)| state.lanes[*s].r)
        .chain(std::iter::once(r))
        .fold(f64::NEG_INFINITY, f64::max);

    let lane = &mut state.lanes[slot];
    lane.r = x + width;
    lane.max_height = lane.max_height.max(height);
    lane.height = SWIMLANE_MIN_HEIGHT.max(lane.max_height) + 2.0 * SWIMLANE_PADDING;

    state.boxes.push(BoxNode {
        x,
        r,
        width,
        height,
        lane: slot,
        fill: visual.0,
        stroke: visual.1,
        text: text.0,
        name: frame.id.clone(),
    });
    if state.lane(index).is_none() {
        state.keys.push((index, slot));
    }
    state.previous_lane = Some(index);
    state.max_r = max_r;

    let sorted = state.sorted();
    let mut y = 0.0;
    for (i, &s) in sorted.iter().enumerate() {
        if i > 0 {
            let prev = &state.lanes[sorted[i - 1]];
            y = prev.y + prev.height + SWIMLANE_GAP;
        }
        state.lanes[s].y = y;
    }
}

/// `decidePositionRelation` and `evolveRelationPositioned`.
fn position_relation(state: &mut State, index: usize, frame: &Frame, source: Option<&Frame>) {
    if index == 0 && frame.sources.is_empty() {
        return;
    }
    let Some(target) = state.boxes.iter().position(|b| b.name == frame.id) else {
        return;
    };
    let source = match source {
        Some(source) => state.boxes.iter().position(|b| b.name == source.id),
        None => {
            if frame.kind == FrameKind::Reset {
                return;
            }
            let lane = state.lanes[state.boxes[target].lane].index;
            (0..index)
                .rev()
                .find(|&i| state.lanes[state.boxes[i].lane].index != lane)
        }
    };
    if let Some(source) = source {
        state.relations.push((source, target));
    }
}

fn layout(diagram: &EventModeling, theme: &Theme) -> State {
    let mut state = State {
        boxes: Vec::new(),
        lanes: Vec::new(),
        keys: Vec::new(),
        relations: Vec::new(),
        max_r: 0.0,
        previous_lane: None,
    };
    for (index, frame) in diagram.frames.iter().enumerate() {
        let text = text_props(frame, diagram);
        position_frame(&mut state, frame, visual(theme, frame.entity_type), text);
        if frame.sources.is_empty() {
            position_relation(&mut state, index, frame, None);
        } else {
            for source in diagram
                .frames
                .iter()
                .filter(|f| frame.sources.contains(&f.id))
            {
                position_relation(&mut state, index, frame, Some(source));
            }
        }
    }
    state
}

/// Renders an Event Modeling diagram like Mermaid 12.3.
pub fn render(diagram: &EventModeling, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let theme = Theme::resolve(config, "eventmodeling");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    // The diagram's `getStyles` is empty.
    let css = stylesheet(&style, "", &user_styles(config));
    let raw = config.raw.as_ref();
    let setting = |name: &str| raw.and_then(|r| r.path(&format!("eventmodeling.{name}")));
    let padding = setting("padding").and_then(Value::as_f64).unwrap_or(30.0);
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let state = layout(diagram, &theme);
    let mut dom = doc::root(id);

    let lane_fill = var(&theme, "emSwimlaneBackgroundOdd", "rgb(250,250,250)");
    let lane_stroke = var(&theme, "emSwimlaneBackgroundStroke", "rgb(240,240,240)");
    let sorted = state.sorted();
    for &s in &sorted {
        let lane = &state.lanes[s];
        let g = dom.append(Dom::ROOT, "g");
        dom.attr(g, "class", "em-swimlane");
        let rect = dom.append(g, "rect");
        dom.attr(rect, "x", "0")
            .num(rect, "y", lane.y)
            .attr(rect, "rx", "3")
            .num(rect, "width", state.max_r + SWIMLANE_PADDING)
            .num(rect, "height", lane.height)
            .attr(rect, "fill", lane_fill.clone())
            .attr(rect, "stroke", lane_stroke.clone());
        let text = dom.append(g, "text");
        dom.attr(text, "font-weight", "bold")
            .attr(text, "x", "30")
            .num(text, "y", lane.y + 30.0)
            .text(text, lane.label.clone());
    }

    for b in &state.boxes {
        let y = state.lanes[b.lane].y + SWIMLANE_PADDING;
        let g = dom.append(Dom::ROOT, "g");
        dom.attr(g, "class", "em-box");
        let rect = dom.append(g, "rect");
        dom.num(rect, "x", b.x)
            .num(rect, "y", y)
            .attr(rect, "rx", "3")
            .num(rect, "width", b.width)
            .num(rect, "height", b.height)
            .attr(rect, "stroke", b.stroke.clone())
            .attr(rect, "fill", b.fill.clone());
        let fo = dom.append(g, "foreignObject");
        dom.num(fo, "x", b.x + BOX_PADDING)
            .num(fo, "y", y + 10.0)
            .num(fo, "width", b.width - 2.0 * BOX_PADDING)
            .num(fo, "height", b.height - 2.0 * BOX_PADDING);
        let div = dom.append(fo, "div");
        dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml")
            .style(div, "display", "table")
            .style(div, "height", "100%")
            .style(div, "width", "100%");
        let span = dom.append(div, "span");
        dom.style(span, "display", "table-cell")
            .style(span, "text-align", "center")
            .style(span, "vertical-align", "middle");
        // `.html(text)`: parsed as HTML and serialized back by the browser.
        dom.append_raw(span, crate::purify::sanitize(&b.text));
    }

    let relation_stroke = var(&theme, "emRelationStroke", "#000");
    let arrowhead = format!("em-arrowhead-{id}");
    for &(source, target) in &state.relations {
        let (source, target) = (&state.boxes[source], &state.boxes[target]);
        let source_y = state.lanes[source.lane].y + SWIMLANE_PADDING;
        let target_y = state.lanes[target.lane].y + SWIMLANE_PADDING;
        let sx = source.x + source.width * 2.0 / 3.0;
        let tx = target.x + target.width / 3.0;
        let (sy, ty) = if source_y > target_y {
            (source_y, target_y + target.height)
        } else {
            (source_y + source.height, target_y)
        };
        let path = dom.append(Dom::ROOT, "path");
        dom.attr(path, "class", "em-relation")
            .attr(path, "fill", "none")
            .attr(path, "stroke", relation_stroke.clone())
            .attr(path, "stroke-width", "1")
            .attr(path, "marker-end", format!("url(#{arrowhead})"))
            .attr(
                path,
                "d",
                format!(
                    "M{} {} L{} {}",
                    js_num(sx),
                    js_num(sy),
                    js_num(tx),
                    js_num(ty)
                ),
            );
    }

    let defs = dom.append(Dom::ROOT, "defs");
    let marker = dom.append(defs, "marker");
    dom.attr(marker, "id", arrowhead)
        .attr(marker, "markerWidth", "10")
        .attr(marker, "markerHeight", "7")
        .attr(marker, "refX", "10")
        .attr(marker, "refY", "3.5")
        .attr(marker, "orient", "auto");
    let polygon = dom.append(marker, "polygon");
    let arrow = match theme.get("emArrowhead") {
        V::Undef | V::Null => "#000000".to_string(),
        v => v.to_js_string(),
    };
    dom.attr(polygon, "points", "0 0, 10 3.5, 0 7")
        .attr(polygon, "fill", arrow);

    // setupGraphViewbox: the content's bounding box, in single precision.
    let width = if sorted.is_empty() {
        0.0
    } else {
        f64::from((state.max_r + SWIMLANE_PADDING) as f32)
    };
    let height = sorted.last().map_or(0.0, |&s| {
        f64::from((state.lanes[s].y + state.lanes[s].height) as f32)
    });
    let (vw, vh) = (width + padding * 2.0, height + padding * 2.0);
    doc::configure_size(&mut dom, js_num(vh), js_num(vw), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(-padding),
            js_num(-padding),
            js_num(width + 2.0 * padding),
            js_num(height + 2.0 * padding)
        ),
    );
    doc::finish(dom, id, "eventmodeling", None, None, css)
}
