//! The marker offset tables of `utils/lineWithOffset.ts`.

/// `markerOffsets`: how far a path end is pulled back for its marker.
pub(crate) fn marker_offsets(arrow_type: &str) -> Option<f64> {
    Some(match arrow_type {
        "aggregation" => 17.25,
        "extension" => 17.25,
        "composition" => 17.25,
        "dependency" => 6.0,
        "lollipop" => 13.5,
        "arrow_point" => 4.0,
        "arrow_barb" => 0.0,
        "arrow_barb_neo" => 5.5,
        _ => return None,
    })
}

/// `markerOffsets2`: the room a marker takes at a path end, for dash arrays.
pub(crate) fn marker_offsets2(arrow_type: &str) -> Option<f64> {
    Some(match arrow_type {
        "arrow_point" => 4.0,
        "arrow_cross" => 12.5,
        "arrow_circle" => 12.5,
        "arrow_open_head" => 4.0,
        "arrow_hollow_circle" => 8.0,
        _ => return None,
    })
}
