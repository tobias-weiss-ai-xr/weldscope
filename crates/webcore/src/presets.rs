use wasm_bindgen::prelude::*;

/// Built-in sim recipes as a JSON array, embedded at compile time so the
/// static GitHub Pages site needs no fetches outside `web/`:
///
/// ```json
/// [{"name": "<file stem>", "kind": "preset"|"scenario", "json": "<SimConfig recipe>"}]
/// ```
///
/// `preset` = sensor/recipe files from `config/presets/*.json`,
/// `scenario` = welding scenarios from `config/presets/scenarios/*.json`.
///
/// `json` is the recipe file verbatim (a JSON *string* inside the array, so
/// the browser hands it straight to `generate_spectra`/`process_run`/
/// `seam_report_json`). The array is assembled with `serde_json` instead of
/// string concatenation so the embedded recipes are escaped correctly.
///
/// Entries are `(name, kind, json)`; the name is the file stem.
const BUILTIN: &[(&str, &str, &str)] = &[
    (
        "trumpf-visionline-oct-check",
        "preset",
        include_str!("../../../config/presets/trumpf-visionline-oct-check.json"),
    ),
    (
        "literature-generic",
        "preset",
        include_str!("../../../config/presets/literature-generic.json"),
    ),
];

#[wasm_bindgen]
pub fn builtin_presets_json() -> String {
    let entries: Vec<serde_json::Value> = BUILTIN
        .iter()
        .map(|(name, kind, json)| serde_json::json!({ "name": name, "kind": kind, "json": json }))
        .collect();
    serde_json::to_string(&entries).expect("serialising an array of strings cannot fail")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_presets_embed_both_sensor_presets_verbatim() {
        let doc: serde_json::Value =
            serde_json::from_str(&builtin_presets_json()).expect("array of preset objects");
        let arr = doc.as_array().expect("JSON array");
        assert_eq!(arr.len(), BUILTIN.len());
        for (entry, (name, kind, json)) in arr.iter().zip(BUILTIN) {
            assert_eq!(entry["name"], *name);
            assert_eq!(entry["kind"], *kind);
            // verbatim file content: parses as the recipe it embeds
            assert_eq!(entry["json"], *json);
            let cfg: sim::SimConfig = serde_json::from_str(entry["json"].as_str().unwrap())
                .expect("embedded preset parses into SimConfig");
            let physics = cfg
                .physics
                .as_ref()
                .expect("preset carries a physics block");
            assert!(physics.ascan_rate_hz > 0.0);
            assert!(physics.depth_bin_um > 0.0);
            // every defect window lies inside the 256-A-scan demo span
            let span = 256.0 / physics.ascan_rate_hz as f64;
            for &(t0, t1, _) in &cfg.defects {
                assert!(t1 <= span, "{name}: window ends at {t1} s > {span} s");
                assert!(t0 < t1);
            }
        }
        // names are the file stems, without .json
        let names: Vec<&str> = arr.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"trumpf-visionline-oct-check"));
        assert!(names.contains(&"literature-generic"));
    }
}
