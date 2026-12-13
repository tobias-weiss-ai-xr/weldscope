//! Per-seam quality record: the wasm entry point into `crates/report`.
//!
//! JSON contract (full schema in `docs/seam-report.md`):
//!
//! * **input** `seam_report_json(sim_json, profiles)`:
//!   `sim_json` — the recipe document (SimConfig plus the optional
//!   `physics` block and the expected `defects` windows), the same string the
//!   demo passes to `generate_spectra`/`process_run`;
//!   `profiles` — the row-major `process_run` output, one depth profile per
//!   A-scan, `depth_bins` values each.
//! * **output** — the pretty seam-report document (statistics in µm or bins,
//!   defect events in ms, verdict, 16-hex-digit `record_hash`), or
//!   `{"error": "..."}` when the input cannot be interpreted. It never
//!   panics: the browser gets a JSON object either way.
//!
//! ```json
//! {"schema_version": 1, "seam_id": "seam-7", "n_ascans": 256,
//!  "duration_ms": 3.2, "depth_um": {"min": 240.0, "p05": 291.0, ...},
//!  "defects": [{"kind": "incomplete", "start_ms": 18.0, "end_ms": 30.0,
//!               "expected": true}],
//!  "verdict": {"value": "nok", "reason": "defects found: incomplete"},
//!  "record_hash": "0123456789abcdef"}
//! ```

use core::{SdOct, PAD_LEN, SPEC_BINS};
use report::SeamInput;
use sim::{Defect, SimConfig};
use wasm_bindgen::prelude::*;

/// Legacy A-scan rate for recipes without a `physics` block (80 kHz).
const LEGACY_ASCAN_RATE_HZ: f32 = 80_000.0;
/// Without `physics.depth_bin_um` the depths stay in bins (1 bin = 1 unit).
const LEGACY_DEPTH_BIN_UM: f32 = 1.0;
/// Background pedestal, mirrors `process_run` in `crates/webcore/src/lib.rs`.
const BG_LEVEL: f32 = 50.0;

/// Build the per-seam quality record from a browser run.
///
/// `sim_json` is the SimConfig recipe used for the run (it carries the
/// optional `physics` block and the expected `defects` windows);
/// `profiles` is the row-major output of `process_run` (one depth profile per
/// A-scan). Returns the JSON document described in `docs/seam-report.md`.
#[wasm_bindgen]
pub fn seam_report_json(sim_json: &str, profiles: &[f32]) -> String {
    match seam_report(sim_json, profiles) {
        Ok(document) => document,
        Err(message) => serde_json::json!({ "error": message }).to_string(),
    }
}

fn seam_report(sim_json: &str, profiles: &[f32]) -> Result<String, String> {
    // Parse twice: once generically (to read the optional physics block, which
    // SimConfig may not know about) and once as the recipe itself.
    let raw: serde_json::Value =
        serde_json::from_str(sim_json).map_err(|e| format!("invalid recipe json: {e}"))?;
    let cfg: SimConfig = serde_json::from_value(raw.clone())
        .map_err(|e| format!("recipe is not a SimConfig: {e}"))?;
    let physics = raw.get("physics").filter(|p| p.is_object());
    let number = |key: &str| physics.and_then(|p| p.get(key)).and_then(|v| v.as_f64());
    let depth_bin_um = number("depth_bin_um").unwrap_or(f64::from(LEGACY_DEPTH_BIN_UM)) as f32;
    let ascan_rate_hz = number("ascan_rate_hz").unwrap_or(f64::from(LEGACY_ASCAN_RATE_HZ)) as f32;

    // Same processing chain as `process_run`: the profile width is what the
    // demo and the wire format agree on.
    let oct = SdOct::new(SPEC_BINS, PAD_LEN, vec![BG_LEVEL; SPEC_BINS]);
    let width = oct.depth_bins;
    if profiles.len() % width != 0 {
        return Err(format!(
            "profiles length {} is not a multiple of the profile width {}",
            profiles.len(),
            width
        ));
    }

    // One keyhole depth per A-scan, in µm (bins without a physics block).
    // "No peak found" reads as depth 0: no keyhole, i.e. incomplete.
    let depth_um: Vec<f32> = profiles
        .chunks_exact(width)
        .map(|scan| oct.peak_depth(scan, 0, width).unwrap_or(0.0) * depth_bin_um)
        .collect();

    // The recipe's own defect windows become the expected events; a "none"
    // window injects nothing, so it is not a defect.
    let expected: Vec<(f64, f64, String)> = cfg
        .defects
        .iter()
        .filter(|(_, _, kind)| !matches!(kind, Defect::None))
        .map(|&(start_s, end_s, kind)| (start_s, end_s, kind_name(kind)))
        .collect();

    let input = SeamInput {
        recipe: sim_json,
        ascan_rate_hz,
        depth_um: &depth_um,
        expected: &expected,
        // the browser stamps the document with its own clock
        started_unix_s: 0,
    };
    let seam_id = format!("seam-{}", cfg.seed);
    Ok(report::build(&seam_id, &input).to_json())
}

/// Defect kinds are snake_case in the recipe, so reuse sim's serde mapping
/// instead of duplicating the names here.
fn kind_name(kind: Defect) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{kind:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::KeyholeModel;

    /// A complete recipe: `defects` is the JSON array text, `extra` any extra
    /// top-level members (e.g. the physics block).
    fn recipe_with(defects: &str, extra: &str) -> String {
        format!(
            "{{\"seed\":7,\"noise_amp\":4.0,\"dc_level\":50.0,\"peak_amp\":120.0,\
             \"peak_width_bins\":4.0,\"depth0_bins\":300.0,\"osc_amp_bins\":10.0,\
             \"osc_hz\":120.0,\"defects\":{defects}{extra}}}"
        )
    }

    /// The reference-like recipe with one incomplete window.
    fn recipe(extra: &str) -> String {
        recipe_with("[[0.0,0.0005,\"incomplete\"]]", extra)
    }

    /// The real pipeline output for `n` A-scans (spectra -> depth profiles),
    /// i.e. exactly what `process_run` hands to the browser.
    fn run_profiles(sim_json: &str, n: usize) -> Vec<f32> {
        let cfg: SimConfig = serde_json::from_str(sim_json).unwrap();
        let mut model = KeyholeModel::new(cfg);
        let mut oct = SdOct::new(SPEC_BINS, PAD_LEN, vec![BG_LEVEL; SPEC_BINS]);
        let mut profiles = Vec::with_capacity(n * oct.depth_bins);
        for _ in 0..n {
            let spec = model.advance();
            let mut profile = vec![0.0; oct.depth_bins];
            oct.process(&spec, &mut profile);
            profiles.extend_from_slice(&profile);
        }
        profiles
    }

    #[test]
    fn legacy_recipe_reports_bins_and_80khz() {
        let json = recipe("");
        let profiles = run_profiles(&json, 128);
        let doc = seam_report_json(&json, &profiles);
        let v: serde_json::Value = serde_json::from_str(&doc).expect("json document");
        assert!(v.get("error").is_none(), "{doc}");
        assert_eq!(v["schema_version"], 1);
        assert_eq!(v["seam_id"], "seam-7");
        assert_eq!(v["n_ascans"], 128);
        assert_eq!(v["ascan_rate_hz"], 80_000.0);
        assert_eq!(v["duration_ms"], 1.6); // 128 / 80 kHz * 1000
        assert_eq!(v["started_unix_s"], 0);
        assert_eq!(v["recipe"], json);
        // no physics block: depths stay in bins, nominal depth 300
        let median = v["depth_um"]["median"].as_f64().expect("median");
        assert!((240.0..=320.0).contains(&median), "median {median}");
        // the recipe's incomplete window is the first (expected) event
        let first = &v["defects"][0];
        assert_eq!(first["kind"], "incomplete");
        assert_eq!(first["start_ms"], 0.0);
        assert_eq!(first["end_ms"], 0.5);
        assert_eq!(first["expected"], true);
        assert_eq!(v["verdict"]["value"], "nok");
        let hash = v["record_hash"].as_str().expect("hash");
        assert_eq!(hash.len(), 16);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn physics_block_converts_bins_to_micrometres() {
        // The scale check needs a defect-free run: at 250 kHz the shared
        // [0, 0.5 ms] window would cover almost all 128 A-scans (0-125) and
        // drag the median into the defect band instead of proving the um scale.
        let json = recipe_with(
            "[]",
            ",\"physics\":{\"name\":\"coaxial-vd50\",\"source\":\"x\",\
              \"ascan_rate_hz\":250000.0,\"depth_bin_um\":2.0}",
        );
        let profiles = run_profiles(&json, 128);
        let doc = seam_report_json(&json, &profiles);
        let v: serde_json::Value = serde_json::from_str(&doc).expect("json document");
        assert!(v.get("error").is_none(), "{doc}");
        assert_eq!(v["ascan_rate_hz"], 250_000.0);
        assert_eq!(v["duration_ms"], 0.512); // 128 / 250 kHz * 1000
        let median = v["depth_um"]["median"].as_f64().expect("median");
        assert!((480.0..=640.0).contains(&median), "median {median}");
        // a different scale/rate must change the record hash
        let legacy = seam_report_json(&recipe(""), &profiles);
        let other: serde_json::Value = serde_json::from_str(&legacy).unwrap();
        assert_ne!(v["record_hash"], other["record_hash"]);
    }

    #[test]
    fn broken_input_returns_an_error_object_instead_of_panicking() {
        let err = seam_report_json("not json", &[0.0; 1024]);
        let v: serde_json::Value = serde_json::from_str(&err).expect("json object");
        assert!(v.get("error").is_some(), "{err}");
        // profiles that are not whole A-scans
        let short = seam_report_json(&recipe(""), &[0.0; 1000]);
        let v: serde_json::Value = serde_json::from_str(&short).expect("json object");
        assert!(v.get("error").is_some(), "{short}");
        // a missing SimConfig field
        let bad = seam_report_json("{\"seed\":1}", &[]);
        let v: serde_json::Value = serde_json::from_str(&bad).expect("json object");
        assert!(v.get("error").is_some(), "{bad}");
        // empty run of a defect-free recipe: valid, not an error
        let clean = recipe_with("[]", "");
        let empty = seam_report_json(&clean, &[]);
        let v: serde_json::Value = serde_json::from_str(&empty).expect("json object");
        assert!(v.get("error").is_none(), "{empty}");
        assert_eq!(v["n_ascans"], 0);
        assert_eq!(v["verdict"]["value"], "ok");
    }

    #[test]
    fn the_same_run_produces_the_same_document() {
        let json = recipe("");
        let profiles = run_profiles(&json, 64);
        let a = seam_report_json(&json, &profiles);
        let b = seam_report_json(&json, &profiles);
        assert_eq!(a, b);
        let v: serde_json::Value = serde_json::from_str(&a).unwrap();
        assert_eq!(v["n_ascans"], 64);
    }
}
