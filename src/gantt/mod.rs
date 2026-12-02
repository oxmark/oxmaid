//! Gantt diagrams (`gantt`). Calendar arithmetic uses UTC.

mod date;
mod parser;
mod render;
mod ticks;

pub use date::DateTime;
pub use parser::parse;
pub use render::render;

use crate::config::DiagramConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskFlags {
    pub active: bool,
    pub done: bool,
    pub critical: bool,
    pub milestone: bool,
    pub vertical: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub label: String,
    pub section: Option<usize>,
    pub start: DateTime,
    pub end: DateTime,
    /// The end of the drawn bar when the schedule extends over excluded days.
    pub render_end: Option<DateTime>,
    pub flags: TaskFlags,
    pub link: Option<String>,
    /// CSS classes added by `click` statements, in order.
    pub classes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gantt {
    pub title: String,
    pub acc_title: String,
    pub acc_descr: String,
    pub sections: Vec<String>,
    pub tasks: Vec<Task>,
    pub date_format: String,
    pub axis_format: Option<String>,
    pub tick_interval: Option<String>,
    pub today_marker: String,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
    pub inclusive_end_dates: bool,
    pub top_axis: bool,
    pub compact: bool,
    /// Day to place weekly ticks, from Sunday (0) to Saturday (6).
    pub weekday: u8,
    /// First of two weekend days, Friday (5) or Saturday (6).
    pub weekend: u8,
    pub config: DiagramConfig,
}
