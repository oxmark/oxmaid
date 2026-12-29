<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/oxmark/oxmaid/main/.github/assets/banner-dark.png">
    <img alt="oxmaid" src="https://raw.githubusercontent.com/oxmark/oxmaid/main/.github/assets/banner-light.png" width="100%">
  </picture>
</h1>

A Rust port of [Mermaid](https://mermaid.js.org), the text-to-diagram library.
oxmaid turns Mermaid source into SVG, or into [text](#text-output) for a
terminal, without a browser, a DOM or JavaScript.

**Documentation:** [oxmark.org](https://oxmark.org/rust/oxmaid), with a [migration guide from Mermaid](https://oxmark.org/migrate/mermaid). API reference on [docs.rs](https://docs.rs/oxmaid).

It is part of the Oxmark project (a Rust port of Comark). The core aims for
raw performance and an idiomatic Rust API; bindings for other languages
(such as PHP) will live in separate projects.

## Diagram coverage

Oxmaid renders like **Mermaid 13.0.0**, whose default theme draws every diagram
type in the Neo look. [Mermaid 12.4.1](#mermaid-12) is an option. These headers
go through the same Rust API:

| Diagram | Source headers |
| --- | --- |
| Flowchart and swimlane | `flowchart`, `graph`, `flowchart-elk`, `swimlane-beta` |
| Sequence and ZenUML | `sequenceDiagram`, `zenuml` |
| Class, state, ER, requirement and use case | `classDiagram`, `stateDiagram`, `stateDiagram-v2`, `erDiagram`, `requirementDiagram`, `usecase-beta` |
| Architecture and C4 | `architecture-beta`, `C4Context`, `C4Container`, `C4Component`, `C4Dynamic`, `C4Deployment`, `c4-beta` (Mermaid 13 only) |
| Agentflow, block, Git and mind map | `agentflow-beta`, `block`, `block-beta`, `gitGraph`, `mindmap` |
| Gantt, journey, kanban, timeline and event modeling | `gantt`, `journey`, `kanban`, `timeline`, `eventmodeling` |
| Pie, packet, quadrant, radar and XY | `pie`, `packet`, `packet-beta`, `quadrantChart`, `radar-beta`, `xychart`, `xychart-beta` |
| Sankey, treemap, tree view and Venn | `sankey`, `sankey-beta`, `treemap`, `treemap-beta`, `treeView-beta`, `venn-beta` |
| Cynefin, Ishikawa and Wardley map | `cynefin-beta`, `ishikawa`, `ishikawa-beta`, `wardley-beta` |
| Railroad grammars | `railroad-beta`, `railroad-ebnf-beta`, `railroad-abnf-beta`, `railroad-peg-beta` |
| JSON and YAML data (Mermaid 13 only) | `json`, `json-beta`, `yaml`, `yaml-beta` |
| Version display | `info` |

Icon rendering depends on built-in assets and the fonts available to the SVG
viewer.

## Performance

oxmaid writes the same SVG as Mermaid 13.0.0 **3 to 8 times faster than
Mermaid 13.0.0 in Node** (warm, after warm-up renders), 2026-12-20, 4 vCPU
cloud container:

| Workload | oxmaid (Mermaid 13) | Mermaid 13.0.0 in Node | Speedup |
| --- | ---: | ---: | ---: |
| 2,617 fixture sources (`tests/fixtures/svg13`) | 458 ms | 3,500 ms | 7.6× |
| 739 of them that set no config | 59.8 ms | 365 ms | 6.1× |
| `examples/large/flowchart.mmd` (240 nodes, 6 subgraphs) | 7.07 ms | 19.9 ms | 2.8× |
| `examples/large/sequence.mmd` (300 messages) | 1.76 ms | 6.91 ms | 3.9× |
| `examples/large/class.mmd` (60 classes) | 0.97 ms | 4.53 ms | 4.7× |
| `examples/large/gantt.mmd` (120 tasks) | 0.42 ms | 2.17 ms | 5.2× |

The Mermaid 13 renderer reuses the Mermaid 12 optimizations (number
spelling, cached built-in themes and configs, fast hashing): the fixture
sources took 764 ms before them, 458 ms after
([details](docs/performance.md#the-mermaid-13-renderer-2026-12-20)).

**Mermaid 12.** Mermaid 12 needs a browser. With `RenderOptions::mermaid12()`,
oxmaid renders the example diagrams **30 to 73 times faster than Mermaid
12.4.1** in Chromium, before counting the browser start that a tool such as
mermaid-cli adds on top. oxmaid `main` (`a98aa72`, after 0.4.0), best of 20
renders after 3 warm-up renders, two alternated sessions averaged, same
machine (4 vCPU cloud container), 2026-12-12:

| Diagram | oxmaid (main) | Mermaid 12.4.1 in Chromium | Speedup |
| --- | ---: | ---: | ---: |
| `basic.mmd` (flowchart) | 1.04 ms | 50.1 ms | 48× |
| `class.mmd` | 1.33 ms | 96.8 ms | 73× |
| `links.mmd` (flowchart) | 1.47 ms | 69.7 ms | 47× |
| `nested.mmd` (flowchart) | 1.23 ms | 52.1 ms | 42× |
| `sequence.mmd` | 0.50 ms | 23.5 ms | 47× |
| `shapes.mmd` (flowchart) | 2.28 ms | 68.4 ms | 30× |
| `subgraphs.mmd` (flowchart) | 1.34 ms | 52.7 ms | 39× |

The host was about 1.4 times slower that day than on 2026-12-08, for oxmaid
and Mermaid alike, so the times are higher than in earlier tables while the
ratios hold. `shapes.mmd` is the exception: since the layered layout port
(#80), its stadium node is a rough.js outline of about 200 points, as in
Mermaid 12.4.1, so its SVG is twice as large and it took 2.28 ms against
1.37 ms for the revision before #80 on the same host. Faster number spelling
and trigonometry (#85, same output) bring it to 1.68 ms, against 1.24 ms
before #80 and 2.23 ms on `main` in the same sessions.

**Gains of the 2026-12-08 optimizations** (#73: no exact decimal expansion
when a number cannot be a tie, built-in themes and compiled stylesheets
cached). On the 2,077 diagram sources of the SVG fixtures at the time,
rendering all of them took 1.65 s instead of 3.16 s (×1.9), with the same SVG
on every deterministic fixture. The
[comparison](docs/performance.md#comparison-with-mermaid) and the
[2026-12-08 measurement](docs/performance.md#before-and-after-the-2026-12-08-optimizations)
have the commands to rerun them.

## Conformance

**Mermaid 13.** Mermaid 13.0.0 renders its own end-to-end test corpus, the
sources of its unit tests and generated ones in Node with `deterministic: true`,
and oxmaid writes the same SVG, byte for byte, on all 8,306 cases
(`tests/svg13_conformance.rs`). 19,852 [formulas](#formulas) are drawn with the same
paths as MathJax 4.1.3 (`tests/fixtures/math13.txt`). The [text output](#text-output)
is checked on more of Mermaid's sources, in both charsets, both paddings and a
width to fit: 14,053 of 14,201 draw the same characters
(`tests/text13_conformance.rs`). Of the 148 others, 144 are odd spellings that
oxmaid's parsers read, or accept, otherwise than Mermaid 13's, so their SVG
differs too, 2 crash Mermaid 13 and 2 embed ZenUML, which has no text output
yet.

**Mermaid 12.** Each diagram type is checked against the SVGs that Mermaid
12.4.1 renders in Chromium for its own end-to-end test corpus. A case is *byte-identical* when
oxmaid writes the same SVG, byte for byte; a *known gap* is a case that still
differs. Some cases use `Math.random` in Mermaid (hand-drawn looks without a
seed, generated ids): they are rendered again with `handDrawnSeed: 1`, which
makes rough.js deterministic, and count as identical *with seed* when oxmaid
matches that output. Cases that stay random even with a seed (generated ids,
today's date) cannot be compared. The table is generated from the fixture
statuses by `tests/svg_conformance.rs`, which fails when it is stale
(`OXMAID_SVG_RESTATUS=1 cargo test --release --test svg_conformance`
rewrites it).

<!-- conformance:start -->
| Diagram | Cases | Byte-identical | With seed | Known gaps | Random in Mermaid |
| --- | ---: | ---: | ---: | ---: | ---: |
| agentflow | 39 | 18 | 21 | 0 | 0 |
| architecture | 20 | 10 | 0 | 0 | 10 |
| block | 58 | 41 | 6 | 0 | 11 |
| c4 | 32 | 32 | 0 | 0 | 0 |
| class | 229 | 0 | 229 | 0 | 0 |
| cynefin | 12 | 12 | 0 | 0 | 0 |
| er | 208 | 81 | 127 | 0 | 0 |
| event modeling | 6 | 6 | 0 | 0 | 0 |
| flowchart | 745 | 506 | 239 | 0 | 0 |
| gantt | 52 | 2 | 0 | 0 | 50 |
| gitgraph | 135 | 73 | 0 | 0 | 62 |
| grid | 37 | 33 | 4 | 0 | 0 |
| info | 2 | 2 | 0 | 0 | 0 |
| ishikawa | 13 | 12 | 1 | 0 | 0 |
| journey | 18 | 18 | 0 | 0 | 0 |
| kanban | 11 | 11 | 0 | 0 | 0 |
| mindmap | 34 | 34 | 0 | 0 | 0 |
| packet | 6 | 6 | 0 | 0 | 0 |
| pie | 24 | 24 | 0 | 0 | 0 |
| quadrant chart | 14 | 14 | 0 | 0 | 0 |
| radar | 6 | 6 | 0 | 0 | 0 |
| railroad | 9 | 9 | 0 | 0 | 0 |
| requirement | 171 | 0 | 171 | 0 | 0 |
| sankey | 18 | 18 | 0 | 0 | 0 |
| sequence | 193 | 193 | 0 | 0 | 0 |
| state | 147 | 91 | 27 | 0 | 29 |
| swimlane | 50 | 32 | 18 | 0 | 0 |
| timeline | 30 | 30 | 0 | 0 | 0 |
| tree view | 15 | 15 | 0 | 0 | 0 |
| treemap | 26 | 26 | 0 | 0 | 0 |
| usecase | 28 | 18 | 10 | 0 | 0 |
| venn | 21 | 21 | 0 | 0 | 0 |
| wardley | 10 | 10 | 0 | 0 | 0 |
| xychart | 48 | 47 | 0 | 1 | 0 |
| **total** | **2467** | **1451** | **853** | **1** | **162** |
<!-- conformance:end -->

The flowchart, sequence and class parsers are also checked against Mermaid's
parse results (440, 270 and 416 cases).

## Usage

```rust
let svg = oxmaid::render(r#"
flowchart LR
    A[Start] --> B{Is it working?}
    B -->|Yes| C[Ship it]
    B -->|No| D[Debug] --> B
"#)?;
```

- `oxmaid::render(src)` / `oxmaid::render_with(src, &RenderOptions)` return an SVG string.
- `oxmaid::render_text(src)` / `oxmaid::render_text_with(src, &TextOptions, &RenderOptions)`
  return the diagram [drawn as text](#text-output).
- `oxmaid::parse_with(src, &RenderOptions)` returns a `Diagram` to render later.
  `oxmaid::parse(src)` returns Mermaid 12's typed model, for tools that need
  it: `to_svg` then draws it like Mermaid 12.
- Like Mermaid, rendering refuses sources above `RenderOptions::max_text_size`
  (50,000 UTF-16 units) and diagrams with more than `RenderOptions::max_edges`
  edges (5,000), with `ErrorKind::LimitExceeded`. Where an edge costs far more
  to lay out, oxmaid accepts 500 of them, or a tenth of `max_edges` when that
  is more: the links of ELK, swimlane and compass layouts, and the pairs of sets
  of Venn diagrams (32 sets). So untrusted input cannot make layout run for minutes.
  Raise the limits for trusted input.
- `oxmaid::detect(src)` returns the diagram kind from the header.
- Errors carry a kind, a line and a column (`Error::kind()`, `line()`, `column()`, `message()`).
- Set `RenderOptions::id_prefix` when several diagrams share one HTML page.
- Fonts, colours and spacing come from the diagram's configuration (front
  matter and `%%{init}%%` directives), as in Mermaid 13.
- `RenderOptions::now` is the instant Gantt charts take as today.

### Text output

`oxmaid::render_text` draws any diagram type but ZenUML with characters, like
Mermaid 13's `ascii` format: for a terminal, a log, a code comment or a plain
text README.

```rust
let text = oxmaid::render_text("flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C[End]")?;
```

```text
┌───────┐      ┌──◇──┐           ┌─────┐
│ Start ├─────►◇ Ok? ├─── yes ──►│ End │
└───────┘      └──◇──┘           └─────┘
```

`TextOptions` sets what Mermaid 13's `ascii` configuration does. A field left at
`None` follows the diagram's own configuration, then Mermaid's default:

| Field | Values | Configuration |
| --- | --- | --- |
| `charset` | `Unicode` (default), or `Ascii` for `+--+` boxes and `->` arrows | `ascii.charset` |
| `padding` | `Compact` (default) or `Roomy` | `ascii.padding` |
| `max_width` | the columns to fit: the drawing gets narrower where its type allows it, and is never cropped | `ascii.maxWidth` |

The text has no colours: Mermaid 13's ANSI styles are not ported. The limits of
`RenderOptions` apply, and a drawing that needs more than Mermaid 13's 8,000,000
cells, or 4,000,000 characters, fails with `ErrorKind::LimitExceeded`.

### Formulas

A label can hold TeX between `$$`, in every diagram type:

```rust
let svg = oxmaid::render(r#"
flowchart LR
    A["Mass $$m$$"] --> B["$$E = mc^2$$"]
"#)?;
```

Oxmaid draws it as Mermaid 13's math plugin does, with the layout and the TeX
font of MathJax 4.1.3, as SVG paths that need no font or script. A formula
that MathJax does not read stays as it is written, and so does one that goes
past oxmaid's limits, such as 60 nested groups.

The `math` Cargo feature, on by default, holds this; its font takes about
440 kB. With `default-features = false`, ask for it:

```toml
oxmaid = { version = "...", default-features = false, features = ["math"] }
```

The Mermaid 12 renderer and the text output leave the TeX as text.

### Mermaid 12

Mermaid 13.0.0 rewrote Mermaid, and its SVG differs from Mermaid 12's for
every diagram type: no `<style>` element (colours read `--mermaid-*` CSS
variables), SVG text labels, a new default theme and the Arimo font stack.
Ask for Mermaid 12.4.1's output with `RenderOptions::mermaid12()`:

```rust
let options = oxmaid::RenderOptions::mermaid12();
let svg = oxmaid::render_with("pie\n\"a\": 1", &options)?;
```

Its edge limit is 500, on every graph-like diagram, and counts mindmap nodes,
Sankey links, architecture nodes and pairs of Venn sets. State composites,
class namespaces and architecture groups nest 128 levels deep at most, block
diagrams 22 and configuration values 64. 500 dense swimlane links take most of
a minute: lower `max_edges` before rendering untrusted swimlanes. The font,
spacing, padding and `theme` fields of `RenderOptions` apply to its classic
flowcharts only.

The Mermaid 12 renderer and `oxmaid::parse` are behind the `mermaid12` Cargo
feature, on by default. Leave it out where size matters, such as in
WebAssembly: it takes several megabytes.

```toml
oxmaid = { version = "...", default-features = false }
```

### Stack size

Like Mermaid 13, the railroad parser reads groups nested up to 500 deep;
unoptimized builds need about 4 MB of stack for that (release builds far
less), so render such sources on a thread with a large enough stack.

Try it from the command line:

```sh
cargo run --example render -- examples/diagrams/basic.mmd > basic.svg
cargo run --example render -- examples/diagrams/sequence.mmd > sequence.svg
cargo run --example render -- examples/diagrams/class.mmd > class.svg
cargo run --example render -- --text examples/diagrams/basic.mmd
```

## Supported flowchart syntax

| Feature | Syntax |
| --- | --- |
| Header and direction | `flowchart TB`, `graph LR`, `TD`, `BT`, `RL` |
| Shapes | `[ ]`, `( )`, `([ ])`, `[[ ]]`, `[( )]`, `(( ))`, `((( )))`, `{ }`, `{{ }}`, `> ]`, `[/ /]`, `[\ \]`, `[/ \]`, `[\ /]` |
| Labels | plain or `"quoted"`, `<br>` line breaks, `#quot;` / `#35;` entities |
| Links | `-->`, `---`, `-.->`, `-.-`, `==>`, `===`, `~~~`, `<-->`, `--o`, `--x`, longer forms (`--->`) |
| Link text | `-->\|text\|`, `-- text -->`, `-. text .->`, `== text ==>` |
| Chaining | `A --> B --> C`, `A & B --> C & D` |
| Subgraphs | `subgraph id [title] ... end`, nesting, links to a subgraph |
| Embedded diagrams (Mermaid 13 only) | `mermaid id["Title"] {` … `}` holds a diagram of any type, also in a state diagram; `id@{ view: collapsed }` folds it |
| Styling | `classDef`, `class`, `:::class`, `style` (`fill`, `stroke`, `stroke-width`, `stroke-dasharray`, `color`) |
| Other | `;` separators, `%%` comments, YAML front matter (skipped) |

The parser follows Mermaid 12.3's grammar and `flowDb`, including `linkStyle`,
`click`, `accTitle` / `accDescr`, Markdown strings, Font Awesome icons, edge
ids and `@{ ... }` data (`shape`, `label`, `animate`, `curve`), and the same
quirks (entity handling, ids such as `a-b`, keyword boundaries). See
`tests/conformance.rs` and `tools/conformance/`.

Parsed but not drawn yet: subgraph `direction` and the v12 shapes added with
`@{ shape: ... }` (drawn as rectangles).

## Supported sequence diagram syntax

The whole Mermaid 12.3 grammar and `sequenceDb`:

| Feature | Syntax |
| --- | --- |
| Participants | `participant`, `actor`, `as` aliases, `create` / `destroy`, `@{ "type": ..., "alias": ... }` with the `boundary`, `control`, `entity`, `database`, `collections` and `queue` types |
| Messages | `->`, `-->`, `->>`, `-->>`, `<<->>`, `<<-->>`, `-x`, `--x`, `-)`, `--)`, central connections `()->>()`, `+` / `-` activation shorthands |
| Notes | `note left of`, `right of`, `over A,B`, `:wrap:` / `:nowrap:` |
| Blocks | `loop`, `alt` / `else`, `opt`, `par` / `and`, `par_over`, `critical` / `option`, `break`, `rect` |
| Other | `activate` / `deactivate`, `autonumber` (start, step, `off`), `box`, `links` / `link`, `properties`, `title`, `accTitle` / `accDescr`, `%%{init}%%` directives and front matter config |

The renderer is a port of Mermaid's `sequenceRenderer` and `svgDraw`: the same
SVG structure, ids, classes, markers, layout arithmetic and text metrics
(Mermaid measures sequence labels in Times New Roman, which oxmaid
reproduces glyph by glyph, ink bounds included). Known differences: the
`themeCSS` option is ignored, and classic-look database labels miss the
float32 rounding noise of Chromium's bounding boxes (`229.00000381469727`
instead of `229`). See `tests/sequence_svg.rs` and
`tools/conformance/sequence/`.

## Supported class diagram syntax

The whole Mermaid 12.3 grammar and `classDb`, run from Mermaid's own parse
tables:

| Feature | Syntax |
| --- | --- |
| Classes | `class A`, `class A["label"]`, `` class `A B` ``, generics `A~T~`, bodies `{ ... }`, `A : +member` |
| Members | visibility `+ - # ~`, classifiers `$` (underlined) and `*` (italic), methods with parameters and return types, `*bold*` / `_italic_` markdown |
| Relations | `<\|--`, `*--`, `o--`, `-->`, `..>`, `..\|>`, `--`, `..`, lollipops `()--`, cardinalities `"1" --> "*"`, labels |
| Grouping | `namespace` (nested, dotted names, `hierarchicalNamespaces`), `note`, `note for` |
| Styling | `style`, `classDef`, `cssClass`, `:::class`, `hideEmptyMembersBox` |
| Other | `<<annotation>>`, `direction`, `click` / `link` / `callback` with tooltips, `title`, `accTitle` / `accDescr`, `%%{init}%%` and front matter config |

The renderer follows Mermaid's `classBox` shape, `textHelper` metrics and
neo stylesheet. Mermaid draws outlines with rough.js, whose random control
points oxmaid replaces with fixed ones. Known differences: `htmlLabels: false`
still produces HTML labels, an empty namespace is not drawn, a namespace whose
title is wider than its content can overlap its neighbour, and nested
emphasis in one member keeps only the outer level. See
`tests/class_conformance.rs`, `tests/class_render.rs` and
`tools/conformance/class/`.

## Looks and themes

Mermaid 13 has no `look` setting, and ignores the one of Mermaid 12: the theme
carries the look. The `default` theme draws every diagram type in the Neo
look, and so does oxmaid. Another theme is picked in the diagram:

```
---
config:
  theme: classic
---
flowchart LR
  A --> B
```

| Theme | Look |
| --- | --- |
| `default`, `dark` | Neo shapes, indigo nodes and a colour palette |
| `redux`, `redux-dark`, `redux-color`, `redux-dark-color` | Neo shapes, monochrome or in colour |
| `neo`, `neo-dark` | Neo shapes, gradient outlines |
| `classic`, `classic-dark` | Mermaid 12's `default` and `dark` themes |
| `neutral`, `forest`, `base` | Classic shapes |
| `auto` | `default`, or `dark` when the page prefers a dark colour scheme (both in one SVG) |

`handDrawn: true` (or Mermaid 12's `look: handDrawn`) draws any of them by
hand.

With `RenderOptions::mermaid12()`, flowcharts use the `neo` look, the
`redux-color` theme and the ELK layout by default, as in Mermaid 12, and
`look: classic` is the previous look.

## Architecture

```
src/
  lib.rs           public API: detect, parse, render, Diagram, Error
  source.rs        shared line splitting (front matter, comments)
  v13/             the Mermaid 13 renderer, the default (see src/v13/README.md);
                   every other diagram module is the Mermaid 12 one
  flowchart/
    mod.rs         flowchart model (nodes, edges, subgraphs, classes)
    parser.rs      hand-written parser with line/column errors
    neo.rs         default renderer (`neo` look, `redux-color` theme)
    neo.css        Mermaid's stylesheet for that look
    render.rs      `classic` look renderer
  class/
    mod.rs         class model (classes, members, relations, namespaces)
    parser.rs      port of Mermaid's Jison lexer and `classDb`
    tables.rs      Mermaid's compiled LALR parse tables
    render.rs      `classBox`-based renderer (neo look)
    neo.css        Mermaid's stylesheet for class diagrams
  sequence/
    mod.rs         sequence model (participants, messages, boxes)
    parser.rs      port of Mermaid's Jison lexer and `sequenceDb`
    render.rs      port of `sequenceRenderer` and `svgDraw` (both looks)
    neo.css        Mermaid's stylesheet for sequence diagrams
  config.rs        front matter and `%%{init}%%` configuration
  dom.rs           minimal element tree serialized like the browser's
  elk.rs           ELK-style geometry shared by flowcharts and class diagrams
  elk/             port of ELK Layered (and its rectpacking) from ELK Java
  jison.rs         LALR driver for Mermaid's compiled Jison tables
  purify.rs        the parts of DOMPurify that Mermaid's sanitizer relies on
  layout.rs        dagre-like layered layout for the classic look
  text.rs          text measurement
  font_metrics.rs  Arial advance widths and kerning
  font_metrics_svg.rs  SVG text metrics (Times New Roman, Arial) from Chromium
  svg.rs           escaping and number formatting
```

In the Mermaid 12 renderer, each diagram type gets its own module with a model,
a parser and a renderer. Layout and text measurement are shared.

- **Parser.** Mermaid uses Jison grammars. Flowcharts use a hand-written
  parser that follows the same syntax and reports precise positions; sequence
  and class diagrams port the Jison lexer rule by rule, and class diagrams
  run Mermaid's own compiled parse tables.
- **Layout.** Mermaid 12 uses ELK (layered). `src/elk/` ports ELK Layered
  phase by phase from ELK Java (cycle breaking, layering, crossing
  minimization, Brandes-Köpf placement, orthogonal routing, compound graphs),
  checked step by step against ELK's own output. The classic look keeps a
  dagre-like placement in `layout.rs`.
- **Text.** Mermaid measures text in the browser. oxmaid uses Arial
  (Liberation Sans) advance widths and kerning, which is what Mermaid measures
  with on the default font stack.
- **SVG.** The neo renderer writes the same SVG structure as Mermaid
  (`foreignObject` labels, the same ids and classes). The classic renderer
  inlines presentation attributes, so its output also works in non-browser
  renderers. User styles are filtered to safe values in both.

## Roadmap

For the Mermaid 13 renderer: the text output of ZenUML.
For the Mermaid 12 one:

1. Close the known gaps in the conformance table, type by type, and the
   hand-drawn look (rough.js with Mermaid's seeded random generator).
2. Sequence diagram themes other than `redux-color`, and `themeCSS`.
3. Class diagrams: SVG text labels (`htmlLabels: false`), the classic and
   hand-drawn looks.
4. Improve native layout, styling and icon support across diagram types.
5. Performance work: byte-level parsing, faster crossing counts for large
   graphs.

Run `cargo bench --bench performance` for Oxmaid's performance suite. See
[the performance report](docs/performance.md) for workloads, results, and
instructions to compare revisions, and [Performance](#performance) above for
the comparison with Mermaid.

## Contributing

Commits follow [Conventional Commits](https://www.conventionalcommits.org)
(`feat:`, `fix:`, `docs:`, ...). Releases and the changelog are produced by
[release-please](https://github.com/googleapis/release-please) from those
commit messages.

```sh
cargo fmt --check && cargo clippy --all-targets && cargo test
```

## License

Apache-2.0. Mermaid itself is MIT licensed; oxmaid is an independent
reimplementation. The neo stylesheets (`src/flowchart/neo.css`,
`src/sequence/neo.css`, `src/class/neo.css`), arrow markers
(`src/flowchart/neo_markers.svg`, `src/class/neo_markers.svg`), the class
diagram parse tables (`src/class/tables.rs`) and
the sequence icons (`src/sequence/database_icon.txt`) are adapted from
Mermaid's output and sources,
© Knut Sveidqvist and contributors, under the MIT license.
The formulas are a port of MathJax and its TeX font, © The MathJax Consortium,
under the Apache-2.0 license (`src/v13/plugins/math/NOTICE`).
License notices for the adapted Railroad, Sankey, Treemap and ZenUML code
live beside those implementations.

---

Oxmark is maintained by [Cigalis](https://cigalis.fr).
