//! Event modeling diagrams.
//!
//! Ports `@mermaid-js/diagram-eventmodeling`: `src/model.ts`, `src/plugin.ts`, `src/structure.ts`,
//! `src/frames.ts`, `src/tabs.ts`, `src/config.ts` and `src/parser/convert.ts` (`dataText`)
//! here, the layout (`src/layout/{layout,under,self-loop,detour,geometry,metrics}.ts`) in
//! [`layout`], the render (`src/render/{render,paint,curve}.ts`) in [`render`].
//!
//! The grammar is v12's, so the statements are read by the Mermaid 12 parser
//! ([`crate::event_modeling::parse`]) and converted to the v13 model.

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod detour;
mod layout;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::{limit_error, Limits};
use crate::v13::core::theme::DiagramTable;
use std::collections::HashMap;

pub(crate) use ascii::ascii;
pub(crate) use render::render;

/// The event modeling theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::EVENTMODELING_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::EVENTMODELING_SECTION,
    defaults: Some(generated::eventmodeling_config_defaults),
    layout: generated::EVENTMODELING_LAYOUT,
};

/// `EventModelKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Ui,
    Pcr,
    Cmd,
    Rmo,
    Evt,
}

/// `EventModelFrame` (the parts the layout reads).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    pub(crate) id: String,
    pub(crate) reset: bool,
    pub(crate) kind: Kind,
    /// The written kind keyword.
    pub(crate) keyword: String,
    pub(crate) name: String,
    pub(crate) sources: Vec<String>,
    pub(crate) source_ast_ids: Vec<String>,
    pub(crate) data_ref: Option<String>,
    /// `data.text`.
    pub(crate) data: Option<String>,
    pub(crate) ast: String,
}

/// `EventModel` (the parts the layout and render read).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EventModel {
    pub(crate) frames: Vec<Frame>,
    /// `dataBlocks`: name and text.
    pub(crate) data_blocks: Vec<(String, String)>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
}

/// `expandTabs`: tabs to the next multiple of 4 columns.
pub(crate) fn expand_tabs(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\t') {
        return line.into();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut n = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let k = 4 - (n % 4);
            out.extend(std::iter::repeat_n(' ', k));
            n += k;
        } else {
            out.push(c);
            n += c.len_utf16();
        }
    }
    out.into()
}

/// `dataText`: the text between the braces (the first and the last) or the quotes, dedented
/// and trimmed.
fn data_text(image: &str) -> String {
    let inner = if image.starts_with('{') {
        &image[1..image.rfind('}').unwrap_or(image.len()).max(1)]
    } else {
        let mut c = image.chars();
        c.next();
        c.next_back();
        c.as_str()
    };
    let lines: Vec<std::borrow::Cow<'_, str>> = inner.split('\n').map(expand_tabs).collect();
    let blank = |l: &str| crate::v13::core::svg::style::js_trim(l).is_empty();
    let mut first = 0usize;
    let mut last = lines.len() as isize - 1;
    while (first as isize) <= last && blank(&lines[first]) {
        first += 1;
    }
    while last >= first as isize && blank(&lines[last as usize]) {
        last -= 1;
    }
    let lead = |l: &str| -> usize {
        let body = l.trim_start_matches(crate::v13::core::svg::style::is_js_space);
        l[..l.len() - body.len()].encode_utf16().count()
    };
    let mut indent = usize::MAX;
    for k in first as isize..=last {
        let l = &lines[k as usize];
        if !blank(l) {
            indent = indent.min(lead(l));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for k in first as isize..=last {
        let l: &str = &lines[k as usize];
        let units: Vec<u16> = l.encode_utf16().collect();
        let cut = indent.min(units.len());
        let rest = String::from_utf16_lossy(&units[cut..]);
        out.push(
            rest.trim_end_matches(crate::v13::core::svg::style::is_js_space)
                .to_string(),
        );
    }
    out.join("\n")
}

/// Parses an event modeling diagram: v12's grammar, converted to the v13 model.
pub(crate) fn parse(src: &str, limits: &Limits) -> crate::Result<EventModel> {
    use crate::event_modeling::{EntityType, FrameKind};
    let (v12, keywords) = crate::event_modeling::parse_with_keywords(src)?;
    if v12.frames.len() > limits.max_nodes {
        return Err(limit_error(format!(
            "The diagram has {} frames, over the limit of {}. The limit is set by the page or app that renders the diagram.",
            v12.frames.len(),
            limits.max_nodes
        )));
    }
    let mut mentions: HashMap<String, usize> = HashMap::new();
    let mut id = |base: String| {
        let n = mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{n}")
        }
    };
    let mut frames = Vec::with_capacity(v12.frames.len());
    let mut edges = 0usize;
    for (f, keyword) in v12.frames.into_iter().zip(keywords) {
        let ast = id(format!("frame:{}", f.id));
        let source_ast_ids = f
            .sources
            .iter()
            .map(|s| id(format!("relation:{s}->{}", f.id)))
            .collect();
        edges += f.sources.len().max(1);
        frames.push(Frame {
            reset: f.kind == FrameKind::Reset,
            kind: match f.entity_type {
                EntityType::Ui => Kind::Ui,
                EntityType::Processor => Kind::Pcr,
                EntityType::Command => Kind::Cmd,
                EntityType::ReadModel => Kind::Rmo,
                EntityType::Event => Kind::Evt,
            },
            keyword,
            name: f.entity,
            sources: f.sources,
            source_ast_ids,
            data_ref: f.data_reference,
            data: f.inline_data.map(|d| data_text(&d.value)),
            ast,
            id: f.id,
        });
    }
    if edges > limits.max_edges {
        return Err(limit_error(format!(
            "The diagram has {edges} relations, over the limit of {}. The limit is set by the page or app that renders the diagram.",
            limits.max_edges
        )));
    }
    Ok(EventModel {
        frames,
        data_blocks: v12
            .data
            .into_iter()
            .map(|d| (d.id, data_text(&d.data.value)))
            .collect(),
        acc_title: String::new(),
        acc_descr: String::new(),
    })
}

/// `EventModelBand`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Band {
    Trigger,
    State,
    Stream,
}

impl Band {
    fn of(kind: Kind) -> Band {
        match kind {
            Kind::Ui | Kind::Pcr => Band::Trigger,
            Kind::Cmd | Kind::Rmo => Band::State,
            Kind::Evt => Band::Stream,
        }
    }

    /// `BANDS`: first index, label, namespace prefix.
    fn info(self) -> (usize, &'static str, &'static str) {
        match self {
            Band::Trigger => (0, "UI/Automation", "UI/A: "),
            Band::State => (100, "Command/Read Model", "C/RM: "),
            Band::Stream => (200, "Events", "Stream: "),
        }
    }
}

/// `EventModelLane`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lane {
    pub(crate) index: usize,
    pub(crate) label: String,
}

/// `EventModelBox`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoxItem {
    pub(crate) frame: usize,
    pub(crate) lane: usize,
    pub(crate) name: String,
    pub(crate) data: Option<String>,
}

/// `EventModelRelation`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Relation {
    pub(crate) source: usize,
    pub(crate) target: usize,
    pub(crate) id: String,
    pub(crate) ast: Option<String>,
}

/// `EventModelStructure`.
pub(crate) struct Structure {
    pub(crate) lanes: Vec<Lane>,
    pub(crate) boxes: Vec<BoxItem>,
    pub(crate) relations: Vec<Relation>,
}

/// `eventModelStructure`.
pub(crate) fn structure(model: &EventModel) -> Structure {
    let frames = &model.frames;
    // Lanes by key (`band` or `band namespace`), in first-use order.
    let mut keys: HashMap<(Band, Option<String>), usize> = HashMap::new();
    let mut lanes: Vec<Lane> = Vec::new();
    let mut next: HashMap<Band, usize> = HashMap::new();
    let mut first_data: HashMap<&str, &str> = HashMap::new();
    for (name, text) in &model.data_blocks {
        first_data.entry(name.as_str()).or_insert(text.as_str());
    }
    let mut lane_of: Vec<usize> = Vec::with_capacity(frames.len());
    let mut boxes = Vec::with_capacity(frames.len());
    for (k, f) in frames.iter().enumerate() {
        let band = Band::of(f.kind);
        let parts: Vec<&str> = f.name.split('.').collect();
        let namespace = (parts.len() == 2).then(|| parts[0].to_string());
        let key = (band, namespace.clone());
        let lane = match keys.get(&key) {
            Some(&i) => i,
            None => {
                let (first, label, prefix) = band.info();
                let lane = match &namespace {
                    None => Lane {
                        index: first,
                        label: label.to_string(),
                    },
                    Some(ns) => {
                        let index = *next.get(&band).unwrap_or(&(first + 1));
                        next.insert(band, index + 1);
                        Lane {
                            index,
                            label: format!("{prefix}{ns}"),
                        }
                    }
                };
                lanes.push(lane);
                keys.insert(key, lanes.len() - 1);
                lanes.len() - 1
            }
        };
        lane_of.push(lane);
        let data = f
            .data_ref
            .as_deref()
            .and_then(|r| first_data.get(r).map(|t| t.to_string()))
            .or_else(|| f.data.clone());
        boxes.push(BoxItem {
            frame: k,
            lane,
            name: if parts.len() == 2 {
                parts[1].to_string()
            } else {
                f.name.clone()
            },
            data,
        });
    }
    // Lanes sorted by index (stable), boxes renumbered.
    let mut order: Vec<usize> = (0..lanes.len()).collect();
    order.sort_by_key(|&i| lanes[i].index);
    let mut at = vec![0usize; lanes.len()];
    for (k, &i) in order.iter().enumerate() {
        at[i] = k;
    }
    let relations = relations(frames, &lane_of);
    for b in &mut boxes {
        b.lane = at[b.lane];
    }
    let lanes = order.into_iter().map(|i| lanes[i].clone()).collect();
    Structure {
        lanes,
        boxes,
        relations,
    }
}

fn relations(frames: &[Frame], lane_of: &[usize]) -> Vec<Relation> {
    let mut first_of: HashMap<&str, usize> = HashMap::new();
    for (k, f) in frames.iter().enumerate() {
        first_of.entry(f.id.as_str()).or_insert(k);
    }
    let mut out: Vec<(usize, usize, Option<String>)> = Vec::new();
    let mut run_start: Vec<usize> = Vec::with_capacity(frames.len());
    for (target, f) in frames.iter().enumerate() {
        let start = if target > 0 && lane_of[target - 1] == lane_of[target] {
            run_start[target - 1]
        } else {
            target
        };
        run_start.push(start);
        if !f.sources.is_empty() {
            let mut ast_of: Vec<(&str, String)> = Vec::new();
            for (k, id) in f.sources.iter().enumerate() {
                if !ast_of.iter().any(|(i, _)| *i == id) {
                    let ast = f
                        .source_ast_ids
                        .get(k)
                        .cloned()
                        .unwrap_or_else(|| format!("relation:{id}->{}", f.id));
                    ast_of.push((id, ast));
                }
            }
            let mut sources: Vec<usize> = ast_of
                .iter()
                .filter_map(|(id, _)| first_of.get(id).copied())
                .filter(|&k| k <= target)
                .collect();
            sources.sort_unstable();
            for source in sources {
                let sid = frames[source].id.as_str();
                let ast = ast_of
                    .iter()
                    .find(|(i, _)| *i == sid)
                    .map(|(_, a)| a.clone())
                    .unwrap_or_default();
                out.push((source, target, Some(ast)));
            }
            continue;
        }
        if target == 0 || f.reset {
            continue;
        }
        let before = target - 1;
        let source = if lane_of[before] == lane_of[target] {
            run_start[before] as isize - 1
        } else {
            before as isize
        };
        if source >= 0 {
            out.push((source as usize, target, None));
        }
    }
    let mut used: std::collections::HashSet<String> =
        out.iter().filter_map(|(_, _, a)| a.clone()).collect();
    out.into_iter()
        .map(|(source, target, ast)| match ast {
            Some(a) => Relation {
                source,
                target,
                id: a.clone(),
                ast: Some(a),
            },
            None => {
                let base = format!("relation:{}->{}", frames[source].id, frames[target].id);
                let mut id = base.clone();
                let mut n = 2;
                while used.contains(&id) {
                    id = format!("{base}@{n}");
                    n += 1;
                }
                used.insert(id.clone());
                Relation {
                    source,
                    target,
                    id,
                    ast: None,
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let mut many = String::from("eventmodeling\n");
        for i in 0..600 {
            let kind = ["ui", "cmd", "evt", "rmo", "pcr"][i % 5];
            many.push_str(&format!("tf {i} {kind} N{i}"));
            if i > 3 {
                many.push_str(&format!(" ->> {} ->> {}", i - 2, i - 4));
            }
            many.push('\n');
        }
        let sources = [
            many.as_str(),
            "eventmodeling",
            "eventmodeling\ntf 01 ui A ->> 01\n",
            "eventmodeling\ntf 01 evt A\ntf 02 evt B\ntf 03 evt C ->> 01\n",
            "eventmodeling\ntf 01 cmd A { \t\n }\n",
            "eventmodeling\ntf 01 cmd A [[x]]\ndata x {\n\t a\n}\n",
            "eventmodeling\ntf 01 cmd A.B.C\ntf 02 evt X.Y\n",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
