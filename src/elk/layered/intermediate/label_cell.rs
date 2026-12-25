//! `org.eclipse.elk.alg.common.nodespacing.cellsystem.LabelCell` (with its
//! `Cell` base and `ElkRectangle`), for the LGraph labels the end label
//! processors place: a cell holding labels stacked with a gap.

use crate::elk::layered::graph::{Arena, LabelId};
use crate::elk::math::{KVector, Spacing};

/// `ElkRectangle`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ElkRectangle {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ElkRectangle {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        ElkRectangle {
            x,
            y,
            width,
            height,
        }
    }

    /// `union(other)`.
    pub fn union(&mut self, o: &ElkRectangle) {
        let mut x1 = self.x.min(o.x);
        let mut y1 = self.y.min(o.y);
        let mut x2 = (self.x + self.width).max(o.x + o.width);
        let mut y2 = (self.y + self.height).max(o.y + o.height);
        if x2 < x1 {
            std::mem::swap(&mut x1, &mut x2);
        }
        if y2 < y1 {
            std::mem::swap(&mut y1, &mut y2);
        }
        *self = ElkRectangle::new(x1, y1, x2 - x1, y2 - y1);
    }

    /// `move(offset)`.
    pub fn move_by(&mut self, offset: KVector) {
        self.x += offset.x;
        self.y += offset.y;
    }
}

/// `HorizontalLabelAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HorizontalLabelAlignment {
    Left,
    Center,
    Right,
}

/// `VerticalLabelAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerticalLabelAlignment {
    Top,
    Center,
    Bottom,
}

/// `LabelCell`.
#[derive(Clone, Debug)]
pub(crate) struct LabelCell {
    pub horizontal_layout_mode: bool,
    pub horizontal_alignment: HorizontalLabelAlignment,
    pub vertical_alignment: VerticalLabelAlignment,
    pub gap: f64,
    /// The labels (`LGraphAdapters.LLabelAdapter`s in Java).
    pub labels: Vec<LabelId>,
    pub minimum_content_area_size: KVector,
    // `Cell`.
    pub padding: Spacing,
    pub cell_rectangle: ElkRectangle,
    // Only the step oracle reads it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub contributes_to_minimum_width: bool,
    // Only the step oracle reads it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub contributes_to_minimum_height: bool,
}

impl LabelCell {
    /// `new LabelCell(gap, horizontalLayoutMode)`.
    pub fn new(gap: f64, horizontal_layout_mode: bool) -> Self {
        LabelCell {
            horizontal_layout_mode,
            horizontal_alignment: HorizontalLabelAlignment::Center,
            vertical_alignment: VerticalLabelAlignment::Center,
            gap,
            labels: Vec::new(),
            minimum_content_area_size: KVector::default(),
            padding: Spacing::default(),
            cell_rectangle: ElkRectangle::default(),
            contributes_to_minimum_width: false,
            contributes_to_minimum_height: false,
        }
    }

    /// `getMinimumWidth()`.
    pub fn minimum_width(&self) -> f64 {
        self.minimum_content_area_size.x + self.padding.left + self.padding.right
    }

    /// `getMinimumHeight()`.
    pub fn minimum_height(&self) -> f64 {
        self.minimum_content_area_size.y + self.padding.top + self.padding.bottom
    }

    /// `addLabel(label)`.
    pub fn add_label(&mut self, a: &Arena, label: LabelId) {
        self.labels.push(label);
        let size = a[label].size;
        let m = &mut self.minimum_content_area_size;
        if self.horizontal_layout_mode {
            m.x = m.x.max(size.x);
            m.y += size.y;
            if self.labels.len() > 1 {
                m.y += self.gap;
            }
        } else {
            m.x += size.x;
            m.y = m.y.max(size.y);
            if self.labels.len() > 1 {
                m.x += self.gap;
            }
        }
    }

    /// `applyLabelLayout()`.
    pub fn apply_label_layout(&self, a: &mut Arena) {
        let rect = self.cell_rectangle;
        let pad = self.padding;
        if self.horizontal_layout_mode {
            let mut y = rect.y;
            if self.vertical_alignment == VerticalLabelAlignment::Center {
                y += (rect.height - self.minimum_content_area_size.y) / 2.0;
            } else if self.vertical_alignment == VerticalLabelAlignment::Bottom {
                y += rect.height - self.minimum_content_area_size.y;
            }
            for &l in &self.labels {
                let size = a[l].size;
                let mut pos = KVector::new(0.0, y);
                y += size.y + self.gap;
                pos.x = match self.horizontal_alignment {
                    HorizontalLabelAlignment::Left => rect.x + pad.left,
                    HorizontalLabelAlignment::Center => {
                        rect.x + pad.left + (rect.width - size.x) / 2.0
                    }
                    HorizontalLabelAlignment::Right => rect.x + rect.width - pad.right - size.x,
                };
                a[l].pos = pos;
            }
        } else {
            let mut x = rect.x;
            if self.horizontal_alignment == HorizontalLabelAlignment::Center {
                x += (rect.width - self.minimum_content_area_size.x) / 2.0;
            } else if self.horizontal_alignment == HorizontalLabelAlignment::Right {
                x += rect.width - self.minimum_content_area_size.x;
            }
            for &l in &self.labels {
                let size = a[l].size;
                let mut pos = KVector::new(x, 0.0);
                x += size.x + self.gap;
                pos.y = match self.vertical_alignment {
                    VerticalLabelAlignment::Top => rect.y + pad.top,
                    VerticalLabelAlignment::Center => {
                        rect.y + pad.top + (rect.height - size.y) / 2.0
                    }
                    VerticalLabelAlignment::Bottom => rect.y + rect.height - pad.bottom - size.y,
                };
                a[l].pos = pos;
            }
        }
    }
}

#[cfg(test)]
mod json {
    use super::*;
    use crate::elk::json::Json;
    use crate::elk::layered::graph::PortId;
    use crate::elk::layered::state::{DumpCx, JsonValue, LoadCx};

    fn field<'a>(j: &'a Json, k: &str) -> Result<&'a Json, String> {
        j.get("fields")
            .and_then(|f| f.get(k))
            .ok_or_else(|| format!("LabelCell: missing field {k}"))
    }

    fn obj(class: &str, id: u32, fields: Vec<(&str, Json)>) -> Json {
        Json::Obj(vec![
            ("obj".into(), Json::Str(class.into())),
            ("objid".into(), Json::Num(id as f64)),
            (
                "fields".into(),
                Json::Obj(fields.into_iter().map(|(k, v)| (k.into(), v)).collect()),
            ),
        ])
    }

    /// Whether `ElkRectangle`s are written with their fields (an extended
    /// oracle dump); the standard oracle writes only the class name.
    fn rect_fields() -> bool {
        std::env::var_os("ELK_RECT_FIELDS").is_some()
    }

    impl JsonValue for LabelCell {
        fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
            let b = |k: &str| -> Result<bool, String> {
                field(j, k)?.as_bool().ok_or_else(|| format!("bad {k}"))
            };
            let mut c = LabelCell::new(
                field(j, "gap")?.as_f64().ok_or("bad gap")?,
                b("horizontalLayoutMode")?,
            );
            c.horizontal_alignment = match field(j, "horizontalAlignment")?.as_str() {
                Some("LEFT") => HorizontalLabelAlignment::Left,
                Some("RIGHT") => HorizontalLabelAlignment::Right,
                _ => HorizontalLabelAlignment::Center,
            };
            c.vertical_alignment = match field(j, "verticalAlignment")?.as_str() {
                Some("TOP") => VerticalLabelAlignment::Top,
                Some("BOTTOM") => VerticalLabelAlignment::Bottom,
                _ => VerticalLabelAlignment::Center,
            };
            let labels = field(j, "labels")?.get("list").ok_or("bad labels")?;
            for l in labels.as_arr() {
                let e = l
                    .get("fields")
                    .and_then(|f| f.get("element"))
                    .ok_or("bad label adapter")?;
                c.labels.push(LabelId::from_json(e, cx)?);
            }
            c.minimum_content_area_size =
                KVector::from_json(field(j, "minimumContentAreaSize")?, cx)?;
            c.padding = Spacing::from_json(field(j, "padding")?, cx)?;
            if let Some(f) = field(j, "cellRectangle")?.get("fields") {
                let n = |k: &str| f.get(k).and_then(Json::as_f64).unwrap_or(0.0);
                c.cell_rectangle = ElkRectangle::new(n("x"), n("y"), n("width"), n("height"));
            }
            c.contributes_to_minimum_width = b("contributesToMinimumWidth")?;
            c.contributes_to_minimum_height = b("contributesToMinimumHeight")?;
            Ok(c)
        }

        fn to_json(&self, cx: &DumpCx) -> Json {
            let id = cx.next_objid();
            let labels: Vec<Json> = self
                .labels
                .iter()
                .map(|l| {
                    obj(
                        "org.eclipse.elk.alg.layered.graph.LGraphAdapters$LLabelAdapter",
                        cx.next_objid(),
                        vec![("element", l.to_json(cx))],
                    )
                })
                .collect();
            let r = self.cell_rectangle;
            let mut rect = vec![(
                "obj".to_string(),
                Json::Str("org.eclipse.elk.core.math.ElkRectangle".into()),
            )];
            if rect_fields() {
                rect.push((
                    "fields".into(),
                    Json::Obj(vec![
                        ("x".into(), Json::Num(r.x)),
                        ("y".into(), Json::Num(r.y)),
                        ("width".into(), Json::Num(r.width)),
                        ("height".into(), Json::Num(r.height)),
                    ]),
                ));
            }
            let h = match self.horizontal_alignment {
                HorizontalLabelAlignment::Left => "LEFT",
                HorizontalLabelAlignment::Center => "CENTER",
                HorizontalLabelAlignment::Right => "RIGHT",
            };
            let v = match self.vertical_alignment {
                VerticalLabelAlignment::Top => "TOP",
                VerticalLabelAlignment::Center => "CENTER",
                VerticalLabelAlignment::Bottom => "BOTTOM",
            };
            obj(
                "org.eclipse.elk.alg.common.nodespacing.cellsystem.LabelCell",
                id,
                vec![
                    (
                        "horizontalLayoutMode",
                        Json::Bool(self.horizontal_layout_mode),
                    ),
                    ("horizontalAlignment", Json::Str(h.into())),
                    ("verticalAlignment", Json::Str(v.into())),
                    ("gap", Json::Num(self.gap)),
                    (
                        "labels",
                        Json::Obj(vec![("list".into(), Json::Arr(labels))]),
                    ),
                    (
                        "minimumContentAreaSize",
                        self.minimum_content_area_size.to_json(cx),
                    ),
                    ("padding", self.padding.to_json(cx)),
                    ("cellRectangle", Json::Obj(rect)),
                    (
                        "contributesToMinimumWidth",
                        Json::Bool(self.contributes_to_minimum_width),
                    ),
                    (
                        "contributesToMinimumHeight",
                        Json::Bool(self.contributes_to_minimum_height),
                    ),
                ],
            )
        }
    }

    /// `Map<LPort, LabelCell>` (insertion ordered, as GWT iterates it).
    impl JsonValue for Vec<(PortId, LabelCell)> {
        fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
            j.get("map")
                .ok_or("expected a map")?
                .as_arr()
                .iter()
                .map(|kv| {
                    let a = kv.as_arr();
                    Ok((
                        PortId::from_json(&a[0], cx)?,
                        LabelCell::from_json(&a[1], cx)?,
                    ))
                })
                .collect()
        }
        fn to_json(&self, cx: &DumpCx) -> Json {
            Json::Obj(vec![(
                "map".into(),
                Json::Arr(
                    self.iter()
                        .map(|(p, c)| Json::Arr(vec![p.to_json(cx), c.to_json(cx)]))
                        .collect(),
                ),
            )])
        }
    }
}
