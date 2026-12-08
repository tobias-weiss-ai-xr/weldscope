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
/// Presets come first, scenarios after them.
///
/// `json` is the recipe file verbatim (a JSON *string* inside the array, so
/// the browser hands it straight to `generate_spectra`/`process_run`/
/// `seam_report_json`). The array is assembled with `serde_json` instead of
/// string concatenation so the embedded recipes are escaped correctly.
///
/// Entries are `(name, kind, json)`; the name is the file stem.
const BUILTIN: &[(&str, &str, &str)] = &[
    (
        "coaxial-oct-250khz",
        "preset",
        include_str!("../../../config/presets/coaxial-oct-250khz.json"),
    ),
    (
        "literature-generic",
        "preset",
        include_str!("../../../config/presets/literature-generic.json"),
    ),
    (
        "hairpin",
        "scenario",
        include_str!("../../../config/presets/scenarios/hairpin.json"),
    ),
    (
        "busbar",
        "scenario",
        include_str!("../../../config/presets/scenarios/busbar.json"),
    ),
    (
        "battery-tab",
        "scenario",
        include_str!("../../../config/presets/scenarios/battery-tab.json"),
    ),
    (
        "dc-connector",
        "scenario",
        include_str!("../../../config/presets/scenarios/dc-connector.json"),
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
        assert!(names.contains(&"coaxial-oct-250khz"));
        assert!(names.contains(&"literature-generic"));
    }

    #[test]
    fn builtin_presets_embed_the_scenarios_after_the_presets() {
        let doc: serde_json::Value =
            serde_json::from_str(&builtin_presets_json()).expect("array of preset objects");
        let arr = doc.as_array().expect("JSON array");
        let kinds: Vec<&str> = arr.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        // presets first, then scenarios, nothing mixed in between
        let first = kinds
            .iter()
            .position(|k| *k == "scenario")
            .expect("a scenario entry");
        assert!(kinds[..first].iter().all(|k| *k == "preset"), "{kinds:?}");
        assert!(kinds[first..].iter().all(|k| *k == "scenario"), "{kinds:?}");
        assert_eq!(kinds.len(), BUILTIN.len());

        let names: Vec<&str> = arr.iter().map(|e| e["name"].as_str().unwrap()).collect();
        for name in ["hairpin", "busbar", "battery-tab", "dc-connector"] {
            assert!(names.contains(&name), "{name} not embedded: {names:?}");
        }
        // each scenario is the file verbatim and carries its metadata keys
        for entry in arr.iter().filter(|e| e["kind"] == "scenario") {
            let name = entry["name"].as_str().unwrap();
            let cfg: sim::SimConfig =
                serde_json::from_str(entry["json"].as_str().unwrap()).expect("scenario parses");
            let meta: serde_json::Value =
                serde_json::from_str(entry["json"].as_str().unwrap()).expect("scenario as JSON");
            assert_eq!(meta["name"], name, "scenario name must be the file stem");
            assert!(meta["material"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(meta["application"].as_str().is_some_and(|s| !s.is_empty()));
            let expected = meta["expected"].as_array().expect("'expected' list");
            assert!(!expected.is_empty());
            // every expected kind is really injected by the recipe
            for kind in expected {
                assert!(
                    cfg.defects
                        .iter()
                        .any(|&(_, _, k)| format!("{k:?}")
                            .eq_ignore_ascii_case(kind.as_str().unwrap())),
                    "{name}: expected {kind} is not injected"
                );
            }
            // the scenario inherits the reference time base
            assert_eq!(
                cfg.physics
                    .as_ref()
                    .expect("scenario physics")
                    .ascan_rate_hz,
                250_000.0,
                "{name}"
            );
        }
    }
}
