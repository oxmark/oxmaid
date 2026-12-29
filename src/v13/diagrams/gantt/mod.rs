//! Gantt charts.
//!
//! Ports `@mermaid-js/diagram-gantt` (SVG): the lexer and parser (`src/parser/*.ts`) in
//! [`parser`], dayjs and d3-time (`src/dates/*.ts`) in [`dates`] and [`axis`], the schedule
//! (`src/schedule/*.ts`) in [`schedule`], the layout (`src/layout/*.ts`) in [`layout`] and the
//! render (`src/render/*.ts`) in [`render`].
//!
//! Mermaid 13 reads dates in the host's local time zone; oxmaid reads them in UTC, as the
//! conformance oracle runs with `TZ=UTC`. Today is [`RenderOptions::now`](crate::RenderOptions)
//! (else the system clock). The schedule runs at parse time, so that a chart Mermaid 13 rejects
//! when it lays it out (a date it cannot read, too much work) is rejected by the parse.

mod ascii;
mod axis;
mod dates;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;
mod schedule;

use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use render::render;
use schedule::ScheduledTask;

/// The gantt theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::GANTT_THEME;

/// The config side of the plugin (no `configDefaults`).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::GANTT_SECTION,
    defaults: Some(generated::gantt_config_defaults),
    layout: generated::GANTT_LAYOUT,
};

/// A task's tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Active,
    Done,
    Crit,
    Milestone,
    Vert,
}

/// `GanttSection`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GanttSection {
    pub ast: String,
    /// The name after `section `, untrimmed.
    pub text: String,
}

/// `GanttTask`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GanttTask {
    pub ast: String,
    pub id: String,
    pub text: String,
    pub section: Option<usize>,
    pub tags: Vec<Tag>,
    pub fields: Vec<String>,
    pub start: Option<String>,
    pub end: String,
    pub prev_id: Option<String>,
    /// Where the statement starts in the source.
    pub range_start: usize,
}

impl GanttTask {
    pub(crate) fn has(&self, tag: Tag) -> bool {
        self.tags.contains(&tag)
    }
}

/// `GanttClick`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GanttClick {
    pub ids: Vec<String>,
    pub href: Option<String>,
    pub call: bool,
    pub range_start: usize,
}

/// `GanttModel`, with its schedule at the parse's `now`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct GanttModel {
    pub title: Option<String>,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub date_format: String,
    pub axis_format: String,
    pub tick_interval: Option<String>,
    pub today_marker: String,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
    pub inclusive_end_dates: bool,
    pub top_axis: bool,
    pub weekday: Option<String>,
    /// `weekend friday` (else Saturday).
    pub weekend_friday: bool,
    pub sections: Vec<GanttSection>,
    pub tasks: Vec<GanttTask>,
    pub clicks: Vec<GanttClick>,
    /// The schedule (`schedule()`), one entry per task.
    pub plan: Vec<ScheduledTask>,
    /// `now`, in ms.
    pub now: f64,
}

/// Milliseconds since the Unix epoch. `SystemTime::now` panics on wasm32-unknown-unknown,
/// which has no clock: there the time comes from JavaScript with the `js-date` feature, and
/// is the epoch without it.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "js-date"))]
fn now_millis() -> i64 {
    js_sys::Date::now() as i64
}

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(feature = "js-date")
))]
fn now_millis() -> i64 {
    0
}

/// Parses and schedules a gantt chart at `now` (ms; the system clock when `None`).
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    limits: &Limits,
    now: Option<i64>,
) -> Result<GanttModel> {
    let mut model = parser::parse(src, pre, limits)?;
    let now = now.unwrap_or_else(now_millis) as f64;
    model.now = now;
    let mut steps = schedule::Steps {
        taken: 0,
        max: limits.max_layout_work,
    };
    let limit = |hit: schedule::LimitHit| {
        limit_error(format!(
            "The gantt chart's schedule needs more than {} steps (it had taken {} when it stopped): every day a task spans is walked for its excluded days, on each pass. Shorten the long tasks or drop the excludes; the limit is set by the page or app that renders the diagram (limits.maxLayoutWork).",
            hit.max, hit.taken
        ))
    };
    model.plan = match schedule::schedule(&model, now, &mut steps) {
        Ok(plan) => plan,
        Err(schedule::ScheduleError::Limit(hit)) => return Err(limit(hit)),
        Err(schedule::ScheduleError::Task {
            kind,
            index,
            message,
        }) => {
            let at = model.tasks.get(index).map_or(0, |t| t.range_start);
            return Err(syntax_error(src, at, format!("{kind}: {message}")));
        }
    };
    // The layout walks the exclude ranges on the same counter.
    layout::exclude_work(&model, &mut steps).map_err(limit)?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let opts = RenderOptions {
            now: Some(1_767_225_600_000),
            ..RenderOptions::mermaid13()
        };
        for src in [
            "gantt",
            "gantt\n:",
            "gantt\na :",
            "gantt\na :done",
            "gantt\na :1d",
            "gantt\na :x, 2024-01-01, 1d, 2d",
            "gantt\na :a, after b, 1d\nb :b, after a, 1d",
            "gantt\nexcludes weekdays weekends\na :2024-01-01, 100000d",
            "gantt\ndateFormat X\na :99999999999999999, 1d",
            "gantt\ndateFormat Do MMMM YYYY\na :1st January 2024, 1y",
            "gantt\ntickInterval 1millisecond\na :2000-01-01, 9999d",
            "gantt\ntickInterval 3month\nweekday friday\na :2000-01-01, 2M",
            "gantt\naxisFormat %c %G %V %j %U %W %Q %f %\na :2024-01-01, 1d",
            "gantt\nclick a href \"x\nclick b call f(\n",
            "gantt\naccDescr {\nx",
            "gantt\n%%{x\n",
            "gantt\nsection s\na :milestone, vert, m, 2024-01-01, 0d\nb :crit, active, until m",
            "---\nconfig:\n  gantt:\n    displayMode: compact\n    barHeight: -1\n    numberSectionStyles: 0\n    fontSize: 1e309\n---\ngantt\nsection 1\na :2024-01-01, 1d\nsection 0\nb :2024-01-01, 2d\n",
        ] {
            let _ = crate::render_with(src, &opts);
        }
    }
}
