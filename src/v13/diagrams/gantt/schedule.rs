//! Ports `src/schedule/schedule.ts` and `src/steps.ts`: v12's `getTasks()` as a pure function
//! of the raw tasks, the settings and `now`.

use std::collections::{HashMap, HashSet};

use super::dates::{
    add, add_days, format, parse_duration, parse_strict, read_end_date, read_start_date, JsDate,
    Unit,
};
use super::{GanttModel, GanttTask, Tag};
use crate::v13::core::svg::style::js_trim;

const MAX_PUSHED_DAYS: f64 = 10000.0;
const MANUAL_END_FORMAT: &str = "YYYY-MM-DD";
const NAMES: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// `dayCost`: what one walked day costs with `dateFormat`.
pub(crate) fn day_cost(date_format: &str) -> usize {
    let n = js_trim(date_format).encode_utf16().count();
    n.div_ceil(10).max(1)
}

/// The work counter (`Steps`).
pub(crate) struct Steps {
    pub taken: usize,
    pub max: usize,
}

/// `maxLayoutWork` was passed.
pub(crate) struct LimitHit {
    pub max: usize,
    pub taken: usize,
}

impl Steps {
    pub(crate) fn take(&mut self, n: usize) -> Result<(), LimitHit> {
        self.taken += n;
        if self.taken <= self.max {
            Ok(())
        } else {
            Err(LimitHit {
                max: self.max,
                taken: self.taken,
            })
        }
    }
}

/// A scheduled task.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScheduledTask {
    pub index: usize,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub render_end: Option<f64>,
    pub manual_end: bool,
    /// Row among the tasks that are not `vert`; -1 for `vert`.
    pub order: i64,
}

/// Why scheduling failed.
pub(crate) enum ScheduleError {
    Task {
        kind: &'static str,
        index: usize,
        message: String,
    },
    Limit(LimitHit),
}

impl From<LimitHit> for ScheduleError {
    fn from(l: LimitHit) -> Self {
        ScheduleError::Limit(l)
    }
}

#[derive(Default, Clone)]
struct State {
    start: Option<f64>,
    end: Option<f64>,
    render_end: Option<f64>,
    manual_end: bool,
    processed: bool,
}

/// `weekend` as its first day.
pub(crate) fn weekend_start(weekend_friday: bool) -> f64 {
    if weekend_friday {
        5.0
    } else {
        6.0
    }
}

/// `RE_AFTER` / `RE_UNTIL`: `^<word>\s+([\d\w- ]+)` on the trimmed field.
pub(crate) fn ref_list<'a>(field: &'a str, word: &str) -> Option<&'a str> {
    let rest = field.strip_prefix(word)?;
    let blanks: usize = rest
        .chars()
        .take_while(|&c| crate::v13::core::svg::style::is_js_space(c))
        .map(char::len_utf8)
        .sum();
    if blanks == 0 {
        return None;
    }
    let rest = &rest[blanks..];
    let n: usize = rest
        .chars()
        .take_while(|&c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' ')
        .map(char::len_utf8)
        .sum();
    (n > 0).then(|| &rest[..n])
}

struct Scheduler<'a> {
    tasks: &'a [GanttTask],
    state: Vec<State>,
    by_id: HashMap<&'a str, usize>,
    now: JsDate,
    today: f64,
    format: &'a str,
    includes: HashSet<&'a str>,
    excludes: HashSet<&'a str>,
    has_excludes: bool,
    weekend_start: f64,
    inclusive: bool,
    wait_start: HashMap<usize, Vec<usize>>,
    wait_end: HashMap<usize, Vec<usize>>,
    remaining: HashMap<usize, usize>,
    next_wave: Vec<usize>,
    cost: usize,
    steps: &'a mut Steps,
}

/// `lastById`.
pub(crate) fn last_by_id(tasks: &[GanttTask]) -> HashMap<&str, usize> {
    let mut out = HashMap::new();
    for (i, t) in tasks.iter().enumerate() {
        out.insert(t.id.as_str(), i);
    }
    out.remove("__proto__");
    out
}

/// Schedules the model at `now` (ms).
pub(crate) fn schedule(
    model: &GanttModel,
    now: f64,
    steps: &mut Steps,
) -> Result<Vec<ScheduledTask>, ScheduleError> {
    let mut midnight = JsDate::new(now);
    midnight.set_hours(0.0, 0.0, 0.0, 0.0);
    let mut s = Scheduler {
        tasks: &model.tasks,
        state: vec![State::default(); model.tasks.len()],
        by_id: last_by_id(&model.tasks),
        now: JsDate::new(now),
        today: midnight.time(),
        format: js_trim(&model.date_format),
        includes: model.includes.iter().map(String::as_str).collect(),
        excludes: model.excludes.iter().map(String::as_str).collect(),
        has_excludes: !model.excludes.is_empty(),
        weekend_start: weekend_start(model.weekend_friday),
        inclusive: model.inclusive_end_dates,
        wait_start: HashMap::new(),
        wait_end: HashMap::new(),
        remaining: HashMap::new(),
        next_wave: Vec::new(),
        cost: day_cost(&model.date_format),
        steps,
    };
    for i in 0..s.tasks.len() {
        s.compile(i)?;
    }
    while !s.next_wave.is_empty() {
        let mut wave = std::mem::take(&mut s.next_wave);
        wave.sort_unstable();
        for i in wave {
            s.compile(i)?;
        }
    }
    let mut order = 0;
    Ok(s.tasks
        .iter()
        .enumerate()
        .map(|(index, task)| {
            let st = &s.state[index];
            let o = if task.tags.contains(&Tag::Vert) {
                -1
            } else {
                order += 1;
                order - 1
            };
            ScheduledTask {
                index,
                start: st.start,
                end: st.end,
                render_end: st.render_end,
                manual_end: st.manual_end,
                order: o,
            }
        })
        .collect())
}

impl Scheduler<'_> {
    fn defer(&mut self, waiter: usize, deps: &[usize], start: bool) {
        let mut seen = HashSet::new();
        for &dep in deps {
            if !seen.insert(dep) {
                continue;
            }
            let table = if start {
                &mut self.wait_start
            } else {
                &mut self.wait_end
            };
            table.entry(dep).or_default().push(waiter);
        }
        self.remaining.insert(waiter, seen.len());
    }

    fn wake(&mut self, target: usize, start: bool) {
        let table = if start {
            &mut self.wait_start
        } else {
            &mut self.wait_end
        };
        let Some(waiters) = table.remove(&target) else {
            return;
        };
        for w in waiters {
            let left = self
                .remaining
                .get(&w)
                .copied()
                .unwrap_or(0)
                .saturating_sub(1);
            if left == 0 {
                self.remaining.remove(&w);
                self.next_wave.push(w);
            } else {
                self.remaining.insert(w, left);
            }
        }
    }

    fn fail(&self, kind: &'static str, i: usize, message: String) -> ScheduleError {
        ScheduleError::Task {
            kind,
            index: i,
            message,
        }
    }

    fn compile(&mut self, i: usize) -> Result<(), ScheduleError> {
        let task = &self.tasks[i];
        if self.state[i].processed {
            return Ok(());
        }
        if task.fields.len() > 3 {
            return Err(self.fail(
                "GANTT_TOO_MANY_FIELDS",
                i,
                format!(
                    "Task \"{}\" has too many fields: a task takes tags, then an id, a start, and an end or a duration.",
                    js_trim(&task.text)
                ),
            ));
        }
        if self.state[i].start.is_none() {
            let Some(start) = self.resolve_start(i)? else {
                return Ok(());
            };
            self.state[i].start = Some(start);
            self.wake(i, true);
        }
        let start = self.state[i].start.unwrap_or(f64::NAN);
        let Some(end) = self.end_date(i, start) else {
            return Ok(());
        };
        let s = &mut self.state[i];
        s.end = Some(end);
        s.processed = true;
        s.manual_end = parse_strict(&task.end, MANUAL_END_FORMAT, self.now).is_some();
        if self.has_excludes && !s.manual_end {
            self.push_end(i)?;
        }
        self.wake(i, false);
        Ok(())
    }

    fn resolve_start(&mut self, i: usize) -> Result<Option<f64>, ScheduleError> {
        let task = &self.tasks[i];
        if let Some(start) = &task.start {
            return self.start_date(i, start);
        }
        let prev = task
            .prev_id
            .as_deref()
            .and_then(|id| self.by_id.get(id).copied());
        let Some(prev) = prev else {
            return Err(self.fail(
                "GANTT_NO_START",
                i,
                format!(
                    "Task \"{}\" has no start: the first task needs a start date or \"after <id>\".",
                    js_trim(&task.text)
                ),
            ));
        };
        let end = self.state[prev].end;
        if end.is_none() {
            self.defer(i, &[prev], false);
        }
        Ok(end)
    }

    fn referenced(&self, list: &str) -> Vec<usize> {
        list.split(' ')
            .filter(|id| !id.is_empty())
            .filter_map(|id| self.by_id.get(id).copied())
            .collect()
    }

    /// `after` (latest end, `start` false) or `until` (earliest start).
    fn resolve_ref_date(&mut self, i: usize, list: &str, until: bool) -> Option<f64> {
        let refs = self.referenced(list);
        if refs.is_empty() {
            return Some(self.today);
        }
        let mut best: Option<f64> = None;
        let mut pending = Vec::new();
        for at in refs {
            let value = if until {
                self.state[at].start
            } else {
                self.state[at].end
            };
            match value {
                None => pending.push(at),
                Some(v) => {
                    best = Some(match best {
                        None => v,
                        Some(b) => {
                            if until {
                                js_min(b, v)
                            } else {
                                js_max(b, v)
                            }
                        }
                    })
                }
            }
        }
        if !pending.is_empty() {
            self.defer(i, &pending, until);
            return None;
        }
        best
    }

    fn start_date(&mut self, i: usize, raw: &str) -> Result<Option<f64>, ScheduleError> {
        let s = js_trim(raw);
        if let Some(list) = ref_list(s, "after") {
            return Ok(self.resolve_ref_date(i, list, false));
        }
        match read_start_date(s, self.format, self.now) {
            Some(d) if d.valid() => Ok(Some(d.time())),
            _ => Err(self.fail(
                "GANTT_INVALID_DATE",
                i,
                format!(
                    "Invalid date:{s} (it is not a date in the \"{}\" format, nor one JavaScript can read).",
                    self.format
                ),
            )),
        }
    }

    fn end_date(&mut self, i: usize, start: f64) -> Option<f64> {
        let raw = &self.tasks[i].end;
        let s = js_trim(raw);
        if let Some(list) = ref_list(s, "until") {
            return self.resolve_ref_date(i, list, true);
        }
        if let Some(d) = read_end_date(s, self.format, self.now) {
            return Some(if self.inclusive {
                add(d, 1.0, Unit::D).time()
            } else {
                d.time()
            });
        }
        let Some((value, unit)) = parse_duration(s) else {
            return Some(start);
        };
        let end = add(JsDate::new(start), value, unit);
        Some(if end.valid() { end.time() } else { start })
    }

    fn push_end(&mut self, i: usize) -> Result<(), ScheduleError> {
        let (start, end0) = {
            let s = &self.state[i];
            (s.start.unwrap_or(f64::NAN), s.end.unwrap_or(f64::NAN))
        };
        let mut day = add_days(JsDate::new(start), 1.0);
        let mut end = JsDate::new(end0);
        let limit = add_days(end, MAX_PUSHED_DAYS).time();
        let mut invalid = false;
        let mut render_end: Option<f64> = None;
        while day.time() <= end.time() {
            self.steps.take(self.cost)?;
            if !invalid {
                render_end = Some(end.time());
            }
            invalid = is_excluded(
                day,
                self.format,
                &self.includes,
                &self.excludes,
                self.weekend_start,
            );
            if invalid {
                end = add_days(end, 1.0);
                if end.time() > limit {
                    return Err(self.fail(
                        "GANTT_EXCLUDED_ALL",
                        i,
                        format!(
                            "Failed to find a valid date that was not excluded by `excludes` after 10,000 iterations (task \"{}\").",
                            js_trim(&self.tasks[i].text)
                        ),
                    ));
                }
            }
            day = add_days(day, 1.0);
        }
        let s = &mut self.state[i];
        s.end = Some(end.time());
        s.render_end = render_end;
        Ok(())
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `isExcluded`.
pub(crate) fn is_excluded(
    date: JsDate,
    date_format: &str,
    includes: &HashSet<&str>,
    excludes: &HashSet<&str>,
    weekend_start: f64,
) -> bool {
    let formatted = format(date, js_trim(date_format));
    let date_only = format(date, MANUAL_END_FORMAT).unwrap_or_default();
    if formatted.as_deref().is_some_and(|f| includes.contains(f))
        || includes.contains(date_only.as_str())
    {
        return false;
    }
    let day = date.day();
    let iso = if day == 0.0 || day.is_nan() { 7.0 } else { day };
    if excludes.contains("weekends") && (iso == weekend_start || iso == weekend_start + 1.0) {
        return true;
    }
    if !day.is_nan() && excludes.contains(NAMES[day as usize]) {
        return true;
    }
    formatted.as_deref().is_some_and(|f| excludes.contains(f))
        || excludes.contains(date_only.as_str())
}
