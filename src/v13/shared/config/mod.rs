//! `shared/src/config`: readers of config values whose type a diagram cannot trust
//! (`readers.ts`), the theme colours an author wrote (`authored.ts`) and where group titles
//! sit (`group-title-position.ts`). Warnings are not reported (`ctx.warn` is not ported).

pub(crate) mod readers;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::{LayoutGroup, Size, TitleLadder, TitlePosition};
use crate::v13::core::svg::style::check_css_color;

/// `authoredColours`: the names of `config.themeVariables` that hold a colour the theme
/// accepts.
pub(crate) fn authored_colours(config: &Map) -> Vec<String> {
    let Some(Value::Obj(vars)) = config.get("themeVariables") else {
        return Vec::new();
    };
    vars.iter()
        .filter(|(_, v)| matches!(v, Value::Str(s) if check_css_color(s).is_some()))
        .map(|(n, _)| n.to_string())
        .collect()
}

/// `GroupTitle`: a position, or for `auto` the end of the ladder core walks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GroupTitle {
    Position(TitlePosition),
    Ladder(TitleLadder),
}

/// `GroupTitleOptions` and the config's value: what `groupTitlePositions` returns, the reader
/// of each group's title.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GroupTitles {
    /// A title can sit at the bottom of its frame.
    bottom: bool,
    /// The type reads a group's own value.
    own: bool,
    fallback: Option<GroupTitle>,
}

impl GroupTitles {
    /// `groupTitlePositions(config, { type, bottom, own })`: `type` names the config section
    /// (`flowchart`, `class`, `er`, `state`, `agentflow`); `own` says whether a group may carry
    /// its own value.
    pub(crate) fn new(config: &Map, section: &str, bottom: bool, own: bool) -> Self {
        let mut g = GroupTitles {
            bottom,
            own,
            fallback: None,
        };
        let sect = match config.get(section) {
            Some(Value::Obj(m)) => m.get("groupTitlePosition"),
            _ => None,
        };
        g.fallback = [sect, config.get("groupTitlePosition")]
            .into_iter()
            .flatten()
            .find_map(|v| g.valid(v));
        g
    }

    /// A value the type takes: a position (a top one without `bottom`), or `auto`.
    fn valid(&self, value: &Value) -> Option<GroupTitle> {
        let Value::Str(s) = value else { return None };
        if s == "auto" {
            return Some(GroupTitle::Ladder(if self.bottom {
                TitleLadder::BottomCenter
            } else {
                TitleLadder::TopRight
            }));
        }
        TitlePosition::parse(s)
            .filter(|p| self.bottom || !p.low())
            .map(GroupTitle::Position)
    }

    /// The title of a group whose own value (as written) is `own`: it over the config's.
    pub(crate) fn read(&self, own: Option<&Value>) -> Option<GroupTitle> {
        match own {
            Some(v) if self.own => self.valid(v).or(self.fallback),
            _ => self.fallback,
        }
    }
}

/// `titleGroup`: `group` given its title (the label's size, and `title`'s position or ladder);
/// a label with no height is no title.
pub(crate) fn title_group(group: &mut LayoutGroup, label: Size, title: Option<GroupTitle>) {
    if label.height > 0.0 {
        group.title = Some(label);
        match title {
            Some(GroupTitle::Position(p)) => group.title_position = Some(p),
            Some(GroupTitle::Ladder(l)) => group.title_ladder = Some(l),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;
