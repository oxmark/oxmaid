//! The port against rough.js 4.6.6 (`tests/fixtures/rough.json`, written by
//! `tools/conformance/rough/vectors.mjs`).

use super::*;
use crate::elk::json::Json;

fn options(name: &str) -> Options {
    let base = Options {
        fill: true,
        ..Options::default()
    };
    match name {
        "classic" => Options::mermaid_classic(1.3, 1),
        "hand" => Options::mermaid_node(1.3, 1),
        "hand-seed-42" => Options::mermaid_node(2.0, 42),
        "rough-2" => Options {
            roughness: 2.0,
            seed: 7,
            ..base
        },
        "cross-hatch" => Options {
            roughness: 0.7,
            fill_style: FillStyle::CrossHatch,
            seed: 3,
            fill_weight: 2.0,
            hachure_gap: 6.0,
            ..base
        },
        "solid-rough" => Options {
            roughness: 0.7,
            fill_style: FillStyle::Solid,
            seed: 5,
            ..base
        },
        "no-fill" => Options {
            seed: 9,
            ..Options::default()
        },
        "single-stroke" => Options {
            seed: 11,
            disable_multi_stroke: true,
            preserve_vertices: true,
            ..base
        },
        other => panic!("unknown options {other}"),
    }
}

fn points(v: &Json) -> Vec<Point> {
    v.as_arr()
        .iter()
        .map(|p| {
            [
                p.as_arr()[0].as_f64().unwrap(),
                p.as_arr()[1].as_f64().unwrap(),
            ]
        })
        .collect()
}

fn draw(shape: &str, args: &[Json], o: &Options) -> Drawable {
    let n = |i: usize| args[i].as_f64().unwrap();
    match shape {
        "line" => line(n(0), n(1), n(2), n(3), o),
        "rectangle" => rectangle(n(0), n(1), n(2), n(3), o),
        "polygon" => polygon(&points(&args[0]), o),
        "ellipse" => ellipse(n(0), n(1), n(2), n(3), o),
        "circle" => circle(n(0), n(1), n(2), o),
        "linearPath" => linear_path_shape(&points(&args[0]), o),
        "curve" => curve_shape(&points(&args[0]), o),
        "arc" => arc_shape(
            n(0),
            n(1),
            n(2),
            n(3),
            n(4),
            n(5),
            args[6].as_bool().unwrap(),
            o,
        ),
        "path" => path(args[0].as_str().unwrap(), o),
        other => panic!("unknown shape {other}"),
    }
}

#[test]
fn matches_rough_js() {
    let fixtures = Json::parse(include_str!("../../tests/fixtures/rough.json")).unwrap();
    let mut failures = Vec::new();
    let cases = fixtures.as_arr();
    for case in cases {
        let name = case.get("options").unwrap().as_str().unwrap();
        let shape = case.get("shape").unwrap().as_str().unwrap();
        let drawable = draw(shape, case.get("args").unwrap().as_arr(), &options(name));
        let expected: Vec<(String, String)> = case
            .get("sets")
            .unwrap()
            .as_arr()
            .iter()
            .map(|s| {
                (
                    s.get("type").unwrap().as_str().unwrap().to_string(),
                    s.get("d").unwrap().as_str().unwrap().to_string(),
                )
            })
            .collect();
        let actual: Vec<(String, String)> = drawable
            .sets
            .iter()
            .map(|s| {
                let kind = match s.kind {
                    SetKind::Path => "path",
                    SetKind::FillPath => "fillPath",
                    SetKind::FillSketch => "fillSketch",
                };
                (kind.to_string(), s.to_path())
            })
            .collect();
        if actual != expected {
            let first = expected
                .iter()
                .zip(&actual)
                .find(|(e, a)| e != a)
                .map(|(e, a)| {
                    let at =
                        e.1.bytes()
                            .zip(a.1.bytes())
                            .position(|(x, y)| x != y)
                            .unwrap_or(0);
                    let from = at.saturating_sub(40);
                    format!(
                        "{} vs {}: rough.js …{}… oxmaid …{}…",
                        e.0,
                        a.0,
                        &e.1[from..(at + 60).min(e.1.len())],
                        &a.1[from..(at + 60).min(a.1.len())]
                    )
                })
                .unwrap_or_else(|| format!("{} sets vs {}", expected.len(), actual.len()));
            failures.push(format!("{name} {shape}: {first}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
