//! A render's inline label settings: `InlineSpans` of `packages/core/src/text/inline.ts`
//! (D177), as far as they reach without extensions. Labels read inline links (`<a>`, and
//! Markdown links in Markdown labels) through `link`, and with `imageLabels: true` inline
//! images through `image`.
//!
//! `extract` knows one provider, the math extension (`packages/plugin-math/src/index.ts`),
//! which claims `$$…$$`. The icons extension draws no box without an icon pack (the oracle
//! registers none), so `fa:fa-…` stays text as it does there (`ICON_NOT_RENDERED`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::measurer::{style, FontKey, Measurer};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::fragment::{Fragment, InlineBox};
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::svg::url::SecurityLevel;
use crate::v13::core::svg::Attr;
use crate::v13::plugins::math;

/// `MAX_BOXES`: inline boxes per label.
pub(crate) const MAX_BOXES: usize = 32;

/// `PLACEHOLDER`: the first of the characters that stand for a label's boxes.
const PLACEHOLDER: char = '\u{fdd0}';

/// The index of the box that `c` stands for.
pub(crate) fn placeholder_index(c: char) -> Option<usize> {
    let i = (c as usize).checked_sub(PLACEHOLDER as usize)?;
    (i < MAX_BOXES).then_some(i)
}

/// `LabelBoxes`: a label with a placeholder for each formula.
#[derive(Debug)]
pub(crate) struct LabelBoxes {
    pub source: String,
    pub boxes: Vec<Rc<InlineBox>>,
}

/// The font's size and weight as bits, then its family and the TeX.
type FormulaKey = (u64, u64, String, String);

/// The math extension's provider.
#[derive(Debug, Clone, Default)]
pub(crate) struct MathSpans {
    /// The formulas set so far: a label is often laid out more than once.
    set: Rc<RefCell<HashMap<FormulaKey, Option<Rc<InlineBox>>>>>,
    cost: Rc<math::Cost>,
}

impl PartialEq for MathSpans {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl MathSpans {
    /// `box`: a formula, or `None` for TeX that MathJax refuses.
    fn formula(&self, tex: &str, font: &FontKey, m: &Measurer) -> Option<Rc<InlineBox>> {
        let key = (
            font.size.to_bits(),
            font.weight.to_bits(),
            font.family.clone(),
            tex.to_owned(),
        );
        let mut set = self.set.borrow_mut();
        let formula = set
            .entry(key)
            .or_insert_with(|| typeset(tex, font, m, &self.cost).map(Rc::new));
        let formula = formula.clone()?;
        // Each use draws the paths once more.
        self.cost
            .add(formula.node.children.len())
            .then_some(formula)
    }
}

fn typeset(tex: &str, font: &FontKey, m: &Measurer, cost: &math::Cost) -> Option<InlineBox> {
    let measure = |text: &str, italic: bool, bold: bool| {
        let mut bits = 0;
        if italic {
            bits |= style::ITALIC;
        }
        if !bold {
            return m.width(text, font, bits);
        }
        let mut font = font.clone();
        font.weight = font.weight.max(700.0);
        m.width(text, &font, bits | style::BOLD)
    };
    let font = math::Font {
        ex: font.size / 2.0,
        em: font.size,
        measure: &measure,
    };
    let formula = math::typeset(tex, &font, cost).ok()?;
    let words: Vec<&str> = tex.split(is_js_space).filter(|w| !w.is_empty()).collect();
    let label = words.join(" ");
    let attrs = if label.is_empty() {
        Vec::new()
    } else {
        vec![
            ("role", Attr::Str("math")),
            ("aria-label", Attr::Owned(label)),
        ]
    };
    Some(InlineBox {
        text: format!("$${tex}$$"),
        width: formula.width,
        height: formula.height,
        baseline: formula.baseline,
        node: Fragment {
            tag: "g",
            attrs,
            children: formula.children,
        },
    })
}

/// `LinkLabelConfig`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LinkConfig {
    pub security: SecurityLevel,
    /// The integrator's `linkSchemes` (lowercase, without `:`), replacing http, https and
    /// mailto.
    pub schemes: Option<Vec<String>>,
    /// Text output (no links).
    pub ascii: bool,
}

/// `ImageLabelConfig`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ImageConfig {
    pub security: SecurityLevel,
    pub ascii: bool,
}

/// `InlineSpans`: what `LabelOptions.inline` gives label layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct InlineSpans {
    /// Set when `imageLabels: true`.
    pub image: Option<ImageConfig>,
    /// Inline links; `tagsOnly` clears it.
    pub link: Option<LinkConfig>,
    /// Formulas between `$$`; none in text output.
    pub math: Option<MathSpans>,
}

impl InlineSpans {
    /// `inlineSpans(providers, warn, 'svg', packs, standIns, { image, securityLevel,
    /// linkSchemes })`, as the draw context makes it.
    pub(crate) fn new(
        security: SecurityLevel,
        image_labels: bool,
        schemes: Option<Vec<String>>,
    ) -> Self {
        InlineSpans {
            image: image_labels.then_some(ImageConfig {
                security,
                ascii: false,
            }),
            link: Some(LinkConfig {
                security,
                schemes,
                ascii: false,
            }),
            math: Some(MathSpans::default()),
        }
    }

    /// `extract`: the label with a placeholder character for each formula, or `None` when it
    /// has none. Past [`MAX_BOXES`], in a label that holds a placeholder character and for
    /// TeX that does not parse, a formula stays as it is written.
    pub(crate) fn extract(&self, raw: &str, font: &FontKey, m: &Measurer) -> Option<LabelBoxes> {
        let math = self.math.as_ref()?;
        let mut open = raw.find("$$")?;
        if raw.chars().any(|c| placeholder_index(c).is_some()) {
            return None;
        }
        let mut boxes = Vec::new();
        let mut source = String::new();
        let mut at = 0;
        while let Some(len) = raw[open + 2..].find("$$") {
            let tex = &raw[open + 2..open + 2 + len];
            let next = open + len + 4;
            if boxes.len() == MAX_BOXES {
                break;
            }
            if let Some(formula) = math.formula(tex, font, m) {
                source.push_str(&raw[at..open]);
                source.extend(char::from_u32(PLACEHOLDER as u32 + boxes.len() as u32));
                boxes.push(formula);
                at = next;
            }
            match raw[next..].find("$$") {
                Some(more) => open = next + more,
                None => break,
            }
        }
        source.push_str(&raw[at..]);
        (!boxes.is_empty()).then_some(LabelBoxes { source, boxes })
    }

    /// The render's spans from its config: `securityLevel`, `imageLabels` (truthy) and
    /// `linkSchemes`.
    pub(crate) fn from_config(config: &Map) -> Self {
        let security = SecurityLevel::resolve(config.get("securityLevel").and_then(Value::as_str));
        let images = config.get("imageLabels").is_some_and(Value::truthy);
        let schemes = match config.get("linkSchemes") {
            Some(Value::Arr(list)) => Some(
                list.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
            ),
            _ => None,
        };
        InlineSpans::new(security, images, schemes)
    }

    /// The spans of text output: links drawn as their text, images as their `alt`, formulas
    /// as they are written.
    pub(crate) fn for_text(mut self) -> Self {
        self.math = None;
        if let Some(image) = &mut self.image {
            image.ascii = true;
        }
        if let Some(link) = &mut self.link {
            link.ascii = true;
        }
        self
    }

    /// `tagsOnly`: for a label that draws no inline boxes, images or links, such as a title.
    pub(crate) fn tags_only(&self) -> InlineSpans {
        InlineSpans {
            image: None,
            link: None,
            math: None,
        }
    }
}
