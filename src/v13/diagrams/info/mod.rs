//! The info diagram: `info`, an optional `showInfo`, and the text statements; drawn as the
//! version, `v13.0.0`.
//!
//! Ports `@mermaid-js/diagram-info`: `src/parser/{lexer,parser}.ts`, `src/model.ts`,
//! `src/layout.ts` and `src/render.ts`.

#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;

use crate::v13::core::config::{Map, Plugin};
use crate::v13::core::pipeline::{syntax_error, RenderContext};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::SvgWriter;
use crate::v13::core::text::FontKey;
use crate::v13::shared::layout::Rect;
use crate::v13::shared::parser::rule::{
    self, TextValues, Tokens, EOF, FIRST_DIAGRAM_KIND, NEWLINE,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::Result;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::INFO_SECTION,
    defaults: Some(generated::info_config_defaults),
    layout: generated::INFO_LAYOUT,
};

/// `InfoModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InfoModel {
    pub show_info: bool,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

const SHOW_INFO: u16 = FIRST_DIAGRAM_KIND;
const INFO: u16 = FIRST_DIAGRAM_KIND + 1;

/// `parseInfo`.
pub(crate) fn parse(src: &str, pre: &Preprocessed) -> Result<InfoModel> {
    let tokens = rule::lex(src, pre.body_start, |s, p| {
        s.keyword("showInfo", p)
            .map(|e| (SHOW_INFO, e))
            .or_else(|| s.keyword("info", p).map(|e| (INFO, e)))
            .or_else(|| s.accessibility(p))
    })
    .map_err(|at| syntax_error(src, at, "Unexpected text in an info diagram"))?;
    let mut t = Tokens::new(src, tokens);
    let fail =
        |t: &Tokens<'_>| syntax_error(src, t.token().start, "Unexpected token in an info diagram");
    t.skip_newlines();
    t.accept(INFO).ok_or_else(|| fail(&t))?;
    t.skip_newlines();
    let show_info = t.accept(SHOW_INFO).is_some();
    let mut texts = TextValues::default();
    loop {
        match t.kind() {
            EOF => break,
            NEWLINE => t.i += 1,
            _ => {
                let j = t.i;
                if !texts.read(&t, j) {
                    return Err(fail(&t));
                }
                t.i += 1;
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
        }
    }
    Ok(InfoModel {
        show_info,
        title: texts.title(pre),
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}

/// `INFO_METRICS`.
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 100.0;
const X: f64 = 100.0;
const Y: f64 = 40.0;
const FONT_SIZE: f64 = 32.0;

/// `layoutInfo`: the text and the bounds that hold it.
fn layout(ctx: &RenderContext<'_>) -> (String, Rect) {
    let text = format!("v{}", ctx.version);
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: FONT_SIZE,
        weight: 400.0,
    };
    let half = ctx.measurer.width(&text, &font, 0) / 2.0;
    let m = ctx.measurer.metrics(&font);
    let left = (X - half).min(0.0);
    let top = (Y - m.ascent).min(0.0);
    let right = (X + half).max(WIDTH);
    let bottom = (Y + m.descent).max(HEIGHT);
    (text, Rect::new(left, top, right - left, bottom - top))
}

/// The `ascii` hook: the version, without a title, as in the SVG.
pub(crate) fn ascii(_model: &InfoModel, ctx: &RenderContext<'_>) -> Result<String> {
    Ok(layout(ctx).0)
}

/// `renderInfo`.
pub(crate) fn render(model: &InfoModel, ctx: &RenderContext<'_>, _config: &Map) -> String {
    let (text, bounds) = layout(ctx);
    let mut w = SvgWriter::new();
    let fill = ctx.theme.color("textColor");
    let font = ctx.theme.font("fontFamily");
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "info",
            role_description: None,
            view_box: bounds_view_box(bounds.x, bounds.y, bounds.width, bounds.height),
            max_width: true,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open(
        "text",
        &[
            ("class", "version".into()),
            ("data-ast", "info".into()),
            ("x", X.into()),
            ("y", Y.into()),
            ("font-size", FONT_SIZE.into()),
            ("text-anchor", "middle".into()),
            ("fill", fill.as_str().into()),
        ],
    );
    w.text(&text);
    w.close();
    w.close();
    w.finish()
}
