// Classic palette values from the corresponding Mermaid 12.3.0 themes.

use crate::config::{DiagramConfig, Value};
use crate::svg::safe_css_value;

pub(super) struct Style<'a> {
    config: &'a DiagramConfig,
    palette: &'static Palette,
    pub neo: bool,
    pub redux: bool,
    dark: bool,
    color: bool,
    pub font: &'a str,
    pub font_size: f64,
    pub layout_font_size: f64,
    pub title_color: &'a str,
    pub section_count: usize,
    pub gradient: Option<[&'a str; 2]>,
    pub outline: &'a str,
    pub stroke_width: f64,
    pub bold: bool,
}

pub(super) struct Colors<'a> {
    pub fill: &'a str,
    pub text: &'a str,
    pub stroke: &'a str,
    pub underline: &'a str,
}

impl<'a> Style<'a> {
    pub fn new(config: &'a DiagramConfig) -> Self {
        let theme = config.theme.as_deref().unwrap_or("default");
        let redux = matches!(
            theme,
            "redux" | "redux-dark" | "redux-color" | "redux-dark-color"
        );
        let dark = matches!(
            theme,
            "dark" | "neo-dark" | "redux-dark" | "redux-dark-color"
        );
        let neo = config.look.as_deref() == Some("neo");
        let color = matches!(theme, "redux-color" | "redux-dark-color");
        let palette = match theme {
            "base" => &BASE,
            "dark" => &DARK,
            "forest" => &FOREST,
            "neutral" => &NEUTRAL,
            "neo" => &NEO,
            "neo-dark" => &NEO_DARK,
            _ => &DEFAULT,
        };
        let variables = config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"));
        let variable = |key| variables.and_then(|values| values.get(key));
        let value = |key, default| {
            variable(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(default)
        };
        let number = |value: Option<&Value>, default| {
            value
                .and_then(Value::as_f64)
                .filter(|&n| (1.0..=1000.0).contains(&n))
                .unwrap_or(default)
        };
        let (default_font, default_size) = match theme {
            _ if redux => ("\"Recursive Variable\", arial, sans-serif", 14.0),
            "neo" | "neo-dark" => ("arial, sans-serif", 14.0),
            _ => ("\"trebuchet ms\", verdana, arial, sans-serif", 16.0),
        };
        let gradient = if neo
            && theme != "neutral"
            && variable("useGradient")
                .and_then(Value::as_bool)
                .unwrap_or(!redux && palette.gradient.is_some())
        {
            let [start, stop] = palette.gradient.unwrap_or(["#0042eb", "#eb0042"]);
            Some([value("gradientStart", start), value("gradientStop", stop)])
        } else {
            None
        };
        let outline = value("nodeBorder", if dark { "#fff" } else { "#28253d" });
        let title_color = value(
            "textColor",
            match theme {
                _ if dark => "#ccc",
                _ if redux => "#28253d",
                "forest" | "neutral" => "#000",
                _ => "#333",
            },
        );
        Self {
            config,
            palette,
            neo,
            redux,
            dark,
            color,
            font: variable("fontFamily")
                .or_else(|| config.lookup("timeline", "fontFamily"))
                .and_then(Value::as_str)
                .unwrap_or(default_font),
            font_size: number(variable("fontSize"), default_size),
            layout_font_size: number(config.lookup("timeline", "fontSize"), 16.0),
            title_color,
            section_count: number(variable("THEME_COLOR_LIMIT"), 12.0) as usize,
            gradient,
            outline,
            stroke_width: number(variable("strokeWidth"), if redux { 2.0 } else { 1.0 }),
            bold: redux,
        }
    }

    fn color(&self, name: &str, index: usize, default: &'a str) -> &'a str {
        self.variable_color(&format!("{name}{index}"), default)
    }

    fn variable_color(&self, key: &str, default: &'a str) -> &'a str {
        self.config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"))
            .and_then(|variables| variables.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    }

    pub fn colors(&self, index: usize) -> Colors<'a> {
        let slot = index % 12;
        let main = self.variable_color(
            "mainBkg",
            if self.redux {
                if self.dark {
                    "#111113"
                } else {
                    "#fff"
                }
            } else {
                self.palette.main
            },
        );
        if self.redux {
            let stroke = if self.color {
                self.config
                    .raw
                    .as_ref()
                    .and_then(|raw| raw.path("themeVariables.borderColorArray"))
                    .and_then(|colors| match colors {
                        Value::List(colors) if !colors.is_empty() => {
                            colors.get(index % colors.len())
                        }
                        _ => None,
                    })
                    .and_then(Value::as_str)
                    .and_then(safe_css_value)
                    .unwrap_or(REDUX_COLORS[slot])
            } else {
                self.outline
            };
            Colors {
                fill: if self.color && !self.dark {
                    stroke
                } else {
                    main
                },
                text: self.outline,
                stroke,
                underline: "none",
            }
        } else {
            Colors {
                fill: if self.gradient.is_some() {
                    main
                } else {
                    self.color("cScale", index, self.palette.fills[slot])
                },
                text: self.color("cScaleLabel", index, self.palette.text[slot]),
                stroke: "none",
                underline: self.color("cScaleInv", index, self.palette.underline[slot]),
            }
        }
    }

    pub fn line_color(&self) -> &'a str {
        if self.redux {
            self.outline
        } else {
            self.colors(self.section_count - 1).text
        }
    }
}

struct Palette {
    fills: [&'static str; 12],
    text: [&'static str; 12],
    underline: [&'static str; 12],
    main: &'static str,
    gradient: Option<[&'static str; 2]>,
}

const BASE: Palette = Palette {
    fills: [
        "hsl(40.5882352941, 100%, 68.3333333333%)",
        "hsl(-79.4117647059, 100%, 68.3333333333%)",
        "hsl(220.5882352941, 100%, 73.3333333333%)",
        "hsl(70.5882352941, 100%, 68.3333333333%)",
        "hsl(100.5882352941, 100%, 68.3333333333%)",
        "hsl(130.5882352941, 100%, 68.3333333333%)",
        "hsl(160.5882352941, 100%, 68.3333333333%)",
        "hsl(190.5882352941, 100%, 68.3333333333%)",
        "hsl(250.5882352941, 100%, 75%)",
        "hsl(310.5882352941, 100%, 68.3333333333%)",
        "hsl(340.5882352941, 100%, 68.3333333333%)",
        "hsl(10.5882352941, 100%, 68.3333333333%)",
    ],
    text: ["#333"; 12],
    underline: [
        "rgb(0, 52.2500000001, 161.5000000002)",
        "rgb(52.2500000001, 161.5000000002, 0)",
        "rgb(136.0000000002, 92.0000000001, 0)",
        "rgb(28.5, 0, 161.5000000002)",
        "rgb(109.2500000001, 0, 161.5000000002)",
        "rgb(161.5000000002, 0, 133.0000000002)",
        "rgb(161.5000000002, 0, 52.2500000001)",
        "rgb(161.5000000002, 28.5, 0)",
        "rgb(105, 127.5, 0)",
        "rgb(0, 161.5000000002, 28.5)",
        "rgb(0, 161.5000000002, 109.2500000001)",
        "rgb(0, 133.0000000002, 161.5000000002)",
    ],
    main: "#fff4dd",
    gradient: Some([
        "hsl(40.5882352941, 60%, 83.3333333333%)",
        "hsl(-79.4117647059, 60%, 83.3333333333%)",
    ]),
};

const DEFAULT: Palette = Palette {
    fills: [
        "hsl(240, 100%, 76.2745098039%)",
        "hsl(60, 100%, 73.5294117647%)",
        "hsl(80, 100%, 76.2745098039%)",
        "hsl(270, 100%, 76.2745098039%)",
        "hsl(300, 100%, 76.2745098039%)",
        "hsl(330, 100%, 76.2745098039%)",
        "hsl(0, 100%, 76.2745098039%)",
        "hsl(30, 100%, 76.2745098039%)",
        "hsl(90, 100%, 76.2745098039%)",
        "hsl(150, 100%, 76.2745098039%)",
        "hsl(180, 100%, 76.2745098039%)",
        "hsl(210, 100%, 76.2745098039%)",
    ],
    text: [
        "#ffffff", "black", "black", "#ffffff", "black", "black", "black", "black", "black",
        "black", "black", "black",
    ],
    underline: [
        "hsl(60, 100%, 86.2745098039%)",
        "hsl(240, 100%, 83.5294117647%)",
        "hsl(260, 100%, 86.2745098039%)",
        "hsl(90, 100%, 86.2745098039%)",
        "hsl(120, 100%, 86.2745098039%)",
        "hsl(150, 100%, 86.2745098039%)",
        "hsl(180, 100%, 86.2745098039%)",
        "hsl(210, 100%, 86.2745098039%)",
        "hsl(270, 100%, 86.2745098039%)",
        "hsl(330, 100%, 86.2745098039%)",
        "hsl(0, 100%, 86.2745098039%)",
        "hsl(30, 100%, 86.2745098039%)",
    ],
    main: "#ECECFF",
    gradient: None,
};

const DARK: Palette = Palette {
    fills: [
        "#1f2020", "#0b0000", "#4d1037", "#3f5258", "#4f2f1b", "#6e0a0a", "#3b0048", "#995a01",
        "#154706", "#161722", "#00296f", "#01629c",
    ],
    text: ["lightgrey"; 12],
    underline: [
        "#e0dfdf", "#f4ffff", "#b2efc8", "#c0ada7", "#b0d0e4", "#91f5f5", "#c4ffb7", "#66a5fe",
        "#eab8f9", "#e9e8dd", "#ffd690", "#fe9d63",
    ],
    main: "#1f2020",
    gradient: Some(["#cccccc", "hsl(180, 0%, 18.3529411765%)"]),
};

const FOREST: Palette = Palette {
    fills: [
        "hsl(78.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(98.961038961, 100%, 74.9019607843%)",
        "hsl(78.1578947368, 58.4615384615%, 74.5098039216%)",
        "hsl(108.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(138.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(168.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(198.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(228.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(288.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(348.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(18.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(48.1578947368, 58.4615384615%, 64.5098039216%)",
    ],
    text: ["black"; 12],
    underline: [
        "hsl(258.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(278.961038961, 100%, 74.9019607843%)",
        "hsl(258.1578947368, 58.4615384615%, 74.5098039216%)",
        "hsl(288.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(318.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(348.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(18.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(48.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(108.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(168.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(198.1578947368, 58.4615384615%, 64.5098039216%)",
        "hsl(228.1578947368, 58.4615384615%, 64.5098039216%)",
    ],
    main: "#cde498",
    gradient: Some([
        "hsl(78.1578947368, 18.4615384615%, 64.5098039216%)",
        "hsl(98.961038961, 60%, 74.9019607843%)",
    ]),
};

const NEUTRAL: Palette = Palette {
    fills: [
        "#555", "#F4F4F4", "#555", "#BBB", "#777", "#999", "#DDD", "#FFF", "#DDD", "#BBB", "#999",
        "#777",
    ],
    text: [
        "#F4F4F4", "#333", "#F4F4F4", "#333", "#333", "#333", "#333", "#333", "#333", "#333",
        "#333", "#333",
    ],
    underline: [
        "#aaaaaa", "#0b0b0b", "#aaaaaa", "#444444", "#888888", "#666666", "#222222", "#000000",
        "#222222", "#444444", "#666666", "#888888",
    ],
    main: "#eee",
    gradient: Some(["hsl(0, 0%, 83.3333333333%)", "hsl(0, 0%, 88.9215686275%)"]),
};

const NEO: Palette = Palette {
    fills: [
        "hsl(240, 90%, 71.0784313725%)",
        "hsl(240, 22.2222222222%, 67.9411764706%)",
        "hsl(60, 90%, 75%)",
        "hsl(270, 90%, 71.0784313725%)",
        "hsl(300, 90%, 71.0784313725%)",
        "hsl(330, 90%, 71.0784313725%)",
        "hsl(0, 90%, 71.0784313725%)",
        "hsl(30, 90%, 71.0784313725%)",
        "hsl(90, 90%, 75%)",
        "hsl(150, 90%, 71.0784313725%)",
        "hsl(180, 90%, 71.0784313725%)",
        "hsl(210, 90%, 71.0784313725%)",
    ],
    text: ["#333"; 12],
    underline: [
        "rgb(140.1250000002, 140.1250000002, 7.375)",
        "rgb(99.9166666666, 99.9166666666, 63.5833333333)",
        "rgb(6.375, 6.375, 121.125)",
        "rgb(73.7500000001, 140.1250000002, 7.375)",
        "rgb(7.375, 140.1250000002, 7.375)",
        "rgb(7.375, 140.1250000002, 73.7500000001)",
        "rgb(7.375, 140.1250000002, 140.1250000002)",
        "rgb(7.375, 73.7500000001, 140.1250000002)",
        "rgb(63.75, 6.375, 121.125)",
        "rgb(140.1250000002, 7.375, 73.7500000001)",
        "rgb(140.1250000002, 7.375, 7.375)",
        "rgb(140.1250000002, 73.7500000001, 7.375)",
    ],
    main: "#ffffff",
    gradient: Some(["#0042eb", "#eb0042"]),
};

const NEO_DARK: Palette = Palette {
    fills: [
        "hsl(180, 1.5873015873%, 0%)",
        "hsl(180, 1.5873015873%, 3.3529411765%)",
        "hsl(20, 1.5873015873%, 0%)",
        "hsl(210, 1.5873015873%, 0%)",
        "hsl(240, 1.5873015873%, 0%)",
        "hsl(270, 1.5873015873%, 0%)",
        "hsl(300, 1.5873015873%, 0%)",
        "hsl(330, 1.5873015873%, 0%)",
        "hsl(30, 1.5873015873%, 75%)",
        "hsl(90, 1.5873015873%, 0%)",
        "hsl(120, 1.5873015873%, 0%)",
        "hsl(150, 1.5873015873%, 0%)",
    ],
    text: ["#e0dfdf"; 12],
    underline: [
        "#ffffff",
        "rgb(246.5857142856, 246.3142857142, 246.3142857142)",
        "#ffffff",
        "#ffffff",
        "#ffffff",
        "#ffffff",
        "#ffffff",
        "#ffffff",
        "rgb(62.7380952381, 63.75, 64.7619047619)",
        "#ffffff",
        "#ffffff",
        "#ffffff",
    ],
    main: "#2a2020",
    gradient: Some(["#0042eb", "#eb0042"]),
};

const REDUX_COLORS: [&str; 12] = [
    "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171", "#FACC15",
    "#818CF8", "#A3E635", "#38BDF8", "#FB7185",
];
