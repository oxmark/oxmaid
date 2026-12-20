//! Text: `packages/core/src/text` (the table measurer, character references, the label
//! handler and label layout).

pub(crate) mod breaks;
pub(crate) mod entities;
pub(crate) mod font_size;
#[rustfmt::skip]
#[allow(clippy::all)]
pub(crate) mod generated;
pub(crate) mod image_label;
pub(crate) mod inline;
pub(crate) mod label;
#[cfg(test)]
mod label_tests;
pub(crate) mod link_label;
pub(crate) mod measurer;
pub(crate) mod source;

pub(crate) use entities::decode_entities;
pub(crate) use inline::InlineSpans;
pub(crate) use label::{layout_label, LabelOptions, Markup, MeasuredLabel, Run};
pub(crate) use measurer::{style, FontKey, Measurer, VerticalMetrics, DEFAULT_FONT_FAMILY};
pub(crate) use source::{label_source, LabelSource};
