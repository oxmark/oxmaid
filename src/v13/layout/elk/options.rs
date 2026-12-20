//! Ports `packages/layout-elk/src/options.ts` (Mermaid 13.0.0): the `elk.*` config keys as ELK
//! layout options, and the presets, as v12 develop maps them.

use crate::v13::core::config::Value;

/// The `elk` config section. Every key is optional; a `null` reads as unset where the TS
/// writes `??`, and as ELK's ignored `"null"` where it forwards the value.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkConfig {
    pub merge_edges: Option<Value>,
    pub node_placement_strategy: Option<Value>,
    pub node_placement_alignment: Option<Value>,
    pub preset: Option<Value>,
    pub straighten_edges: Option<Value>,
    pub layering_strategy: Option<Value>,
    pub layering_layer_bound: Option<Value>,
    pub cycle_breaking_strategy: Option<Value>,
    pub force_node_model_order: Option<Value>,
    pub consider_model_order: Option<Value>,
    pub keep_entry_node_on_top: Option<Value>,
    pub orient_feedback_edges: Option<Value>,
}

impl ElkConfig {
    /// `elkConfigOf`: the section from a resolved config (`ctx.config.elk`), or nothing.
    pub(crate) fn of(config: &crate::v13::core::config::Map) -> ElkConfig {
        match config.get("elk") {
            Some(Value::Obj(m)) => Self::from_section(m),
            _ => ElkConfig::default(),
        }
    }

    /// The section itself.
    pub(crate) fn from_section(m: &crate::v13::core::config::Map) -> ElkConfig {
        let g = |k: &str| m.get(k).cloned();
        ElkConfig {
            merge_edges: g("mergeEdges"),
            node_placement_strategy: g("nodePlacementStrategy"),
            node_placement_alignment: g("nodePlacementAlignment"),
            preset: g("preset"),
            straighten_edges: g("straightenEdges"),
            layering_strategy: g("layeringStrategy"),
            layering_layer_bound: g("layeringLayerBound"),
            cycle_breaking_strategy: g("cycleBreakingStrategy"),
            force_node_model_order: g("forceNodeModelOrder"),
            consider_model_order: g("considerModelOrder"),
            keep_entry_node_on_top: g("keepEntryNodeOnTop"),
            orient_feedback_edges: g("orientFeedbackEdges"),
        }
    }
}

/// A preset: the layout choices it supplies when the author leaves them unset.
pub(crate) struct ElkPreset {
    pub layering: &'static str,
    pub placement: &'static str,
    pub container_placement: &'static str,
    pub alignment: &'static str,
    pub cycle_breaking: &'static str,
}

/// v12 develop's presets (`ELK_PRESETS`).
const ELK_PRESETS: [(&str, ElkPreset); 4] = [
    (
        "default",
        ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "BRANDES_KOEPF",
            container_placement: "BRANDES_KOEPF",
            alignment: "BALANCED",
            cycle_breaking: "DEPTH_FIRST",
        },
    ),
    (
        "legacy",
        ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "BRANDES_KOEPF",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "GREEDY",
        },
    ),
    (
        "modelOrder",
        ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "NETWORK_SIMPLEX",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "GREEDY_MODEL_ORDER",
        },
    ),
    (
        "depthFirst",
        ElkPreset {
            layering: "NETWORK_SIMPLEX",
            placement: "NETWORK_SIMPLEX",
            container_placement: "BRANDES_KOEPF",
            alignment: "NONE",
            cycle_breaking: "DEPTH_FIRST",
        },
    ),
];

/// `resolveElkPreset`: the preset `name` names (`Object.hasOwn`), else `default`.
pub(crate) fn resolve_elk_preset(name: Option<&Value>) -> &'static ElkPreset {
    let key = match name {
        Some(Value::Str(s)) => s.as_str(),
        // `hasOwn` reads any other value as its string, which names no preset.
        _ => "default",
    };
    ELK_PRESETS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(&ELK_PRESETS[0].1, |(_, p)| p)
}

/// An option value as ELK's string (`String(value)`), or `None` when unset (`undefined`).
pub(crate) type Opt = Option<String>;

fn js(v: &Option<Value>) -> Opt {
    match v {
        None => None,
        // `String(null)`: ELK's importer ignores it.
        Some(v) => Some(v.js_string().unwrap_or_else(|| {
            match v {
                Value::Arr(a) => a
                    .iter()
                    .map(|x| {
                        x.js_string().map_or(String::new(), |s| {
                            if matches!(x, Value::Null) {
                                String::new()
                            } else {
                                s
                            }
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(","),
                _ => "[object Object]".into(),
            }
        })),
    }
}

/// `x ?? fallback`: `null` and `undefined` take the fallback.
fn or(v: &Option<Value>, fallback: &str) -> Opt {
    match v {
        None | Some(Value::Null) => Some(fallback.to_string()),
        _ => js(v),
    }
}

/// `rootOptions`: the root's `elk.*` options, unset ones left out, in the TS order.
pub(crate) fn root_options(elk: &ElkConfig) -> [(&'static str, Opt); 8] {
    let preset = resolve_elk_preset(elk.preset.as_ref());
    [
        (
            "elk.layered.nodePlacement.strategy",
            or(&elk.node_placement_strategy, preset.placement),
        ),
        (
            "elk.layered.nodePlacement.bk.fixedAlignment",
            or(&elk.node_placement_alignment, preset.alignment),
        ),
        ("elk.layered.mergeEdges", js(&elk.merge_edges)),
        (
            "elk.layered.crossingMinimization.forceNodeModelOrder",
            js(&elk.force_node_model_order),
        ),
        (
            "elk.layered.considerModelOrder.strategy",
            js(&elk.consider_model_order),
        ),
        (
            "elk.layered.cycleBreaking.strategy",
            or(&elk.cycle_breaking_strategy, preset.cycle_breaking),
        ),
        (
            "elk.layered.layering.strategy",
            or(&elk.layering_strategy, preset.layering),
        ),
        (
            "elk.layered.layering.coffmanGraham.layerBound",
            js(&elk.layering_layer_bound),
        ),
    ]
}

/// `groupOptions`: a group's `elk.*` options. `MODEL_ORDER` cycle breaking is left off a
/// group ELK lays out with its parent (`separate` false).
pub(crate) fn group_options(elk: &ElkConfig, separate: bool) -> [(&'static str, Opt); 4] {
    let preset = resolve_elk_preset(elk.preset.as_ref());
    let cycle_breaking = or(&elk.cycle_breaking_strategy, preset.cycle_breaking);
    [
        ("elk.layered.mergeEdges", js(&elk.merge_edges)),
        (
            "elk.layered.nodePlacement.bk.fixedAlignment",
            or(&elk.node_placement_alignment, preset.alignment),
        ),
        (
            "elk.layered.nodePlacement.strategy",
            or(&elk.node_placement_strategy, preset.container_placement),
        ),
        (
            "elk.layered.cycleBreaking.strategy",
            if cycle_breaking.as_deref() == Some("MODEL_ORDER") && !separate {
                None
            } else {
                cycle_breaking
            },
        ),
    ]
}
