use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use crate::config::Value;
use crate::svg::{esc, safe_css_value, Decimal};
use crate::text::split_breaks;
use crate::RenderOptions;

use super::{EntityType, EventModeling, FrameKind};

mod metrics;

const DEFAULT_FAMILY: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const DATA_OPEN: &str = r#"<code style="text-align: left; display: block;max-width:430px">"#;
const BOX_PADDING: f64 = 10.0;
const LANE_PADDING: f64 = 15.0;
const LANE_GAP: f64 = 10.0;

struct FrameBox {
    x: f64,
    width: f64,
    height: f64,
    lane: usize,
    label: String,
    data: Option<String>,
}

struct Swimlane {
    y: f64,
    height: f64,
    label: String,
}

struct Scene {
    boxes: Vec<FrameBox>,
    lanes: BTreeMap<usize, Swimlane>,
    links: Vec<(usize, usize)>,
    width: f64,
    height: f64,
}

impl Scene {
    fn new(diagram: &EventModeling) -> Self {
        let mut scene = Self {
            boxes: Vec::with_capacity(diagram.frames.len()),
            lanes: BTreeMap::new(),
            links: Vec::new(),
            width: 0.0,
            height: 0.0,
        };
        let mut seen_frames = HashMap::new();
        let mut data = HashMap::new();
        for block in &diagram.data {
            data.entry(block.id.as_str())
                .or_insert(block.data.value.as_str());
        }
        let mut prior_lane_boundary = None;
        for (i, frame) in diagram.frames.iter().enumerate() {
            let (namespace, display_name) = match frame.entity.split_once('.') {
                Some((namespace, name)) if !name.contains('.') => (Some(namespace), name),
                _ => (None, frame.entity.as_str()),
            };
            let (base, default_label, prefix) = match frame.entity_type {
                EntityType::Ui | EntityType::Processor => (0, "UI/Automation", "UI/A: "),
                EntityType::Command | EntityType::ReadModel => {
                    (100, "Command/Read Model", "C/RM: ")
                }
                EntityType::Event => (200, "Events", "Stream: "),
            };
            let (lane, lane_label) = if let Some(namespace) = namespace {
                // Mermaid allocates one lane per qualified frame, including repeated namespaces.
                let lane = scene
                    .lanes
                    .range(base + 1..base + 100)
                    .next_back()
                    .map_or(base + 1, |(&last, _)| last + 1);
                (lane, format!("{prefix}{namespace}"))
            } else {
                (base, default_label.to_owned())
            };

            let referenced = frame
                .data_reference
                .as_deref()
                .and_then(|name| data.get(name).copied());
            let inline = frame.inline_data.as_ref().map(|d| d.value.as_str());
            let rendered_data = referenced
                .or(inline)
                .map(|value| format_data(value, referenced.is_some()));
            let label = metrics::wrap(display_name);
            let mut measured = format!("<b>{label}</b>");
            if let Some(data) = &rendered_data {
                write!(measured, "<br/><br/>{DATA_OPEN}{data}</code>").unwrap();
            }
            let lines = split_breaks(&measured);
            let text_width = lines
                .iter()
                .map(|line| metrics::width(line).round())
                .fold(0.0, f64::max);
            let text_width = if rendered_data.is_some() {
                text_width / 3.0
            } else {
                text_width
            };
            let text_height = lines.len() as f64 * 19.0;
            let width = (text_width + 20.0).clamp(80.0, 450.0) + 2.0 * BOX_PADDING;
            let height = (text_height + 20.0).clamp(80.0, 750.0) + 2.0 * BOX_PADDING;
            let x = if let Some(previous) = scene.boxes.last() {
                let same_lane = previous.lane == lane;
                if !same_lane {
                    prior_lane_boundary = i.checked_sub(1);
                }
                previous.x + previous.width + if same_lane { BOX_PADDING } else { -70.0 }
            } else {
                250.0
            };

            scene.width = x + width + BOX_PADDING + LANE_PADDING;
            let lane_height = height + 2.0 * LANE_PADDING;
            let swimlane = scene.lanes.entry(lane).or_insert(Swimlane {
                y: 0.0,
                height: 0.0,
                label: lane_label,
            });
            swimlane.height = swimlane.height.max(lane_height);
            scene.boxes.push(FrameBox {
                x,
                width,
                height,
                lane,
                label,
                data: rendered_data,
            });

            seen_frames.insert(frame.id.as_str(), i);
            if frame.sources.is_empty() {
                if let (FrameKind::Time, Some(source)) = (frame.kind, prior_lane_boundary) {
                    scene.links.push((source, i));
                }
            } else {
                let mut sources: Vec<_> = frame
                    .sources
                    .iter()
                    .filter_map(|id| seen_frames.get(id.as_str()).copied())
                    .collect();
                sources.sort_unstable();
                sources.dedup();
                scene
                    .links
                    .extend(sources.into_iter().map(|source| (source, i)));
            }
        }
        for lane in scene.lanes.values_mut() {
            lane.y = scene.height;
            scene.height += lane.height + LANE_GAP;
        }
        if !scene.lanes.is_empty() {
            scene.height -= LANE_GAP;
        }
        scene
    }
}

/// Renders the frames and links of an Event Modeling diagram to SVG.
pub fn render(diagram: &EventModeling, options: &RenderOptions) -> String {
    let scene = Scene::new(diagram);
    let raw = diagram.config.raw.as_ref();
    let settings = raw.and_then(|config| config.get("eventmodeling"));
    let vars = raw.and_then(|config| config.get("themeVariables"));
    let theme = diagram.config.theme.as_deref().unwrap_or("default");
    let dark = theme == "dark";
    let redux = theme.starts_with("redux");
    let neo = matches!(theme, "neo" | "neo-dark");
    let fallback_family = if redux {
        "\"Recursive Variable\", arial, sans-serif"
    } else if neo {
        "arial, sans-serif"
    } else {
        DEFAULT_FAMILY
    };
    let font_family = vars
        .and_then(|v| v.get("fontFamily"))
        .or_else(|| raw.and_then(|v| v.get("fontFamily")))
        .and_then(Value::as_str)
        .unwrap_or(fallback_family);
    let font_size = vars
        .and_then(|v| v.get("fontSize"))
        .and_then(Value::as_str)
        .and_then(safe_css_value)
        .unwrap_or(if neo || redux { "14px" } else { "16px" });
    let color = |key: &str, default: &'static str| {
        vars.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let text = color(
        "textColor",
        match theme {
            "dark" | "neo-dark" | "redux-dark" | "redux-dark-color" => "#ccc",
            "forest" | "neutral" => "#000000",
            "redux" | "redux-color" => "#28253D",
            _ => "#333",
        },
    );
    let relation_color = match theme {
        "dark" => "lightgrey",
        "base" => "#0b0b0b",
        "forest" => "#000000",
        "neutral" => "#666",
        "default" => "#333333",
        _ => "#000",
    };
    let lane_fill = color(
        "emSwimlaneBackgroundOdd",
        if dark {
            "hsl(0, 0%, 25%)"
        } else {
            "rgb(250,250,250)"
        },
    );
    let lane_stroke = color(
        "emSwimlaneBackgroundStroke",
        if dark {
            "hsl(0, 0%, 32%)"
        } else {
            "rgb(240,240,240)"
        },
    );
    let padding = settings
        .and_then(|s| s.get("padding"))
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(30.0);
    let use_max_width = settings
        .and_then(|s| s.get("useMaxWidth"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let width = Decimal(f64::from(scene.width as f32) + padding * 2.0);
    let height = Decimal(scene.height + padding * 2.0);
    let origin = Decimal(-padding);
    let id = esc(&options.id_prefix);
    let arrow = format!("em-arrowhead-{id}");

    let mut out = format!(r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" "#);
    if use_max_width {
        write!(out, r#"width="100%" style="max-width: {width}px;" "#).unwrap();
    } else {
        write!(out, r#"width="{width}" height="{height}" "#).unwrap();
    }
    writeln!(out, r#"viewBox="{origin} {origin} {width} {height}" role="graphics-document document" aria-roledescription="eventmodeling" font-family="{}" font-size="{font_size}" fill="{text}">"#, esc(font_family)).unwrap();

    for lane in scene.lanes.values() {
        let y = Decimal(lane.y);
        let label_y = Decimal(lane.y + 30.0);
        let height = Decimal(lane.height);
        let width = Decimal(scene.width);
        writeln!(out, r#"<g class="em-swimlane"><rect x="0" y="{y}" rx="3" width="{width}" height="{height}" fill="{lane_fill}" stroke="{lane_stroke}"/><text font-weight="bold" x="30" y="{label_y}">{}</text></g>"#, esc(&lane.label)).unwrap();
    }
    for (b, frame) in scene.boxes.iter().zip(&diagram.frames) {
        let (fill_key, stroke_key, default_fill, default_stroke) = colors(frame.entity_type, dark);
        let fill = color(fill_key, default_fill);
        let stroke = color(stroke_key, default_stroke);
        let y = scene.lanes[&b.lane].y + LANE_PADDING;
        writeln!(out, r#"<g class="em-box"><rect x="{}" y="{}" rx="3" width="{}" height="{}" stroke="{stroke}" fill="{fill}"/>"#,
            Decimal(b.x), Decimal(y), Decimal(b.width), Decimal(b.height)).unwrap();
        write!(out, r#"<foreignObject x="{}" y="{}" width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table; height: 100%; width: 100%; color: {text}"><span style="display: table-cell; text-align: center; vertical-align: middle"><b>"#,
            Decimal(b.x + BOX_PADDING), Decimal(y + BOX_PADDING), Decimal(b.width - 2.0 * BOX_PADDING), Decimal(b.height - 2.0 * BOX_PADDING)).unwrap();
        write_text(&mut out, &b.label);
        out.push_str("</b>");
        if let Some(data) = &b.data {
            write!(out, "<br/><br/>{DATA_OPEN}").unwrap();
            write_text(&mut out, data);
            out.push_str("</code>");
        }
        out.push_str("</span></div></foreignObject></g>\n");
    }

    let stroke = color("emRelationStroke", relation_color);
    for &(source, target) in &scene.links {
        let source = &scene.boxes[source];
        let target = &scene.boxes[target];
        let sx = Decimal(source.x + source.width * 2.0 / 3.0);
        let tx = Decimal(target.x + target.width / 3.0);
        let sy = scene.lanes[&source.lane].y + LANE_PADDING;
        let ty = scene.lanes[&target.lane].y + LANE_PADDING;
        let (sy, ty) = if sy > ty {
            (sy, ty + target.height)
        } else {
            (sy + source.height, ty)
        };
        writeln!(out, r#"<path class="em-relation" fill="none" stroke="{stroke}" stroke-width="1" marker-end="url(#{arrow})" d="M{sx} {} L{tx} {}"/>"#, Decimal(sy), Decimal(ty)).unwrap();
    }
    let arrow_color = color(
        "emArrowhead",
        if neo || redux {
            "#000000"
        } else {
            relation_color
        },
    );
    write!(out, r#"<defs><marker id="{arrow}" markerWidth="10" markerHeight="7" refX="10" refY="3.5" orient="auto"><polygon points="0 0, 10 3.5, 0 7" fill="{arrow_color}"/></marker></defs></svg>"#).unwrap();
    out
}

fn colors(
    kind: EntityType,
    dark: bool,
) -> (&'static str, &'static str, &'static str, &'static str) {
    let (fill, stroke, normal, night) = match kind {
        EntityType::Ui => (
            "emUiFill",
            "emUiStroke",
            ("white", "#dbdada"),
            ("#2d2d2d", "#555"),
        ),
        EntityType::Processor => (
            "emProcessorFill",
            "emProcessorStroke",
            ("#edb3f6", "#b88cbf"),
            ("hsl(296.1290322581, 20.2614379085%, 40%)", "#8a6d8c"),
        ),
        EntityType::ReadModel => (
            "emReadModelFill",
            "emReadModelStroke",
            ("#d3f1a2", "#a3b732"),
            (
                "hsl(98.6666666667, 33.3333333333%, 36.4705882353%)",
                "#6d8c5c",
            ),
        ),
        EntityType::Command => (
            "emCommandFill",
            "emCommandStroke",
            ("#bcd6fe", "#679ac3"),
            (
                "hsl(218.6666666667, 33.3333333333%, 36.4705882353%)",
                "#5c6d8c",
            ),
        ),
        EntityType::Event => (
            "emEventFill",
            "emEventStroke",
            ("#ffb778", "#c19a0f"),
            ("hsl(32, 33.3333333333%, 36.4705882353%)", "#8c755c"),
        ),
    };
    let (fill_value, stroke_value) = if dark { night } else { normal };
    (fill, stroke, fill_value, stroke_value)
}

fn format_data(value: &str, is_block: bool) -> String {
    let start = if is_block {
        value.find("{\n").map_or(1, |i| i + 2)
    } else {
        value.find('{').map_or(0, |i| i + 1)
    };
    // Mermaid omits one character before the closing brace as a closing space
    // or newline, including in compact inline payloads.
    let payload = value.get(start..).unwrap_or_default();
    let payload = payload
        .rfind('}')
        .and_then(|end| {
            payload
                .get(..end)?
                .char_indices()
                .next_back()
                .map(|(i, _)| &payload[..i])
        })
        .unwrap_or_default();
    let clean = crate::purify::sanitize(payload);
    let mut rendered = metrics::wrap(&clean).replace(' ', "&nbsp;");
    if is_block {
        rendered.push_str("<br/>");
    }
    rendered
}

fn write_text(out: &mut String, text: &str) {
    for (i, line) in split_breaks(text).into_iter().enumerate() {
        if i != 0 {
            out.push_str("<br/>");
        }
        // Only the wrapping markup above enters the XHTML tree. Render payload
        // markup as text, keeping the XML export self-contained.
        let visible = line
            .replace("&nbsp;", "\u{a0}")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        out.push_str(&esc(&visible));
    }
}
