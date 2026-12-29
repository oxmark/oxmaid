//! The column templates of tables: `ColumnParser.ts`.

use super::items::ArrayItem;
use super::{text, Refused, Res};

/// `MAXCOLUMNS`: the template characters read, repetitions included.
const MAX_COLUMNS: usize = 10_000;
/// The longest template a repetition may write.
const MAX_TEMPLATE: usize = 20_000;

#[derive(Debug, Default)]
struct State {
    template: String,
    i: usize,
    j: usize,
    width: Vec<Option<String>>,
    align: Vec<Option<&'static str>>,
    space: Vec<Option<&'static str>>,
    lines: Vec<Option<&'static str>>,
}

fn put<T: Clone + Default>(list: &mut Vec<T>, at: usize, value: T) {
    if list.len() <= at {
        list.resize(at + 1, T::default());
    }
    list[at] = value;
}

fn got<T: Clone + Default>(list: &[T], at: usize) -> T {
    list.get(at).cloned().unwrap_or_default()
}

/// Reads a template of columns into the attributes of `array`.
pub(super) fn process(template: &str, array: &mut ArrayItem) -> Res {
    let mut state = State {
        template: template.to_owned(),
        ..State::default()
    };
    if template.starts_with('{') && template.ends_with('}') {
        let inner = state.braces()?;
        if inner.len() + 2 == template.len() {
            state.template = inner;
        }
        state.i = 0;
    }
    let mut n = 0;
    while let Some(c) = state.take() {
        if n > MAX_COLUMNS || state.template.len() > MAX_TEMPLATE {
            return Err(Refused);
        }
        n += 1;
        state.column(c, array)?;
    }
    state.finish(array);
    Ok(())
}

impl State {
    fn take(&mut self) -> Option<char> {
        let c = self.template[self.i..].chars().next()?;
        self.i += c.len_utf8();
        Some(c)
    }

    /// `getBraces`: a group, or one character.
    fn braces(&mut self) -> Res<String> {
        while self.template[self.i..].starts_with(' ') {
            self.i += 1;
        }
        let c = self.take().ok_or(Refused)?;
        if c != '{' {
            return Ok(c.to_string());
        }
        let start = self.i;
        let mut depth = 1;
        while let Some(c) = self.take() {
            match c {
                '\\' => {
                    self.take();
                }
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(self.template[start..self.i - 1].to_owned());
                    }
                }
                _ => {}
            }
        }
        Err(Refused)
    }

    fn column(&mut self, c: char, array: &mut ArrayItem) -> Res {
        let j = self.j;
        match c {
            'l' => self.plain("left"),
            'c' => self.plain("center"),
            'r' => self.plain("right"),
            'p' => self.paragraph("top", false, array)?,
            'm' => self.paragraph("middle", false, array)?,
            'b' => self.paragraph("bottom", false, array)?,
            'w' | 'W' => self.paragraph("top", true, array)?,
            '|' => self.rule("solid", array),
            ':' => self.rule("dashed", array),
            '>' => {
                let start = self.braces()? + &got(&array.starts, j).unwrap_or_default();
                put(&mut array.starts, j, Some(start));
            }
            '<' => {
                let end = self.braces()?;
                if let Some(j) = j.checked_sub(1) {
                    let end = end + &got(&array.ends, j).unwrap_or_default();
                    put(&mut array.ends, j, Some(end));
                }
            }
            '@' => {
                let between = self.braces()?;
                self.at(between, array);
            }
            '!' => {
                let between = self.braces()?;
                put(&mut array.extra, j, true);
                put(&mut self.align, j, Some("center"));
                let space = got(&self.space, j);
                let joined = space == Some("0") && got(&self.lines, j).is_some();
                let head = if joined { "\\hspace{.25em}" } else { "" };
                put(&mut array.starts, j, Some(format!("{head}{between}")));
                if space.is_none() {
                    put(&mut self.space, j, Some(".5em"));
                }
                self.j += 1;
                put(&mut self.space, j + 1, Some(".5em"));
            }
            '*' => {
                let count = self.braces()?;
                let columns = self.braces()?;
                let n: usize = count.parse().map_err(|_| Refused)?;
                if n.to_string() != count || n.saturating_mul(columns.len()) > MAX_TEMPLATE {
                    return Err(Refused);
                }
                self.template = columns.repeat(n) + &self.template[self.i..];
                self.i = 0;
            }
            '{' => {
                self.i -= 1;
                let inner = self.braces()?;
                let mut chars = inner.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if c != '{' => self.column(c, array)?,
                    _ => return Err(Refused),
                }
            }
            'P' | 'M' | 'B' => {
                let width = self.braces()?;
                let macro_text = format!(">{{$}}{}{{#1}}<{{$}}", c.to_ascii_lowercase());
                self.template = text::substitute(&[width], &macro_text)? + &self.template[self.i..];
                self.i = 0;
            }
            ' ' | '\n' => {}
            _ => return Err(Refused),
        }
        Ok(())
    }

    fn plain(&mut self, align: &'static str) {
        put(&mut self.align, self.j, Some(align));
        self.j += 1;
    }

    /// `getColumn`: a column of paragraphs.
    fn paragraph(&mut self, valign: &'static str, aligned: bool, array: &mut ArrayItem) -> Res {
        let align = if aligned {
            match self.braces()?.as_str() {
                "l" | "L" => "left",
                "c" | "C" => "center",
                "r" | "R" => "right",
                _ => "",
            }
        } else {
            "left"
        };
        let width = self.braces()?;
        text::match_dimen(&width, false).ok_or(Refused)?;
        put(&mut self.align, self.j, Some(align));
        put(&mut self.width, self.j, Some(width.clone()));
        put(&mut array.boxes, self.j, Some((valign, width, align)));
        self.j += 1;
        Ok(())
    }

    /// `addRule`.
    fn rule(&mut self, style: &'static str, array: &mut ArrayItem) {
        if got(&self.lines, self.j).is_some() {
            self.at("\\,".to_owned(), array);
        }
        put(&mut self.lines, self.j, Some(style));
        if got(&self.space, self.j) == Some("0") {
            put(&mut array.starts, self.j, Some("\\hspace{.5em}".to_owned()));
        }
    }

    /// `addAt`: `text` in place of the space between columns.
    fn at(&mut self, text: String, array: &mut ArrayItem) {
        let j = self.j;
        put(&mut array.extra, j, true);
        put(&mut self.align, j, Some("center"));
        if let (Some(_), Some(before)) = (got(&self.lines, j), j.checked_sub(1)) {
            let (list, space) = match got(&self.space, j) {
                Some(".5em") => (&mut array.starts, "\\hspace{.25em}"),
                None => (&mut array.ends, "\\hspace{.5em}"),
                _ => (&mut array.ends, ""),
            };
            let joined = got(list, before).unwrap_or_default() + space;
            put(list, before, Some(joined));
        }
        put(&mut array.starts, j, Some(text));
        put(&mut self.space, j, Some("0"));
        self.j += 1;
        put(&mut self.space, j + 1, Some("0"));
    }

    fn finish(mut self, array: &mut ArrayItem) {
        let columns = self.align.len();
        let align: Vec<&str> = self.align.iter().map(|a| a.unwrap_or("")).collect();
        array.set("columnalign", align.join(" "));
        if !self.width.is_empty() {
            if self.width.len() < columns {
                self.width.push(None);
            }
            let widths: Vec<&str> = self
                .width
                .iter()
                .map(|w| w.as_deref().filter(|w| !w.is_empty()).unwrap_or("auto"))
                .collect();
            array.set("columnwidth", widths.join(" "));
        }
        if !self.space.is_empty() {
            let mut space = self.space.clone();
            if space.len() < columns {
                space.push(None);
            }
            let space: Vec<&str> = space.iter().skip(1).map(|s| s.unwrap_or("1em")).collect();
            array.set("columnspacing", space.join(" "));
        }
        if let Some(first) = self.lines.first().copied() {
            if let Some(style) = first {
                array.frame.push(("left", style.to_owned()));
            }
            if self.lines.len() > columns {
                let last = self.lines.pop().flatten().unwrap_or("");
                array.frame.push(("right", last.to_owned()));
            } else if self.lines.len() < columns {
                self.lines.push(None);
            }
            if self.lines.len() > 1 {
                let lines: Vec<&str> = self.lines[1..]
                    .iter()
                    .map(|l| l.unwrap_or("none"))
                    .collect();
                array.set("columnlines", lines.join(" "));
            }
        }
        let last = columns.wrapping_sub(1);
        if got(&array.extra, 0) || got(&array.extra, last) {
            let first = got(&self.space, 0).unwrap_or(".5em");
            let last = got(&self.space, last)
                .filter(|_| got(&array.extra, last))
                .unwrap_or(".5em");
            array.set("data-array-padding", format!("{first} {last}"));
        }
    }
}
