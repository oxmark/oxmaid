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

- **Maths**: `Math.sin`, `cos`, `atan2`, `pow`, `exp`, `log`… must come from `crate::jsmath`
  (fdlibm ports, bit-identical to V8), never `f64::sin`. `Math.round` is `escape::js_round`.
  `Math.min`/`max` spread NaN; `f64::min`/`max` do not (see `RectUnion::add`).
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

## Not ported yet (core)

- `theme: 'auto'` (light and dark style sheets in the SVG): `auto` renders as `default`.
- Gradients (`theme.gradient()`), the reduced-motion style sheet, extension hooks, icons.
- Links, images and inline boxes in labels (`inline` spans): labels are text, markdown
  emphasis, inline code, bullets and `<br>`.
- Warnings (`ctx.warn`): not reported.
- The literal (non-CSS-variable) output mode.
