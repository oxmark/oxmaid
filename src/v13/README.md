# Porting a diagram type to Mermaid 13

`src/v13` ports Mermaid 13.0.0 (`/packages` of the Mermaid 13 sources) with the same split as
the TypeScript, so each Rust file names the TypeScript files it reproduces in its top comment:

| TypeScript                     | Rust                         |
| ------------------------------ | ---------------------------- |
| `@mermaid-js/core`             | `src/v13/core/`              |
| `@mermaid-js/shared`           | `src/v13/shared/`            |
| `@mermaid-js/diagram-<type>`   | `src/v13/diagrams/<type>/`   |

The reference is the `mermaid-max` bundle rendered with `deterministic: true` and
`now: Date.UTC(2026, 0, 1)` (`tools/conformance/v13`). A type is done when every case of
`tests/fixtures/svg13/<type>.txt` is byte-identical. `info` and `pie` are the worked examples:
read them first (`diagrams/info/mod.rs` is one file; `diagrams/pie/` splits parser, layout and
render like the package).

## Steps

1. **Generate the static data.** `cd tools/conformance/v13 && node gen-rust.mjs diagram <type>`
   writes `src/v13/diagrams/<type>/generated.rs`: the theme table (`<TYPE>_THEME`), the config
   section (`<TYPE>_SECTION`), its defaults (`<type>_config_defaults()`) and the default layout
   engine (`<TYPE>_LAYOUT`). Declare it as
   `#[rustfmt::skip] #[allow(clippy::all)] mod generated;`. Never edit it by hand.
2. **Declare the plugin**: a `pub(crate) const PLUGIN: Plugin` (`core::config::Plugin`) with the
   generated section, defaults and layout, and `pub(crate) static THEME: &DiagramTable` when the
   package has a `theme` table.
3. **Parse** into a model struct: `pub(crate) fn parse(src: &str, pre: &Preprocessed, …) ->
   crate::Result<Model>`. Parse from `pre.body_start` (front matter is already read). Every error
   is returned here: rendering cannot fail. Map `MermaidError('SYNTAX')` and parse diagnostics of
   severity error to `pipeline::syntax_error(src, byte_offset, msg)`, limit errors (`*_LIMIT`,
   `LimitError`) to `pipeline::limit_error(msg)`. Warnings are dropped.
4. **Lay out and render**: `pub(crate) fn render(model: &Model, ctx: &RenderContext<'_>) ->
   String`, opening the root with `shared::svg::document::open_svg_root` and closing it last.
5. **Wire** it in `src/v13/mod.rs`: a `Model` variant, the `PLUGIN` in `parse`'s match, the
   table and the render call in `Diagram::to_svg`.
6. **Check**: `OXMAID_SVG13_TYPES=<type> OXMAID_SVG_RESTATUS=1 cargo test --release --test
   svg13_conformance`; `OXMAID_CONFORMANCE_OUT=/tmp/x` writes our SVGs to diff against
   `cd tools/conformance/v13 && TZ=UTC node render.mjs case.mmd`.

## The core API

`RenderContext` (`core::pipeline`) is built once per render and passed by reference:

| field         | what                                                                   |
| ------------- | ---------------------------------------------------------------------- |
| `config`      | the resolved config, a `core::config::Map` (read with `ConfigExt`)    |
| `theme`       | `core::theme::Theme`, the theme the config names, with the type's table |
| `measurer`    | `core::text::Measurer`, the table measurer (Arimo, Courier New)       |
| `id_prefix`   | `ctx.idPrefix`, also the root `<svg>` id                               |
| `version`     | `"13.0.0"`                                                             |
| `now`         | `ctx.now`, ms since the epoch                                          |
| `limits`      | `Limits` (`maxNodes`, `maxEdges`, …)                                   |

**Config** (`core::config`). `ctx.config.num("pie.textPosition")`, `.str(..)`, `.flag(..)`,
`.at(..)` read dotted paths and return `None` when the value is missing or of another type —
which is what `typeof x === 'number' ? x : default` in the TypeScript means. The resolution
(defaults, plugin defaults, front matter, directives, secure keys, aliases, `look` stripping,
`theme`/`layout`/`markdownAlwaysOn` resolution, the schema check and v12's sanitising) is done.
`initialize()` does not exist in oxmaid: the integrator layer is always empty.

**Theme** (`core::theme::Theme`), as `ctx.theme` in TypeScript:

- `color(name)`, `length(name)`, `font(name)`, `filter(name)` give the CSS reference
  (`var(--_xx)`) for an attribute **and record the variable as used**: the root style declares
  exactly the variables used, in first-use order. Call them in the same order as the TypeScript,
  and before `open_svg_root` when the TypeScript does.
- `value(name)` (the literal value, e.g. the font stack to measure with), `number(name)`,
  `padding(name, pad)`, `rgba(name)`, `palette(name)`, `ink(fill)` do not record a use.
- `theme.font()` with no argument in TypeScript is `theme.font("fontFamily")`.

**Text** (`core::text`). `FontKey { family: ctx.theme.value("fontFamily"), size, weight }`;
`ctx.measurer.width(text, &font, style)`, `metrics(&font)`. A label is read with
`label_source(text, markdown_string, config.markdownAlwaysOn)` (`readLabel`/`labelSource`) and
laid out with `layout_label(&source.text, &font, max_width, &ctx.measurer, LabelOptions {
markup: source.markup, .. })` into a `MeasuredLabel` (`lines`, `width`, `height`,
`line_height`, `baseline`, `left`). Use `f64::INFINITY` for "no wrapping".

**SVG** (`core::svg`). `SvgWriter` mirrors the stream writer: `open(tag, &attrs)`, `close()`
(writes `/>` for an empty element), `leaf`, `text` (escaped), `style_sheet`, `label(&label, cx,
cy, &attrs)` / `label_with(&label, left, cx, cy, &attrs)` (a `MeasuredLabel` as `<text>` and
`<tspan>`s, centred on `cx, cy`), `finish()`. Attributes are `&[(&str, Attr)]` in the
TypeScript object's order; `Attr` converts from `f64`, `i32`, `&str`, `String`, `Option<T>`
(`None` and `Attr::None` are left out, like `undefined`), and `Attr::List` for number lists.
Numbers go through `num` (JavaScript rounding to 2 decimals, like core's `num`): never format a
float yourself. Also: `to_fixed` (`Number#toFixed`), `js_number` (`String(n)`), `px`,
`PathBuilder` (`pathBuilder`), `translate`, `rotate`, `scale`, `esc`/`esc_attr`, and the style
allow-list checks in `svg::style` (`check_css_color`, `split_top_level`, `check_filter`, …).

**Shared** (`shared`): `svg::document::{open_svg_root, RootOptions, bounds_view_box}`;
`layout::{Rect, RectUnion, PlacedLabel}`; `parser::common_values` (`unquote`,
`is_markdown_string`, `one_line`, `title_value`, `acc_title_value`, `acc_descr_value`);
`parser::rule`, the Langium-family token rules (`Scanner::{keyword, accessibility, string,
digits, blanks, line_tail, trivia}`, `lex`, the `Tokens` cursor with `id()` for AST ids,
`TextValues` for `title`/`accTitle`/`accDescr` and the front-matter title fallback, and
`escape_id` for `idEscaper(ID_RESERVED + ID_CONTROL)`).

## Pitfalls

- **Maths**: `Math.sin`, `cos`, `atan`, `atan2` must come from `crate::fdlibm` (Node's V8
  fdlibm, see "The graph kit" below); `pow`, `exp`, `log`, `hypot`… from `crate::jsmath`; never
  `f64::sin`. `Math.round` is `escape::js_round`. `Math.min`/`max` spread NaN and order -0
  below 0; `f64::min`/`max` do neither: use `escape::js_min`/`js_max`.
- **Strings**: JavaScript indexes UTF-16 units. Byte offsets are fine for ASCII delimiters, but
  any length or slice the output depends on (`text.length`, `slice(0, 24)`, limits) must count
  UTF-16 units.
- **Order**: attribute order, theme-variable first use and element order are all visible in
  the output. Port the TypeScript statement by statement.
- **Defaults**: a config value of the wrong type is ignored, not coerced
  (`typeof tp === 'number'`). `ConfigExt` returns `None` for it.
- **v12 must not move**: `cargo test --release --test svg_conformance` stays green. Share only
  `jsmath`, `ryu`, `rough`, `elk` and v12 parsers that behave the same.
- **No panics**: diagram text is untrusted. No `unwrap` on parsed data, no slicing at offsets
  that may split a character, no recursion without a depth bound.

## The graph kit (`shared/`, for the node/edge/group diagrams)

What flowchart, class, state, ER, requirement, agentflow, use case, block, C4, mindmap,
kanban, architecture, event modeling and swimlane draw with. Each item is checked bit for bit
against the 13.0.0 dist JS by replaying fixtures recorded with
`tools/conformance/v13/kit/record.mjs <section> [count] [seed]` (sections `shapes`, `misc`,
`labels`, `helpers`; small fixtures in `tests/fixtures/v13kit/`, set `V13_KIT_EXTRA=<dir>/` to
replay big ones too, e.g. `/mnt/project-files/oxmaid/v13-kit/`).

- **The writer.** Get it with `ctx.writer("<plugin id>")` once, *after* layout and before
  drawing: it carries the theme's gradient (`useGradient`), the hand-drawn drawer when
  `handDrawn: true` (seeded with `handDrawnSeed` as Mermaid 13 does, `plugins/hand_drawn`),
  and the id prefix. Draw every shape outline with
  `w.outline(OutlineRole::Node|Part|Divider|Mark|Group|Edge|Label, OutlineTag::Rect|…, &attrs)`
  (a plain `leaf` unless the drawer sketches it), an edge line with
  `w.outline(OutlineRole::Edge, OutlineTag::Path, …)` or `w.plain_edge(…)` for one that stays
  plain in every look. A `fill`/`stroke` equal to `theme.outline(name)` (`url(#<scope>-gradient)`
  when the gradient is on) makes `finish()` write the `<defs>`; user-space gradients:
  `w.linear_gradient(&LinearGradient { … })` returns the paint.
- **Node shapes** (`shared/shapes`): `shapes::by_name("rect" | "diamond" | "cylinder" | …)`
  (the TS export names, 57 shapes in `shapes::ALL`) gives a `Shape`:
  `(shape.size)(label_w, label_h, &pads) -> ShapeSize { w, h, dy, dx, frame }`, then
  `(shape.draw)(w, size.w, size.h, &attrs, &line_attrs, &pads)` draws it centred on the origin
  (open a `<g transform>` first); `attrs` is the outline's paint, `line_attrs` the inner lines'.
  `pads = theme_pads(&ctx.theme, pad)`. For edge ends: `shape.inset` (how far in from the box a
  side's outline is), `shape.span`, `shape.points` / `shape.outline` / `shape.polygons()`
  (outline polygons about the centre) and `kit::toward_centre(dx, dy, &polygons)`. Flags:
  `symbol`, `no_label`, `bare`, `plain` (draw `node_paint.plain_stroke` instead of the gradient),
  `solid`. `shared/shapes/outline.rs` has the outline boxes ELK/TALA use.
- **Node paint**: `svg::node_paint::node_paint(&theme, || uses_plain_shapes)` reads the flow
  family's colours in the TS order (the order theme variables first appear in the root style);
  `plain_line` swaps the gradient stroke on a plain shape's inner lines.
- **Edges** (`shared/svg/route.rs`, `arrowheads.rs`): `curve_kind(config curve)` /
  `resolve_curve`, then `draw_edge_route(&model_edge, source, target, curve, start_trim,
  end_trim) -> EdgePath { d, sx, sy, sdx, sdy, ex, ey, edx, edy }` (or `route_path` on points).
  Trims: `marker_trim(kind, &arrowheads(&theme))`; markers are drawn inline with
  `marker(w, kind, LineEnd { x: ex, y: ey, dx: edx, dy: edy }, &MarkerPaint::fill(colour), &g,
  fade)` (`MarkerPaint` writes `fill`, `opacity`, `fill-opacity` in that order).
  `marker_reach` gives a head's extent for label placement.
- **Labels**: `layout_label(text, &font, max_w, &ctx.measurer, LabelOptions { markup,
  inline: Some(&ctx.inline), .. })` reads inline links (`<a href>`, Markdown `[t](url)` in
  Markdown labels, URLs checked by `core/svg/url.rs` at `securityLevel`) and, with
  `imageLabels: true`, images (`<img>`, `![alt](src)`; else a `data:` payload is drawn as `…`).
  Pass `Some(&ctx.inline.tags_only())` where the TS passes `tagsOnly(ctx.inline)` (titles), and
  `inline: None` where it passes none. `w.label(&label, cx, cy, &attrs)` writes the `<a>`s (or
  flattens them inside an enclosing `<a>`) and the `<image>` boxes. Edge labels:
  `svg::graph::edge_label(w, &label, x, y, id, &EdgeLabelPaint { … })`. Author styles:
  `core/svg/declarations.rs` `check_style(&decls, joined) -> CheckedStyle { shape, text }`,
  `graph::text_style(&checked, &font)` for the label font and emphasis bits;
  `core/text/font_size.rs` for `font-size` values. Cut a line to fit with
  `shared::text::truncate_line_with_ellipsis`.
- **Graph building** (`shared/layout`): `graph::graph_spacing(&PX_BUILDER, |key| px, min_rank)`,
  `group_padding`, `labelled_edge`, `grown_box`, `clip_segment`; `pin::layout_node` (pins and
  grid `@{ row, column, … }`), `with_config_pins`, `with_placement_keys`;
  `symbol_end::ends_on_symbols`; `RectUnion`, `union_rects`, `points_box`.
- **Config** (`shared/config`): `readers::{config_number, config_length, font_weight_of, use_max_width, numeric_value, js_to_number}`,
  `GroupTitles::new(config, "flowchart", bottom, own).read(own_value)` + `title_group`,
  `authored_colours`.
- **Icons**: no icon pack is registered (the oracle has
  none), so `ctx.icon` gives no glyph (`null` in the TS): each diagram draws its own fallback
  (architecture and treeView v12's `?` square, `svg::unknown_icon::unknown_icon(w, size)`;
  mindmap the name as written; flowchart its `ICON_UNAVAILABLE` fallback), and `fa:fa-…` in a
  label stays text (`ICON_NOT_RENDERED`).
- **Root**: `svg::document::open_svg_root_with(w, ctx, &o, reduced_motion)` for
  `RootOptions.reducedMotion` (step-animated edges: `data-p` and the scoped `<style>`).
- **Maths: `crate::fdlibm` vs `crate::jsmath`.** Mermaid 13 runs in Node, whose `Math.sin`,
  `cos`, `atan` and `atan2` are V8's fdlibm ports, which are sometimes 1 ulp away from the
  results `crate::jsmath` gives (which match Mermaid 12's Chromium oracle). Use `crate::fdlibm`
  for those four in v13 code (`tests/fixtures/v13kit/math.txt` checks them and `hypot` against
  Node; `pow`, `exp`, `log` were not compared). The kit uses
  it; `core/theme/color.rs`, `core/layout/{hops,compass,layered}` and `diagrams/pie` still call
  `jsmath` and may differ by an ulp where they use trigonometry.

## The flow parser (`shared/parser/flow`, for flowchart, agentflow, swimlane)

Ports `packages/shared/src/parser/flow-*.ts` (lexer, parser base, model, tables, dialect,
kinds, shapes) over the parser kit of `packages/core/src/parser-kit` (`core/parser_kit`:
`SourceView`, `chars`, `AstIds`, the Unicode letter table). The flowchart dialect
(`diagrams/flowchart/parser.rs`) is the reference user.

- **Source view** (`core/parser_kit/source_view.rs`): `SourceView::new(src, pre.body_start,
  &directive_ranges, SourceViewOptions { tag_quotes, style_semicolons, brace_newline })` is
  v12's preprocessed text: directives and `%%` comments cut out, quotes inside tags and the
  `;` of `style`/`classDef` lines masked, `}\s*\n` → `}\n` with `brace_newline`. Lexers work
  on `view.text` (local offsets): `view.source(i)` maps back to the source for errors,
  `view.cook(from, to)` gives a token's text as v12 saw it (`#name;` → `&name;`, CRLF → LF).
- **Lexer** (`lexer.rs`): `FlowLexer::new(&view, from, graph_keyword, dialect).run()` gives
  `Vec<Token { kind: K, start, end }>` (trivia not emitted). A dialect implements
  `LexDialect`: `chars()` (its character classes, `kinds::flow_chars(label_comments,
  brackets_end_link_id, starts)`), `keywords()` (`(word, kind, Tail)`), `link`, `blank_rule`,
  `edge_text`, `label_token`, `ellipse_run`, and optionally `initial`. Its own token kinds are
  `K::Own(n)`. The lexer works on UTF-8 bytes; `chars::cp_at` decodes a code point (a stray
  continuation byte reads as U+FFFD, so no class matches it).
- **Model** (`model.rs`): `BuilderBase<V, X>` holds v12 FlowDB's common state (vertices in
  order, edges `EdgeRecord<X>` with the dialect's `ext`, classes, tooltips, links, limits:
  `maxNodes`, `maxEdges`), and its statements (`add_link`, `update_link`,
  `update_link_interpolate`, `add_class`, `set_direction`, `set_tooltip`, `set_acc_*`). A
  dialect's builder implements `FlowBuilder` (`base`, `base_ref`, `add_vertex`,
  `container_classes`; `set_class`, `set_link`, `set_click_event` have v12's defaults) and
  its vertex type `VertexRecord`.
- **Parser** (`parser.rs`): `FlowParser::new(src, &view, tokens, builder, dialect)`, then
  `header()?` and `document()?`; `p.db` is the builder. A dialect implements `ParseDialect`
  (`type B`, `DATA_BLANKS`, `is_keyword`, `destruct_link`, `block` for its block openers such
  as `subgraph`, `close_end`, `close_open_blocks`, `own_statement`, `shape_data`). The parser
  stops at the first error (Mermaid 13 recovers and reports more, but any error diagnostic
  rejects the render, so the first is enough); errors carry Mermaid's messages and positions.
  AST ids (`n:A`, `e:A>B#2`, `s:X`) come from `parser_kit::ast_ids::AstIds`.
- **Shapes**: `kinds::SHAPE_GROUPS` (each v12 shape name and its aliases),
  `is_valid_shape`, `shape_group_head`.

- **Embedded diagrams** (`mermaid id { … }` in a flowchart or a state diagram): the host's
  parser lists its blocks (`embed::EmbeddedBlock`), `parse_level` in `mod.rs` parses each body
  with the host's config under it, and the host's render splices the finished `<svg>` in with
  `SvgWriter::embed`. An empty `usecase` block is drawn empty, where Mermaid 13 fails with an
  internal error (its `<svg/>` is not a root element with an end tag).

## Text output (`ascii.rs`)

Mermaid 13 also draws each type with characters (`format: 'ascii'`, the package's
`src/ascii.ts`). `Diagram::render_text` lays the model out in character cells
(`RenderContext::for_text`: `ctx.units` is a cell profile, `ctx.measurer` counts terminal
cells, `ctx.ascii` holds the resolved `ascii` options) and calls the type's
`ascii(model, &ctx) -> Result<String>`.

- `core::ascii` (`packages/core/src/ascii`): the `Canvas`, which joins line glyphs where they
  meet; the glyph sets; grapheme widths; `draw_text`, `draw_box`, `draw_frame`; `snap_route` and
  `repair_routes`, the router that takes a layout's edges around the boxes; `check_cell_work`.
- `shared::ascii` (`packages/shared/src/ascii`): `cell_rect`, `draw_line_cells`, `tee`,
  `box_form`, labels (`cell_label`, `text_of`, `write_centred`, `draw_edge_labels`), `outline_rows`,
  chart bars, and `finish`, which trims the drawing and puts the title over it.
- A layout both outputs share reads its lengths from `ctx.units`, never from `PX_BUILDER`, and
  branches on `ctx.units.cells` only where the TypeScript does. Sequence, C4 and json keep a
  table of lengths per profile; block and architecture have a grid of their own for text,
  and ZenUML a whole layout of its own (`zenuml/ascii/layout.rs`): only its px one follows Core.
- Styles are not ported (`ctx.styleCells`, `CellOwnership`, ANSI colours): the port writes the
  plain text only.
- Check with `OXMAID_TEXT13_TYPES=<type> OXMAID_TEXT_RESTATUS=1 cargo test --release --test
  text13_conformance`, and hostile sources with `cargo test --test text13_hostile`.

## Formulas

- `plugins::math` (`packages/plugin-math`, the `math` Cargo feature) sets `$$…$$` as paths. The
  package bundles MathJax 4.1.3, so this is a port of MathJax: `tex` reads TeX into the MathML
  tree of `mml`, `output` lays the tree out and draws it. `typeset` is `engine.ts`.
- `core::text::inline`'s `extract` takes the formulas out of a label before its markup is read,
  and `label.rs` sets them as boxes in the line. A label that measures its text any other way
  than with `layout_label` and `ctx.inline` draws the TeX instead.
- MathJax sets few limits. A formula past the port's own (`MAX_DEPTH`, `MAX_WORK`, `MAX_NODES`…)
  is refused, which leaves its TeX in the label, and so are those of a diagram past `MAX_COST`.
- Check with `cargo test --lib math` and `OXMAID_SVG13_TYPES=math cargo test --test
  svg13_conformance`. `gen-math.mjs` writes the tables and the font.

## Not ported yet (core)

- The extension hooks beyond the outline drawer and the math extension's inline boxes.
- Warnings (`ctx.warn`): not reported.
- The literal (non-CSS-variable) output mode.
