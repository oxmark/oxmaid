//! User journey diagrams.
//!
//! Ports `@mermaid-js/diagram-journey`: `src/model.ts`, `src/plugin.ts`, `src/score.ts` and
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

/// The journey theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::JOURNEY_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::JOURNEY_SECTION,
    defaults: Some(generated::journey_config_defaults),
    layout: generated::JOURNEY_LAYOUT,
};

/// `SCORE`.
pub(crate) const SCORE_MIN: f64 = 0.0;
pub(crate) const SCORE_MAX: f64 = 5.0;
pub(crate) const SCORE_MID: f64 = 3.0;

/// `drawnScore`: NaN at the middle, the rest clamped to the scale.
pub(crate) fn drawn_score(score: f64) -> f64 {
    if score.is_nan() {
        return SCORE_MID;
    }
    SCORE_MAX.min(SCORE_MIN.max(score))
}

/// `JourneySection`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JourneySection {
    pub ast: String,
    pub name: String,
}

/// `JourneyTask`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JourneyTask {
    pub ast: String,
    pub name: String,
    pub score: f64,
    pub people: Vec<String>,
    pub mentions: Vec<String>,
    pub section: String,
    pub section_index: Option<usize>,
}

/// `JourneyModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JourneyModel {
    pub sections: Vec<JourneySection>,
    pub tasks: Vec<JourneyTask>,
    /// Unique, sorted by UTF-16 code unit.
    pub actors: Vec<String>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let opts = RenderOptions::mermaid13();
        for src in [
            "journey",
            "journey\n",
            "journey\ntitle",
            "journey\ntitle \u{a0}x",
            "journey\naccTitle:",
            "journey\naccDescr {\nnever closed",
            "journey\naccDescr {\n a\n  b }\n",
            "journey\nsection\u{2028}x\nTask: 5: A, , B\n",
            "journey\n: 5\n",
            "journey\nTask:\n",
            "journey\nTask: ; x\n",
            "journey\nTask: 0x10: Me\nT2: 2rem: Me, You: extra\nT3: -4\nT4: 99\n",
            "journey\r\nsection a\r\n  t: 1: x\r\n",
            "journey\nsection A\nt: 1\nsection B\nsection A\nt: 2\n",
            "journey\n%% c\nx #y\nt: 3 %% z\n",
            "journey\nT: 5: #amp; #59; @%>\n",
            "journey\ntitle **bold** `code`\nt: 4: <b>x</b>\n",
            "journey journey\n",
        ] {
            let _ = crate::render_with(src, &opts);
        }
    }
}
