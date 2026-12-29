//! Replays label layout with inline links and images, and the writer's label drawing, recorded
//! from Mermaid 13.0.0 by `tools/conformance/v13/kit/record-labels.mjs` (`record.mjs labels`).

use super::inline::InlineSpans;
use super::label::{layout_label, LabelOptions, Markup};
use super::measurer::{FontKey, Measurer};
use crate::elk::json::Json;
use crate::v13::core::svg::url::SecurityLevel;
use crate::v13::core::svg::SvgWriter;
use crate::v13::kit_replay::{each_line, num, run, same};
use crate::v13::shared::shapes::tests::attrs_of;

fn spans(name: &str) -> Option<InlineSpans> {
    let s = SecurityLevel::resolve;
    let mut spans = match name {
        "strict" => InlineSpans::new(s(Some("strict")), false, None),
        "images" => InlineSpans::new(s(Some("strict")), true, None),
        "loose" => InlineSpans::new(s(Some("loose")), true, None),
        "stricter" => InlineSpans::new(s(Some("stricter")), true, None),
        "schemes" => InlineSpans::new(
            s(Some("strict")),
            false,
            Some(vec!["ftp".into(), "https".into(), "javascript".into()]),
        ),
        "tagsOnly" => InlineSpans::new(s(Some("strict")), false, None).tags_only(),
        _ => return None,
    };
    // Recorded without the math extension.
    spans.math = None;
    Some(spans)
}

fn replay(text: &str, file: &str) -> (usize, Vec<String>) {
    let m = Measurer::new();
    let mut bad = Vec::new();
    let mut n = 0;
    each_line(text, |i, j| {
        n += 1;
        let s = |k: &str| j.opt(k).and_then(Json::as_str).unwrap_or("");
        let f = |k: &str| j.opt(k).and_then(num).unwrap_or(f64::NAN);
        let b = |k: &str| j.opt(k).and_then(Json::as_bool).unwrap_or(false);
        let fj = j.opt("font").unwrap_or(&Json::Null);
        let font = FontKey {
            family: fj.opt("family").and_then(Json::as_str).unwrap_or("").into(),
            size: fj.opt("size").and_then(num).unwrap_or(16.0),
            weight: fj.opt("weight").and_then(num).unwrap_or(400.0),
        };
        let inline = spans(s("setting"));
        let options = LabelOptions {
            markup: match s("markup") {
                "emphasis" => Markup::Emphasis,
                "markdown" => Markup::Markdown,
                _ => Markup::Plain,
            },
            style: f("style") as u32,
            keep_words: b("keepWords"),
            inline: inline.as_ref(),
        };
        let label = layout_label(s("raw"), &font, f("maxWidth"), &m, options);
        let attrs = attrs_of(j.opt("attrs").unwrap_or(&Json::Null));
        let mut w = SvgWriter::new();
        w.open("g", &[]);
        let anchor = b("inAnchor");
        if anchor {
            w.open("a", &[("href", "#z".into())]);
        }
        w.label(&label, 10.5, -3.25, &attrs);
        if anchor {
            w.close();
        }
        w.close();
        let svg = w.finish();
        let baselines_ok = match (&label.baselines, j.opt("baselines")) {
            (None, None | Some(Json::Null)) => true,
            (Some(g), Some(Json::Arr(w))) => {
                g.len() == w.len()
                    && g.iter()
                        .zip(w)
                        .all(|(a, b)| num(b).is_some_and(|b| same(*a, b)))
            }
            _ => false,
        };
        if svg != s("svg")
            || !same(label.width, f("width"))
            || !same(label.height, f("height"))
            || !baselines_ok
        {
            bad.push(format!(
                "{file}:{i} {:?} ({} {}):\n  got  {} {} {:?} {svg}\n  want {} {} {:?} {}",
                s("raw"),
                s("setting"),
                s("markup"),
                label.width,
                label.height,
                label.baselines,
                f("width"),
                f("height"),
                j.opt("baselines"),
                s("svg")
            ));
        }
    });
    (n, bad)
}

#[test]
fn labels_match_mermaid_13() {
    run("labels", replay);
}
