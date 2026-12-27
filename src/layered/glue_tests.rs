//! The `layered` glue against Mermaid 12.4.1, without the engine:
//!
//! ```sh
//! LAYERED_CASES=/path/cases.json LAYERED_ORACLE=/path/oracle-dir \
//!   cargo test --release --lib layered::glue_tests -- --nocapture
//! ```
//!
//! `cases.json` holds, per corpus case, the source and the `{graph, model}`
//! the JS engine received and returned. Each case is rendered with the
//! recorded model standing in for the engine; the graph handed to it must be
//! the recorded one, and the SVG must be `<oracle-dir>/<key>.svg` (Mermaid's,
//! for `<key>.mmd`). `LAYERED_OUT=dir` writes oxmaid's SVGs there, and
//! `LAYERED_ENGINE=1` runs the engine instead of replaying the models.

use std::collections::HashMap;

use super::*;
use crate::elk::json::Json;

fn num(v: f64) -> Json {
    Json::Num(v)
}

fn obj(members: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::TB => "TB",
        Dir::BT => "BT",
        Dir::LR => "LR",
        Dir::RL => "RL",
    }
}

/// The graph as the JS engine saw it, keys in their insertion order.
fn graph_json(g: &LayoutGraph) -> Json {
    let nodes = g
        .nodes
        .iter()
        .map(|n| {
            let mut m = vec![
                ("id", Json::Str(n.id.clone())),
                ("width", num(n.width)),
                ("height", num(n.height)),
            ];
            if let Some(p) = &n.parent {
                m.push(("parent", Json::Str(p.clone())));
            }
            if let Some(s) = n.span {
                m.push(("span", num(s)));
            }
            obj(m)
        })
        .collect();
    let edges = g
        .edges
        .iter()
        .map(|e| {
            let mut m = vec![
                ("id", Json::Str(e.id.clone())),
                ("source", Json::Str(e.source.clone())),
                ("target", Json::Str(e.target.clone())),
                ("minLen", num(e.min_len)),
            ];
            if let Some((w, h)) = e.label {
                m.push(("label", obj(vec![("width", num(w)), ("height", num(h))])));
            }
            obj(m)
        })
        .collect();
    let groups = g
        .groups
        .iter()
        .map(|gr| {
            let mut m = vec![
                ("id", Json::Str(gr.id.clone())),
                (
                    "padding",
                    obj(vec![
                        ("top", num(gr.padding.top)),
                        ("right", num(gr.padding.right)),
                        ("bottom", num(gr.padding.bottom)),
                        ("left", num(gr.padding.left)),
                    ]),
                ),
            ];
            if let Some(p) = &gr.parent {
                m.push(("parent", Json::Str(p.clone())));
            }
            if let Some(d) = gr.direction {
                m.push(("direction", Json::Str(dir_name(d).into())));
            }
            if let Some((w, h)) = gr.title {
                m.push(("title", obj(vec![("width", num(w)), ("height", num(h))])));
            }
            obj(m)
        })
        .collect();
    let mut m = vec![
        ("direction", Json::Str(dir_name(g.direction).into())),
        ("nodes", Json::Arr(nodes)),
        ("edges", Json::Arr(edges)),
        ("groups", Json::Arr(groups)),
        (
            "spacing",
            obj(vec![
                ("node", num(g.spacing.0)),
                ("rank", num(g.spacing.1)),
                ("edge", num(g.spacing.2)),
            ]),
        ),
    ];
    if let Some(p) = g.diagram_padding {
        m.push(("diagramPadding", num(p)));
    }
    if let Some(r) = g.routing {
        let r = match r {
            Routing::Curved => "curved",
            Routing::Stepped => "stepped",
            Routing::Straight => "straight",
        };
        m.push(("routing", Json::Str(r.into())));
    }
    if let Some(h) = g.head_room {
        m.push(("headRoom", num(h)));
    }
    obj(m)
}

fn f(j: &Json, k: &str) -> f64 {
    j.get(k).and_then(Json::as_f64).unwrap_or(f64::NAN)
}

fn side(s: Option<&str>) -> Side {
    match s {
        Some("top") => Side::Top,
        Some("right") => Side::Right,
        Some("left") => Side::Left,
        _ => Side::Bottom,
    }
}

fn parse_dir(s: Option<&str>) -> Dir {
    match s {
        Some("BT") => Dir::BT,
        Some("LR") => Dir::LR,
        Some("RL") => Dir::RL,
        _ => Dir::TB,
    }
}

fn model_from(j: &Json) -> LayoutModel {
    let bx = |b: &Json| ModelBox {
        x: f(b, "x"),
        y: f(b, "y"),
        width: f(b, "width"),
        height: f(b, "height"),
    };
    let entries = |k: &str| j.get(k).map(Json::as_arr).unwrap_or(&[]);
    let key = |e: &Json| e.as_arr()[0].as_str().unwrap().to_string();
    LayoutModel {
        width: f(j, "width"),
        height: f(j, "height"),
        direction: parse_dir(j.get("direction").and_then(Json::as_str)),
        nodes: entries("nodes")
            .iter()
            .map(|e| (key(e), bx(&e.as_arr()[1])))
            .collect(),
        edges: entries("edges")
            .iter()
            .map(|e| {
                let v = &e.as_arr()[1];
                let ports = v.get("ports");
                let port = |k: &str| side(ports.and_then(|p| p.get(k)).and_then(Json::as_str));
                (
                    key(e),
                    ModelEdge {
                        points: v
                            .get("points")
                            .map(Json::as_arr)
                            .unwrap_or(&[])
                            .iter()
                            .map(|p| RoutePoint {
                                x: f(p, "x"),
                                y: f(p, "y"),
                                h: p.get("axis").and_then(Json::as_str) == Some("h"),
                            })
                            .collect(),
                        label: v.get("label").map(|l| (f(l, "x"), f(l, "y"))),
                        ports: (port("source"), port("target")),
                    },
                )
            })
            .collect(),
        groups: entries("groups")
            .iter()
            .map(|e| {
                let v = &e.as_arr()[1];
                let t = v.get("title");
                (
                    key(e),
                    ModelGroup {
                        bbox: bx(v),
                        title: t.map_or((f64::NAN, f64::NAN), |t| (f(t, "x"), f(t, "y"))),
                    },
                )
            })
            .collect(),
    }
}

const SEED: &str = "%%{init: {\"handDrawnSeed\": 1}}%%\n";

#[test]
fn layered_glue_matches_mermaid() {
    let (Ok(cases), Ok(oracle)) = (
        std::env::var("LAYERED_CASES"),
        std::env::var("LAYERED_ORACLE"),
    ) else {
        return;
    };
    let out = std::env::var("LAYERED_OUT").ok();
    let filter = std::env::var("LAYERED_CASE").ok();
    let text = std::fs::read_to_string(cases).unwrap();
    let json = Json::parse(&text).unwrap();
    let recorded: HashMap<&str, &Json> = json
        .as_arr()
        .iter()
        .map(|c| {
            (
                c.get("src").and_then(Json::as_str).unwrap(),
                &c.get("calls").unwrap().as_arr()[0],
            )
        })
        .collect();
    let mut keys: Vec<String> = std::fs::read_dir(&oracle)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().to_string();
            name.strip_suffix(".mmd").map(str::to_string)
        })
        .collect();
    keys.sort();
    // per type: cases, graph ok, svg ok
    let mut summary: std::collections::BTreeMap<String, [usize; 3]> = Default::default();
    let options = crate::RenderOptions {
        id_prefix: "d".into(),
        ..crate::RenderOptions::mermaid12()
    };
    for key in keys {
        if filter
            .as_ref()
            .is_some_and(|f| !f.split(',').any(|f| f == key))
        {
            continue;
        }
        let src = std::fs::read_to_string(format!("{oracle}/{key}.mmd")).unwrap();
        let expected = std::fs::read_to_string(format!("{oracle}/{key}.svg")).unwrap();
        let base = src.replacen(SEED, "", 1);
        let ty = key.rsplit_once('-').unwrap().0.to_string();
        let counts = summary.entry(ty).or_default();
        counts[0] += 1;
        let Some(call) = recorded.get(base.as_str()) else {
            println!("{key}: no recorded call");
            continue;
        };
        let model = model_from(call.get("model").unwrap());
        let theirs = call.get("graph").unwrap().clone();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
        let seen2 = seen.clone();
        // `LAYERED_ENGINE=1`: the port's engine, not the recorded model.
        let real = std::env::var_os("LAYERED_ENGINE").is_some();
        mermaid::ENGINE.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |g: &LayoutGraph| {
                *seen2.borrow_mut() = Some(graph_json(g));
                if real {
                    super::layered(g)
                } else {
                    Ok(model.clone())
                }
            }))
        });
        let svg = std::panic::catch_unwind(|| crate::render_with(&src, &options));
        mermaid::ENGINE.with(|e| *e.borrow_mut() = None);
        let svg = match svg {
            Ok(Ok(svg)) => svg,
            Ok(Err(e)) => {
                println!("{key}: error {e}");
                continue;
            }
            Err(_) => {
                println!("{key}: panic");
                continue;
            }
        };
        let ours = seen.borrow_mut().take();
        match &ours {
            Some(g) if *g == theirs => counts[1] += 1,
            Some(g) => println!("{key}: graph\n  ours   {g}\n  theirs {theirs}"),
            None => println!("{key}: engine not called"),
        }
        if svg == expected {
            counts[2] += 1;
        } else {
            let at = svg
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(svg.len().min(expected.len()));
            let from = at.saturating_sub(60);
            let show = |s: &str| {
                s.get(from..(at + 100).min(s.len()))
                    .unwrap_or("")
                    .to_string()
            };
            println!(
                "{key}: svg differs at {at}\n  ours   {}\n  theirs {}",
                show(&svg),
                show(&expected)
            );
        }
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(format!("{dir}/{key}.svg"), &svg).unwrap();
        }
    }
    for (ty, [n, g, s]) in summary {
        println!("{ty}: {n} cases, graph {g}, svg {s}");
    }
}
