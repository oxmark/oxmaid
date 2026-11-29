use std::collections::BTreeMap;

use crate::config::{DiagramConfig, Value};
use crate::svg::safe_css_value;

use super::{ElementStyle, NodeKind};

const BORDER: &[&str] = &[
    "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171", "#FACC15",
    "#818CF8", "#A3E635", "#38BDF8", "#FB7185",
];
const FILL: &[&str] = &[
    "#FDF4FF", "#F0FDFA", "#FFF7ED", "#ECFEFF", "#F0FDF4", "#F5F3FF", "#FEF2F2", "#FEFCE8",
    "#EEF2FF", "#F7FEE7", "#F0F9FF", "#FFF1F2",
];
const FONT: &str = "\"Open Sans\", sans-serif";

pub(super) struct Config<'a> {
    pub look: &'static str,
    pub actor_font: &'a str,
    pub usecase_font: &'a str,
    pub actor_size: f64,
    pub usecase_size: f64,
    pub actor_weight: &'a str,
    pub usecase_weight: &'a str,
    pub node_gap: f64,
    pub rank_gap: f64,
    pub padding: f64,
    pub wrap: f64,
    pub min_node_width: f64,
    pub responsive: bool,
    pub text: &'a str,
    pub line: &'a str,
    pub include: &'a str,
    pub extend: &'a str,
    pub edge_background: &'a str,
    pub line_width: f64,
    roles: [[&'a str; 2]; 5],
    rotate: bool,
    borders: Vec<&'a str>,
    fills: Vec<&'a str>,
}

impl<'a> Config<'a> {
    pub fn new(config: &'a DiagramConfig) -> Self {
        let theme = config.theme.as_deref().unwrap_or("redux-color");
        let look = match config.look.as_deref() {
            Some("classic") => "classic",
            Some("handDrawn") => "handDrawn",
            _ => "neo",
        };
        let option = |name| config.lookup("usecase", name);
        let number = |name, default, min| numeric(option(name), default, min);
        let font = |key| {
            option(key)
                .and_then(Value::as_str)
                .filter(|font| {
                    !font.is_empty() && !font.contains([';', '<', '>', '{', '}', '(', ')', '\\'])
                })
                .unwrap_or(FONT)
        };
        let weight = |key| {
            option(key)
                .and_then(Value::as_str)
                .filter(|w| valid_weight(w))
                .unwrap_or("normal")
        };
        let v = |key| config.raw.as_ref()?.get("themeVariables")?.get(key);
        let color = |key, fallback: &'a str| {
            v(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fallback)
        };
        let list = |key, fallback: &[&'a str]| match v(key) {
            Some(Value::List(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .filter_map(safe_css_value)
                .collect(),
            _ => fallback.to_vec(),
        };
        let (main, border, text, line, boundary, notes) = match theme {
            "base" => (
                "#fff4dd",
                "#d4c69c",
                "#333",
                "#0b0b0b",
                ["#efecff", "#b7a1ed"],
                ["#fff5ad", "#aaaa33"],
            ),
            "dark" => (
                "#1f2020",
                "#ccc",
                "#e0dfdf",
                "#ccc",
                ["#474949", "#888"],
                ["#fff5ad", "#aaa"],
            ),
            "forest" => (
                "#cde498",
                "#13540c",
                "#000",
                "#000",
                ["#cdffb2", "#6eaa49"],
                ["#fff5ad", "#6eaa49"],
            ),
            "neutral" => (
                "#eee",
                "#999",
                "#000",
                "#666",
                ["#fcfcfc", "#707070"],
                ["#fff", "#999"],
            ),
            "neo" => (
                "#fff",
                "#000",
                "#333",
                "#000",
                ["#f9f9f9", "#333"],
                ["#fff5ad", "#aaa"],
            ),
            "neo-dark" => (
                "#2a2020",
                "#ccc",
                "#e0dfdf",
                "#ccc",
                ["#333", "#ccc"],
                ["#fff5ad", "#aaa"],
            ),
            "redux" | "redux-color" => (
                "#fff",
                "#28253D",
                "#28253D",
                "#28253D",
                ["#FAFAFC", "#BDBCCC"],
                ["#fff5ad", "#aaa"],
            ),
            "redux-dark" | "redux-dark-color" => (
                "#111113",
                "#fff",
                "#e0dfdf",
                "#ccc",
                ["#1E1A2E", "#BDBCCC"],
                ["#fff5ad", "#aaa"],
            ),
            _ => (
                "#ECECFF",
                "#9370DB",
                "#333",
                "#333",
                ["#ffffde", "#aaaa33"],
                ["#fff5ad", "#aaaa33"],
            ),
        };
        let color_theme = matches!(theme, "redux-color" | "redux-dark-color");
        let main = color("mainBkg", main);
        let border = color("nodeBorder", border);
        let line = color("lineColor", line);
        let case = [
            color(
                "usecaseBkg",
                if theme == "redux-color" {
                    "#F0FDFA"
                } else {
                    main
                },
            ),
            color(
                "usecaseBorder",
                if color_theme { "#2DD4BF" } else { border },
            ),
        ];
        let actor = [
            color(
                "usecaseActorBkg",
                if theme == "redux-color" {
                    "#F5F3FF"
                } else {
                    main
                },
            ),
            color(
                "usecaseActorBorder",
                if color_theme { "#A78BFA" } else { border },
            ),
        ];
        let note = [
            color("noteBkgColor", notes[0]),
            color("noteBorderColor", notes[1]),
        ];
        let boundary = [
            color("usecaseBoundaryBkg", color("clusterBkg", boundary[0])),
            color(
                "usecaseBoundaryBorder",
                if color_theme {
                    "#BDBCCC"
                } else {
                    color("clusterBorder", boundary[1])
                },
            ),
        ];
        Self {
            look,
            actor_font: font("actorFontFamily"),
            usecase_font: font("usecaseFontFamily"),
            actor_size: number("actorFontSize", 14.0, 1.0),
            usecase_size: number("usecaseFontSize", 12.0, 1.0),
            actor_weight: weight("actorFontWeight"),
            usecase_weight: weight("usecaseFontWeight"),
            node_gap: number("nodeSpacing", 50.0, 0.0),
            rank_gap: number("rankSpacing", 50.0, 0.0),
            padding: number("diagramPadding", 20.0, 0.0),
            wrap: number("wrappingWidth", 120.0, 1.0),
            min_node_width: number("minNodeWidth", 120.0, 1.0),
            responsive: option("useMaxWidth")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            text: color("primaryTextColor", color("textColor", text)),
            line,
            include: color(
                "usecaseIncludeLine",
                if color_theme { "#38BDF8" } else { line },
            ),
            extend: color(
                "usecaseExtendLine",
                if color_theme { "#FB923C" } else { line },
            ),
            edge_background: color(
                "edgeLabelBackground",
                if matches!(
                    theme,
                    "dark" | "neo-dark" | "redux-dark" | "redux-dark-color"
                ) {
                    "#272535"
                } else {
                    "#f2f1f5"
                },
            ),
            line_width: numeric(
                v("strokeWidth"),
                if theme.starts_with("redux") || theme == "neo" {
                    2.0
                } else {
                    1.0
                },
                0.0,
            ),
            roles: [actor, case, note, [main, border], boundary],
            rotate: option("colorScheme").and_then(Value::as_str) == Some("rotate"),
            borders: if color_theme {
                list("borderColorArray", BORDER)
            } else {
                Vec::new()
            },
            fills: if color_theme {
                list(
                    "bkgColorArray",
                    if theme == "redux-color" { FILL } else { &[] },
                )
            } else {
                Vec::new()
            },
        }
    }

    pub fn node(&self, kind: &NodeKind, index: usize) -> ([&str; 2], Option<usize>) {
        let role = match kind {
            NodeKind::Actor(_) => 0,
            NodeKind::Ellipse | NodeKind::Rectangle => 1,
            NodeKind::Note { .. } => 2,
            NodeKind::Json { .. } => 3,
        };
        self.color(role, index)
    }

    pub fn boundary(&self, index: usize) -> ([&str; 2], Option<usize>) {
        self.color(4, index)
    }

    fn color(&self, role: usize, index: usize) -> ([&str; 2], Option<usize>) {
        let mut result = self.roles[role];
        if self.borders.is_empty() || matches!(role, 2 | 3) {
            return (result, None);
        }
        let slot = index % self.borders.len();
        if self.rotate || role == 4 {
            result[1] = self.borders[slot];
            if !self.fills.is_empty() {
                result[0] = self.fills[slot % self.fills.len()];
            }
        }
        (result, Some(slot))
    }
}

fn numeric(value: Option<&Value>, default: f64, min: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| *n >= min && *n <= 100_000.0)
        .unwrap_or(default)
}

fn valid_weight(weight: &str) -> bool {
    matches!(
        weight,
        "normal" | "bold" | "bolder" | "lighter" | "inherit" | "initial" | "revert" | "unset"
    ) || weight.parse::<u16>().is_ok_and(|v| (1..=1000).contains(&v))
}

pub(super) fn declarations<'a>(
    node: &'a ElementStyle,
    class_defs: &'a BTreeMap<String, Vec<String>>,
) -> BTreeMap<&'a str, &'a str> {
    std::iter::once("default")
        .chain(node.classes.iter().map(String::as_str))
        .filter_map(|key| class_defs.get(key))
        .flatten()
        .chain(&node.declarations)
        .filter_map(|declaration| {
            let (key, value) = declaration.split_once(':')?;
            Some((key.trim(), safe_css_value(value)?))
        })
        .collect()
}
