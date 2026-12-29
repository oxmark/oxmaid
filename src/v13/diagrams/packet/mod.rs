//! Packet diagrams: bit fields in rows.
//!
//! Ports `@mermaid-js/diagram-packet`: `src/model.ts`, `src/config.ts`, `src/plugin.ts` and
//! `src/theme/table.ts` here, the parser (`src/parser/*.ts`, `src/normalise.ts`) in [`parser`],
//! the layout (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::{ConfigExt, Map, Plugin};
use crate::v13::core::theme::DiagramTable;
use crate::v13::diagrams::chart_kit::raw_config_number;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The packet theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::PACKET_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::PACKET_SECTION,
    defaults: Some(generated::packet_config_defaults),
    layout: generated::PACKET_LAYOUT,
};

/// `PacketField`. Bit numbers are JavaScript numbers, as the TypeScript keeps them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PacketField {
    pub start: f64,
    pub end: f64,
    /// The label as written, quotes removed (a markdown string keeps its backticks).
    pub label: String,
    pub markdown: bool,
    pub ast_id: String,
}

/// `PacketPiece`: one piece of a field inside one row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PacketPiece {
    pub field: usize,
    pub start: f64,
    pub end: f64,
}

/// `PacketModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PacketModel {
    pub fields: Vec<PacketField>,
    pub rows: Vec<Vec<PacketPiece>>,
    pub bits_per_row: f64,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

/// `PacketConfig`, checked (`packetConfig`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PacketConfig {
    pub row_height: f64,
    pub bit_width: f64,
    pub bits_per_row: f64,
    pub show_bits: bool,
    pub descending: bool,
    pub padding_x: f64,
    pub padding_y: f64,
}

/// `packetConfig(ctx.config.packet)`: each length that is not a usable number falls back to
/// its default.
pub(crate) fn packet_config(config: &Map) -> PacketConfig {
    let length = |key: &str, default: f64, min: f64, whole: bool| {
        let Some(v) = config.at(&format!("packet.{key}")) else {
            return default;
        };
        if matches!(v, crate::v13::core::config::value::Value::Null) {
            // `null` is not `undefined`: Number(null) is NaN for rawConfigNumber.
            return default;
        }
        let n = raw_config_number(Some(v));
        if n.is_finite() && n >= min && (!whole || n.fract() == 0.0) {
            n
        } else {
            default
        }
    };
    let show_bits = config.at("packet.showBits").is_none_or(|v| v.truthy());
    PacketConfig {
        row_height: length("rowHeight", 32.0, 1.0, false),
        bit_width: length("bitWidth", 32.0, 1.0, false),
        bits_per_row: length("bitsPerRow", 32.0, 1.0, true),
        show_bits,
        descending: config.str("packet.bitOrder") == Some("descending"),
        padding_x: length("paddingX", 5.0, 0.0, false),
        padding_y: length("paddingY", 5.0, 0.0, false),
    }
}
