use detect::{analyse, DetectConfig, DetectResult};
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
/// found. The analysis runs with the default `DetectConfig`. Never panics:
/// invalid or empty input yields the `NOK` result with null step and gap.
#[wasm_bindgen]
pub fn detect_result_json(points_json: &str) -> String {
    match parse_points(points_json) {
        Some(points) if !points.is_empty() => {
            to_json(&analyse(&points, &DetectConfig::default()))
        }
        _ => to_json(&DetectResult::missing()),
    }
}

/// `[[x_um, z_um], ...]` -> `[(x_um, z_um)]`; `None` on any parse error.
/// Extra coordinates of a point are ignored, points without two numbers are
/// dropped, so one malformed entry does not lose the whole scan.
fn parse_points(points_json: &str) -> Option<Vec<(f32, f32)>> {
    let raw: Vec<Vec<f32>> = serde_json::from_str(points_json).ok()?;
    let mut points = Vec::with_capacity(raw.len());
    for point in raw {
        if point.len() >= 2 {
            points.push((point[0], point[1]));
        }
    }
    Some(points)
}

/// Serialise a result; the fallback is only reachable if serde_json itself
/// failed, and is a valid `NOK` document so the page never breaks.
fn to_json(result: &DetectResult) -> String {
    serde_json::to_string(result).unwrap_or_else(|_| {
        r#"{"step_um":null,"gap_um":null,"tilt_deg":0.0,"focus_offset_um":0.0,"verdict":"NOK"}"#
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(json: &str) -> serde_json::Value {
        serde_json::from_str(json).expect("the binding always returns valid JSON")
    }

    #[test]
    fn a_good_profile_gives_upper_case_ok() {
        let mut points = String::from("[");
        for i in 0..=200u32 {
            if i > 0 {
                points.push(',');
            }
            // 800 um step down at x = 1000 um
            let z = if i < 100 { 800.0 } else { 0.0 };
            points.push_str(&format!("[{},{}]", i * 10, z));
        }
        points.push(']');
        let doc = doc(&detect_result_json(&points));
        assert_eq!(doc["verdict"], "OK");
        assert!((doc["step_um"].as_f64().unwrap() - 800.0).abs() < 10.0);
        assert!(doc["gap_um"].is_null());
        assert!(doc["tilt_deg"].as_f64().unwrap().abs() < 0.5);
        assert!(doc["focus_offset_um"].as_f64().unwrap().abs() < 10.0);
    }

    #[test]
    fn bad_or_empty_input_is_nok_without_panicking() {
        for input in [
            "",
            "[]",
            "not json",
            "{}",
            "[[1,2],[3]]",
            "[[null,2]]",
            "[[1,2,3],[4,5,6],[7,8,9],[10,11,12]]",
        ] {
            let doc = doc(&detect_result_json(input));
            assert_eq!(doc["verdict"], "NOK", "{input}");
            assert!(doc["step_um"].is_null(), "{input}");
            assert!(doc["gap_um"].is_null(), "{input}");
        }
    }
}
