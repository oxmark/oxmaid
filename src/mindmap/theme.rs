use super::Mindmap;
use crate::config::Value;
use crate::svg::safe_css_value;
use crate::RenderOptions;

const CLASSIC_HUES: [u16; 12] = [240, 60, 80, 270, 300, 330, 0, 30, 90, 150, 180, 210];
const REDUX_COLORS: [&str; 12] = [
    "#f4a8ff", "#46ecd5", "#ffb86a", "#dab2ff", "#7bf1a8", "#c4b4ff", "#ffa2a2", "#ffdf20",
    "#a3b3ff", "#bbf451", "#74d4ff", "#ffa1ad",
];

pub(super) struct Theme<'a> {
    map: &'a Mindmap,
    name: &'a str,
    pub look: &'static str,
    pub neo: bool,
    pub redux: bool,
    dark: bool,
    pub font: String,
    pub font_size: f64,
    pub gradient: Option<(String, String)>,
}

pub(super) struct Paint {
    pub fill: String,
    pub stroke: String,
    pub label: String,
    pub accent: String,
    pub edge: String,
}

impl<'a> Theme<'a> {
    pub fn new(map: &'a Mindmap, options: &RenderOptions) -> Self {
        let source = &map.config;
        let name = source.theme.as_deref().unwrap_or("default");
        let look = match source.look.as_deref() {
            Some("neo") => "neo",
            Some("handDrawn") => "handDrawn",
            _ => "classic",
        };
        let neo = look == "neo";
        let redux = name.contains("redux");
        let dark = name.contains("dark");
        let modern = redux || name.starts_with("neo");
        let variable = |key: &str| variable(map, key);
        let font = variable("fontFamily")
            .or_else(|| source.lookup("mindmap", "fontFamily"))
            .and_then(Value::as_str)
            .filter(|font| valid_font(font))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if options.font_family != RenderOptions::default().font_family
                    && valid_font(&options.font_family)
                {
                    options.font_family.clone()
                } else if redux {
                    "\"Recursive Variable\", arial, sans-serif".into()
                } else if modern {
                    "arial, sans-serif".into()
                } else {
                    RenderOptions::default().font_family
                }
            });
        let font_size = variable("fontSize")
            .and_then(|value| {
                value
                    .as_f64()
                    .or_else(|| value.as_str()?.trim_end_matches("px").parse().ok())
            })
            .filter(|&size| (1.0..=128.0).contains(&size))
            .unwrap_or_else(|| {
                if modern {
                    14.0
                } else if options.font_size.is_finite() {
                    options.font_size.clamp(1.0, 128.0)
                } else {
                    16.0
                }
            });
        let gradient = if neo
            && variable("useGradient")
                .and_then(Value::as_bool)
                .unwrap_or(name.starts_with("neo"))
        {
            let color = |key, fallback| {
                variable(key)
                    .and_then(Value::as_str)
                    .and_then(safe_css_value)
                    .unwrap_or(fallback)
                    .to_owned()
            };
            Some((
                color("gradientStart", "#0042eb"),
                color("gradientStop", "#eb0042"),
            ))
        } else {
            None
        };
        Self {
            map,
            name,
            look,
            neo,
            redux,
            dark,
            font,
            font_size,
            gradient,
        }
    }

    pub fn paint(&self, section: Option<usize>, gradient_id: &str) -> Paint {
        let i = section.map_or(0, |i| i + 1);
        let get = |key: &str, fallback: &str| {
            variable(self.map, key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fallback)
                .to_owned()
        };
        let label_default = if self.dark {
            if self.name == "redux-dark-color" {
                "#28253d"
            } else {
                "#e0dfdf"
            }
        } else if self.redux {
            "#28253d"
        } else if self.name == "default" {
            if matches!(i, 0 | 3) {
                "#ffffff"
            } else {
                "black"
            }
        } else {
            "#333"
        };
        let (base, border) = match self.name {
            "forest" => ("#cde498", "#13540c"),
            "neutral" => ("#eee", "#999"),
            "base" => ("#fff4dd", "#d7b675"),
            "dark" => ("#1f2020", "#ccc"),
            "neo" => ("#fff", "#000"),
            "neo-dark" => ("#2a2020", "#ccc"),
            "redux" | "redux-color" => ("#fff", "#28253d"),
            "redux-dark" | "redux-dark-color" => ("#111113", "#fff"),
            _ => ("#ececff", "#9370db"),
        };
        let main = get("mainBkg", base);
        let node_border = get("nodeBorder", border);
        let hsv = CLASSIC_HUES[i];
        let default_fill = match self.name {
            "redux-color" | "redux-dark-color" => REDUX_COLORS[i].to_owned(),
            "redux" | "neutral" => "#bfbfbf".to_owned(),
            "redux-dark" | "neo-dark" | "dark" => "#242424".to_owned(),
            "neo" => format!("hsl({hsv}, 90%, 71%)"),
            "forest" => format!("hsl({}, 65%, 73%)", (hsv + 165) % 360),
            "base" => format!("hsl({}, 100%, 68.33%)", (hsv + 161) % 360),
            _ => format!(
                "hsl({hsv}, 100%, {}%)",
                if i == 1 { "73.5294" } else { "76.2745" }
            ),
        };
        let scale = get(&format!("cScale{i}"), &default_fill);
        let section_label = get(&format!("cScaleLabel{i}"), label_default);
        let root_default = match self.name {
            "neo-dark" => "hsl(0, 100%, 27.1569%)",
            "redux-dark" | "redux-dark-color" => "#000",
            "neo" | "redux" | "redux-color" => "hsl(240, 90%, 71.0784%)",
            "neutral" => "#666",
            "forest" => "#146436",
            "base" => "hsl(40.5882, 100%, 38.3333%)",
            _ => "hsl(240, 100%, 46.2745%)",
        };
        let root = section.is_none();
        let stroke = if self.gradient.is_some() {
            format!("url(#{gradient_id})")
        } else if !self.neo {
            "none".to_owned()
        } else if matches!(self.name, "redux" | "redux-dark") || root {
            node_border.clone()
        } else {
            scale.clone()
        };
        let fill = if self.gradient.is_some()
            || self.neo
                && (matches!(self.name, "redux" | "redux-dark" | "neutral") || (root && self.redux))
        {
            main
        } else if root {
            get("git0", root_default)
        } else {
            scale.clone()
        };
        let label = if self.neo && matches!(self.name, "redux" | "redux-dark") {
            node_border.clone()
        } else if root && !self.neo {
            get("gitBranchLabel0", label_default)
        } else {
            section_label
        };
        let accent = get(
            &format!("cScaleInv{i}"),
            &format!("hsl({}, 100%, 86.2745%)", (hsv + 180) % 360),
        );
        let edge = if self.neo && (self.redux || self.name == "neo-dark") {
            node_border
        } else {
            scale
        };
        Paint {
            fill,
            stroke,
            label,
            accent,
            edge,
        }
    }

    pub fn stroke_width(&self) -> f64 {
        variable(self.map, "strokeWidth")
            .and_then(Value::as_f64)
            .filter(|&n| (0.0..=20.0).contains(&n))
            .unwrap_or(if self.redux || self.name == "neo" {
                2.0
            } else {
                1.0
            })
    }
}

fn variable<'a>(map: &'a Mindmap, key: &str) -> Option<&'a Value> {
    let raw = map.config.raw.as_ref()?;
    raw.path("mindmap.themeVariables")
        .and_then(|variables| variables.get(key))
        .or_else(|| raw.get("themeVariables")?.get(key))
}

fn valid_font(font: &str) -> bool {
    !font.is_empty()
        && font
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " '\",_-".contains(c))
}
