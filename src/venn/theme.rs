//! Default Venn theme colors from Mermaid 12.3.0.

pub(super) struct Palette {
    pub circles: &'static [&'static str],
    pub primary: &'static str,
    pub text: &'static str,
    pub title: &'static str,
    pub font: &'static str,
}

pub(super) fn palette(theme: &str) -> Palette {
    match theme {
        "default" => Palette {
            circles: &[
                "hsl(240, 100%, 66.2745098039%)",
                "hsl(60, 100%, 63.5294117647%)",
                "hsl(80, 100%, 56.2745098039%)",
                "hsl(300, 100%, 66.2745098039%)",
                "hsl(180, 100%, 66.2745098039%)",
                "hsl(120, 100%, 63.5294117647%)",
                "hsl(0, 100%, 66.2745098039%)",
                "hsl(180, 100%, 63.5294117647%)",
            ],
            primary: "#ECECFF",
            text: "#333",
            title: "#333",
            font: "\"trebuchet ms\", verdana, arial, sans-serif",
        },
        "forest" => Palette {
            circles: &[
                "hsl(78.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(98.961038961, 100%, 54.9019607843%)",
                "hsl(78.1578947368, 58.4615384615%, 54.5098039216%)",
                "hsl(138.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(18.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(158.961038961, 100%, 54.9019607843%)",
                "hsl(198.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(218.961038961, 100%, 54.9019607843%)",
            ],
            primary: "#cde498",
            text: "#000000",
            title: "#333",
            font: "\"trebuchet ms\", verdana, arial, sans-serif",
        },
        "dark" => Palette {
            circles: &[
                "hsl(180, 1.5873015873%, 42.3529411765%)",
                "hsl(0, 100%, 32.1568627451%)",
                "hsl(321.6393442623, 65.5913978495%, 48.2352941176%)",
                "hsl(194.4, 16.5562913907%, 59.6078431373%)",
                "hsl(23.0769230769, 49.0566037736%, 50.7843137255%)",
                "hsl(0, 83.3333333333%, 53.5294117647%)",
                "hsl(289.1666666667, 100%, 44.1176470588%)",
                "hsl(35.1315789474, 98.7012987013%, 60.1960784314%)",
            ],
            primary: "#1f2020",
            text: "#ccc",
            title: "#F9FFFE",
            font: "\"trebuchet ms\", verdana, arial, sans-serif",
        },
        "neutral" => Palette {
            circles: &[
                "#555", "#F4F4F4", "#555", "#BBB", "#777", "#999", "#DDD", "#FFF",
            ],
            primary: "#eee",
            text: "#000000",
            title: "#333",
            font: "\"trebuchet ms\", verdana, arial, sans-serif",
        },
        "base" => Palette {
            circles: &[
                "hsl(40.5882352941, 100%, 63.3333333333%)",
                "hsl(-79.4117647059, 100%, 63.3333333333%)",
                "hsl(220.5882352941, 100%, 68.3333333333%)",
                "hsl(100.5882352941, 100%, 63.3333333333%)",
                "hsl(-19.4117647059, 100%, 63.3333333333%)",
                "hsl(-19.4117647059, 100%, 63.3333333333%)",
                "hsl(160.5882352941, 100%, 63.3333333333%)",
                "hsl(40.5882352941, 100%, 63.3333333333%)",
            ],
            primary: "#fff4dd",
            text: "#333",
            title: "rgb(8.5000000002, 5.7500000001, 0)",
            font: "\"trebuchet ms\", verdana, arial, sans-serif",
        },
        "neo" => Palette {
            circles: &[],
            primary: "#cccccc",
            text: "#333",
            title: "#000000",
            font: "arial, sans-serif",
        },
        "neo-dark" => Palette {
            circles: &[],
            primary: "#1f2020",
            text: "#ccc",
            title: "rgb(222.9999999999, 223.6666666666, 223.9999999999)",
            font: "arial, sans-serif",
        },
        "redux" => Palette {
            circles: &[],
            primary: "#cccccc",
            text: "#28253D",
            title: "#000000",
            font: "\"Recursive Variable\", arial, sans-serif",
        },
        "redux-dark" => Palette {
            circles: &[],
            primary: "#1f2020",
            text: "#ccc",
            title: "rgb(222.9999999999, 223.6666666666, 223.9999999999)",
            font: "\"Recursive Variable\", arial, sans-serif",
        },
        "redux-dark-color" => Palette {
            circles: &[
                "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171",
                "#FACC15",
            ],
            primary: "#1f2020",
            text: "#ccc",
            title: "rgb(222.9999999999, 223.6666666666, 223.9999999999)",
            font: "\"Recursive Variable\", arial, sans-serif",
        },
        _ => Palette {
            circles: &[
                "#E879F9", "#2DD4BF", "#FB923C", "#22D3EE", "#4ADE80", "#A78BFA", "#F87171",
                "#FACC15",
            ],
            primary: "#cccccc",
            text: "#28253D",
            title: "#000000",
            font: "\"Recursive Variable\", arial, sans-serif",
        },
    }
}
