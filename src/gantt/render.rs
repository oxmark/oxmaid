//! Mermaid 12.3's `ganttRenderer.js`, step by step: the same elements, in the
//! same order, with the same attributes and number arithmetic.

use super::date::{DateTime, DAY};
use super::parser::Calendar;
use super::{ticks, Gantt, Task};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::source::decode_entity_markers;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_bbox_width, split_breaks};
use crate::theme::Theme;
use crate::RenderOptions;

/// The width Mermaid reads from the diagram container (`offsetWidth`) when
/// `useWidth` is unset: a 1280 px page with the default 8 px body margins.
const CONTAINER_WIDTH: f64 = 1264.0;
const MAX_TICK_COUNT: f64 = 10_000.0;

const STYLES: &str = r#"
  .mermaid-main-font {
        font-family: ${options.fontFamily};
  }

  .exclude-range {
    fill: ${options.excludeBkgColor};
  }

  .section {
    stroke: none;
    opacity: 0.2;
  }

  .section0 {
    fill: ${options.sectionBkgColor};
  }

  .section2 {
    fill: ${options.sectionBkgColor2};
  }

  .section1,
  .section3 {
    fill: ${options.altSectionBkgColor};
    opacity: 0.2;
  }

  .sectionTitle0 {
    fill: ${options.titleColor};
  }

  .sectionTitle1 {
    fill: ${options.titleColor};
  }

  .sectionTitle2 {
    fill: ${options.titleColor};
  }

  .sectionTitle3 {
    fill: ${options.titleColor};
  }

  .sectionTitle {
    text-anchor: start;
    font-family: ${options.fontFamily};
  }


  /* Grid and axis */

  .grid .tick {
    stroke: ${options.gridColor};
    opacity: 0.8;
    shape-rendering: crispEdges;
  }

  .grid .tick text {
    font-family: ${options.fontFamily};
    fill: ${options.textColor};
  }

  .grid path {
    stroke-width: 0;
  }


  /* Today line */

  .today {
    fill: none;
    stroke: ${options.todayLineColor};
    stroke-width: 2px;
  }


  /* Task styling */

  /* Default task */

  .task {
    stroke-width: 2;
  }

  .taskText {
    text-anchor: middle;
    font-family: ${options.fontFamily};
  }

  .taskTextOutsideRight {
    fill: ${options.taskTextDarkColor};
    text-anchor: start;
    font-family: ${options.fontFamily};
  }

  .taskTextOutsideLeft {
    fill: ${options.taskTextDarkColor};
    text-anchor: end;
  }


  /* Special case clickable */

  .task.clickable {
    cursor: pointer;
  }

  .taskText.clickable {
    cursor: pointer;
    fill: ${options.taskTextClickableColor} !important;
    font-weight: bold;
  }

  .taskTextOutsideLeft.clickable {
    cursor: pointer;
    fill: ${options.taskTextClickableColor} !important;
    font-weight: bold;
  }

  .taskTextOutsideRight.clickable {
    cursor: pointer;
    fill: ${options.taskTextClickableColor} !important;
    font-weight: bold;
  }


  /* Specific task settings for the sections*/

  .taskText0,
  .taskText1,
  .taskText2,
  .taskText3 {
    fill: ${options.taskTextColor};
  }

  .task0,
  .task1,
  .task2,
  .task3 {
    fill: ${options.taskBkgColor};
    stroke: ${options.taskBorderColor};
  }

  .taskTextOutside0,
  .taskTextOutside2
  {
    fill: ${options.taskTextOutsideColor};
  }

  .taskTextOutside1,
  .taskTextOutside3 {
    fill: ${options.taskTextOutsideColor};
  }


  /* Active task */

  .active0,
  .active1,
  .active2,
  .active3 {
    fill: ${options.activeTaskBkgColor};
    stroke: ${options.activeTaskBorderColor};
  }

  .activeText0,
  .activeText1,
  .activeText2,
  .activeText3 {
    fill: ${options.taskTextDarkColor} !important;
  }


  /* Completed task */

  .done0,
  .done1,
  .done2,
  .done3 {
    stroke: ${options.doneTaskBorderColor};
    fill: ${options.doneTaskBkgColor};
    stroke-width: 2;
  }

  .doneText0,
  .doneText1,
  .doneText2,
  .doneText3 {
    fill: ${options.taskTextDarkColor} !important;
  }

  /* Done task text displayed outside the bar sits against the diagram background,
     not against the done-task bar, so it must use the outside/contrast color. */
  .doneText0.taskTextOutsideLeft,
  .doneText0.taskTextOutsideRight,
  .doneText1.taskTextOutsideLeft,
  .doneText1.taskTextOutsideRight,
  .doneText2.taskTextOutsideLeft,
  .doneText2.taskTextOutsideRight,
  .doneText3.taskTextOutsideLeft,
  .doneText3.taskTextOutsideRight {
    fill: ${options.taskTextOutsideColor} !important;
  }


  /* Tasks on the critical line */

  .crit0,
  .crit1,
  .crit2,
  .crit3 {
    stroke: ${options.critBorderColor};
    fill: ${options.critBkgColor};
    stroke-width: 2;
  }

  .activeCrit0,
  .activeCrit1,
  .activeCrit2,
  .activeCrit3 {
    stroke: ${options.critBorderColor};
    fill: ${options.activeTaskBkgColor};
    stroke-width: 2;
  }

  .doneCrit0,
  .doneCrit1,
  .doneCrit2,
  .doneCrit3 {
    stroke: ${options.critBorderColor};
    fill: ${options.doneTaskBkgColor};
    stroke-width: 2;
    cursor: pointer;
    shape-rendering: crispEdges;
  }

  .milestone {
    transform: rotate(45deg) scale(0.8,0.8);
  }

  .milestoneText {
    font-style: italic;
  }
  .doneCritText0,
  .doneCritText1,
  .doneCritText2,
  .doneCritText3 {
    fill: ${options.taskTextDarkColor} !important;
  }

  /* Done-crit task text outside the bar — same reasoning as doneText above. */
  .doneCritText0.taskTextOutsideLeft,
  .doneCritText0.taskTextOutsideRight,
  .doneCritText1.taskTextOutsideLeft,
  .doneCritText1.taskTextOutsideRight,
  .doneCritText2.taskTextOutsideLeft,
  .doneCritText2.taskTextOutsideRight,
  .doneCritText3.taskTextOutsideLeft,
  .doneCritText3.taskTextOutsideRight {
    fill: ${options.taskTextOutsideColor} !important;
  }

  .vert {
    stroke: ${options.vertLineColor};
  }

  .vertText {
    font-size: 15px;
    text-anchor: middle;
    fill: ${options.vertLineColor} !important;
  }

  .activeCritText0,
  .activeCritText1,
  .activeCritText2,
  .activeCritText3 {
    fill: ${options.taskTextDarkColor} !important;
  }

  .titleText {
    text-anchor: middle;
    font-size: 18px;
    fill: ${options.titleColor || options.textColor};
    font-family: ${options.fontFamily};
  }
"#;

/// JavaScript's `Math.round`: halves round up.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// d3's `scaleTime().domain([min, max]).rangeRound([0, size])`.
struct TimeScale {
    min: f64,
    span: f64,
    size: f64,
}

impl TimeScale {
    fn at(&self, millis: f64) -> f64 {
        let t = if self.span.is_nan() {
            f64::NAN
        } else if self.span == 0.0 {
            0.5
        } else {
            (millis - self.min) / self.span
        };
        js_round(self.size * t)
    }

    fn of(&self, date: DateTime) -> f64 {
        self.at(date.unix_millis() as f64)
    }
}

/// The order `Object.keys` lists keys in: array indices first, ascending,
/// then the other keys in insertion order.
fn js_key_order<T>(entries: &mut Vec<(String, T)>) {
    let index = |k: &str| -> Option<u64> {
        if k == "0" || (!k.starts_with('0') && !k.is_empty() && k.len() <= 10) {
            k.parse::<u64>().ok().filter(|&n| n < u64::from(u32::MAX))
        } else {
            None
        }
    };
    let mut keyed: Vec<_> = std::mem::take(entries)
        .into_iter()
        .enumerate()
        .map(|(i, e)| (index(&e.0), i, e))
        .collect();
    keyed.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });
    entries.extend(keyed.into_iter().map(|(_, _, e)| e));
}

/// A task as the renderer sees it: Mermaid's task object with its `order`.
struct Item<'a> {
    task: &'a Task,
    section: &'a str,
    order: i64,
}

/// Renders a Gantt chart to a standalone SVG, as Mermaid 12.3's
/// `ganttRenderer.draw`.
pub fn render(chart: &Gantt, options: &RenderOptions) -> String {
    let setting = |key: &str| chart.config.lookup("gantt", key);
    let number =
        |key: &str, fallback: f64| setting(key).and_then(Value::as_f64).unwrap_or(fallback);
    let theme = Theme::resolve(&chart.config, "gantt");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: chart.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let diagram_css = fill(STYLES, &style_options, &mut |e| match e {
        "options.titleColor || options.textColor" => {
            let v = theme.get("titleColor");
            if v.truthy() {
                v.to_js_string()
            } else {
                theme.s("textColor")
            }
        }
        e => panic!("gantt style {e}"),
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(&chart.config));

    let w = number("useWidth", CONTAINER_WIDTH);
    let top_padding = number("topPadding", 50.0);
    let left_padding = number("leftPadding", 75.0);
    let right_padding = number("rightPadding", 75.0);
    let grid_start = number("gridLineStartPadding", 35.0);
    let bar_height = number("barHeight", 20.0);
    let bar_gap = number("barGap", 4.0);
    let font_size = number("fontSize", 11.0);
    let section_font_size = number("sectionFontSize", 11.0);
    let title_top = number("titleTopMargin", 25.0);
    let styles = number("numberSectionStyles", 4.0);
    let style_index = |i: usize| {
        let n = i as f64 % styles;
        if n.is_nan() {
            "NaN".to_string()
        } else {
            js_num(n)
        }
    };

    let mut items: Vec<Item> = Vec::with_capacity(chart.tasks.len());
    let mut last_order = 0;
    for task in &chart.tasks {
        let order = if task.flags.vertical {
            -1
        } else {
            last_order += 1;
            last_order - 1
        };
        let section = task
            .section
            .and_then(|i| chart.sections.get(i))
            .map_or("", String::as_str);
        items.push(Item {
            task,
            section,
            order,
        });
    }
    let non_vert = items.iter().filter(|t| !t.task.flags.vertical).count();
    let mut categories: Vec<&str> = Vec::new();
    for item in items.iter().filter(|t| !t.task.flags.vertical) {
        if !categories.contains(&item.section) {
            categories.push(item.section);
        }
    }
    let category_index = |section: &str| categories.iter().position(|c| *c == section);

    let mut h = 2.0 * top_padding;
    let mut category_heights: Vec<(String, f64)> = Vec::new();
    if chart.compact {
        let mut elements: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if item.task.flags.vertical {
                continue;
            }
            match elements.iter_mut().find(|(k, _)| k == item.section) {
                Some((_, list)) => list.push(i),
                None => elements.push((item.section.to_string(), vec![i])),
            }
        }
        js_key_order(&mut elements);
        let mut intersections = 0;
        for (category, list) in &elements {
            let height = max_intersections(&mut items, list, intersections) + 1;
            intersections += height;
            h += height as f64 * (bar_height + bar_gap);
            category_heights.push((category.clone(), height as f64));
        }
    } else {
        h += non_vert as f64 * (bar_height + bar_gap);
        for category in &categories {
            let count = items
                .iter()
                .filter(|t| !t.task.flags.vertical && t.section == *category)
                .count();
            category_heights.push((category.to_string(), count as f64));
        }
    }
    js_key_order(&mut category_heights);

    let mut dom = doc::root(id);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(w), js_num(h)),
    );

    let min = chart.tasks.iter().map(|t| t.start).min();
    let max = chart.tasks.iter().map(|t| t.end).max();
    let scale = TimeScale {
        min: min.map_or(f64::NAN, |d| d.unix_millis() as f64),
        span: match (min, max) {
            (Some(a), Some(b)) => (b.unix_millis() - a.unix_millis()) as f64,
            _ => f64::NAN,
        },
        size: w - left_padding - right_padding,
    };

    // `taskArray.sort(taskCompare)`: stable, by start time.
    items.sort_by_key(|t| t.task.start);

    // makeGantt
    let gap = bar_height + bar_gap;
    draw_exclude_days(
        &mut dom,
        chart,
        id,
        &scale,
        (gap, top_padding, left_padding, h, grid_start),
        min.zip(max),
    );
    // makeGrid
    let axis_format = chart
        .axis_format
        .clone()
        .or_else(|| (chart.date_format == "D").then(|| "%d".to_string()))
        .or_else(|| {
            setting("axisFormat")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "%Y-%m-%d".to_string());
    let interval = chart
        .tick_interval
        .clone()
        .or_else(|| {
            setting("tickInterval")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let weekday = chart.weekday;
    let tick_values = match (min, max) {
        (Some(a), Some(b)) => {
            let custom = custom_interval(&interval).filter(|&ms| {
                ((b.unix_millis() - a.unix_millis()) as f64 / ms).ceil() <= MAX_TICK_COUNT
            });
            ticks::get(a, b, if custom.is_some() { &interval } else { "" }, weekday)
        }
        _ => Vec::new(),
    };
    let tick_size = -h + top_padding + grid_start;
    let range1 = scale.size;
    draw_axis(
        &mut dom,
        (left_padding, h - 50.0),
        tick_size,
        range1,
        &tick_values,
        &scale,
        &axis_format,
        false,
    );
    let top_axis = chart.top_axis || setting("topAxis").and_then(Value::as_bool).unwrap_or(false);
    if top_axis {
        draw_axis(
            &mut dom,
            (left_padding, top_padding),
            tick_size,
            range1,
            &tick_values,
            &scale,
            &axis_format,
            true,
        );
    }

    // drawRects
    items.sort_by_key(|t| t.task.flags.vertical);
    let background = dom.append(Dom::ROOT, "g");
    let mut seen = Vec::new();
    for item in items.iter().filter(|t| !t.task.flags.vertical) {
        if seen.contains(&item.order) {
            continue;
        }
        seen.push(item.order);
        let rect = dom.append(background, "rect");
        dom.attr(rect, "x", "0")
            .num(rect, "y", item.order as f64 * gap + top_padding - 2.0)
            .num(rect, "width", w - right_padding / 2.0)
            .num(rect, "height", gap);
        let class = match category_index(item.section) {
            Some(i) => format!("section section{}", style_index(i)),
            None => "section section0".to_string(),
        };
        dom.attr(rect, "class", class);
    }
    let group = dom.append(Dom::ROOT, "g");
    // d3 appends every bar to the enter selection, then every label.
    for (item, bar) in items
        .iter()
        .map(|i| (i, true))
        .chain(items.iter().map(|i| (i, false)))
    {
        draw_task(
            &mut dom,
            group,
            item,
            bar,
            &scale,
            id,
            &TaskLayout {
                gap,
                top_padding,
                left_padding,
                bar_height,
                grid_start,
                font_size,
                w,
                non_vert,
                sec: category_index(item.section).map_or_else(|| "0".into(), style_index),
            },
        );
    }

    // vertLabels
    let labels = dom.append(Dom::ROOT, "g");
    let mut prev_gap = 0.0;
    for (i, (name, count)) in category_heights.iter().enumerate() {
        let rows = split_breaks(name);
        let dy = -((rows.len() as f64) - 1.0) / 2.0;
        let text = dom.append(labels, "text");
        dom.attr(text, "dy", format!("{}em", js_num(dy)));
        for (j, row) in rows.iter().enumerate() {
            let tspan = dom.append(text, "tspan");
            dom.attr(tspan, "alignment-baseline", "central")
                .attr(tspan, "x", "10");
            if j > 0 {
                dom.attr(tspan, "dy", "1em");
            }
            dom.text(tspan, row.to_string());
        }
        let y = if i > 0 {
            prev_gap += category_heights[i - 1].1;
            (count * gap) / 2.0 + prev_gap * gap + top_padding
        } else {
            (count * gap) / 2.0 + top_padding
        };
        dom.attr(text, "x", "10")
            .num(text, "y", y)
            .num(text, "font-size", section_font_size);
        let class = match category_index(name) {
            Some(i) => format!("sectionTitle sectionTitle{}", style_index(i)),
            None => "sectionTitle".to_string(),
        };
        dom.attr(text, "class", class);
    }

    // drawToday
    if chart.today_marker != "off" {
        let g = dom.append(Dom::ROOT, "g");
        dom.attr(g, "class", "today");
        let line = dom.append(g, "line");
        let x = scale.of(DateTime::now()) + left_padding;
        dom.num(line, "x1", x)
            .num(line, "x2", x)
            .num(line, "y1", title_top)
            .num(line, "y2", h - title_top)
            .attr(line, "class", "today");
        if !chart.today_marker.is_empty() {
            dom.attr(line, "style", chart.today_marker.replace(',', ";"));
        }
    }

    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    doc::configure_size(&mut dom, js_num(h), js_num(w), use_max_width);

    let title = dom.append(Dom::ROOT, "text");
    dom.text(title, chart.title.clone());
    dom.num(title, "x", w / 2.0)
        .num(title, "y", title_top)
        .attr(title, "class", "titleText");

    doc::finish(
        dom,
        id,
        "gantt",
        Some(chart.acc_title.as_str()),
        Some(chart.acc_descr.as_str()),
        css,
    )
}

/// `getMaxIntersections`: assigns compact rows within one section.
fn max_intersections(items: &mut [Item], list: &[usize], offset: i64) -> i64 {
    let mut timeline = vec![f64::NEG_INFINITY; list.len()];
    let mut sorted = list.to_vec();
    sorted.sort_by(|&a, &b| {
        items[a]
            .task
            .start
            .cmp(&items[b].task.start)
            .then(items[a].order.cmp(&items[b].order))
    });
    let mut max = 0;
    for i in sorted {
        let start = items[i].task.start.unix_millis() as f64;
        for (j, slot) in timeline.iter_mut().enumerate() {
            if start >= *slot {
                *slot = items[i].task.end.unix_millis() as f64;
                items[i].order = j as i64 + offset;
                max = max.max(j as i64);
                break;
            }
        }
    }
    max
}

/// The length of a `tickInterval` in milliseconds as `dayjs.duration`
/// measures it, when it matches Mermaid's pattern.
fn custom_interval(text: &str) -> Option<f64> {
    let i = text.bytes().position(|b| !b.is_ascii_digit())?;
    if i == 0 || text.starts_with('0') {
        return None;
    }
    let every: f64 = text[..i].parse().ok()?;
    let unit = match &text[i..] {
        "millisecond" => 1.0,
        "second" => 1000.0,
        "minute" => 60_000.0,
        "hour" => 3_600_000.0,
        "day" => DAY as f64,
        "week" => 7.0 * DAY as f64,
        "month" => 365.0 * DAY as f64 / 12.0,
        _ => return None,
    };
    Some(every * unit)
}

/// d3's `axisBottom` / `axisTop` with Mermaid's text adjustments.
#[allow(clippy::too_many_arguments)]
fn draw_axis(
    dom: &mut Dom,
    (x, y): (f64, f64),
    tick_size: f64,
    range1: f64,
    values: &[DateTime],
    scale: &TimeScale,
    format: &str,
    top: bool,
) {
    let k = if top { -1.0 } else { 1.0 };
    let offset = 0.5;
    let g = dom.append(Dom::ROOT, "g");
    dom.attr(g, "class", "grid").attr(
        g,
        "transform",
        format!("translate({}, {})", js_num(x), js_num(y)),
    );
    dom.attr(g, "fill", "none")
        .attr(g, "font-size", "10")
        .attr(g, "font-family", "sans-serif")
        .attr(g, "text-anchor", "middle");
    let path = dom.append(g, "path");
    dom.attr(path, "class", "domain")
        .attr(path, "stroke", "currentColor")
        .attr(
            path,
            "d",
            format!(
                "M{},{}V{}H{}V{}",
                js_num(offset),
                js_num(k * tick_size),
                js_num(offset),
                js_num(range1 + offset),
                js_num(k * tick_size)
            ),
        );
    for value in values {
        let tick = dom.append(g, "g");
        dom.attr(tick, "class", "tick")
            .attr(tick, "opacity", "1")
            .attr(
                tick,
                "transform",
                format!("translate({},0)", js_num(scale.of(*value) + offset)),
            );
        let line = dom.append(tick, "line");
        dom.attr(line, "stroke", "currentColor")
            .num(line, "y2", k * tick_size);
        let text = dom.append(tick, "text");
        dom.attr(text, "fill", "#000")
            .num(text, "y", k * 3.0)
            .attr(text, "dy", if top { "0em" } else { "1em" })
            .attr(text, "stroke", "none")
            .attr(text, "font-size", "10")
            .style(text, "text-anchor", "middle");
        dom.text(text, value.axis_label(format));
    }
}

/// `drawExcludeDays`.
fn draw_exclude_days(
    dom: &mut Dom,
    chart: &Gantt,
    id: &str,
    scale: &TimeScale,
    (gap, top_padding, side_padding, h, grid_start): (f64, f64, f64, f64, f64),
    range: Option<(DateTime, DateTime)>,
) {
    if chart.excludes.is_empty() && chart.includes.is_empty() {
        return;
    }
    let Some((min, max)) = range else {
        return;
    };
    if whole_years(min, max) > 5 {
        return;
    }
    let calendar = Calendar::new(chart);
    let mut ranges: Vec<(DateTime, DateTime)> = Vec::new();
    let mut current: Option<(DateTime, DateTime)> = None;
    let mut cursor = Some(min);
    while let Some(d) = cursor.filter(|d| *d <= max) {
        if calendar.excluded(d) {
            match &mut current {
                Some(r) => r.1 = d,
                None => current = Some((d, d)),
            }
        } else if let Some(r) = current.take() {
            ranges.push(r);
        }
        cursor = d.shift(DAY);
    }
    let g = dom.append(Dom::ROOT, "g");
    for (i, (start, end)) in ranges.into_iter().enumerate() {
        let rect = dom.append(g, "rect");
        let day_start = start.midnight();
        let day_end = end.midnight().unix_millis() as f64 + DAY as f64 - 1.0;
        dom.attr(
            rect,
            "id",
            format!("{id}-exclude-{}", start.input_label("YYYY-MM-DD")),
        )
        .num(rect, "x", scale.of(day_start) + side_padding)
        .num(rect, "y", grid_start)
        .num(rect, "width", scale.at(day_end) - scale.of(day_start))
        .num(rect, "height", h - top_padding - grid_start)
        .attr(
            rect,
            "transform-origin",
            format!(
                "{}px {}px",
                js_num(scale.of(start) + side_padding + 0.5 * (scale.of(end) - scale.of(start))),
                js_num(i as f64 * gap + 0.5 * h)
            ),
        )
        .attr(rect, "class", "exclude-range");
    }
}

/// dayjs's `diff(…, 'year')`: whole years from `a` to `b`.
fn whole_years(a: DateTime, b: DateTime) -> i64 {
    let (pa, pb) = (a.parts(), b.parts());
    let mut years = pb.year - pa.year;
    let rest = |p: &super::date::Parts| {
        (
            p.month,
            p.day,
            p.hour * 3_600_000 + p.minute * 60_000 + p.second * 1000 + p.millis,
        )
    };
    if years > 0 && rest(&pb) < rest(&pa) {
        years -= 1;
    }
    years
}

struct TaskLayout {
    gap: f64,
    top_padding: f64,
    left_padding: f64,
    bar_height: f64,
    grid_start: f64,
    font_size: f64,
    w: f64,
    non_vert: usize,
    sec: String,
}

/// One task of `drawRects`: its bar, then its label.
fn draw_task(
    dom: &mut Dom,
    group: NodeId,
    item: &Item,
    bar: bool,
    scale: &TimeScale,
    id: &str,
    l: &TaskLayout,
) {
    let d = item.task;
    let flags = d.flags;
    let order = item.order as f64;
    let start = scale.of(d.start);
    let end = scale.of(d.end);
    let render_end = scale.of(d.render_end.unwrap_or(d.end));
    let class_str = d.classes.join(" ");
    if !bar {
        return draw_label(
            dom,
            group,
            item,
            (start, end, render_end),
            &class_str,
            id,
            l,
        );
    }
    let rect = dom.append(group, "rect");
    let x = if flags.milestone {
        start + l.left_padding + 0.5 * (end - start) - 0.5 * l.bar_height
    } else {
        start + l.left_padding
    };
    let y = if flags.vertical {
        l.grid_start
    } else {
        order * l.gap + l.top_padding
    };
    let width = if flags.milestone {
        l.bar_height
    } else if flags.vertical {
        0.08 * l.bar_height
    } else {
        render_end - start
    };
    let height = if flags.vertical {
        l.non_vert as f64 * l.gap + l.bar_height * 2.0
    } else {
        l.bar_height
    };
    let mut task_class = String::new();
    if flags.active {
        task_class = if flags.critical {
            " activeCrit"
        } else {
            " active"
        }
        .into();
    } else if flags.done {
        task_class = if flags.critical { " doneCrit" } else { " done" }.into();
    } else if flags.critical {
        task_class = " crit".into();
    }
    if task_class.is_empty() {
        task_class = " task".into();
    }
    if flags.milestone {
        task_class = format!(" milestone {task_class}");
    }
    if flags.vertical {
        task_class = format!(" vert {task_class}");
    }
    dom.attr(rect, "id", format!("{id}-{}", d.id))
        .attr(rect, "rx", "3")
        .attr(rect, "ry", "3")
        .num(rect, "x", x)
        .num(rect, "y", y)
        .num(rect, "width", width)
        .num(rect, "height", height)
        .attr(
            rect,
            "transform-origin",
            format!(
                "{}px {}px",
                js_num(start + l.left_padding + 0.5 * (end - start)),
                js_num(order * l.gap + l.top_padding + 0.5 * l.bar_height)
            ),
        )
        .attr(
            rect,
            "class",
            format!("task{task_class}{} {class_str}", l.sec)
                .trim()
                .to_string(),
        );
}

/// The label of one task.
fn draw_label(
    dom: &mut Dom,
    group: NodeId,
    item: &Item,
    (start, end, render_end): (f64, f64, f64),
    class_str: &str,
    id: &str,
    l: &TaskLayout,
) {
    let d = item.task;
    let flags = d.flags;
    let order = item.order as f64;
    let text = dom.append(group, "text");
    let label = decode_entity_markers(&d.label);
    let text_width = arial_bbox_width(&label, l.font_size);
    dom.attr(text, "id", format!("{id}-{}-text", d.id));
    dom.text(text, d.label.clone());
    let (mut start_x, mut end_x) = (start, render_end);
    if flags.milestone {
        start_x += 0.5 * (end - start) - 0.5 * l.bar_height;
        end_x = start_x + l.bar_height;
    }
    let text_x = if flags.vertical {
        start + l.left_padding
    } else if text_width > end_x - start_x {
        if end_x + text_width + 1.5 * l.left_padding > l.w {
            start_x + l.left_padding - 5.0
        } else {
            end_x + l.left_padding + 5.0
        }
    } else {
        (end_x - start_x) / 2.0 + start_x + l.left_padding
    };
    let text_y = if flags.vertical {
        l.grid_start + l.non_vert as f64 * l.gap + 60.0
    } else {
        order * l.gap + l.bar_height / 2.0 + (l.font_size / 2.0 - 2.0) + l.top_padding
    };
    dom.num(text, "font-size", l.font_size)
        .num(text, "x", text_x)
        .num(text, "y", text_y);

    let start_x = start;
    let end_x = if flags.milestone {
        start_x + l.bar_height
    } else {
        end
    };
    let sec = &l.sec;
    let mut task_type = String::new();
    if flags.active {
        task_type = if flags.critical {
            format!("activeCritText{sec}")
        } else {
            format!("activeText{sec}")
        };
    }
    if flags.done {
        if flags.critical {
            task_type = format!("{task_type} doneCritText{sec}");
        } else {
            task_type = format!("{task_type} doneText{sec}");
        }
    } else if flags.critical {
        task_type = format!("{task_type} critText{sec}");
    }
    if flags.milestone {
        task_type.push_str(" milestoneText");
    }
    if flags.vertical {
        task_type.push_str(" vertText");
    }
    let width = js_num(text_width);
    let class = if text_width > end_x - start_x {
        if end_x + text_width + 1.5 * l.left_padding > l.w {
            format!("{class_str} taskTextOutsideLeft taskTextOutside{sec} {task_type}")
        } else {
            format!(
                "{class_str} taskTextOutsideRight taskTextOutside{sec} {task_type} width-{width}"
            )
        }
    } else {
        format!("{class_str} taskText taskText{sec} {task_type} width-{width}")
    };
    dom.attr(text, "class", class.trim().to_string());
}
