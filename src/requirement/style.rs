use crate::config::{DiagramConfig, Value};
use crate::svg::safe_css_value;

const DEFAULT_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const REDUX_FONT: &str = "\"Recursive Variable\", arial, sans-serif";
const BORDER: &[&str] = &[
    "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171", "#FACC15",
    "#818CF8", "#A3E635", "#38BDF8", "#FB7185",
];
const FILL: &[&str] = &[
    "#FDF4FF", "#F0FDFA", "#FFF7ED", "#ECFEFF", "#F0FDF4", "#F5F3FF", "#FEF2F2", "#FEFCE8",
    "#EEF2FF", "#F7FEE7", "#F0F9FF", "#FFF1F2",
];

pub(super) struct Theme<'a> {
    pub look: &'static str,
    pub redux: bool,
    pub dark: bool,
    pub font: &'a str,
    pub size: f64,
    pub fill: &'a str,
    pub border: &'a str,
    pub text: &'a str,
    pub relation: &'a str,
    pub edge_background: &'a str,
    pub line_width: f64,
    pub gradient: Option<[&'a str; 2]>,
    palette_border: Vec<&'a str>,
    palette_fill: Vec<&'a str>,
}

impl<'a> Theme<'a> {
    pub fn new(config: &'a DiagramConfig) -> Self {
        let name = config.theme.as_deref().unwrap_or("redux-color");
        let redux = matches!(
            name,
            "redux" | "redux-color" | "redux-dark" | "redux-dark-color"
        );
        let dark = matches!(
            name,
            "dark" | "neo-dark" | "redux-dark" | "redux-dark-color"
        );
        let look = match config.look.as_deref() {
            Some("classic") => "classic",
            Some("handDrawn") => "handDrawn",
            _ => "neo",
        };
        let get = |key| config.raw.as_ref()?.get("themeVariables")?.get(key);
        let color = |key, default: &'a str| {
            get(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(default)
        };
        let colors = |key, default: &[&'a str]| match get(key) {
            Some(Value::List(list)) => list
                .iter()
                .filter_map(Value::as_str)
                .filter_map(safe_css_value)
                .collect(),
            _ => default.to_vec(),
        };
        let (fill, border, text, relation, label) = match name {
            "base" => (
                "#fff4dd",
                "hsl(40.5882,60%,83.3333%)",
                "#333",
                "#0b0b0b",
                "hsl(-79.4118,100%,93.3333%)",
            ),
            "dark" => ("#1f2020", "#ccc", "#ccc", "lightgrey", "hsl(0,0%,34.4118%)"),
            "forest" => ("#cde498", "#13540c", "#000", "#000", "#e8e8e8"),
            "neutral" => ("#eee", "#999", "#000", "#666", "white"),
            "neo" => ("#fff", "#000", "#333", "#000", "#ccc"),
            "neo-dark" => (
                "#2a2020",
                "#ccc",
                "#e0dfdf",
                "#ccc",
                "hsl(180,1.5873%,28.3529%)",
            ),
            "redux" | "redux-color" => ("#fff", "#28253D", "#28253D", "#000", "#fff"),
            "redux-dark" | "redux-dark-color" => ("#111113", "#fff", "#e0dfdf", "#ccc", "#16141F"),
            _ => (
                "#ECECFF",
                "#9370DB",
                "#333",
                "#333333",
                "rgba(232,232,232,0.8)",
            ),
        };
        let (default_font, default_size, default_stroke) = match name {
            _ if redux => (REDUX_FONT, 14.0, 2.0),
            "neo" => ("arial, sans-serif", 14.0, 2.0),
            "neo-dark" => ("arial, sans-serif", 14.0, 1.0),
            _ => (DEFAULT_FONT, 16.0, 1.0),
        };
        let palette_border = if matches!(name, "redux-color" | "redux-dark-color") {
            colors("borderColorArray", BORDER)
        } else {
            Vec::new()
        };
        let palette_fill = colors(
            "bkgColorArray",
            if name == "redux-color" { FILL } else { &[] },
        );
        let has_gradient = look == "neo"
            && get("useGradient")
                .and_then(Value::as_bool)
                .unwrap_or(matches!(name, "neo" | "neo-dark"));
        Self {
            look,
            redux,
            dark,
            font: get("fontFamily")
                .or_else(|| config.lookup("requirement", "fontFamily"))
                .and_then(Value::as_str)
                .unwrap_or(default_font),
            size: number(get("fontSize"), default_size, 1.0),
            fill: color("mainBkg", fill),
            border: color("nodeBorder", border),
            text: color("nodeTextColor", color("textColor", text)),
            relation: color("relationColor", relation),
            edge_background: color(
                "requirementEdgeLabelBackground",
                color("edgeLabelBackground", label),
            ),
            line_width: number(get("strokeWidth"), default_stroke, 0.0),
            gradient: has_gradient.then(|| {
                [
                    color("gradientStart", "#0042eb"),
                    color("gradientStop", "#eb0042"),
                ]
            }),
            palette_border,
            palette_fill,
        }
    }

    pub fn colors(&self, i: usize) -> (&str, &str, Option<usize>) {
        if self.palette_border.is_empty() {
            return (self.fill, self.border, None);
        }
        let slot = i % self.palette_border.len();
        if self.look == "handDrawn" {
            return (self.fill, self.border, Some(slot));
        }
        let fill = if self.palette_fill.is_empty() {
            self.fill
        } else {
            self.palette_fill[slot % self.palette_fill.len()]
        };
        (fill, self.palette_border[slot], Some(slot))
    }
}

pub(super) fn number(value: Option<&Value>, default: f64, min: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| *n >= min && *n <= 1_000.0)
        .unwrap_or(default)
}
