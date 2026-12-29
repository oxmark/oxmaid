//! MathJax's SVG output (`output/svg.ts`), drawn as Mermaid draws it (`typeset` of `engine.ts`).

mod bbox;
mod draw;
mod enclose;
mod font;
mod font_tables;
mod layout;
mod path;
mod row;
mod shapes;
mod svg;
mod table;

use super::mml::{Id, Tree};
use super::{Cost, Refused};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::fragment::FragChild;
use font::params::X_HEIGHT;
use layout::{Layout, Metrics};
use path::{scale, Matrix};
use svg::{fixed, Shape};

/// The size of the label's characters, and the width of those the math font lacks.
pub(crate) struct Font<'a> {
    pub(crate) ex: f64,
    pub(crate) em: f64,
    pub(crate) measure: &'a dyn Fn(&str, bool, bool) -> f64,
}

/// A formula, in pixels from its top left corner.
#[derive(Debug)]
pub(crate) struct Formula {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) baseline: f64,
    pub(crate) children: Vec<FragChild>,
}

pub(super) fn typeset(
    mut tree: Tree,
    root: Id,
    font: &Font,
    cost: &Cost,
) -> Result<Formula, Refused> {
    tree.set_classes(root, None);
    let em = font.ex / X_HEIGHT;
    let metrics = Metrics {
        em,
        text_size: X_HEIGHT / font.ex * font.em * 1000.0,
        measure: font.measure,
    };
    let mut layout = Layout::new(tree, root, metrics);
    let formula = draw(&mut layout, root, font);
    cost.add(layout.cost());
    formula
}

fn draw(layout: &mut Layout, root: Id, font: &Font) -> Result<Formula, Refused> {
    let math = layout.wrap(root, None)?;
    let b = layout.outer_size(math);
    layout.check()?;
    if b.percent {
        // The width of the page, which a label does not have.
        return Err(Refused);
    }
    let least = font.em / 1000.0;
    let top = fixed(-b.h);
    let width = fixed(js_max(b.w, least));
    let height = fixed(js_max(b.h + b.d, least));
    if !(top.is_finite() && width.is_finite() && height.is_finite()) {
        return Err(Refused);
    }
    let group = layout.svg.add(Shape::Group);
    layout.svg[group].transform.push(scale(1.0, -1.0));
    layout.draw(math, &[group])?;
    layout.check()?;
    let k = font.ex / (X_HEIGHT * 1000.0);
    let place: Matrix = [k, 0.0, 0.0, k, 0.0, -top * k];
    Ok(Formula {
        width: width * k,
        height: height * k,
        baseline: -top * k,
        children: layout.svg.paths(group, place)?,
    })
}
