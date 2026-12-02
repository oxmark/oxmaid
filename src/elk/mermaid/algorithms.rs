//! `algorithms.ts`: the ELK algorithms selectable as `layout: <name>`, in
//! addition to the plain `elk` name which maps to `elk.layered`.

pub(crate) const ELK_ALGORITHMS: [&str; 6] = [
    "elk.stress",
    "elk.force",
    "elk.mrtree",
    "elk.sporeOverlap",
    "elk.box",
    "elk.rectpacking",
];
