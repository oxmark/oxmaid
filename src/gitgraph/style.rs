use crate::config::{DiagramConfig, Value};
use crate::svg::safe_css_value;

const CLASSIC_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const REDUX_FONT: &str = "\"Recursive Variable\", arial, sans-serif";
const COLOR_PALETTE: [&str; 8] = [
    "#28253D", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171", "#FACC15",
];

pub(super) struct Theme<'a> {
    pub redux: bool,
    pub neo: bool,
    pub colorful: bool,
    pub dark: bool,
    pub font: &'a str,
    pub font_size: f64,
    pub text: &'a str,
    pub background: &'a str,
    pub marker_inner: &'a str,
    pub node_border: &'a str,
    pub line_color: &'a str,
    pub stroke: f64,
    pub gradient: Option<(&'a str, &'a str)>,
    pub commit_label_size: f64,
    pub commit_label_color: &'a str,
    pub commit_label_bg: &'a str,
    pub tag_size: f64,
    pub tag_text: &'a str,
    pub tag_bg: &'a str,
    pub tag_border: &'a str,
    colors: [&'a str; 8],
    highlights: [&'a str; 8],
    labels: [&'a str; 8],
}

impl<'a> Theme<'a> {
    pub fn new(config: &'a DiagramConfig) -> Self {
        let name = config.theme.as_deref().unwrap_or("default");
        let vars = config.raw.as_ref().and_then(|v| v.get("themeVariables"));
        let get = |key: &str| -> Option<&'a Value> { vars?.get(key) };
        let color = |key: &str, fallback: &'a str| -> &'a str {
            get(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fallback)
        };
        let mut t = Self {
            redux: matches!(
                name,
                "redux" | "redux-dark" | "redux-color" | "redux-dark-color"
            ),
            neo: matches!(name, "neo" | "neo-dark"),
            colorful: matches!(name, "redux-color" | "redux-dark-color"),
            dark: matches!(
                name,
                "dark" | "neo-dark" | "redux-dark" | "redux-dark-color"
            ),
            font: CLASSIC_FONT,
            font_size: 16.0,
            text: "#333",
            background: "#ECECFF",
            marker_inner: "#ECECFF",
            node_border: "#9370DB",
            line_color: "#333333",
            stroke: 1.0,
            gradient: None,
            commit_label_size: 10.0,
            commit_label_color: "#000021",
            commit_label_bg: "#ffffde",
            tag_size: 10.0,
            tag_text: "#131300",
            tag_bg: "#ECECFF",
            tag_border: "#c7c7f1",
            colors: [
                "#0000ec", "#dede00", "#9dec00", "#0076ec", "#00ecec", "#00ec76", "#ec00ec",
                "#ec0000",
            ],
            highlights: [
                "#131300", "#0000a1", "#310093", "#934900", "#930000", "#930049", "#009300",
                "#009393",
            ],
            labels: [
                "#fff", "#000", "#000", "#fff", "#000", "#000", "#000", "#000",
            ],
        };
        match name {
            "base" => {
                t.colors = [
                    "#ffcb5d", "#cb5dff", "#77a3ff", "#ff7a5d", "#ff5d92", "#ff5de3", "#92ff5d",
                    "#5dffcb",
                ];
                t.highlights = [
                    "#0034a2", "#34a200", "#885c00", "#0085a2", "#00a26d", "#00a21d", "#6d00a2",
                    "#a20034",
                ];
                t.labels = ["#333"; 8];
                t.background = "#fff4dd";
                t.marker_inner = "#fff4dd";
                t.node_border = "#eeddbb";
                t.line_color = "#0b0b0b";
                t.commit_label_color = "#0b2200";
                t.commit_label_bg = "hsl(-79.4118,100%,93.3333%)";
                t.tag_text = "#333";
                t.tag_bg = "#fff4dd";
                t.tag_border = "#eeddbb";
            }
            "dark" => {
                t.colors = [
                    "#797d7d", "#a12273", "#6a8993", "#9b5c35", "#cb1313", "#65007b", "#cc7801",
                    "#31a50e",
                ];
                t.highlights = [
                    "#868282", "#5edd8c", "#95766c", "#64a3ca", "#34eded", "#9aff84", "#3387fe",
                    "#ce5af1",
                ];
                t.labels = [
                    "#2c2c2c", "#d3d3d3", "#d3d3d3", "#2c2c2c", "#d3d3d3", "#d3d3d3", "#d3d3d3",
                    "#d3d3d3",
                ];
                t.background = "#1f2020";
                t.marker_inner = "#1f2020";
                t.node_border = "#ccc";
                t.text = "#ccc";
                t.line_color = "#d3d3d3";
                t.commit_label_color = "#b8b6b6";
                t.commit_label_bg = "#474949";
                t.tag_text = "#e0dfdf";
                t.tag_bg = "#1f2020";
                t.tag_border = "#ccc";
            }
            "forest" => {
                t.colors = [
                    "#9bc834", "#7aff32", "#b0d45b", "#c8ab34", "#c86134", "#c83452", "#34c861",
                    "#349bc8",
                ];
                t.highlights = [
                    "#6437cb", "#8500cd", "#4f2ba4", "#3754cb", "#379ecb", "#37cbad", "#cb379e",
                    "#cb6437",
                ];
                t.background = "#cde498";
                t.marker_inner = "#cde498";
                t.node_border = "#13540c";
                t.text = "#000";
                t.line_color = "#000";
                t.commit_label_color = "#32004d";
                t.commit_label_bg = "#cdffb2";
                t.tag_text = "#321b67";
                t.tag_bg = "#cde498";
                t.tag_border = "#abb594";
            }
            "neutral" => {
                t.colors = [
                    "#b4b4b4", "#555555", "#bbbbbb", "#777777", "#999999", "#dddddd", "#ffffff",
                    "#dddddd",
                ];
                t.highlights = [
                    "#4b4b4b", "#aaaaaa", "#444444", "#888888", "#666666", "#222222", "#000000",
                    "#222222",
                ];
                t.labels = [
                    "#333", "#fff", "#333", "#fff", "#333", "#333", "#333", "#333",
                ];
                t.background = "#eee";
                t.marker_inner = "#eee";
                t.node_border = "#999";
                t.text = "#000";
                t.line_color = "#666";
                t.commit_label_color = "#030303";
                t.commit_label_bg = "#fcfcfc";
                t.tag_text = "#111";
                t.tag_bg = "#eee";
                t.tag_border = "#d4d4d4";
            }
            "neo" | "neo-dark" => {
                t.font = "arial, sans-serif";
                t.font_size = 14.0;
                t.gradient = Some(("#0042eb", "#eb0042"));
                t.colors = if t.dark {
                    [
                        "#ccc", "#b72682", "#78959e", "#ae683b", "#e31515", "#a300c7", "#fea01c",
                        "#38bd10",
                    ]
                } else {
                    [
                        "#000", "#9b9bbf", "#f9f986", "#73b5f8", "#73f8f8", "#73f8b5", "#f873f8",
                        "#f87373",
                    ]
                };
                t.highlights = if t.dark {
                    [
                        "#ccc", "#48d97d", "#876a61", "#5197c4", "#1ceaea", "#5cff38", "#015fe3",
                        "#c742ef",
                    ]
                } else {
                    [
                        "#000", "#646440", "#060679", "#8c4a07", "#8c0707", "#8c074a", "#078c07",
                        "#078c8c",
                    ]
                };
                t.labels = if t.dark { ["#e0dfdf"; 8] } else { ["#333"; 8] };
                t.node_border = if t.dark { "#ccc" } else { "#000" };
                t.text = if t.dark { "#ccc" } else { "#333" };
                t.background = if t.dark { "#2a2020" } else { "#fff" };
                t.line_color = t.node_border;
                t.stroke = if t.dark { 1.0 } else { 2.0 };
                t.tag_text = if t.dark { "#e0dfdf" } else { "#333" };
            }
            _ if t.redux => {
                t.font = REDUX_FONT;
                t.font_size = 14.0;
                t.stroke = 2.0;
                t.line_color = "#BDBCCC";
                t.text = if t.dark { "#ccc" } else { "#28253D" };
                t.node_border = if t.dark { "#fff" } else { "#28253D" };
                t.background = if t.dark { "#111113" } else { "#fff" };
                t.tag_text = if t.dark { "#e0dfdf" } else { "#28253D" };
                t.colors = if t.colorful {
                    COLOR_PALETTE
                } else {
                    [t.node_border; 8]
                };
                t.colors[0] = t.node_border;
                t.highlights = t.colors;
                t.labels = [t.node_border; 8];
            }
            _ => {}
        }
        if let Some(Value::List(colors)) = get("borderColorArray").filter(|_| t.colorful) {
            let safe: Vec<_> = colors
                .iter()
                .filter_map(Value::as_str)
                .filter_map(safe_css_value)
                .collect();
            for (i, value) in t.colors.iter_mut().enumerate().skip(1) {
                if let Some(color) = safe.get(i % safe.len().max(1)) {
                    *value = color;
                    t.highlights[i] = color;
                }
            }
        }
        t.font = get("fontFamily").and_then(Value::as_str).unwrap_or(t.font);
        t.font_size = number(get("fontSize"), t.font_size);
        t.text = color("textColor", t.text);
        t.background = color("mainBkg", t.background);
        t.node_border = color("nodeBorder", t.node_border);
        t.line_color = color("commitLineColor", color("lineColor", t.line_color));
        t.stroke = number(get("strokeWidth"), t.stroke);
        t.commit_label_size = number(get("commitLabelFontSize"), 10.0);
        t.tag_size = number(get("tagLabelFontSize"), 10.0);
        t.tag_text = color("tagLabelColor", t.tag_text);
        if t.redux || t.neo {
            t.commit_label_color = t.node_border;
            t.commit_label_bg = "transparent";
            t.tag_bg = t.background;
            t.tag_border = t.node_border;
            t.marker_inner = t.background;
        } else {
            t.commit_label_color = color("commitLabelColor", t.commit_label_color);
            t.commit_label_bg = color("commitLabelBackground", t.commit_label_bg);
            t.tag_bg = color("tagLabelBackground", t.tag_bg);
            t.tag_border = color("tagLabelBorder", t.tag_border);
            t.marker_inner = color("primaryColor", t.marker_inner);
        }
        if get("useGradient").and_then(Value::as_bool) == Some(false) {
            t.gradient = None;
        } else if let Some((start, stop)) = t.gradient {
            t.gradient = Some((color("gradientStart", start), color("gradientStop", stop)));
        }
        for i in 0..8 {
            if !t.redux && (!t.neo || i != 0) {
                t.colors[i] = color(&format!("git{i}"), t.colors[i]);
                t.highlights[i] = color(&format!("gitInv{i}"), t.highlights[i]);
                t.labels[i] = color(&format!("gitBranchLabel{i}"), t.labels[i]);
            }
        }
        t
    }

    pub fn index(&self, branch: usize) -> usize {
        if self.colorful && branch > 0 {
            (branch - 1) % 7 + 1
        } else {
            branch % 8
        }
    }

    pub fn commit(&self, index: usize) -> &str {
        if (self.redux || self.neo) && index == 0 || self.redux && !self.colorful {
            self.node_border
        } else {
            self.colors[index]
        }
    }

    pub fn highlight(&self, index: usize) -> &str {
        if self.colorful && index == 0 {
            self.background
        } else if (self.redux || self.neo) && index == 0 || self.redux && !self.colorful {
            self.node_border
        } else {
            self.highlights[index]
        }
    }

    pub fn label(&self, index: usize) -> &str {
        if self.redux || self.neo && index == 0 {
            self.node_border
        } else {
            self.labels[index]
        }
    }

    pub fn branch_fill(&self, index: usize) -> &str {
        if self.redux || self.neo {
            if self.colorful && !self.dark && index != 0 {
                self.commit(index)
            } else {
                self.background
            }
        } else {
            self.commit(index)
        }
    }
}

pub(super) fn number(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(default)
}
