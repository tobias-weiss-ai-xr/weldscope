use wasm_bindgen::prelude::*;

/// Build the per-seam quality record from a browser run.
///
/// `sim_json` is the SimConfig recipe used for the run (it carries the
/// optional `physics` block and the expected `defects` windows);
/// `profiles` is the row-major output of `process_run` (one depth profile per
/// A-scan). Returns the JSON document described in `docs/seam-report.md`.
#[wasm_bindgen]
pub fn seam_report_json(sim_json: &str, profiles: &[f32]) -> String {
    // shortcut: stub until the campaign's REPORT-CRATE task lands
    let _ = (sim_json, profiles);
    "null".to_string()
}
