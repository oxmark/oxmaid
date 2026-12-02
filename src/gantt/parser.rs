use std::collections::{HashMap, HashSet, VecDeque};

use super::date::{DateTime, DAY, WEEKDAYS};
use super::{Gantt, Task, TaskFlags};
use crate::config::{parse_yaml, DiagramConfig, Value};
use crate::purify::sanitize;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

/// Parses a Gantt diagram and resolves task dates and dependencies.
pub fn parse(src: &str) -> Result<Gantt> {
    let split = source::split(src);
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "gantt");
    let yaml = split.front_matter.as_deref().map(parse_yaml);
    let settings = |key| config.lookup("gantt", key);
    let mut chart = Gantt {
        title: config.title.as_deref().map(sanitize).unwrap_or_default(),
        acc_title: String::new(),
        acc_descr: String::new(),
        sections: Vec::new(),
        tasks: Vec::new(),
        date_format: "YYYY-MM-DD".into(),
        axis_format: None,
        tick_interval: None,
        today_marker: String::new(),
        includes: Vec::new(),
        excludes: Vec::new(),
        inclusive_end_dates: false,
        top_axis: settings("topAxis")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        compact: settings("displayMode")
            .or_else(|| yaml.as_ref()?.get("displayMode"))
            .and_then(Value::as_str)
            == Some("compact"),
        weekday: settings("weekday")
            .and_then(Value::as_str)
            .and_then(weekday)
            .unwrap_or(0),
        weekend: 6,
        config,
    };
    let prepared = Prepared::new(src);
    let mut raw = Vec::new();
    let mut links = HashMap::new();
    let mut clicks = Vec::new();
    let mut auto_id = 0;
    let mut pos = 0;
    let mut header = false;
    while pos < prepared.text.len() {
        let start_pos = pos;
        let offset = prepared.text[pos..]
            .iter()
            .take_while(|&&c| c != '\n')
            .count();
        let end = pos + offset;
        let line: String = prepared.text[pos..end].iter().collect();
        pos = end + 1;
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        let here = start_pos + line[..line.len() - trimmed.len()].chars().count();
        let error = |message| syntax(&prepared, here, message);
        let line = if header {
            trimmed
        } else {
            let Some(rest) = keyword(trimmed, "gantt") else {
                return Err(error("expected `gantt` header"));
            };
            header = true;
            rest
        };
        if line.is_empty() || line.starts_with('%') {
            continue;
        }
        if let Some(rest) = keyword(line, "accDescr") {
            if let Some(body) = rest.strip_prefix('{') {
                let mut content = body.to_owned();
                if !content.contains('}') {
                    let end = prepared.text[pos..]
                        .iter()
                        .position(|&c| c == '}')
                        .map(|i| pos + i)
                        .ok_or_else(|| error("unclosed accessibility description"))?;
                    content.push('\n');
                    content.extend(prepared.text[pos..end].iter());
                    pos = end + 1;
                } else if let Some((head, _)) = content.split_once('}') {
                    content = head.to_owned();
                }
                chart.acc_descr = sanitize(content.trim())
                    .lines()
                    .map(str::trim_start)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                continue;
            }
            if let Some(text) = rest.strip_prefix(':') {
                chart.acc_descr = sanitize(text.trim());
                continue;
            }
        }
        if let Some(rest) = keyword(line, "accTitle").and_then(|s| s.strip_prefix(':')) {
            chart.acc_title = sanitize(rest.trim()).trim_start().to_owned();
        } else if let Some(rest) = directive(line, "dateFormat") {
            chart.date_format = rest.trim().to_owned();
        } else if directive(line, "axisFormat").is_some() {
            chart.axis_format = Some(token_value(line, "axisFormat", "#;").to_owned());
        } else if directive(line, "tickInterval").is_some() {
            chart.tick_interval = Some(token_value(line, "tickInterval", "#;").to_owned());
        } else if let Some(rest) = directive(line, "includes") {
            merge_tokens(&mut chart.includes, rest);
        } else if let Some(rest) = directive(line, "excludes") {
            merge_tokens(&mut chart.excludes, rest);
        } else if directive(line, "todayMarker").is_some() {
            chart.today_marker = token_value(line, "todayMarker", ";").to_owned();
        } else if let Some(rest) = keyword(line, "weekday").filter(|s| !s.starts_with(':')) {
            chart.weekday = weekday(rest.trim()).ok_or_else(|| error("invalid tick weekday"))?;
        } else if let Some(rest) = keyword(line, "weekend").filter(|s| !s.starts_with(':')) {
            chart.weekend = weekday(rest.trim())
                .filter(|d| *d >= 5)
                .ok_or_else(|| error("weekend must begin on Friday or Saturday"))?;
        } else if keyword(line, "inclusiveEndDates").is_some_and(|s| s.trim().is_empty()) {
            chart.inclusive_end_dates = true;
        } else if keyword(line, "topAxis").is_some_and(|s| s.trim().is_empty()) {
            chart.top_axis = true;
        } else if directive(line, "title").is_some() {
            chart.title = sanitize(token_value(line, "title", ""));
        } else if directive(line, "section").is_some() {
            chart
                .sections
                .push(token_value(line, "section", "").to_owned());
        } else if let Some(rest) = keyword(line, "click").filter(|s| !s.starts_with(':')) {
            parse_click(rest, &mut links, &mut clicks)
                .ok_or_else(|| error("expected a task ID and a quoted href or callback"))?;
        } else {
            // Mermaid's lexer: `taskTxt` runs up to `:`, `taskData` from
            // there up to `#` or `;`, and what follows starts the next task.
            let mut statements = Vec::new();
            let mut rest = line;
            while !rest.trim().is_empty() {
                let (label, after) = rest
                    .split_once(':')
                    .ok_or_else(|| error("expected `:` and task metadata"))?;
                let end = after.find(['#', ';']).unwrap_or(after.len());
                statements.push((label, &after[..end]));
                rest = &after[end..];
            }
            for (label, data) in statements {
                let mut fields: Vec<_> = data.split(',').map(str::trim).collect();
                let mut flags = TaskFlags::default();
                let tag_count = fields
                    .iter()
                    .take_while(|&&tag| match tag {
                        "active" => {
                            flags.active = true;
                            true
                        }
                        "done" => {
                            flags.done = true;
                            true
                        }
                        "crit" => {
                            flags.critical = true;
                            true
                        }
                        "milestone" => {
                            flags.milestone = true;
                            true
                        }
                        "vert" => {
                            flags.vertical = true;
                            true
                        }
                        _ => false,
                    })
                    .count();
                fields.drain(..tag_count);
                let auto = &mut || {
                    auto_id += 1;
                    format!("task{auto_id}")
                };
                let (id, start, end) = match fields.as_slice() {
                    [end] => (auto(), None, *end),
                    [start, end] => (auto(), Some((*start).to_owned()), *end),
                    [id, start, end] => ((*id).to_owned(), Some((*start).to_owned()), *end),
                    _ => return Err(error("expected an optional task ID and start date followed by an end date or duration")),
                };
                if label.trim().is_empty() || id.is_empty() {
                    return Err(error("task label and ID must be nonempty"));
                }
                raw.push(RawTask {
                    id,
                    start,
                    end: end.to_owned(),
                    label: label.trim_start().to_owned(),
                    flags,
                    section: chart.sections.len().checked_sub(1),
                    source: here,
                });
            }
        }
    }
    if !header {
        return Err(syntax(&prepared, 0, "expected `gantt` header"));
    }
    chart.tasks = schedule(raw, &chart, links, &clicks, &prepared)?;
    Ok(chart)
}

fn keyword<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let prefix = line.get(..key.len())?;
    let rest = &line[key.len()..];
    (prefix.eq_ignore_ascii_case(key)
        && (rest.is_empty()
            || rest.starts_with(char::is_whitespace)
            || rest.starts_with([':', '{'])
            || rest.starts_with("%%")))
    .then(|| rest.trim_start())
}

fn directive<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let value = keyword(line, key)?;
    (line[key.len()..].starts_with(char::is_whitespace) && !value.is_empty()).then_some(value)
}

/// The value of a statement as Mermaid's lexer cuts it: everything after the
/// keyword and one white-space character, up to one of `stops`.
fn token_value<'a>(line: &'a str, key: &str, stops: &str) -> &'a str {
    let rest = &line[key.len()..];
    let rest = rest.char_indices().nth(1).map_or("", |(i, _)| &rest[i..]);
    rest.find(|c| stops.contains(c))
        .map_or(rest, |i| &rest[..i])
}

fn weekday(value: &str) -> Option<u8> {
    WEEKDAYS
        .iter()
        .position(|w| w.eq_ignore_ascii_case(value))
        .map(|i| i as u8)
}

fn syntax(source: &Prepared, pos: usize, message: impl Into<String>) -> Error {
    let (line, column) = source.line_col(pos);
    Error::new(ErrorKind::Syntax, line, column, message)
}

fn merge_tokens(tokens: &mut Vec<String>, text: &str) {
    let mut seen: HashSet<_> = tokens.iter().cloned().collect();
    for token in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
    {
        if seen.insert(token.clone()) {
            tokens.push(token);
        }
    }
}

/// Parses a `click` statement. Each `href` and `call` adds the `clickable`
/// class once to every listed task, as Mermaid's `setLink` and
/// `setClickEvent` do; `clicks` collects those task IDs.
fn parse_click(
    rest: &str,
    links: &mut HashMap<String, String>,
    clicks: &mut Vec<String>,
) -> Option<()> {
    let (ids, mut rest) = rest.split_once(char::is_whitespace)?;
    let mut any = false;
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        if let Some(href) = keyword(rest, "href") {
            let (url, after) = href.strip_prefix('"')?.split_once('"')?;
            for id in ids.split(',') {
                links.insert(id.to_owned(), url.to_owned());
            }
            clicks.extend(ids.split(',').map(str::to_owned));
            rest = after;
        } else {
            let (name, args) = keyword(rest, "call")?.split_once('(')?;
            if name.trim().is_empty() {
                return None;
            }
            let (_, after) = args.split_once(')')?;
            clicks.extend(ids.split(',').map(str::to_owned));
            rest = after;
        }
        any = true;
    }
    any.then_some(())
}

struct RawTask {
    id: String,
    start: Option<String>,
    end: String,
    label: String,
    flags: TaskFlags,
    section: Option<usize>,
    source: usize,
}

fn dependencies<'a>(text: &'a str, prefix: &str) -> Option<impl Iterator<Item = &'a str>> {
    let list = text.strip_prefix(prefix)?;
    if !list.starts_with(char::is_whitespace) {
        return None;
    }
    Some(list.split_whitespace())
}

fn schedule(
    raw: Vec<RawTask>,
    chart: &Gantt,
    links: HashMap<String, String>,
    clicks: &[String],
    source: &Prepared,
) -> Result<Vec<Task>> {
    let ids: HashMap<_, _> = raw
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    let mut incoming = vec![0usize; raw.len()];
    let mut outgoing = vec![Vec::new(); raw.len()];
    let references = |ids_: Vec<&str>| {
        ids_.into_iter()
            .filter_map(|key| ids.get(key).copied())
            .collect::<Vec<_>>()
    };
    for (i, task) in raw.iter().enumerate() {
        let start = match &task.start {
            Some(text) => dependencies(text, "after")
                .map(|keys| references(keys.collect()))
                .unwrap_or_default(),
            None => vec![i.checked_sub(1).ok_or_else(|| {
                syntax(source, task.source, "first Gantt task needs a start date")
            })?],
        };
        let end = dependencies(&task.end, "until")
            .map(|keys| references(keys.collect()))
            .unwrap_or_default();
        for dependency in start.into_iter().chain(end) {
            incoming[i] += 1;
            outgoing[dependency].push(i);
        }
    }
    let today = DateTime::now().midnight();
    let mut queue: VecDeque<_> = incoming
        .iter()
        .enumerate()
        .filter_map(|(i, &count)| (count == 0).then_some(i))
        .collect();
    let mut dates = vec![None; raw.len()];
    let calendar = Calendar::new(chart);
    while let Some(i) = queue.pop_front() {
        let task = &raw[i];
        let resolved = &dates;
        let start = if let Some(text) = &task.start {
            if let Some(keys) = dependencies(text, "after") {
                keys.filter_map(|k| ids.get(k).and_then(|&j| resolved[j]).map(|(_, end, _)| end))
                    .max()
                    .unwrap_or(today)
            } else {
                parse_start(text, &chart.date_format, today).ok_or_else(|| {
                    syntax(
                        source,
                        task.source,
                        format!("invalid task start date `{text}`"),
                    )
                })?
            }
        } else {
            let (_, end, _) = resolved[i - 1]
                .ok_or_else(|| syntax(source, task.source, "missing preceding task date"))?;
            end
        };
        let mut end = if let Some(keys) = dependencies(&task.end, "until") {
            keys.filter_map(|k| {
                ids.get(k)
                    .and_then(|&j| resolved[j])
                    .map(|(start, _, _)| start)
            })
            .min()
            .unwrap_or(today)
        } else if let Some(date) = DateTime::parse(&task.end, &chart.date_format, today, false) {
            date.shift(if chart.inclusive_end_dates { DAY } else { 0 })
                .unwrap_or(date)
        } else {
            start.add_duration(&task.end).unwrap_or(start)
        };
        let mut render_end = None;
        if !chart.excludes.is_empty()
            && DateTime::parse(&task.end, "YYYY-MM-DD", today, false).is_none()
        {
            let original_end = end;
            let mut cursor = start.shift(DAY);
            let mut invalid = false;
            while let Some(date) = cursor.filter(|date| *date <= end) {
                if !invalid {
                    render_end = Some(end);
                }
                invalid = calendar.excluded(date);
                if invalid {
                    end = end
                        .shift(DAY)
                        .filter(|end| {
                            end.unix_millis() - original_end.unix_millis() <= 10_000 * DAY
                        })
                        .ok_or_else(|| {
                            syntax(
                                source,
                                task.source,
                                "no valid task end after 10,000 excluded days",
                            )
                        })?;
                }
                cursor = date.shift(DAY);
            }
        }
        dates[i] = Some((start, end, render_end));
        for &dependent in &outgoing[i] {
            incoming[dependent] -= 1;
            if incoming[dependent] == 0 {
                queue.push_back(dependent);
            }
        }
    }
    raw.into_iter()
        .zip(dates)
        .map(|(task, dates)| {
            let (start, end, render_end) = dates.ok_or_else(|| {
                syntax(
                    source,
                    task.source,
                    format!("cyclic Gantt dependency at `{}`", task.id),
                )
            })?;
            Ok(Task {
                link: links.get(&task.id).cloned(),
                classes: clicks
                    .iter()
                    .filter(|id| **id == task.id)
                    .map(|_| "clickable".to_owned())
                    .collect(),
                id: task.id,
                label: task.label,
                section: task.section,
                start,
                end,
                render_end,
                flags: task.flags,
            })
        })
        .collect()
}

fn parse_start(text: &str, format: &str, today: DateTime) -> Option<DateTime> {
    DateTime::parse(text, format, today, true)
        .or_else(|| {
            [
                "YYYY-MM-DD",
                "Y-M-D",
                "YYYY-MM",
                "YYYY",
                "YYYY-MM-DD[T]HH:mm:ss.SSSZ",
                "YYYY-MM-DD[T]HH:mm:ssZ",
                "YYYY-MM-DD[T]HH:mm:ss",
                "YYYY-MM-DD HH:mm:ss",
                "YYYY-MM-DD[T]HH:mmZ",
                "YYYY-MM-DD[T]HH:mm",
            ]
            .into_iter()
            .find_map(|format| DateTime::parse(text, format, today, true))
        })
        .or_else(|| legacy_numeric_date(text, today))
}

// Browsers accept a few legacy numeric spellings after strict date parsing fails.
fn legacy_numeric_date(text: &str, today: DateTime) -> Option<DateTime> {
    if text.is_empty() || text.len() >= 4 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: u32 = text.parse().ok()?;
    let (year, month) = match value {
        0 => (2000, 1),
        1..=12 => (2001, value),
        13..=31 => return None,
        32..=49 => (2000 + value, 1),
        50..=99 => (1900 + value, 1),
        _ => (value, 1),
    };
    DateTime::parse(
        &format!("{year:04}-{month:02}-01"),
        "YYYY-MM-DD",
        today,
        true,
    )
}

pub(super) struct Calendar<'a> {
    excludes: HashSet<&'a str>,
    includes: HashSet<&'a str>,
    format: &'a str,
    weekend: u8,
}

impl<'a> Calendar<'a> {
    pub(super) fn new(chart: &'a Gantt) -> Self {
        Self {
            excludes: chart.excludes.iter().map(String::as_str).collect(),
            includes: chart.includes.iter().map(String::as_str).collect(),
            format: &chart.date_format,
            weekend: chart.weekend,
        }
    }

    pub(super) fn excluded(&self, date: DateTime) -> bool {
        let iso = date.input_label("YYYY-MM-DD");
        let formatted = if self.format == "YYYY-MM-DD" {
            None
        } else {
            Some(date.input_label(self.format))
        };
        let matches = |tokens: &HashSet<&str>| {
            tokens.contains(iso.as_str())
                || formatted
                    .as_ref()
                    .is_some_and(|s| tokens.contains(s.as_str()))
        };
        if matches(&self.includes) {
            return false;
        }
        let weekday = date.weekday();
        (self.excludes.contains("weekends")
            && (weekday == self.weekend || weekday == (self.weekend + 1) % 7))
            || self
                .excludes
                .contains(WEEKDAYS[weekday as usize].to_ascii_lowercase().as_str())
            || matches(&self.excludes)
    }
}
