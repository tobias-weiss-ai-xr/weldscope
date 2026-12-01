use wasm_bindgen::prelude::*;

/// Reduce a measured height profile to step/gap/tilt/focus numbers.
///
/// `points_json` is a JSON array `[[x_um, z_um], ...]` (lateral scan,
/// monotonic in x). Returns a JSON object:
///
/// ```json
/// {"step_um": 812.5, "gap_um": 291.0, "tilt_deg": 1.4,
///  "focus_offset_um": 12.5, "verdict": "OK"}
/// ```
///
/// `verdict` is `"OK"`, `"ADJUST"` or `"NOK"`; step/gap are `null` when not
/// found. Never panics: invalid or empty input yields the `NOK` result.
#[wasm_bindgen]
pub fn detect_result_json(points_json: &str) -> String {
    // shortcut: stub until the campaign's DETECT-CRATE task lands
    let _ = points_json;
    "null".to_string()
}
