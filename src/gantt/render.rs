use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::date::{DateTime, DAY};
use super::parser::Calendar;
use super::{theme, ticks, Gantt, Task};
use crate::config::Value;
use crate::dom::escape_text;
use crate::source::decode_entity_markers;
use crate::svg::{esc, safe_css_value};
use crate::text::{arial_width, split_breaks, FontStyle};
use crate::RenderOptions;

/// Renders a Gantt chart as a standalone SVG.
pub fn render(chart: &Gantt, options: &RenderOptions) -> String {
    let settings = |key| chart.config.lookup("gantt", key);
    let number = |key, fallback| {
        settings(key)
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=1e6).contains(n))
            .unwrap_or(fallback)
    };
    let mut width = number("useWidth", 1200.0).max(1.0);
    let left = number("leftPadding", 75.0);
    let right = number("rightPadding", 75.0);
    width = width.max(left + right + 1.0);
    let top = number("topPadding", 50.0);
    let grid_top = number("gridLineStartPadding", 35.0);
    let bar = number("barHeight", 20.0);
    let row_height = bar + number("barGap", 4.0);
    let font_size = number("fontSize", 11.0);
    let section_font = number("sectionFontSize", 11.0);
    let styles = (number("numberSectionStyles", 4.0) as usize).max(1);
    let title_y = number("titleTopMargin", 25.0);
    let max_width = settings("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let links = matches!(
        settings("securityLevel").and_then(Value::as_str),
        Some("loose" | "sandbox")
    );
    let theme = Theme::new(chart);
    let size = width - left - right;
    let id = esc(&options.id_prefix);
    let layout = Rows::new(chart);
    let height = top * 2.0 + layout.total as f64 * row_height;
    let mut out = format!(
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="graphics-document document" aria-roledescription="gantt" font-family="{}""#,
        esc(theme.font)
    );
    if max_width {
        let _ = write!(out, r#" width="100%" style="max-width: {width}px;""#);
    } else {
        let _ = write!(out, r#" width="{width}" height="{height}""#);
    }
    if !chart.acc_descr.is_empty() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if !chart.acc_title.is_empty() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if !chart.acc_title.is_empty() {
        let _ = write!(out, r#"<title id="chart-title-{id}">"#);
        text(&mut out, &chart.acc_title);
        out.push_str("</title>");
    }
    if !chart.acc_descr.is_empty() {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">"#);
        text(&mut out, &chart.acc_descr);
        out.push_str("</desc>");
    }
    if let (Some(min), Some(max)) = (
        chart.tasks.iter().map(|t| t.start).min(),
        chart.tasks.iter().map(|t| t.end).max(),
    ) {
        let scale = |date: DateTime| {
            let span = max.unix_millis() - min.unix_millis();
            let ratio = if span == 0 {
                0.5
            } else {
                (date.unix_millis() - min.unix_millis()) as f64 / span as f64
            };
            (ratio * size + 0.5).floor()
        };
        if !chart.excludes.is_empty() && max.unix_millis() - min.unix_millis() < 6 * 366 * DAY {
            let mut run = None;
            let mut cursor = Some(min);
            let calendar = Calendar::new(chart);
            let color = theme.get("excludeBkgColor");
            out.push_str("<g>");
            while let Some(date) = cursor.filter(|d| *d <= max) {
                if calendar.excluded(date) {
                    run.get_or_insert(date.midnight());
                } else if let Some(start) = run.take() {
                    let end = date.midnight().shift(-1).unwrap_or(date);
                    let x = scale(start);
                    let range_width = (scale(end) - x).max(0.0);
                    let x = x + left;
                    let height = (height - top - grid_top).max(0.0);
                    let start = start.input_label("YYYY-MM-DD");
                    let _ = write!(
                        out,
                        r#"<rect id="{id}-exclude-{start}" x="{x}" y="{grid_top}" width="{range_width}" height="{height}" class="exclude-range" fill="{color}"></rect>"#
                    );
                }
                cursor = date.shift(DAY);
            }
            out.push_str("</g>");
        }
        let interval = chart
            .tick_interval
            .as_deref()
            .or_else(|| settings("tickInterval").and_then(Value::as_str))
            .unwrap_or_default();
        let labels = chart
            .axis_format
            .as_deref()
            .or_else(|| (chart.date_format == "D").then_some("%d"))
            .or_else(|| settings("axisFormat").and_then(Value::as_str))
            .unwrap_or("%Y-%m-%d");
        let tick_marks = ticks::get(min, max, interval, chart.weekday);
        let color = theme.get("gridColor");
        let text_color = theme.get("titleColor");
        for at_top in [false, true] {
            if at_top && !chart.top_axis {
                break;
            }
            let y = if at_top { top } else { height - 50.0 };
            let line_y = (height - top - grid_top) * if at_top { 1.0 } else { -1.0 };
            let text_y = if at_top { -3.0 } else { 3.0 };
            let dy = if at_top { "0em" } else { "1em" };
            let _ = write!(
                out,
                r#"<g class="grid" transform="translate({left}, {y})" font-size="10" text-anchor="middle">"#
            );
            for date in &tick_marks {
                let x = scale(*date) + 0.5;
                let _ = write!(
                    out,
                    r#"<g class="tick" opacity="0.8" transform="translate({x},0)"><line y2="{line_y}" stroke="{color}" shape-rendering="crispEdges"></line><text x="0" y="{text_y}" dy="{dy}" fill="{text_color}">"#
                );
                text(&mut out, &date.axis_label(labels));
                out.push_str("</text></g>");
            }
            out.push_str("</g>");
        }
        let mut order: Vec<_> = (0..chart.tasks.len()).collect();
        order.sort_by_key(|&i| (chart.tasks[i].flags.vertical, chart.tasks[i].start));
        let mut displayed = HashSet::new();
        let section_width = width - right / 2.0;
        out.push_str("<g>");
        for &index in &order {
            let Some(row) = layout.task_row[index] else {
                continue;
            };
            if !displayed.insert(row) {
                continue;
            }
            let y = row as f64 * row_height + top - 2.0;
            let sec = layout.task_section[index] % styles;
            let color = theme.get(match sec {
                0 => "sectionBkgColor",
                2 => "sectionBkgColor2",
                _ => "altSectionBkgColor",
            });
            let _ = write!(
                out,
                r#"<rect x="0" y="{y}" width="{section_width}" height="{row_height}" class="section section{sec}" fill="{color}" opacity="0.2"></rect>"#
            );
        }
        out.push_str("</g><g>");
        for &index in &order {
            let task = &chart.tasks[index];
            let row = layout.task_row[index].map_or(-1.0, |i| i as f64);
            let sec = layout.task_section[index] % styles;
            let label = decode_entity_markers(&task.label);
            let start = scale(task.start);
            let middle = start + (scale(task.end) - start) / 2.0;
            let end = scale(task.render_end.unwrap_or(task.end));
            let row_y = row * row_height + top;
            let (rect_x, bar_width) = if task.flags.milestone {
                (middle - bar / 2.0, bar)
            } else if task.flags.vertical {
                (start, bar * 0.08)
            } else {
                (start, (end - start).max(0.0))
            };
            let rect_x = rect_x + left;
            let rect_y = if task.flags.vertical { grid_top } else { row_y };
            let bar_height = if task.flags.vertical {
                layout.visible as f64 * row_height + bar * 2.0
            } else {
                bar
            };
            let mark = if task.flags.milestone {
                " milestone"
            } else if task.flags.vertical {
                " vert"
            } else {
                ""
            };
            let (status, fill, stroke) = task_colors(task, &theme);
            let link = task.link.as_deref().filter(|url| links && safe_url(url));
            if let Some(url) = link {
                let _ = write!(out, r#"<a href="{}" target="_top">"#, esc(url));
            }
            let clickable = if link.is_some() { " clickable" } else { "" };
            let task_id = esc(&task.id);
            let _ = write!(
                out,
                r#"<rect id="{id}-{task_id}" rx="3" ry="3" x="{rect_x}" y="{rect_y}" width="{bar_width}" height="{bar_height}" class="task{mark} {status}{sec}{clickable}" fill="{fill}" stroke="{stroke}" stroke-width="2""#
            );
            if task.flags.milestone {
                let x = middle + left;
                let y = row_y + bar / 2.0;
                let _ = write!(
                    out,
                    r#" transform="translate({x},{y}) rotate(45) scale(.8) translate({},{})""#,
                    -x, -y
                );
            }
            out.push_str("></rect>");
            let area_start = rect_x - left;
            let area_end = area_start + bar_width;
            let text_width = arial_width(label.trim_end(), font_size, FontStyle::Regular);
            let (text_x, anchor, place) = if task.flags.vertical {
                (start + left, "middle", "vertText")
            } else if text_width > bar_width && area_end + text_width + 1.5 * left > width {
                (rect_x - 5.0, "end", "taskTextOutsideLeft")
            } else if text_width > bar_width {
                (rect_x + bar_width + 5.0, "start", "taskTextOutsideRight")
            } else {
                (rect_x + bar_width / 2.0, "middle", "taskText")
            };
            let outside = place.starts_with("taskTextOutside");
            let typed = if outside {
                "taskTextOutside"
            } else {
                "taskText"
            };
            let text_type = if status == "task" {
                String::new()
            } else {
                format!(" {status}Text{sec}")
            };
            let text_mark = if task.flags.milestone {
                " milestoneText"
            } else {
                ""
            };
            let text_y = if task.flags.vertical {
                grid_top + layout.visible as f64 * row_height + 60.0
            } else {
                row_y + bar / 2.0 + font_size / 2.0 - 2.0
            };
            let fill = if task.flags.vertical {
                theme.get("vertLineColor")
            } else if outside {
                theme.get("taskTextOutsideColor")
            } else if task.flags.active || task.flags.done {
                theme.get("taskTextDarkColor")
            } else {
                theme.get("taskTextColor")
            };
            let size = if task.flags.vertical { 15.0 } else { font_size };
            let style = if task.flags.milestone {
                "italic"
            } else {
                "normal"
            };
            let _ = write!(
                out,
                r#"<text id="{id}-{task_id}-text" x="{text_x}" y="{text_y}" font-size="{size}" font-style="{style}" text-anchor="{anchor}" class="{place} {typed}{sec}{text_type}{text_mark}{clickable}" fill="{fill}">"#
            );
            escape_text(&label, &mut out);
            out.push_str("</text>");
            if link.is_some() {
                out.push_str("</a>");
            }
        }
        out.push_str("</g><g>");
        let mut row = 0usize;
        let title_color = theme.get("titleColor");
        for (i, (name, count)) in layout.sections.iter().enumerate() {
            let y = (row as f64 + *count as f64 / 2.0) * row_height + top;
            row += count;
            let sec = i % styles;
            let lines = split_breaks(name);
            let dy = -(lines.len().saturating_sub(1) as f64) / 2.0;
            let _ = write!(
                out,
                r#"<text x="10" y="{y}" dy="{dy}em" font-size="{section_font}" class="sectionTitle sectionTitle{sec}" fill="{title_color}">"#
            );
            for (j, line) in lines.into_iter().enumerate() {
                let offset = if j == 0 { "" } else { r#" dy="1em""# };
                let _ = write!(
                    out,
                    r#"<tspan alignment-baseline="central" x="10"{offset}>"#
                );
                text(&mut out, line);
                out.push_str("</tspan>");
            }
            out.push_str("</text>");
        }
        out.push_str("</g>");
        if chart.today_marker != "off" {
            let now = scale(DateTime::now()) + left;
            let y2 = height - title_y;
            let color = theme.get("todayLineColor");
            let _ = write!(
                out,
                r#"<g class="today"><line x1="{now}" x2="{now}" y1="{title_y}" y2="{y2}" class="today" fill="none" stroke="{color}" stroke-width="2""#
            );
            let style = today_style(&chart.today_marker);
            if !style.is_empty() {
                let _ = write!(out, r#" style="{style}""#);
            }
            out.push_str("></line></g>");
        }
    }
    let title_color = theme.get("titleColor");
    let _ = write!(
        out,
        r#"<text x="{}" y="{title_y}" class="titleText" font-size="18" text-anchor="middle" fill="{title_color}">"#,
        width / 2.0
    );
    text(&mut out, &chart.title);
    out.push_str("</text></svg>");
    out
}

struct Rows<'a> {
    task_row: Vec<Option<usize>>,
    task_section: Vec<usize>,
    sections: Vec<(&'a str, usize)>,
    total: usize,
    visible: usize,
}

impl<'a> Rows<'a> {
    fn new(chart: &'a Gantt) -> Self {
        let mut task_row = vec![None; chart.tasks.len()];
        let mut task_section = vec![0; chart.tasks.len()];
        let mut map = HashMap::new();
        let mut sections = Vec::new();
        let mut section_tasks = Vec::<Vec<usize>>::new();
        let mut total = 0;
        let mut visible = 0;
        let name = |task: &Task| {
            task.section
                .and_then(|i| chart.sections.get(i))
                .map_or("", String::as_str)
        };
        for (i, task) in chart.tasks.iter().enumerate() {
            if task.flags.vertical {
                continue;
            }
            let section = name(task);
            let index = *map.entry(section).or_insert_with(|| {
                sections.push((section, 0));
                section_tasks.push(Vec::new());
                sections.len() - 1
            });
            section_tasks[index].push(i);
            task_section[i] = index;
            visible += 1;
            if !chart.compact {
                task_row[i] = Some(total);
                total += 1;
                sections[index].1 += 1;
            }
        }
        for (i, task) in chart
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.flags.vertical)
        {
            task_section[i] = map.get(name(task)).copied().unwrap_or(0);
        }
        if chart.compact {
            for (section, indexes) in section_tasks.iter_mut().enumerate() {
                indexes.sort_by_key(|&i| chart.tasks[i].start);
                let mut lanes = Vec::new();
                for &i in indexes.iter() {
                    let task = &chart.tasks[i];
                    let lane = lanes
                        .iter()
                        .position(|&end| task.start >= end)
                        .unwrap_or_else(|| {
                            lanes.push(task.end);
                            lanes.len() - 1
                        });
                    lanes[lane] = task.end;
                    task_row[i] = Some(total + lane);
                }
                sections[section].1 = lanes.len();
                total += lanes.len();
            }
        }
        Self {
            task_row,
            task_section,
            sections,
            total,
            visible,
        }
    }
}

fn text(out: &mut String, value: &str) {
    escape_text(&decode_entity_markers(value), out);
}

fn safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let safe_scheme = ["https://", "http://", "mailto:", "tel:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix));
    !url.chars().any(|c| c.is_control() || c == '\\') && (safe_scheme || !url.contains(':'))
}

fn today_style(style: &str) -> String {
    let mut out = String::new();
    for (name, value) in style.split(',').filter_map(|prop| prop.split_once(':')) {
        let name = name.trim();
        if matches!(
            name,
            "stroke" | "stroke-width" | "stroke-dasharray" | "stroke-opacity" | "opacity"
        ) {
            if let Some(value) = safe_css_value(value) {
                let _ = write!(out, "{name}:{value};");
            }
        }
    }
    out
}

fn task_colors<'a>(task: &Task, theme: &Theme<'a>) -> (&'static str, &'a str, &'a str) {
    let critical = task.flags.critical;
    let (class, fill, stroke) = if task.flags.active {
        (
            if critical { "activeCrit" } else { "active" },
            "activeTaskBkgColor",
            "activeTaskBorderColor",
        )
    } else if task.flags.done {
        (
            if critical { "doneCrit" } else { "done" },
            "doneTaskBkgColor",
            "doneTaskBorderColor",
        )
    } else if critical {
        ("crit", "critBkgColor", "critBorderColor")
    } else {
        ("task", "taskBkgColor", "taskBorderColor")
    };
    let stroke = if task.flags.vertical {
        "vertLineColor"
    } else if critical {
        "critBorderColor"
    } else {
        stroke
    };
    (class, theme.get(fill), theme.get(stroke))
}

struct Theme<'a> {
    builtin: HashMap<&'static str, &'static str>,
    variables: Option<&'a Value>,
    font: &'a str,
}

impl<'a> Theme<'a> {
    fn new(chart: &'a Gantt) -> Self {
        let builtin: HashMap<_, _> = theme::defaults(chart.config.theme.as_deref()).collect();
        let variables = chart.config.lookup("gantt", "themeVariables");
        let font = variables
            .and_then(|v| v.get("fontFamily"))
            .and_then(Value::as_str)
            .unwrap_or(builtin["fontFamily"]);
        Self {
            builtin,
            variables,
            font,
        }
    }

    fn get(&self, key: &str) -> &'a str {
        self.variables
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(self.builtin[key])
    }
}
