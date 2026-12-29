//! Timeline diagrams.
//!
//! Ports `@mermaid-js/diagram-timeline`: `src/model.ts`, `src/plugin.ts` and
//! `src/theme/table.ts` here, the lexer and parser (`src/parser/*.ts`) in [`parser`], the
//! layout (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The timeline theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::TIMELINE_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::TIMELINE_SECTION,
    defaults: Some(generated::timeline_config_defaults),
    layout: generated::TIMELINE_LAYOUT,
};

/// `TimelineSection`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TimelineSection {
    pub ast: String,
    pub text: String,
}

/// `TimelineEvent`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TimelineEvent {
    pub ast: String,
    pub text: String,
}

/// `TimelinePeriod`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TimelinePeriod {
    pub ast: String,
    pub text: String,
    pub section: Option<usize>,
    pub events: Vec<TimelineEvent>,
}

/// `TimelineModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TimelineModel {
    /// `TD` when true, else `LR`.
    pub td: bool,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub sections: Vec<TimelineSection>,
    pub periods: Vec<TimelinePeriod>,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let opts = RenderOptions::mermaid13();
        for src in [
            "timeline",
            "timeline TD\n",
            "timeline LRx\n",
            "timeline\ntitle",
            "timeline\ntitle \u{a0}x",
            "timeline\naccTitle:",
            "timeline\naccDescr {\nnever closed",
            "timeline\naccDescr {}\naccDescr {\n a\n  b }\n",
            "timeline\n: orphan\n",
            "timeline\nsection\n2001 : a\n",
            "timeline\n2001 : a : b :c\n: d\n2002\n",
            "timeline\r\nsection a\r\n  2001 : x\r\n",
            "timeline\ntimeline\n",
            "timeline TD\nsection A\nsection B\n2001: x\nsection C\n",
            "---\nconfig:\n  timeline:\n    padding: -3\n    leftMargin: 1e308\n    disableMulticolor: true\n---\ntimeline\n2001 : a\n",
            "timeline\n2001 : **bold** `code` #amp; %% c\n",
            "%%{init: {'theme':'neo','look':'neo'}}%%\ntimeline TD\ntitle T\nsection S\n2001 : a\n",
        ] {
            let _ = crate::render_with(src, &opts);
        }
    }
}
