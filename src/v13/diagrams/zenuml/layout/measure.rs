//! `layout/metrics.ts` and `layout/measure.ts`: the lengths of a ZenUML diagram, in px, and how
//! its texts are measured.

use super::super::emoji;
use super::super::model::Call;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_round};
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::measurer::style;
use crate::v13::core::text::{
    label_source, layout_label, FontKey, LabelOptions, MeasuredLabel, Run,
};
use crate::v13::shared::config::readers::config_number;

pub(in crate::v13::diagrams::zenuml) const FRAGMENT_TAB_HEIGHT: f64 = 25.0;
pub(in crate::v13::diagrams::zenuml) const FRAME_TAB_CUT: f64 = 10.0;
pub(super) const REF_BODY_PADDING: f64 = 8.0;
const COMMENT_CODE_PADDING: f64 = 2.0;
pub(in crate::v13::diagrams::zenuml) const COMMENT_LINE_HEIGHT: f64 = 20.0;
pub(in crate::v13::diagrams::zenuml) const COMMENT_FONT_ASCENT: f64 = 15.0;
pub(in crate::v13::diagrams::zenuml) const PARTICIPANT_EMOJI_WIDTH: f64 = 22.0;
pub(super) const FRAGMENT_PADDING: f64 = 10.0;
pub(super) const LABEL_PADDING: f64 = 10.0;
/// `CORE_STATEMENT_MARGIN`.
pub(super) const STATEMENT_MARGIN: f64 = 16.0;
/// `CORE_FRAGMENT_GUARD`.
pub(super) const FRAGMENT_GUARD: f64 = 28.0;
pub(in crate::v13::diagrams::zenuml) const HEAD_LENGTH: f64 = 5.15;
pub(in crate::v13::diagrams::zenuml) const HEAD_HALF_WIDTH: f64 = 3.25;
pub(in crate::v13::diagrams::zenuml) const DIVIDER_PADDING_X: f64 = 8.0;
pub(in crate::v13::diagrams::zenuml) const DIVIDER_BOX_HEIGHT: f64 = 28.0;
/// `CORE_FRAME_HEADER`: the height of the band the title is in.
pub(in crate::v13::diagrams::zenuml) const FRAME_HEADER: f64 = 34.0;
/// The top of the participants: `CORE_FRAME_HEADER + CORE_PARTICIPANT_INSET_TOP`.
pub(super) const HEADER_TOP: f64 = FRAME_HEADER + 28.0;
pub(super) const PARTICIPANT_MIN_WIDTH: f64 = 80.0;
pub(super) const PARTICIPANT_MIN_HEIGHT: f64 = 40.0;
pub(super) const PARTICIPANT_PAD_X: f64 = 8.0;
pub(super) const PARTICIPANT_PAD_Y: f64 = 2.0;
pub(in crate::v13::diagrams::zenuml) const PARTICIPANT_LINE_GAP: f64 = 4.0;
/// `glyphClassicHeight`.
pub(in crate::v13::diagrams::zenuml) const GLYPH_HEIGHT: f64 = 24.0;
pub(super) const MESSAGE_LABEL_PAD_X: f64 = 25.0;
pub(super) const ACTIVATION_WIDTH: f64 = 15.0;
/// Half an activation bar in whole pixels, also the step between nested bars.
pub(super) const ACTIVATION_SIDE: f64 = 7.0;
pub(super) const ACTIVATION_MIN_HEIGHT: f64 = 24.0;

const MAX_CONFIG: f64 = 1e4;

/// `CORE_SELF_CALL`: the offsets of a self call from the top of its row.
#[derive(Clone, Copy)]
pub(in crate::v13::diagrams::zenuml) struct SelfCall {
    pub height: f64,
    pub label_baseline: f64,
    pub arrow_top: f64,
}

pub(in crate::v13::diagrams::zenuml) fn self_call(is_async: bool) -> SelfCall {
    if is_async {
        SelfCall {
            height: 44.0,
            label_baseline: 15.0,
            arrow_top: 20.0,
        }
    } else {
        SelfCall {
            height: 31.0,
            label_baseline: 13.0,
            arrow_top: 15.0,
        }
    }
}

/// `ZenumlFonts`.
pub(super) struct Fonts {
    pub main: FontKey,
    pub small: FontKey,
    /// Participants, dividers and comments. Bold only in the text output.
    pub bold: FontKey,
}

/// What measures the texts, with the metrics that the config and the theme set.
pub(super) struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    pub fonts: Fonts,
    pub actor_margin: f64,
    pub mirror_actors: bool,
    pub numbers: bool,
    pub glyph_band: f64,
    always: bool,
}

/// `MeasuredFragmentText`.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::v13::diagrams::zenuml) struct FragmentText {
    pub text: String,
    pub font_size: f64,
    pub width: f64,
}

/// A run of a comment (`CommentRun`).
pub(in crate::v13::diagrams::zenuml) struct CommentRun {
    pub run: Run,
    pub dx: Option<f64>,
    /// Inline code, drawn over a box.
    pub isolated: bool,
}

/// `MeasuredComment`.
pub(in crate::v13::diagrams::zenuml) struct Comment {
    pub lines: Vec<Vec<CommentRun>>,
    pub indents: Vec<f64>,
    pub width: f64,
    /// The boxes behind the inline code of each line: their x and width.
    pub code_boxes: Vec<Vec<(f64, f64)>>,
}

impl<'a, 'c> Env<'a, 'c> {
    /// `zenumlMetrics` and `zenumlFonts`.
    pub(super) fn new(ctx: &'a RenderContext<'c>) -> Self {
        let family = ctx.theme.value("zenumlFontFamily");
        let base = ctx.theme.number("fontSize");
        let size = if base.is_finite() && base > 0.0 {
            base
        } else {
            14.0
        };
        let font = |size: f64| FontKey {
            family: family.clone(),
            size,
            weight: 400.0,
        };
        let band = ctx.theme.number("zenumlGlyphBand");
        let flag = |path: &str| matches!(ctx.config.at(path), Some(Value::Bool(true)));
        Env {
            fonts: Fonts {
                main: font(size + 1.0),
                small: font(js_max(11.0, js_round(size * 0.85))),
                bold: font(size),
            },
            actor_margin: config_number(ctx.config.at("zenuml.actorMargin"), 0.0, MAX_CONFIG, true)
                .unwrap_or(20.0),
            mirror_actors: flag("zenuml.mirrorActors"),
            numbers: flag("zenuml.showSequenceNumbers"),
            glyph_band: if band.is_finite() && band > 0.0 {
                band.min(MAX_CONFIG)
            } else {
                0.0
            },
            always: flag("markdownAlwaysOn"),
            ctx,
        }
    }

    /// `measureText`, its shortcodes already resolved.
    pub(super) fn label(&self, text: &str, font: &FontKey) -> MeasuredLabel {
        let source = label_source(text, false, self.always);
        layout_label(
            &source.text,
            font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        )
    }

    /// `measureText`.
    pub(super) fn text(&self, text: &str, font: &FontKey) -> MeasuredLabel {
        self.label(&emoji::resolve(text), font)
    }

    /// `coreTextWidth(…, 'svg')`: the width of the trimmed text.
    pub(super) fn width(&self, text: &str, font: &FontKey) -> f64 {
        let text = js_trim(text);
        if text.is_empty() {
            return 0.0;
        }
        self.ctx.measurer.width(text, font, 0)
    }

    /// `coreTextWidth(…, 'column-gap')`.
    pub(super) fn gap_width(&self, text: &str) -> f64 {
        js_round(self.width(text, &self.fonts.main))
    }

    /// `measureFragmentText`, in small caps.
    pub(super) fn small_caps(&self, label: &str, font: &FontKey) -> FragmentText {
        let text = label.to_uppercase();
        let font_size = js_round(font.size * 70.0) / 100.0;
        let font = FontKey {
            size: font_size,
            ..font.clone()
        };
        FragmentText {
            width: self.width(&text, &font),
            text,
            font_size,
        }
    }

    /// The width of a sequence number, in 64ths of a pixel.
    pub(super) fn number_width(&self, number: &str) -> f64 {
        (self.width(number, &self.fonts.small) * 64.0).ceil() / 64.0
    }

    /// `measureCoreComment`: a comment is Markdown, its inline code drawn over boxes.
    pub(super) fn comment(&self, text: &str) -> Comment {
        let font = &self.fonts.bold;
        let source = label_source(text, true, self.always);
        let label = layout_label(
            &source.text,
            font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        let mut out = Comment {
            lines: Vec::with_capacity(label.lines.len()),
            width: label.width,
            code_boxes: Vec::new(),
            indents: label.indents,
        };
        let is_code = |r: &Run| r.style & style::MONO != 0;
        if !label.lines.iter().flatten().any(is_code) {
            out.lines.extend(label.lines.into_iter().map(|line| {
                line.into_iter()
                    .map(|run| CommentRun {
                        run,
                        dx: None,
                        isolated: false,
                    })
                    .collect()
            }));
            return out;
        }
        out.width = 0.0;
        for (i, line) in label.lines.into_iter().enumerate() {
            let mut runs = Vec::with_capacity(line.len());
            let mut boxes = Vec::new();
            let mut x = out.indents.get(i).copied().unwrap_or(0.0);
            let mut pending = 0.0;
            for run in line {
                if run.text.is_empty() {
                    continue;
                }
                if !is_code(&run) {
                    x += run.width;
                    runs.push(CommentRun {
                        run,
                        dx: (pending != 0.0).then_some(pending),
                        isolated: false,
                    });
                    pending = 0.0;
                    continue;
                }
                let mut run = run.without_mono();
                let width = self.ctx.measurer.width(&run.text, font, run.style);
                run.width = width;
                let start = x;
                runs.push(CommentRun {
                    run,
                    dx: Some(pending + COMMENT_CODE_PADDING),
                    isolated: true,
                });
                x += 2.0 * COMMENT_CODE_PADDING + width;
                pending = COMMENT_CODE_PADDING;
                boxes.push((start, x - start));
            }
            out.code_boxes.push(boxes);
            out.width = js_max(out.width, x);
            out.lines.push(runs);
        }
        out
    }
}

/// `formatCoreText`: white space collapsed, and none beside `,`, `;`, `.`, `(` or before `)`.
fn format_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if is_js_space(c) {
            space = true;
            continue;
        }
        if space
            && !matches!(c, ',' | ';' | '.' | '(' | ')')
            && !out.ends_with([',', ';', '.', '('])
        {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// The label of a call: `formatSyncLabel` or, for a creation, `formatCreateLabel`.
pub(super) fn call_label(call: &Call) -> String {
    if call.create {
        let args = format_text(&format!("({})", call.args.as_deref().unwrap_or("")));
        let args = &args[1..args.len() - 1];
        return format!("«{}»", if args.is_empty() { "create" } else { args });
    }
    match &call.args {
        None => call.method.clone(),
        Some(args) => format_text(&format!("{}({args})", call.method)),
    }
}

/// `assignmentReturn`: the variable whose return a call draws.
pub(super) fn assignment_return(call: &Call) -> Option<&str> {
    call.assignee.as_deref().filter(|_| call.from != call.to)
}

/// `[stmt.assignee, stmt.assigneeType].filter(Boolean).join(':')`.
pub(super) fn typed_assignee(call: &Call) -> String {
    let name = call.assignee.as_deref().unwrap_or("");
    let kind = call.assignee_type.as_deref().unwrap_or("");
    if name.is_empty() || kind.is_empty() {
        format!("{name}{kind}")
    } else {
        format!("{name}:{kind}")
    }
}

#[cfg(test)]
mod tests {
    use super::format_text;

    #[test]
    fn signatures_lose_their_spaces() {
        assert_eq!(format_text("a( b , c )"), "a(b,c)");
        assert_eq!(format_text("a . b ( ) "), "a.b()");
        assert_eq!(format_text("(x)  y;\n z"), "(x) y;z");
        assert_eq!(format_text(" a"), " a");
    }
}
