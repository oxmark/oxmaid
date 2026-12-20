//! Swimlane lanes: `src/render/lanes.ts` (`lanesOf`, `laneBox`, `drawLane`, `makeLanes`) and
//! the lane side of `src/render/render.ts` (`lanesFor`). When the `swimlane` engine lays a
//! flowchart out, each top-level group is a lane, drawn as v12's swimlane cluster: a title band
//! and a body. Loose nodes sit in a lane the engine makes, which the model does not have.
//! v12's warnings for shared nodes and nested lanes (`SWIMLANE_SHARED_NODE`,
//! `SWIMLANE_NESTED_LANE`) change nothing in the drawing and are not kept.

use std::collections::HashSet;

use super::document::{cls, PaletteTint};
use super::prepare::{NodeView, Prepared};
use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::types::{Dir, LayoutModel, LayoutModelGroup};
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::path::rotate;
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, Attr, Attrs, SvgWriter};
use crate::v13::core::theme::Theme;

/// Whether the render lays out with the `swimlane` layout (`layoutName`): then the drawing
/// has lanes (`ctx.layoutPart`, flowchart's `layoutParts`).
pub(crate) fn is_swimlane_layout(config: &Map) -> bool {
    matches!(config.get("layout"), Some(Value::Str(s)) if s == "swimlane")
}

/// The lanes of a render the swimlane engine laid out (`lanesOf`): its top-level groups, the
/// engine's default lane included, in the layout's order.
pub(crate) struct Lanes {
    ids: Vec<String>,
    set: HashSet<String>,
}

impl Lanes {
    pub(crate) fn new(layout: &LayoutModel, flow: &Prepared<'_>) -> Lanes {
        let ids: Vec<String> = layout
            .groups
            .iter()
            .filter(|(id, _)| flow.view(id).is_none_or(|v| v.parent.is_none()))
            .map(|(id, _)| id.to_string())
            .collect();
        let set = ids.iter().cloned().collect();
        Lanes { ids, set }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.set.contains(id)
    }

    /// The lanes the engine made (no subgraph), in order.
    pub(crate) fn made<'a>(&'a self, flow: &'a Prepared<'_>) -> impl Iterator<Item = &'a str> {
        self.ids
            .iter()
            .filter(|id| flow.view(id).is_none())
            .map(String::as_str)
    }
}

/// A rect: left, top, width, height.
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// `laneBox`: a lane's title band and body, and whether its label is turned (−90°). The band
/// runs from the box's start to twice the title's offset: on top for TB and BT, on the left for
/// LR and RL.
fn lane_box(b: &LayoutModelGroup, direction: Dir) -> (Rect, Rect, bool) {
    let turned = matches!(direction, Dir::LR | Dir::RL);
    let left = b.x - b.width / 2.0;
    let top = b.y - b.height / 2.0;
    if turned {
        let band = js_min(b.width, js_max(0.0, 2.0 * (b.title.x - left)));
        return (
            Rect {
                x: left,
                y: top,
                width: band,
                height: b.height,
            },
            Rect {
                x: left + band,
                y: top,
                width: b.width - band,
                height: b.height,
            },
            turned,
        );
    }
    let band = js_min(b.height, js_max(0.0, 2.0 * (b.title.y - top)));
    (
        Rect {
            x: left,
            y: top,
            width: b.width,
            height: band,
        },
        Rect {
            x: left,
            y: top + band,
            width: b.width,
            height: b.height - band,
        },
        turned,
    )
}

/// What a lane is painted with (`Paints.cluster` and `Paints.laneStroke`).
pub(crate) struct LanePaint<'p> {
    pub fill: &'p str,
    pub stroke: &'p str,
    pub stroke_width: &'p str,
    pub text: &'p str,
}

/// `drawLane`: `rect.swimlane-body` and `rect.swimlane-title`, then the label, centred in the
/// band and turned −90° when the band is on the left. The palette slot paints both rects; the
/// author's `style` and `classDef` still win. `view` is `None` for a lane the engine made.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_lane(
    w: &mut SvgWriter,
    theme: &Theme,
    paint: &LanePaint<'_>,
    direction: Dir,
    id: &str,
    b: &LayoutModelGroup,
    view: Option<&NodeView<'_>>,
    slot: Option<PaletteTint>,
) {
    let (title, body, turned) = lane_box(b, direction);
    let classes = view.map_or(String::new(), |v| cls(v.classes));
    w.open(
        "g",
        &[
            ("class", Attr::Owned(format!("cluster swimlane{classes}"))),
            ("data-id", Attr::Str(id)),
            ("data-ast", view.map(|v| v.ast).into()),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
        ],
    );
    let fill = slot
        .as_ref()
        .and_then(|s| s.fill.as_deref())
        .unwrap_or(paint.fill);
    let stroke = slot.as_ref().map_or(paint.stroke, |s| s.stroke.as_str());
    for (class, r) in [("swimlane-body", body), ("swimlane-title", title)] {
        let mut attrs: Attrs<'_> = vec![
            ("class", Attr::Str(class)),
            ("x", Attr::Num(r.x)),
            ("y", Attr::Num(r.y)),
            ("width", Attr::Num(r.width)),
            ("height", Attr::Num(r.height)),
            ("fill", Attr::Str(fill)),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Str(paint.stroke_width)),
        ];
        if let Some(v) = view {
            for (n, val) in &v.style.shape {
                set_attr(&mut attrs, n, Attr::Str(val));
            }
        }
        w.outline(OutlineRole::Group, OutlineTag::Rect, &attrs);
    }
    if let Some(v) = view {
        let (x, y) = (b.title.x, b.title.y);
        let ink = v.style.shape_get("fill").and_then(|f| theme.ink(f));
        let mut text: Attrs<'_> = vec![
            ("class", Attr::Str("cluster-label swimlane-label")),
            (
                "transform",
                turned
                    .then(|| rotate(-90.0, Some((x, y))))
                    .map_or(Attr::None, Attr::Owned),
            ),
            ("fill", Attr::Str(ink.unwrap_or(paint.text))),
        ];
        for (n, val) in &v.style.text {
            set_attr(&mut text, n, Attr::Str(val));
        }
        w.label(&v.label, x, y, &text);
    }
    w.close();
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile swimlanes neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let parallel = format!("swimlane-beta\n{}", "a-->b\n".repeat(120));
        let invisible = format!("swimlane-beta LR\n{}", "a~~~b\nb-.-a\n".repeat(60));
        let hub = format!(
            "swimlane-beta TB\n{}{}",
            (0..6)
                .map(|l| format!("subgraph L{l}\nh{l}\nend\n"))
                .collect::<String>(),
            (0..240)
                .map(|i| format!("h{}-->n{i}\n", i % 6))
                .collect::<String>()
        );
        let loops = format!("swimlane-beta\nsubgraph L\n{}end", "a-->a\n".repeat(80));
        let nested = format!(
            "swimlane-beta\nsubgraph L\n{}a\n{}end\nb-->a",
            "subgraph s\n".repeat(60),
            "end\n".repeat(60)
        );
        let crossing = format!(
            "swimlane-beta RL\n{}{}",
            (0..8)
                .map(|l| format!(
                    "subgraph L{l}\n{}end\n",
                    (0..6)
                        .map(|i| format!("n{}\n", l * 6 + i))
                        .collect::<String>()
                ))
                .collect::<String>(),
            (0..48)
                .map(|i| format!("n{i}-->|e{i}|n{}\n", (i * 29 + 7) % 48))
                .collect::<String>()
        );
        let sources = [
            parallel.as_str(),
            invisible.as_str(),
            hub.as_str(),
            loops.as_str(),
            nested.as_str(),
            crossing.as_str(),
            "swimlane-beta",
            "swimlane-beta BT\nsubgraph A\nend\nsubgraph B\nsubgraph C\nend\nend",
            "swimlane-beta\nsubgraph A\nx\nend\nsubgraph B\nx\ny\nend\nA-->B\nB-->A\nx-->A",
            "swimlane-beta LR\nsubgraph A[\"`**a**`\"]\nx[\"`- a\n- b`\"]\nend\nx-- \"long long long long long long label\" -->y",
            "---\nconfig:\n  swimlane:\n    ignoreCrossLaneEdges: x\n    optimizeRanksByCrossings: 0\n    automaticLaneOrdering: null\n    lineHops: 7\n    curve: nope\n---\nswimlane-beta\nsubgraph A\na-->b\nend\nb-->c",
            "%%{init: {\"config\": {\"lineHops\": \"gap\", \"look\": \"handDrawn\"}, \"layout\": \"swimlane\"}}%%\nswimlane\nsubgraph A\na\nend\na-->b-->a",
            "---\nconfig:\n  layout: swimlane\n---\nstateDiagram-v2\n[*]-->A\nstate A {\n[*]-->B\n}\nA-->[*]",
            "---\nconfig:\n  layout: swimlane\n---\nclassDiagram\nnamespace N {\nclass A\n}\nA<|--B\nB-->B",
            "---\nconfig:\n  layout: swimlane\n  look: handDrawn\n---\nflowchart TD\nsubgraph A\na@{ shape: cloud }\nend\na-->b",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }

    /// The engine's cost grows with the edges that cross or share a track, as Mermaid's does;
    /// a mid-sized random swimlane renders well within a second in release builds.
    #[test]
    fn random_swimlane_renders() {
        let src = crate::v13::core::layout::swimlane::debug::random_source(3, 6, 50, 80);
        let svg = crate::render_with(&src, &RenderOptions::mermaid13()).unwrap();
        assert!(svg.contains("swimlane-body"));
    }
}
