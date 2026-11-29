use std::collections::BTreeMap;

use crate::config::{DiagramConfig, Value};
use crate::svg::safe_css_value;

const DEFAULT_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const REDUX_FONT: &str = "\"Recursive Variable\", arial, sans-serif";
const PALETTE_BORDER: &[&str] = &[
    "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171", "#FACC15",
    "#818CF8", "#A3E635", "#38BDF8", "#FB7185",
];
const PALETTE_FILL: &[&str] = &[
    "#FDF4FF", "#F0FDFA", "#FFF7ED", "#ECFEFF", "#F0FDF4", "#F5F3FF", "#FEF2F2", "#FEFCE8",
    "#EEF2FF", "#F7FEE7", "#F0F9FF", "#FFF1F2",
];

pub(super) struct Theme<'a> {
    pub font: &'a str,
    pub size: f64,
    pub bg: &'a str,
    pub border: &'a str,
    pub text: &'a str,
    pub line: &'a str,
    pub label: &'a str,
    pub rows: [&'a str; 2],
    pub cluster: [&'a str; 2],
    pub line_width: f64,
    palette_border: Vec<&'a str>,
    palette_fill: Vec<&'a str>,
}

impl<'a> Theme<'a> {
    pub fn new(config: &'a DiagramConfig) -> Self {
        let name = config.theme.as_deref().unwrap_or("redux-color");
        let option = |key: &str| config.raw.as_ref()?.get("themeVariables")?.get(key);
        let color = |key: &str, fallback: &'a str| {
            option(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fallback)
        };
        let color_array = |key: &str, default: &[&'a str]| match option(key) {
            Some(Value::List(values)) => values
                .iter()
                .filter_map(Value::as_str)
                .filter_map(safe_css_value)
                .collect(),
            _ => default.to_vec(),
        };
        let mut style = Self {
            font: DEFAULT_FONT,
            size: 16.0,
            bg: "#ECECFF",
            border: "#9370DB",
            text: "#333",
            line: "#333333",
            label: "#e8e8e8",
            rows: ["#fff", "hsl(240,100%,97.2745%)"],
            cluster: ["#ffffde", "#aaaa33"],
            line_width: 1.0,
            palette_border: Vec::new(),
            palette_fill: Vec::new(),
        };
        match name {
            "base" => {
                style.bg = "#fff4dd";
                style.border = "hsl(40.5882,60%,83.3333%)";
                style.line = "#0b0b0b";
                style.label = "hsl(-79.4118,100%,93.3333%)";
                style.rows = ["#fff", "hsl(40.5882,100%,98.3333%)"];
                style.cluster = ["hsl(220.5882,100%,98.3333%)", "hsl(220.5882,60%,88.3333%)"];
            }
            "forest" => {
                style.bg = "#cde498";
                style.text = "#000";
                style.line = "#000";
                style.border = "#13540c";
                style.rows = ["#fff", "hsl(78.1579,58.4615%,94.5098%)"];
                style.cluster = ["#cdffb2", "#6eaa49"];
            }
            "neutral" => {
                style.bg = "#eee";
                style.text = "#000";
                style.line = "#666";
                style.border = "#999";
                style.label = "#fff";
                style.rows = ["#fff", "#f4f4f4"];
                style.cluster = ["#fcfcfc", "#707070"];
            }
            "dark" | "neo-dark" | "redux-dark" | "redux-dark-color" => {
                style.bg = "#1f2020";
                style.text = "#ccc";
                style.line = "#ccc";
                style.border = "#ccc";
                style.label = "hsl(0,0%,34.4118%)";
                style.rows = ["#2c2d2d", "#060606"];
                style.cluster = ["#474949", "rgba(255,255,255,0.25)"];
                if name != "dark" {
                    style.font = if name == "neo-dark" {
                        "arial, sans-serif"
                    } else {
                        REDUX_FONT
                    };
                    style.size = 14.0;
                    style.bg = if name == "neo-dark" {
                        "#2a2020"
                    } else {
                        "#111113"
                    };
                    style.text = "#e0dfdf";
                    style.label = "#16141F";
                    style.cluster = ["#1E1A2E", "#BDBCCC"];
                    style.rows = [style.bg; 2];
                    style.line_width = 2.0;
                }
            }
            "neo" | "redux" | "redux-color" => {
                style.font = if name == "neo" {
                    "arial, sans-serif"
                } else {
                    REDUX_FONT
                };
                style.size = 14.0;
                style.bg = "#fff";
                style.border = if name == "neo" { "#000" } else { "#28253D" };
                style.text = style.border;
                style.line = "#000";
                style.label = if name == "redux-color" {
                    "#fff"
                } else {
                    "#ccc"
                };
                style.rows = ["#fff"; 2];
                style.cluster = ["#F9F9FB", "#BDBCCC"];
                style.line_width = 2.0;
            }
            _ => {}
        }
        if matches!(name, "redux-color" | "redux-dark-color") {
            style.palette_border = color_array("borderColorArray", PALETTE_BORDER);
            style.palette_fill = color_array(
                "bkgColorArray",
                if name == "redux-color" {
                    PALETTE_FILL
                } else {
                    &[]
                },
            );
        }
        style.font = option("fontFamily")
            .or_else(|| config.lookup("er", "fontFamily"))
            .and_then(Value::as_str)
            .unwrap_or(style.font);
        style.size = positive(
            option("fontSize").or_else(|| config.lookup("er", "fontSize")),
            style.size,
        );
        style.bg = color("mainBkg", style.bg);
        style.border = color("nodeBorder", style.border);
        style.text = color("nodeTextColor", color("textColor", style.text));
        style.line = color("lineColor", style.line);
        style.label = color(
            "erEdgeLabelBackground",
            color("edgeLabelBackground", style.label),
        );
        style.cluster = [
            color("clusterBkg", style.cluster[0]),
            color("clusterBorder", style.cluster[1]),
        ];
        style.rows = [
            color("rowOdd", style.rows[0]),
            color("rowEven", style.rows[1]),
        ];
        style.line_width = positive(option("strokeWidth"), style.line_width);
        style
    }

    pub fn entity_colors(&self, index: usize) -> (&str, &str, Option<usize>) {
        if self.palette_border.is_empty() {
            return (self.bg, self.border, None);
        }
        let slot = index % self.palette_border.len();
        let fill = if self.palette_fill.is_empty() {
            self.bg
        } else {
            self.palette_fill[slot % self.palette_fill.len()]
        };
        (fill, self.palette_border[slot], Some(slot))
    }
}

pub(super) fn positive(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(default)
}

pub(super) fn declarations<'a>(
    classes: &'a [String],
    own: &'a [String],
    defs: &'a BTreeMap<String, Vec<String>>,
) -> BTreeMap<&'a str, &'a str> {
    classes
        .iter()
        .filter_map(|class| defs.get(class))
        .flatten()
        .chain(own)
        .filter_map(|s| {
            let (name, value) = s.split_once(':')?;
            Some((name.trim(), safe_css_value(value)?))
        })
        .collect()
}
