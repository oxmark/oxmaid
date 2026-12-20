//! `shared/src/theme/tint.ts`: "tint and outline" (D909), the theme-table rules of a palette
//! slot's fill and outline.

/// `slotTint(n, weight)`: the rule for the fill of palette slot `n`.
pub(crate) fn slot_tint(n: usize, weight: f64) -> String {
    format!(
        "slot(bkgColorArray, {n}, mix(background, borderColorArray{n}, {}%))",
        crate::v13::core::svg::js_number(weight)
    )
}

/// `slotOutline(n)`: the rule for the outline of palette slot `n`.
pub(crate) fn slot_outline(n: usize) -> String {
    format!("slot(borderColorArray, {n}, nodeBorder)")
}
