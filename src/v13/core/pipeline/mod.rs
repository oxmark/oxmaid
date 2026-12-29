//! What every stage of one render reads, and the render's errors and limits.
//!
//! Ports `core/src/pipeline/types.ts` (`RenderContext`), `core/src/limits/index.ts`
//! (`DEFAULT_LIMITS`, `checkSource`, `checkLimit`) and the error mapping of
//! `core/src/pipeline/errors.ts`, for oxmaid's synchronous, single-diagram pipeline:
//!
//! 1. [`check_source`] (the source limit, before the text is read);
//! 2. `preprocess` (front matter, directives) and detection;
//! 3. [`crate::v13::core::config::Site::resolve`] for the plugin's section;
//! 4. the diagram's parser, whose model the [`crate::v13::Diagram`] keeps;
//! 5. at render time, [`RenderContext::new`], then the diagram's layout and render.

use crate::v13::core::ascii::AsciiOptions;
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::embed::{Drawn, DrawnText, Embed};
use crate::v13::core::layout::units::{cell_profile, UnitProfile, PX_PROFILE};
use crate::v13::core::text::Measurer;
use crate::v13::core::theme::{DiagramTable, Theme};
use crate::{Error, ErrorKind, RenderOptions, TextCharset, TextOptions, TextPadding};

/// `VERSION` of `mermaid-base`, written as `data-mermaid-version`.
pub(crate) const VERSION: &str = "13.0.0";

/// `Limits` of `core/src/limits`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) max_source_length: usize,
    pub(crate) max_edges: usize,
    pub(crate) max_nodes: usize,
    pub(crate) max_depth: usize,
    pub(crate) max_output_length: usize,
    pub(crate) max_layout_work: usize,
}

impl Limits {
    /// `DEFAULT_LIMITS` with oxmaid's `max_text_size` and `max_edges` options.
    pub(crate) fn of(options: &RenderOptions) -> Limits {
        Limits {
            max_source_length: options.max_text_size,
            max_edges: options.max_edges,
            max_nodes: 10_000,
            max_depth: 100,
            max_output_length: 4_000_000,
            max_layout_work: 1_500_000,
        }
    }

    /// The edges accepted where laying one out costs far more than in the layered layout: 500,
    /// Mermaid 12's limit, and a tenth of `max_edges` past 5,000. Mermaid 13 has no such limit
    /// and runs for minutes.
    pub(crate) fn costly_edges(&self) -> usize {
        self.max_edges.min((self.max_edges / 10).max(500))
    }
}

/// `checkSource`: the source limit, in UTF-16 code units, on the whole text.
pub(crate) fn check_source(src: &str, limits: &Limits) -> crate::Result<()> {
    let max = limits.max_source_length;
    if src.len() <= max {
        return Ok(());
    }
    let len = src.encode_utf16().count();
    if len > max {
        return Err(limit_error(format!(
            "The diagram text is {len} characters long, over the limit of {max}. The limit is set by the page or app that renders the diagram (maxTextSize)."
        )));
    }
    Ok(())
}

/// `checkOutput`: the last step of every render, refusing an SVG or a text (`what`) over
/// `maxOutputLength` (UTF-16 code units, as JavaScript counts them).
pub(crate) fn check_output(svg: &str, what: &str, limits: &Limits) -> crate::Result<()> {
    let max = limits.max_output_length;
    // A UTF-16 length never exceeds the UTF-8 one.
    if svg.len() <= max {
        return Ok(());
    }
    let len = svg.encode_utf16().count();
    if len > max {
        return Err(limit_error(format!(
            "The rendered {what} is {len} characters long, over the limit of {max}."
        )));
    }
    Ok(())
}

/// A `LimitError` (`LIMIT`, and the parse diagnostics `*_LIMIT`).
pub(crate) fn limit_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::LimitExceeded, 0, 0, message.into())
}

/// A `MermaidError('SYNTAX')` at byte offset `at` of `src` (1-based line and column, columns
/// in characters).
pub(crate) fn syntax_error(src: &str, at: usize, message: impl Into<String>) -> Error {
    let at = at.min(src.len());
    let at = (0..=at)
        .rev()
        .find(|&i| src.is_char_boundary(i))
        .unwrap_or(0);
    let before = &src[..at];
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[start..].chars().count() + 1;
    Error::new(ErrorKind::Syntax, line, column, message.into())
}

/// Everything a diagram's layout and render read (`RenderContext`).
///
/// Built once per render by [`RenderContext::new`]; diagram code takes it by reference.
pub(crate) struct RenderContext<'a> {
    /// The resolved config (`ctx.config`).
    pub(crate) config: &'a Map,
    /// The theme, with the diagram's table (`ctx.theme`).
    pub(crate) theme: Theme,
    /// The text measurer (`ctx.measurer`).
    pub(crate) measurer: Measurer,
    /// The id prefix (`ctx.idPrefix`).
    pub(crate) id_prefix: &'a str,
    /// The root `<svg>`'s id (`ctx.rootId`): the prefix, or none for an embedded diagram.
    pub(crate) root_id: Option<&'a str>,
    /// The embedded diagrams, drawn before their host, by block id (`ctx.embed`,
    /// `ctx.foldedType`).
    pub(crate) embeds: std::collections::HashMap<&'a str, Embed>,
    /// `ctx.version`.
    pub(crate) version: &'static str,
    /// `ctx.limits`.
    pub(crate) limits: Limits,
    /// `ctx.inline`: the inline links and images labels read (`LabelOptions::inline`).
    pub(crate) inline: crate::v13::core::text::InlineSpans,
    /// `ctx.units`: px, or character cells for text output.
    pub(crate) units: &'static UnitProfile,
    /// The resolved `ascii` options of text output.
    pub(crate) ascii: AsciiOptions,
    /// `ctx.title`: the front matter's title, in text output.
    pub(crate) title: Option<&'a str>,
}

impl<'a> RenderContext<'a> {
    /// The context of a render: the theme `config.theme` names (unknown names give the
    /// default), with `config.themeVariables` and the diagram's theme table.
    pub(crate) fn new(
        config: &'a Map,
        table: Option<&'static DiagramTable>,
        options: &'a RenderOptions,
    ) -> RenderContext<'a> {
        let vars = match config.at("themeVariables") {
            Some(Value::Obj(m)) => Some(m),
            _ => None,
        };
        let mut theme = Theme::from_config(config.at("theme"), vars, table);
        theme.set_id_prefix(&options.id_prefix);
        RenderContext {
            config,
            theme,
            measurer: Measurer::new(),
            id_prefix: &options.id_prefix,
            root_id: Some(&options.id_prefix),
            embeds: Default::default(),
            version: VERSION,
            limits: Limits::of(options),
            inline: crate::v13::core::text::InlineSpans::from_config(config),
            units: &PX_PROFILE,
            ascii: AsciiOptions::default(),
            title: None,
        }
    }

    /// The context of a text render (`drawAscii`): laid out in cells, under `front matter`'s
    /// `title`.
    pub(crate) fn for_text(
        config: &'a Map,
        table: Option<&'static DiagramTable>,
        options: &'a RenderOptions,
        text: &TextOptions,
        title: Option<&'a str>,
    ) -> RenderContext<'a> {
        let mut ctx = RenderContext::new(config, table, options);
        // `missingFor`: a text render loads the theme `config.theme` names for its variables
        // alone. Without any, it reads the lengths of the default theme.
        if !matches!(config.at("themeVariables"), Some(Value::Obj(m)) if !m.is_empty()) {
            ctx.theme = Theme::from_config(None, None, table);
        }
        let ascii = ascii_options(config, text);
        RenderContext {
            measurer: Measurer::cells(),
            units: cell_profile(ascii.roomy),
            inline: ctx.inline.clone().for_text(),
            ascii,
            title,
            ..ctx
        }
    }

    /// `ctx.availableWidth`: the columns text output has to fit.
    pub(crate) fn available_width(&self) -> Option<f64> {
        self.ascii.max_width.map(|w| w as f64)
    }
}

/// `asciiOptions`: what the call asks for wins over the diagram's `ascii` section, key by key.
fn ascii_options(config: &Map, text: &TextOptions) -> AsciiOptions {
    let own = |key: &str| config.at(&format!("ascii.{key}"));
    let is = |key: &str, value: &str| own(key).and_then(Value::as_str) == Some(value);
    let max_width = match text.max_width {
        Some(w) => Some(w as f64),
        None => match own("maxWidth") {
            Some(Value::Num(w)) => Some(*w),
            _ => None,
        },
    };
    AsciiOptions {
        ascii: match text.charset {
            Some(c) => c == TextCharset::Ascii,
            None => is("charset", "ascii"),
        },
        roomy: match text.padding {
            Some(p) => p == TextPadding::Roomy,
            None => is("padding", "roomy"),
        },
        max_width: max_width.filter(|&w| w >= 1.0).map(|w| w.min(1e9) as i64),
    }
}

impl RenderContext<'_> {
    /// The inner diagram of the open block `id`.
    pub(crate) fn embed(&self, id: &str) -> Option<&Drawn> {
        match self.embeds.get(id)? {
            Embed::Open(drawn) => Some(drawn),
            Embed::Text(_) | Embed::Folded(_) => None,
        }
    }

    /// The inner diagram of the open block `id`, in text output (`ctx.embedText`).
    pub(crate) fn embed_text(&self, id: &str) -> Option<&DrawnText> {
        match self.embeds.get(id)? {
            Embed::Text(drawn) => Some(drawn),
            Embed::Open(_) | Embed::Folded(_) => None,
        }
    }

    /// The type of the folded block `id`.
    pub(crate) fn folded_type(&self, id: &str) -> Option<&str> {
        match self.embeds.get(id)? {
            Embed::Folded(name) => Some(name),
            Embed::Open(_) | Embed::Text(_) => None,
        }
    }

    /// The render's writer, as the draw step makes it (`drawDiagram`): with the theme's gradient,
    /// the active outline drawer (the hand-drawn plugin's, when `handDrawn` is true) and the
    /// line-hop step when the render draws hops (`lineHops`). Call
    /// it once, after layout and before drawing anything: the hand-drawn plugin's `postLayout`
    /// reads `nodeBorder` for a mindmap here. `diagram` is the plugin id (`mindmap`, …).
    pub(crate) fn writer(&self, diagram: &str) -> crate::v13::core::svg::SvgWriter {
        use crate::v13::core::svg::writer::{OutlineDraw, WriterOptions};
        let outline =
            crate::v13::plugins::hand_drawn::HandDrawn::activate(self.config, diagram, &self.theme)
                .map(|h| std::rc::Rc::new(h) as std::rc::Rc<dyn OutlineDraw>);
        crate::v13::core::svg::SvgWriter::with_options(WriterOptions {
            gradient: self.theme.gradient(),
            outline,
            hops: crate::v13::core::layout::hops::style::line_hops(self.config, diagram),
        })
    }
}

#[cfg(test)]
mod output_limit_tests {
    use super::{check_output, Limits};
    use crate::{ErrorKind, RenderOptions};

    /// `checkOutput` counts UTF-16 code units and refuses only past the limit.
    #[test]
    fn refuses_an_svg_over_the_output_limit() {
        let limits = Limits {
            max_output_length: 4,
            ..Limits::of(&RenderOptions::mermaid13())
        };
        assert!(check_output("<sv>", "SVG", &limits).is_ok());
        // Nine UTF-8 bytes, four UTF-16 code units.
        assert!(check_output("ééé€", "SVG", &limits).is_ok());
        let err = check_output("<svg/>", "SVG", &limits).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded);
        assert_eq!(
            err.message(),
            "The rendered SVG is 6 characters long, over the limit of 4."
        );
        // The default limit is Mermaid's.
        assert_eq!(
            Limits::of(&RenderOptions::mermaid13()).max_output_length,
            4_000_000
        );
    }
}
