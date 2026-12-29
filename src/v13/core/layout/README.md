# Mermaid 13 layout engines

Ports of `packages/core/src/layout/` of Mermaid 13.0.0. Every engine is a
pure function, graph in, positions and routes out: no text measuring, no
SVG. A diagram port measures its boxes and labels, builds a
[`LayoutGraph`](types.rs), calls an engine through
[`layout_titles`](title_ladder.rs) (what `ctx.layout` does), and draws the
[`LayoutModel`](types.rs) it gets back.

Each engine is replayed bit for bit against calls recorded from Mermaid
13.0.0 (`replay.rs`, `tools/conformance/v13-layout`).

## Calling an engine

```rust
use crate::v13::core::layout::{layered, title_ladder, types::*};

let graph = LayoutGraph {
    direction: Dir::TB,
    nodes: vec![/* LayoutNode { id, width, height, parent, shape, span, … } */],
    edges: vec![/* LayoutEdge { id, source, target, min_len: 1.0, label, … } */],
    groups: vec![/* LayoutGroup { id, parent, padding, title, direction, … } */],
    spacing: LayoutSpacing { node: 50.0, rank: 50.0, edge: 20.0 },
    diagram_padding: Some(8.0),
    routing: Some(EdgeRouting::Stepped),
    head_room: Some(7.0),
    ..LayoutGraph::default()
};
// As `ctx.layout(graph)` (layoutCall in core's draw context):
let engine = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| layered::layered(g);
let model = title_ladder::layout_titles(&engine, &graph, &mut Vec::new())?;
```

Ids are strings, as in TypeScript; an edge end is a node id or a group id.
Every optional TypeScript field is an `Option` (or `Vec`/`bool` where
absence and empty mean the same); `None` behaves as `undefined`.
`LayoutGraph::metrics` defaults to the px profile (`units::PX_ENGINE`).

Input errors (`check`, `check.rs`) come back as `Err(LayoutError)` with
Mermaid's exact message (`layout: width of node 'a' must be a finite number
>= 0, got NaN`, …). None of the engines panicked on the recorded corpus or
on about 20 000 seeded random graphs (the replay catches panics); the loops
keep Mermaid's work limits (`MAX_PORTS`, crossing budgets, the ladder of four
layouts, end-label tries, …), and `compass`'s bucket index falls back to a
linear scan for huge boxes, where TypeScript would loop for ever.

### The model

| Field | Meaning |
| --- | --- |
| `width`, `height` | The drawing, padding included. |
| `nodes[id]` | Centre `x`, `y` and the box size given. |
| `edges[id].points` | The route, `RoutePoint { x, y, h }`: `h` is `axis: 'h'`, the way the route runs into the point. |
| `edges[id].ports` | `(source side, target side)`. |
| `edges[id].label`, `start_label`, `end_label` | Centres, when the edge has those labels. |
| `edges[id].curve`, `radius` | Only engines that ask for a curve set them; the ported ones never do. |
| `groups[id]` | Centre, size, and `title` (the title's centre). |
| `direction` | The graph's. |

`IdMap` keeps insertion order, like a JavaScript `Map`: draw in that order.

## Engines

| Engine | Rust | TypeScript | Notes |
| --- | --- | --- | --- |
| `layered` | `layered::layered(&graph)` | `layered/index.ts` and the files beside it | The default graph engine. `grid` lays out in character cells (see below). |
| `honourSides` | `layered::sides::honour_sides(&graph, model)` | `layered/sides.ts` | Redraws the edges that name `sides`, after `layered`. |
| `tree` | `tree::tree(&graph)` | `tree/` | Two-sided tidy tree. |
| `compass` | `compass::compass(&graph)` | `compass/` | Grid placement from edge sides, orthogonal routes. `compass::grid::place_on_grid` is the ASCII facet's placement too. |
| `layoutTitles` | `title_ladder::layout_titles(&engine, &graph, &mut warnings)` | `title-ladder.ts` | Wraps every engine call (`withTitleRoom`, the `auto` title ladder). |
| line hops | `hops::hop_paths(&paths, HopStyle::Arc)` | `hops/hops.ts` | Over the SVG path data of the edges drawn in one frame; `None` where a line does not hop. |
| hop style | `hops::style::line_hops(config, diagram)`, `hop_style(config, section)` | `hops/style.ts` | Which style a render draws: the author's `lineHops`, else the layout's section (`grid.lineHops` is `arc` by default). The pipeline passes it to the writer as `WriterOptions::hops`. |
| hop writer | `hops::writer::HopNotes` | `hops/writer.ts` | Held by `SvgWriter`: notes edge paths per frame (`outline(Edge, …)`, `plain_edge`) and rewrites their `d` in `finish`. |
| `swimlane` | `swimlane::swimlane(&graph, tuning)`; `swimlane::layout_call(&graph, config)` as `ctx.layout` | `swimlane/` (adapter, phases 0–4, orthogonal router, `direction/*` post-processing, self-loops, terminal reattach, nested titles) | Lanes are the top-level groups (plus a default lane for loose nodes); orthogonal routes. Tuning from `config.swimlane` (`ignoreCrossLaneEdges`, `optimizeRanksByCrossings`, `automaticLaneOrdering`). Any graph diagram may select it with `layout: swimlane` (`plugin_layout` has the arm); only flowchart draws lanes (`diagrams/flowchart/lanes.rs`). `lineHops` defaults to `arc` under it (`swimlane.lineHops`). Replayed bit for bit (`tests/fixtures/v13-layout/swimlane.txt`: 40 recorded calls, 250 random graphs). `js_sort` reproduces V8's whole `Array.prototype.sort` (`swimlane/sort.rs`, TimSort with galloping), so an inconsistent comparator gives V8's order and never panics. |
| `grid` (plugin) | `crate::v13::layout::plugin_layout(config, &graph)`; `crate::v13::layout::grid::layout_grid(&graph, grid_section, &LIMITS, &mut warn)` | `packages/layout-grid/src` | Placements (`row`, `column`, alignment, `grid.placements`), frames, lattice router, label avoidance, `grid.curve`/`edgeCornerRadius`. Replayed bit for bit (`tests/fixtures/v13-layout/grid.txt`, recorder in `tools/conformance/v13-layout/grid/`). `plugin_layout` returns `None` when the layout is not a ported plugin, so a diagram falls back to its own engine. |

### Character cells

Text output lays every graph out with `layered`, on the cell profile of
`units.rs` (`cell_profile(roomy)`): a unit is a character cell, `LayoutGraph::grid`
is `Some(1.0)` and `metrics` the profile's engine constants. `layered/grid.rs`
(`layered/grid*.ts`) then moves boxes and routes to whole cells. A diagram reads
its lengths from `ctx.units`, which SVG output gives the px profile.
`v13::layout::text_layout` is `ctx.layout` there: it also turns or tightens the
graph to fit `ascii.maxWidth`.

### Swimlane cost

The swimlane engine has no work limit in Mermaid, and none is added: its
post-processing passes compare edges pairwise where their extents meet, so
the cost grows about quadratically with edges that cross or share a track.
The Rust port runs the same steps 2.5 to 5 times faster than Mermaid 13
(400 nodes and 640 random edges: 4.0 s against 10.7 s; 1000 parallel
invisible edges between two nodes: 9.7 s against 49 s). Maps hash with
`crate::grid::hash` (SipHash dominated the profile), and the `toFixed(3)`
path keys are numbered once per spelling (`swimlane::FixedKeys`).

The plugin engines `layout-elk` and `layout-tidy-tree` live in
`src/v13/layout` (`elk::elk_engine`, `tidy_tree::tidy_tree`);
`v13::layout::plugin_layout(config, &graph)` is `ctx.layout` for a
`layout` name a plugin lays out (`elk`, `elk.<algorithm>`, `grid`,
`tidy-tree`, and core's `swimlane`),
through `layoutTitles`, and `None` for any other name. Their replays are
`v13::layout::*::tests` (fixtures `elk.txt`, `tidy.txt`, recorded with
`tools/conformance/v13-layout/record-plugins.sh`). The crate's ELK port has
`layered`, `box` and `rectpacking`; the other ELK algorithms (`stress`,
`force`, `mrtree`, `sporeOverlap`, `radial`) and the ELK Layered strategies
the port lacks (greedy and model-order cycle breaking, other layering and
node placement strategies, merged edges, node model order in crossing
minimisation, north/south ports, separately laid out groups with ports and a
minimum size) lay out with core's `layered` instead.

Shared helpers: `check.rs` (`check_graph`, the check compass, swimlane and
tree share), `title.rs` (`title_point`, `title_low`, `title_align`),
`title_room.rs`, `validate.rs` (`count_title_crossings`), `box_exit.rs`,
`rect.rs`, `units.rs` (`LayoutMetrics`, `PX_ENGINE`, `PX_BUILDER`), and in
`mod.rs` `js_number` (`String(n)`), `js_round` (`Math.round`) and
`to_fixed3` (`toFixed(3)`).

## Which diagram calls which engine

Recorded from the fixture corpus (`tests/fixtures/svg`) rendered by
Mermaid 13.0.0. Every call goes through `layout_titles`.

| Diagram | Engine | Options it passes |
| --- | --- | --- |
| flowchart | `layered` (also for `layout: dagre`/`layered`); `swimlane` for `layout: swimlane`; plugins for `elk`, `grid` | spacing 50/50/20, `diagramPadding` 8 (0 or rank 100 with some configs), `routing: stepped`, `headRoom` 7; nodes with `shape`, `span`; groups with `direction`, `title`, `padding`; edges with `label`, `heads` |
| class | `layered` (`elk` plugin when asked) | as flowchart; edges with `startLabel`/`endLabel` (multiplicities), `startMarker`/`endMarker`, `heads` |
| state | `layered` | as flowchart; nodes and groups with `order` |
| er | `layered` (`elk` plugin when asked) | spacing node 40, rank 80, edge 20; `diagramPadding` 20; `stepped`; `headRoom` 7 |
| requirement | `layered` (`elk` plugin when asked) | `headRoom` 20; `startMarker`/`endMarker` |
| agentflow | `layered` | as flowchart |
| usecase | `layered` | `routing: curved`, `diagramPadding` 20 or 24 |
| mindmap | `tree` (`layout: tidy-tree` → plugin; `layered` when named) | spacing node 20, rank 40, edge 20; `diagramPadding` 10; `twoSided` |
| architecture | `compass`; with a flow engine (`layered`, …) its model goes through `honour_sides` | spacing 50/50/20, `diagramPadding` 40; nodes with `anchorY` (the icon line); edges with `sides`, `border`; `align` hints |
| json | `layered` with edge `ports` (`side: facing`), then `honour_sides` | |
| swimlane, `layout: swimlane` | `swimlane` | as flowchart |

Line hops (`hop_paths`) run on er, flowchart, requirement, state, swimlane
and grid layouts when `lineHops` is on.

Every value here is what the recorded inputs hold; a diagram port should
still read them from its own TypeScript (`layout/prepare.ts` of each
diagram package), which may pass more under other configs.
