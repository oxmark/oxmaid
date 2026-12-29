//! What stands for the formulas without the `math` Cargo feature: labels keep the TeX as it is
//! written, as for TeX that MathJax does not read.

use crate::v13::core::svg::fragment::FragChild;

pub(crate) struct Refused;

pub(crate) struct Font<'a> {
    pub(crate) ex: f64,
    pub(crate) em: f64,
    pub(crate) measure: &'a dyn Fn(&str, bool, bool) -> f64,
}

pub(crate) struct Formula {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) baseline: f64,
    pub(crate) children: Vec<FragChild>,
}

#[derive(Debug, Default)]
pub(crate) struct Cost;

impl Cost {
    pub(crate) fn add(&self, _: usize) -> bool {
        true
    }
}

pub(crate) fn typeset(_: &str, _: &Font, _: &Cost) -> Result<Formula, Refused> {
    Err(Refused)
}
