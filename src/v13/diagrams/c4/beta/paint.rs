//! The colours a c4-beta diagram is drawn with (`beta/paint.ts`, `beta/style-keys.ts`,
//! `beta/colour.ts`): the theme's, then the styles for an item's kind, then those for its tags.

use std::collections::HashMap;

use super::super::render::{
    BoundaryPaint, Colours, ElementPaint, LegendPaint, Paints, RelationPaint,
};
use super::scene::{Entry, Scene};
use super::{Element, Kind, Model};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::check_color;
use crate::v13::core::theme::color::parse_color;

/// What the `style` statements for one target say, the last of a key winning. A colour the
/// check refuses is `Some(None)`: it still replaces an earlier one, and the theme's is drawn.
#[derive(Debug, Clone, Default)]
pub(super) struct Keys {
    pub fill: Option<Option<String>>,
    pub stroke: Option<Option<String>>,
    pub color: Option<Option<String>>,
    /// The line's dash; `Some(None)` for a solid one.
    pub line: Option<Option<&'static str>>,
}

impl Keys {
    fn and(&mut self, later: &Keys) {
        if later.fill.is_some() {
            self.fill.clone_from(&later.fill);
        }
        if later.stroke.is_some() {
            self.stroke.clone_from(&later.stroke);
        }
        if later.color.is_some() {
            self.color.clone_from(&later.color);
        }
        if later.line.is_some() {
            self.line = later.line;
        }
    }

    /// `coloursOf`: `stroke` is `fill` when only a `fill` is given.
    fn colours(self) -> Colouring {
        let fill = self.fill.flatten();
        Colouring {
            stroke: self.stroke.flatten().or_else(|| fill.clone()),
            fill,
            color: self.color.flatten(),
        }
    }
}

struct Colouring {
    fill: Option<String>,
    stroke: Option<String>,
    color: Option<String>,
}

/// `styleColour`: a word must be a colour name or `currentColor`.
fn style_colour(v: &str) -> Option<String> {
    let word = v
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if word && !v.eq_ignore_ascii_case("currentColor") && parse_color(v).is_none() {
        return None;
    }
    check_color(v).map(str::to_string)
}

/// `stylesByTarget` and `keysOf` for each target.
pub(super) fn keys_by_target(model: &Model) -> HashMap<&str, Keys> {
    let mut out: HashMap<&str, Keys> = HashMap::new();
    for s in &model.styles {
        let keys = out.entry(&s.target).or_default();
        for (key, value) in &s.entries {
            match key.as_str() {
                "fill" => keys.fill = Some(style_colour(value)),
                "stroke" => keys.stroke = Some(style_colour(value)),
                "color" => keys.color = Some(style_colour(value)),
                "line" => {
                    keys.line = Some(match value.as_str() {
                        "dashed" => Some("3"),
                        "dotted" => Some("2"),
                        _ => None,
                    });
                }
                _ => {}
            }
        }
    }
    out
}

fn keys_of<'a>(styles: &HashMap<&str, Keys>, targets: impl Iterator<Item = &'a str>) -> Keys {
    let mut out = Keys::default();
    for k in targets.filter_map(|t| styles.get(t)) {
        out.and(k);
    }
    out
}

/// The theme rows of an element's text and outline; an external element's win over its kind's.
fn rows(kind: Kind, external: bool) -> (&'static str, &'static str) {
    if external {
        return ("c4ExternalColor", "c4ExternalBorder");
    }
    match kind {
        Kind::Person => ("c4PersonColor", "c4PersonBorder"),
        Kind::SoftwareSystem => ("c4SoftwareSystemColor", "c4SoftwareSystemBorder"),
        Kind::Container | Kind::Group | Kind::DeploymentNode => {
            ("c4ContainerColor", "c4ContainerBorder")
        }
        Kind::Component => ("c4ComponentColor", "c4ComponentBorder"),
        Kind::InfrastructureNode => ("c4InfrastructureNodeColor", "c4InfrastructureNodeBorder"),
    }
}

/// `betaPaints`: every theme colour is read here, in drawing order, before the root is written.
pub(super) fn paints(model: &Model, scene: &Scene, ctx: &RenderContext<'_>) -> Paints {
    let colours = Colours { ctx };
    let styles = keys_by_target(model);
    let style_of = |e: &Element| {
        let tags = e.tags.iter().map(String::as_str);
        keys_of(&styles, std::iter::once(e.kind.word()).chain(tags)).colours()
    };
    let boundaries = scene
        .layout
        .boundaries
        .iter()
        .map(|b| {
            let s = style_of(&model.elements[scene.boundaries[b.index]]);
            let frame = colours.theme("c4BoundaryColor");
            let header = b.label.is_some() || b.ty.is_some() || b.descr.is_some();
            BoundaryPaint {
                text: header.then(|| {
                    s.color
                        .unwrap_or_else(|| colours.text_on(s.fill.as_deref(), "c4BoundaryColor"))
                }),
                fill: s.fill.unwrap_or_else(|| "none".to_string()),
                stroke: s.stroke.unwrap_or(frame),
            }
        })
        .collect();
    let elements = scene
        .layout
        .elements
        .iter()
        .map(|l| {
            let e = &model.elements[scene.leaves[l.index]];
            let (color, border) = rows(e.kind, e.external());
            // Both are read, so both are declared, whatever a style says.
            colours.theme(color);
            let border = colours.theme(border);
            let s = style_of(e);
            let fill = s
                .fill
                .clone()
                .unwrap_or_else(|| colours.theme("background"));
            ElementPaint {
                fill,
                stroke: s.stroke.unwrap_or(border),
                text: s
                    .color
                    .unwrap_or_else(|| colours.text_on(s.fill.as_deref(), color)),
            }
        })
        .collect();
    let relations = scene
        .layout
        .relations
        .iter()
        .map(|r| {
            let line = colours.theme("c4RelationColor");
            let tags = model.relations[r.index].tags.iter().map(String::as_str);
            let keys = keys_of(&styles, tags);
            let dash = keys.line.flatten();
            let s = keys.colours();
            let head = s
                .stroke
                .clone()
                .unwrap_or_else(|| colours.theme("textColor"));
            let labelled = r.label.is_some() || r.techn.is_some();
            RelationPaint {
                stroke: s.stroke.unwrap_or(line),
                head,
                text: labelled
                    .then(|| s.color.unwrap_or_else(|| colours.theme("c4EdgeLabelColor"))),
                label_bkg: labelled.then(|| colours.theme("c4EdgeLabelBackground")),
                dash,
            }
        })
        .collect();
    let title = scene
        .layout
        .title
        .as_ref()
        .map(|_| colours.theme("c4TitleColor"));
    let legend = scene.layout.legend.as_ref().map(|_| {
        let text = colours.theme("textColor");
        let rows = scene
            .legend
            .iter()
            .map(|entry| match entry {
                Entry::Kind(kind, external) => {
                    let (color, border) = rows(*kind, *external);
                    colours.theme(color);
                    let border = colours.theme(border);
                    let s = keys_of(&styles, std::iter::once(kind.word())).colours();
                    let fill = s.fill.unwrap_or_else(|| colours.theme("background"));
                    (fill, s.stroke.unwrap_or(border))
                }
                Entry::Tag(tag) => {
                    let s = keys_of(&styles, std::iter::once(tag.as_str())).colours();
                    (
                        s.fill.unwrap_or_else(|| "none".to_string()),
                        s.stroke.unwrap_or_else(|| text.clone()),
                    )
                }
            })
            .collect();
        LegendPaint { text, rows }
    });
    Paints {
        boundaries,
        elements,
        relations,
        title,
        legend,
    }
}
