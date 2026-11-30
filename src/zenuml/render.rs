use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use super::{Marker, ParticipantDetails, ZenUml};
use crate::config::Value;
use crate::elk::js;
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::sequence::{LineType, Message, Participant};
use crate::svg::{esc, safe_css_value};
use crate::text::{arial_width, FontStyle};
use crate::RenderOptions;

const STYLES: &str = include_str!("styles.css");
const ACTOR: &str =
    r#"<circle cx="12" cy="4" r="3"/><path d="M12 7v8m-7-5h14M12 15l-5 7m5-7 5 7"/>"#;

struct Column<'a> {
    actor: &'a Participant,
    detail: Option<&'a ParticipantDetails>,
    x: f64,
    width: f64,
    creations: Vec<f64>,
}

struct Fragment<'a> {
    name: &'static str,
    caption: &'a str,
    top: f64,
    depth: usize,
    number: String,
    sections: Vec<(&'a str, f64)>,
    child_right: f64,
}

struct Activation {
    target: usize,
    top: f64,
    first_child: f64,
}

struct Drawing<'a> {
    columns: Vec<Column<'a>>,
    index: HashMap<&'a str, usize>,
    activation: Vec<Activation>,
    fragments: Vec<Fragment<'a>>,
    numbering: Vec<usize>,
    occurrences: String,
    arrows: String,
    frames: String,
    annotations: String,
    width: f64,
    horizontal_bounds: (f64, f64),
    y: f64,
}

pub(crate) fn render(model: &ZenUml, options: &RenderOptions) -> String {
    let mut drawing = Drawing::new(model);
    drawing.events(model);
    let height = if drawing.y == 72.0 {
        84.0
    } else {
        drawing.y + 28.0
    };
    let padding: f64 = if model
        .sequence
        .messages
        .iter()
        .any(|m| fragment_name(m.kind).is_some())
        || model
            .markers
            .values()
            .any(|m| matches!(m, Marker::Reference(_)))
    {
        10.0
    } else {
        0.0
    };
    let mut groups = String::new();
    for group in &model.sequence.boxes {
        let bounds = group
            .participants
            .iter()
            .filter_map(|id| drawing.index.get(id.as_str()))
            .map(|&i| &drawing.columns[i])
            .map(|c| (c.x - c.width / 2.0 - 2.0, c.x + c.width / 2.0 + 2.0))
            .reduce(|(left, right), (x1, x2)| (left.min(x1), right.max(x2)));
        if let Some((x, right)) = bounds {
            let w = right - x;
            let _ = write!(groups, "<rect x=\"{}\" y=\"9.5\" width=\"{}\" height=\"{}\" rx=\"4\" class=\"group-outline\"/>", js(x), js(w), js(height + 3.5));
            if let Some(name) = &group.name {
                let center = x + w / 2.0;
                let half_label = text_width(name, 13.0) / 2.0;
                drawing.include_horizontal(center - half_label, center + half_label);
                let _ = write!(groups, "<text x=\"{}\" y=\"14\" text-anchor=\"middle\" class=\"group-title-text\">{}</text>", js(center), esc(name));
            }
        }
    }
    let left = (-11.0 - padding).min(drawing.horizontal_bounds.0 - 1.0);
    let right = (drawing.width + 11.0 + padding).max(drawing.horizontal_bounds.1 + 4.0);
    let title_width = model.sequence.title.as_deref().map_or(0.0, |title| {
        arial_width(title, 16.0, FontStyle::Bold).ceil() + 10.0
    });
    let width = (right - left).max(title_width);
    let view_height = height + 47.0;
    let id = esc(&options.id_prefix);
    let mut svg = format!(
        "<svg id=\"{id}\" xmlns=\"http://www.w3.org/2000/svg\" class=\"zenuml\" viewBox=\"0 0 {} {}\" role=\"graphics-document document\" aria-roledescription=\"zenuml\"",
        js(width), js(view_height)
    );
    if model
        .sequence
        .config
        .lookup("sequence", "useMaxWidth")
        .and_then(Value::as_bool)
        == Some(false)
    {
        let _ = write!(
            svg,
            " width=\"{}\" height=\"{}\"",
            js(width),
            js(view_height)
        );
    } else {
        let _ = write!(svg, " width=\"100%\" style=\"max-width: {}px;\"", js(width));
    }
    let title = model
        .sequence
        .acc_title
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(model.sequence.title.as_deref().filter(|s| !s.is_empty()));
    let description = model
        .sequence
        .acc_descr
        .as_deref()
        .filter(|s| !s.is_empty());
    if title.is_some() {
        let _ = write!(svg, " aria-labelledby=\"chart-title-{id}\"");
    }
    if description.is_some() {
        let _ = write!(svg, " aria-describedby=\"chart-desc-{id}\"");
    }
    svg.push('>');
    for (tag, value) in [("title", title), ("desc", description)] {
        if let Some(value) = value {
            let _ = write!(svg, "<{tag} id=\"chart-{tag}-{id}\">{}</{tag}>", esc(value));
        }
    }
    let _ = write!(
        svg,
        "<defs><style>{STYLES}</style></defs><rect class=\"frame-border-outer\" x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"4\"/><rect class=\"frame-border-inner\" x=\"1\" y=\"1\" width=\"{}\" height=\"{}\" rx=\"3\"/><line class=\"frame-header-line\" x1=\"1\" y1=\"33.5\" x2=\"{}\" y2=\"33.5\"/>",
        js(width), js(view_height), js(width - 2.0), js(view_height - 2.0), js(width - 1.0)
    );
    if let Some(title) = &model.sequence.title {
        let _ = write!(svg, "<text x=\"5\" y=\"16.75\" dominant-baseline=\"central\" class=\"frame-title\">{}</text>", esc(title));
    }
    let _ = write!(svg, "<g transform=\"translate({}, 34)\">", js(-left));
    svg.push_str(&groups);
    for c in &drawing.columns {
        let x = js(c.x + 0.5);
        let start = c.creations.first().copied().unwrap_or(28.0);
        let _ = write!(svg, "<line x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\" class=\"lifeline\" stroke-dasharray=\"5,5\" stroke-dashoffset=\"5\"/>", js(start + 40.0), js(height + 12.0));
    }
    for c in drawing.columns.iter().filter(|c| c.creations.is_empty()) {
        participant(&mut svg, c, 28.0);
    }
    svg.push_str(&drawing.occurrences);
    for c in &drawing.columns {
        for &y in &c.creations {
            participant(&mut svg, c, y);
        }
    }
    svg.push_str(&drawing.arrows);
    svg.push_str(&drawing.frames);
    svg.push_str(&drawing.annotations);
    svg.push_str("</g></svg>");
    svg
}

impl<'a> Drawing<'a> {
    fn new(model: &'a ZenUml) -> Self {
        let mut index = HashMap::new();
        let mut widths = Vec::new();
        let mut columns = Vec::new();
        for actor in &model.sequence.participants {
            index.insert(actor.id.as_str(), columns.len());
            let detail = model.participants.get(&actor.id);
            let icon = if detail.and_then(|p| p.annotation.as_ref()).is_some() {
                40.0
            } else {
                0.0
            };
            let emoji = detail
                .and_then(|p| p.emoji.as_deref())
                .map_or(0.0, |emoji| (text_width(emoji, 16.0) + 5.0).max(24.0));
            let stereotype = detail
                .and_then(|p| p.stereotype.as_deref())
                .map_or(0.0, |label| {
                    text_width(label, 16.0) + text_width("«»", 16.0)
                });
            let label = (text_width(&actor.description, 16.0) + emoji).max(stereotype);
            let phantom = actor.id == "_STARTER_";
            widths.push((label + icon).max(80.0) + 20.0);
            let width = if phantom {
                80.0
            } else {
                (label + icon - icon.min(12.0) + 16.0).max(80.0)
            };
            columns.push(Column {
                actor,
                detail,
                x: 0.0,
                width,
                creations: Vec::new(),
            });
        }
        let created: BTreeMap<_, _> = model
            .sequence
            .created
            .iter()
            .map(|(id, at)| (*at, id))
            .collect();
        let mut gaps: Vec<Vec<(usize, f64)>> = vec![Vec::new(); columns.len()];
        let mut self_widths: Vec<f64> = vec![0.0; columns.len()];
        for (i, message) in model.sequence.messages.iter().enumerate() {
            if !message.kind.is_arrow() {
                continue;
            }
            let Some((&from, &to)) = message
                .from
                .as_deref()
                .and_then(|id| index.get(id))
                .zip(message.to.as_deref().and_then(|id| index.get(id)))
            else {
                continue;
            };
            let text = text_width(&message.text, 16.0);
            if from == to {
                self_widths[from] = self_widths[from].max(text + 12.0);
            } else {
                let target = if created.contains_key(&i) {
                    widths[to] / 2.0
                } else {
                    0.0
                };
                gaps[from.max(to)].push((from.min(to), text + 25.0 + target));
            }
        }
        let mut width: f64 = 0.0;
        for i in 0..columns.len() {
            let mut x = widths[i] / 2.0;
            if i > 0 {
                x += columns[i - 1].x + widths[i - 1] / 2.0;
            }
            for &(left, required) in &gaps[i] {
                x = x.max(columns[left].x + required);
            }
            columns[i].x = x;
            width = width.max(x + (widths[i] / 2.0).max(self_widths[i]));
        }
        for (&i, marker) in &model.markers {
            if let (Marker::Divider, Some(message)) = (marker, model.sequence.messages.get(i)) {
                width = width.max(text_width(&message.text, 14.0) + 32.0);
            }
        }
        Self {
            columns,
            index,
            activation: Vec::new(),
            fragments: Vec::new(),
            numbering: vec![0],
            occurrences: String::new(),
            arrows: String::new(),
            frames: String::new(),
            annotations: String::new(),
            width: width.max(100.0),
            horizontal_bounds: (0.0, 0.0),
            y: 72.0,
        }
    }

    fn events(&mut self, model: &'a ZenUml) {
        let mut arrows = None;
        let creations: HashMap<_, _> = model
            .sequence
            .created
            .iter()
            .map(|(id, i)| (*i, id.as_str()))
            .collect();
        for (i, message) in model.sequence.messages.iter().enumerate() {
            if let Some(marker) = model.markers.get(&i) {
                self.marker(marker, &message.text);
                continue;
            }
            if let Some(name) = fragment_name(message.kind) {
                let number = self.number();
                self.fragments.push(Fragment {
                    name,
                    caption: &message.text,
                    top: self.y,
                    depth: self.fragments.len(),
                    number,
                    sections: Vec::new(),
                    child_right: 0.0,
                });
                self.numbering.push(0);
                self.y += 42.0 + if message.text.is_empty() { 0.0 } else { 20.0 };
                continue;
            }
            match message.kind {
                LineType::Note => self.comment(message),
                LineType::AltElse | LineType::ParAnd | LineType::CriticalOption => {
                    if let Some(fragment) = self.fragments.last_mut() {
                        let parallel = message.kind == LineType::ParAnd;
                        fragment
                            .sections
                            .push((&message.text, self.y + if parallel { 0.0 } else { 8.0 }));
                        self.y += if parallel { 1.0 } else { 45.0 };
                    }
                }
                LineType::AltEnd
                | LineType::OptEnd
                | LineType::ParEnd
                | LineType::CriticalEnd
                | LineType::LoopEnd
                | LineType::BreakEnd
                | LineType::RectEnd => {
                    if let Some(fragment) = self.fragments.pop() {
                        self.draw_fragment(&fragment, self.y + 11.0, None);
                        self.numbering.pop();
                        self.y += 27.0;
                    }
                }
                LineType::ActiveStart => {
                    if let Some((target, top)) = arrows.take() {
                        self.activation.push(Activation {
                            target,
                            top,
                            first_child: self.y,
                        });
                        self.numbering.push(0);
                    }
                }
                LineType::ActiveEnd => {
                    if let Some(active) = self.activation.pop() {
                        let no_children = self.y == active.first_child;
                        self.y += if no_children { 22.0 } else { 18.0 };
                        let depth = self.depth(active.target) as f64;
                        let x = self.columns[active.target].x - 7.0 + depth * 7.0;
                        let h = if no_children {
                            24.0
                        } else {
                            self.y - active.top - 2.0
                        };
                        let _ = write!(self.occurrences, "<rect class=\"occurrence\" x=\"{}\" y=\"{}\" width=\"15\" height=\"{}\"/>", js(x), js(active.top), js(h));
                        self.numbering.pop();
                    }
                }
                kind if kind.is_arrow() => {
                    arrows = self.draw_arrow(message, creations.contains_key(&i));
                }
                _ => {}
            }
        }
    }

    fn include_horizontal(&mut self, left: f64, right: f64) {
        self.horizontal_bounds.0 = self.horizontal_bounds.0.min(left);
        self.horizontal_bounds.1 = self.horizontal_bounds.1.max(right);
    }

    fn number(&mut self) -> String {
        *self.numbering.last_mut().expect("root numbering") += 1;
        self.numbering
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }

    fn depth(&self, participant: usize) -> usize {
        self.activation
            .iter()
            .filter(|a| a.target == participant)
            .count()
    }

    fn draw_arrow(&mut self, message: &Message, create: bool) -> Option<(usize, f64)> {
        let (&from, &to) = message
            .from
            .as_deref()
            .and_then(|id| self.index.get(id))
            .zip(message.to.as_deref().and_then(|id| self.index.get(id)))?;
        let number = self.number();
        let reply = message.kind == LineType::DottedOpen;
        let sync = message.kind == LineType::SolidPoint;
        let dir = if self.columns[from].x > self.columns[to].x {
            -1.0
        } else {
            1.0
        };
        let source_depth = self.depth(from) as f64;
        let target_depth = self.depth(to) as f64;
        let x1 = self.columns[from].x
            + if source_depth == 0.0 {
                0.0
            } else if dir > 0.0 {
                source_depth * 7.0
            } else {
                (source_depth - 2.0) * 7.0
            };
        let x2 = self.columns[to].x
            + if sync || target_depth > 0.0 {
                (target_depth + if dir > 0.0 { -1.0 } else { 1.0 }) * 7.0
            } else {
                0.0
            };
        let class = if create {
            "creation-message"
        } else if reply {
            "return-message"
        } else {
            "message"
        };
        let line_class = if create || reply {
            "return-line"
        } else {
            "message-line"
        };
        let label_class = if reply {
            "return-label"
        } else {
            "message-label"
        };
        let line_y = self.y
            + if create {
                20.0
            } else if reply && !self.activation.is_empty() {
                16.0
            } else {
                15.0
            };
        let text = esc(&message.text);
        let result = Some((to, if create { self.y + 38.0 } else { self.y + 14.0 }));
        let _ = write!(
            self.arrows,
            "<g class=\"{class}{}\">",
            if from == to { " self-call" } else { "" }
        );
        if from == to {
            let path_x = x1 + 28.0;
            let bottom = self.y + 35.0;
            let _ = write!(
                self.arrows,
                "<path class=\"{line_class}\" fill=\"none\" d=\"M{} {}H{}V{}H{}\"/>",
                js(x1),
                js(line_y),
                js(path_x),
                js(bottom),
                js(x1)
            );
            head(&mut self.arrows, x1, bottom, -1.0, sync);
            let _ = write!(
                self.arrows,
                "<text x=\"{}\" y=\"{}\" class=\"{label_class}\">{text}</text>",
                js(x1 + 6.0),
                js(line_y - 3.0)
            );
        } else {
            let x2 = if create {
                self.columns[to].x - dir * self.columns[to].width / 2.0
            } else {
                x2
            };
            let _ = write!(
                self.arrows,
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" class=\"{line_class}\"/>",
                js(x1 + if dir > 0.0 { 1.0 } else { 0.0 }),
                js(line_y),
                js(x2 + if dir < 0.0 { 1.0 } else { 0.0 }),
                js(line_y)
            );
            head(&mut self.arrows, x2, line_y, dir, sync);
            let _ = write!(self.arrows, "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" class=\"{label_class}\">{text}</text>", js((x1 + x2) / 2.0 - dir * 3.5 + 0.5), js(line_y - 3.0));
        }
        let number_x = x1.min(x2) - 3.0;
        self.include_horizontal(number_x - text_width(&number, 12.0), number_x);
        let _ = write!(
            self.arrows,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" class=\"seq-number\">{number}</text></g>",
            js(number_x),
            js(line_y - 3.0)
        );
        if create {
            self.columns[to].creations.push(self.y);
            self.y += 56.0;
        } else if from == to {
            self.y += 54.0;
        } else if reply && !self.activation.is_empty() {
            self.y += 16.0;
        } else {
            self.y += 32.0;
        }
        result
    }

    fn draw_fragment(
        &mut self,
        fragment: &Fragment<'_>,
        bottom: f64,
        reference: Option<(f64, f64)>,
    ) {
        let (x, width) = reference.unwrap_or((
            -10.0 + fragment.depth as f64 * 10.0,
            self.width + 20.0 - fragment.depth as f64 * 20.0,
        ));
        let caption_width = if fragment.caption.is_empty() {
            0.0
        } else {
            text_width(fragment.caption, 14.0) + text_width("[]", 14.0)
        };
        let section_width = fragment
            .sections
            .iter()
            .map(|(label, _)| text_width(label, 14.0))
            .fold(0.0, f64::max);
        let width = width
            .max(100.0)
            .max(caption_width.max(section_width) + 10.0)
            .max(fragment.child_right - x + 10.0);
        let right = x + width;
        if let Some(parent) = self.fragments.last_mut() {
            parent.child_right = parent.child_right.max(right);
        }
        let number_x = x - 3.0;
        self.include_horizontal(number_x - text_width(&fragment.number, 12.0), right);
        let y = fragment.top;
        let _ = write!(
            self.frames,
            "<g class=\"fragment\" data-kind=\"{}\"><rect class=\"fragment-border\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"4\"/><rect class=\"fragment-header\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"25\"/><path class=\"fragment-icon\" d=\"M{} {}l6 -6 6 6-6 6Z\"/><text class=\"fragment-label\" x=\"{}\" y=\"{}\" dominant-baseline=\"central\">{}</text><text class=\"seq-number\" x=\"{}\" y=\"{}\" text-anchor=\"end\">{}</text>",
            fragment.name.to_lowercase(), js(x + 0.5), js(y + 0.5), js(width - 1.0), js(bottom - y - 1.0),
            js(x + 1.0), js(y + 1.0), js(width - 2.0), js(x + 8.0), js(y + 13.0),
            js(x + 27.0), js(y + 13.0), fragment.name, js(number_x), js(y + 11.0), fragment.number
        );
        if !fragment.caption.is_empty() {
            let _ = write!(
                self.frames,
                "<text class=\"fragment-condition\" x=\"{}\" y=\"{}\">[{}]</text>",
                js(x + 5.0),
                js(y + 42.0),
                esc(fragment.caption)
            );
        }
        for &(label, y) in &fragment.sections {
            let _ = write!(
                self.frames,
                "<line class=\"fragment-separator\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                js(x + if fragment.name == "Par" { 61.0 } else { 1.0 }),
                js(y + 0.5),
                js(x + width - 1.0),
                js(y + 0.5)
            );
            if !label.is_empty() {
                let _ = write!(
                    self.frames,
                    "<text class=\"fragment-section-label\" x=\"{}\" y=\"{}\">{}</text>",
                    js(x + 5.0),
                    js(y + 16.0),
                    esc(label)
                );
            }
        }
        self.frames.push_str("</g>");
    }

    fn marker(&mut self, marker: &Marker, text: &str) {
        let number = self.number();
        match marker {
            Marker::Divider => {
                let y = self.y + 20.0;
                let middle = self.width / 2.0;
                let width = text_width(text, 14.0) + 16.0;
                let _ = write!(self.annotations, "<g class=\"divider\"><line class=\"divider-line\" x1=\"0\" x2=\"{}\" y1=\"{}\" y2=\"{}\"/><rect class=\"divider-bg\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"20\"/><text class=\"divider-label\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text></g>", js(self.width), js(y), js(y), js(middle - width / 2.0), js(y - 10.0), js(width), js(middle), js(y + 4.0), esc(text));
                self.y += 56.0;
            }
            Marker::Reference(ids) => {
                let actor_x = |id: &String| self.index.get(id.as_str()).map(|&i| self.columns[i].x);
                let left = ids
                    .iter()
                    .filter_map(actor_x)
                    .reduce(f64::min)
                    .unwrap_or(40.0)
                    - 50.0;
                let right = ids
                    .iter()
                    .filter_map(actor_x)
                    .reduce(f64::max)
                    .unwrap_or(70.0)
                    + 50.0;
                let f = Fragment {
                    name: "Ref",
                    caption: text,
                    top: self.y,
                    depth: 0,
                    number,
                    sections: Vec::new(),
                    child_right: 0.0,
                };
                self.draw_fragment(&f, self.y + 55.0, Some((left, right - left)));
                self.y += 71.0;
            }
        }
    }

    fn comment(&mut self, message: &Message) {
        let x = message
            .from
            .as_deref()
            .and_then(|id| self.index.get(id))
            .map_or(0.0, |&i| {
                self.columns[i].x + 1.0 + 7.0 * self.depth(i) as f64
            });
        for line in message.text.lines() {
            let _ = write!(
                self.annotations,
                "<text x=\"{}\" y=\"{}\" class=\"comment-text\">",
                js(x),
                js(self.y + 15.0)
            );
            let mut width = 0.0;
            for segment in parse_markdown(line) {
                if let Seg::Text(text, style) = segment {
                    width += arial_width(&text, 14.0, style);
                    let attrs = match style {
                        FontStyle::Bold => " font-weight=\"bold\"",
                        FontStyle::Italic => " font-style=\"italic\"",
                        _ => "",
                    };
                    let _ = write!(self.annotations, "<tspan{attrs}>{}</tspan>", esc(&text));
                }
            }
            self.include_horizontal(x, x + width);
            self.annotations.push_str("</text>");
            self.y += 20.0;
        }
    }
}

fn fragment_name(kind: LineType) -> Option<&'static str> {
    Some(match kind {
        LineType::AltStart => "Alt",
        LineType::LoopStart => "Loop",
        LineType::ParStart => "Par",
        LineType::OptStart => "Opt",
        LineType::BreakStart => "Try",
        LineType::CriticalStart => "Critical",
        LineType::RectStart => "Section",
        _ => return None,
    })
}

fn text_width(text: &str, size: f64) -> f64 {
    arial_width(text, size, FontStyle::Regular).round()
}

fn head(svg: &mut String, x: f64, y: f64, dir: f64, full: bool) {
    let tail = js(x - dir * 6.0);
    let _ = write!(
        svg,
        "<path class=\"arrow-head{}\" d=\"M{tail} {}L{} {}L{tail} {}{}\"/>",
        if full { "" } else { " arrow-open" },
        js(y - 3.5),
        js(x),
        js(y),
        js(y + 3.5),
        if full { "Z" } else { "" }
    );
}

fn participant(out: &mut String, col: &Column<'_>, top: f64) {
    let actor = col.actor;
    if actor.id == "_STARTER_" {
        let _ = write!(
            out,
            r#"<g class="participant participant-starter" data-participant="_STARTER_"><rect class="participant-box" x="{}" y="{}" width="78" height="38" rx="3"/><g class="participant-icon" transform="translate({}, {})">{ACTOR}</g></g>"#,
            js(col.x - 39.0),
            js(top + 1.0),
            js(col.x - 14.0),
            js(top + 8.0)
        );
        return;
    }
    let detail = col.detail;
    let color = detail
        .and_then(|d| d.color.as_deref())
        .and_then(safe_css_value);
    let fill = color.map_or_else(String::new, |c| format!(" style=\"fill:{c}\""));
    let _ = write!(
        out,
        "<g class=\"participant\" data-participant=\"{}\"><rect class=\"participant-box\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"38\" rx=\"3\"{fill}/>",
        esc(&actor.id), js(col.x - col.width / 2.0 + 1.0), js(top + 1.0), js(col.width - 2.0)
    );
    let annotation = detail
        .and_then(|d| d.annotation.as_deref())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let icon = match annotation.as_str() {
        "actor" => Some(ACTOR),
        "database" => Some("<ellipse cx=\"12\" cy=\"5\" rx=\"9\" ry=\"3\"/><path d=\"M3 5v14c0 4 18 4 18 0V5M3 12c0 4 18 4 18 0\"/>"),
        "boundary" => Some("<circle cx=\"15\" cy=\"12\" r=\"7\"/><path d=\"M2 5v14m0-7h6\"/>"),
        "control" => Some("<circle cx=\"12\" cy=\"13\" r=\"8\"/><path d=\"M12 5l4-4m-4 4 5 1\"/>"),
        "entity" => Some("<circle cx=\"12\" cy=\"11\" r=\"8\"/><path d=\"M3 21h18\"/>"),
        "ec2" | "lambda" | "azurefunction" | "sqs" | "sns" | "iam" => Some("<path d=\"M4 4h16v16H4zM8 15l4-7 4 7\"/>"),
        _ => None,
    };
    let mut x = col.x;
    if let Some(icon) = icon {
        let _ = write!(
            out,
            "<g class=\"participant-icon\" transform=\"translate({}, {})\">{icon}</g>",
            js(col.x - col.width / 2.0 + 7.0),
            js(top + 8.0)
        );
        x += 12.0;
    }
    let label = detail.and_then(|d| d.emoji.as_deref()).map_or_else(
        || actor.description.clone(),
        |emoji| format!("{emoji} {}", actor.description),
    );
    let mut y = top + 19.75;
    if let Some(stereotype) = detail.and_then(|d| d.stereotype.as_deref()) {
        let _ = write!(out, "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" dominant-baseline=\"central\" class=\"stereotype-label\">«{}»</text>", js(x), js(y - 8.0), esc(stereotype));
        y += 8.0;
    }
    let _ = write!(out, "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" dominant-baseline=\"central\" class=\"participant-label\">{}</text></g>", js(x), js(y), esc(&label));
}
