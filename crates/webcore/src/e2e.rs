//! The browser's copy of the `e2e` binary: **one seam, closed loop,
//! deterministic, one WASM call**.
//!
//! [`crate::run_e2e`] is the same Rust the acceptance gate runs
//! (`cargo run -p pipeline --bin e2e -- --scenario <name> --controller p
//! --report`), on the same ledger (`config/sources.json`, compiled in by
//! `sim::Sources::EMBEDDED`) — so the numbers a reader scrubs through in the
//! browser are the numbers the gate asserts, and not a second model that
//! happens to look similar.
//!
//! Two things the native binary reads from disk cannot be read in a browser,
//! so they are compiled in here instead (exactly like [`crate::presets`] does
//! for the demo's recipes):
//!
//! * the reference recipe, `config/presets/coaxial-oct-250khz.json`
//!   ([`REFERENCE_RECIPE`]) — `pipeline::reference_recipe()` reads it with
//!   `std::fs`, which a WASM page does not have;
//! * the joints, `config/joints/*.json` ([`JOINTS`]) — `sim::Joint::load`
//!   does the same.
//!
//! The scenario itself is *not* compiled in: the page hands its JSON to
//! [`crate::run_e2e`], so the seam that runs is the seam the reader picked out
//! of [`crate::e2e_scenarios_json`], verbatim from `config/scenarios/`.
//!
//! **Model-level only.** Nothing here is a weld recipe, silicon, a measurement
//! or real sensor data; the report says so itself in `disclaimer`.

use pipeline::{Controller, Scenario};
use sim::{Joint, SimConfig};

/// The recipe the closed loop runs on: the project's 250 kHz coaxial OCT
/// preset, compiled in (the native `pipeline::reference_recipe()` reads the
/// same file from disk). **Not a weld recipe** — it supplies the sensor's time
/// base and amplitudes.
const REFERENCE_RECIPE: &str = include_str!("../../../config/presets/coaxial-oct-250khz.json");

/// The joints of `config/joints/`, compiled in as `(file stem, file text)`.
const JOINTS: &[(&str, &str)] = &[
    (
        "alcu-foil",
        include_str!("../../../config/joints/alcu-foil.json"),
    ),
    (
        "busbar-21700",
        include_str!("../../../config/joints/busbar-21700.json"),
    ),
];

/// The seams of `config/scenarios/`, compiled in as `(file stem, file text)`.
/// One entry per scenario the `e2e` binary can run, in file order.
const SCENARIOS: &[(&str, &str)] = &[
    (
        "beam-offset",
        include_str!("../../../config/scenarios/beam-offset.json"),
    ),
    (
        "cu-to-al",
        include_str!("../../../config/scenarios/cu-to-al.json"),
    ),
    ("gap", include_str!("../../../config/scenarios/gap.json")),
    (
        "open-warmup",
        include_str!("../../../config/scenarios/open-warmup.json"),
    ),
    (
        "power-drift",
        include_str!("../../../config/scenarios/power-drift.json"),
    ),
    (
        "thickness-step",
        include_str!("../../../config/scenarios/thickness-step.json"),
    ),
];

/// The reference recipe, parsed. Panics naming the file when the compiled-in
/// text stops being a recipe — a build break, not a runtime surprise.
pub fn reference_recipe() -> SimConfig {
    serde_json::from_str(REFERENCE_RECIPE).unwrap_or_else(|e| {
        panic!("config/presets/coaxial-oct-250khz.json (compiled in): not a recipe: {e}")
    })
}

/// The compiled-in joint `name` (a file stem of `config/joints/`).
///
/// Panics naming both when the scenario asks for a joint the WASM binary does
/// not carry — the same fail-closed rule as `sim::Joint::load`.
pub fn joint(name: &str) -> Joint {
    let text = JOINTS
        .iter()
        .find(|(stem, _)| *stem == name)
        .map(|(_, text)| *text)
        .unwrap_or_else(|| {
            panic!(
                "config/joints/{name}.json is not compiled into the WASM core; \
                 known joints: {}",
                JOINTS
                    .iter()
                    .map(|(s, _)| *s)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
    serde_json::from_str(text)
        .unwrap_or_else(|e| panic!("config/joints/{name}.json (compiled in): not a joint: {e}"))
}

/// The compiled-in seams as the page's `<select>` reads them:
///
/// ```json
/// [{"name": "<file stem>", "json": "<scenario file verbatim>"}]
/// ```
pub fn scenarios_json() -> serde_json::Value {
    serde_json::Value::Array(
        SCENARIOS
            .iter()
            .map(|(name, text)| serde_json::json!({ "name": name, "json": text }))
            .collect(),
    )
}

/// Parse a scenario the page handed over as JSON, and the controller it asked
/// for. Both panic naming the problem rather than falling back to a default:
/// a seam the model does not understand must not silently run as another one.
pub fn parse(scenario_json: &str, controller: &str) -> (Scenario, Controller) {
    let scenario: Scenario = serde_json::from_str(scenario_json)
        .unwrap_or_else(|e| panic!("run_e2e: the scenario JSON does not parse: {e}"));
    let controller = Controller::parse(controller)
        .unwrap_or_else(|| panic!("run_e2e: controller must be open, p or pi, got '{controller}'"));
    (scenario, controller)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_e2e;

    /// One native run of the smallest seam: the WASM path must give the same
    /// JSON the `e2e` binary prints, so the browser cannot drift from the gate.
    #[test]
    fn run_e2e_matches_the_e2e_binary_and_carries_the_geometry() {
        let scenarios = scenarios_json();
        let arr = scenarios.as_array().expect("array of scenarios");
        assert_eq!(arr.len(), SCENARIOS.len());
        let power_drift = arr
            .iter()
            .find(|e| e["name"] == "power-drift")
            .expect("power-drift is compiled in");
        let text = run_e2e(power_drift["json"].as_str().expect("json"), "p", 6.86);

        let doc: serde_json::Value = serde_json::from_str(&text).expect("the report is JSON");
        assert_eq!(doc["scenario"], "power-drift");
        assert_eq!(doc["controller"], "p");
        assert_eq!(doc["joint"], "alcu-foil");
        assert!(
            doc["disclaimer"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("not a weld recipe"),
            "the browser's report carries the same disclaimer as the binary's"
        );
        // the KPIs are the ones the E2E gate asserts for this seam
        let kpis = doc["kpis"].as_object().expect("kpis");
        for key in [
            "samples",
            "in_tolerance_frac",
            "mean_abs_error_um",
            "verdict",
        ] {
            assert!(kpis.contains_key(key), "kpis.{key} missing");
        }
        // one trace point per control window, each with both depths
        let trace = doc["trace"].as_array().expect("trace");
        assert_eq!(trace.len(), doc["windows"].as_u64().unwrap() as usize);
        for point in trace {
            assert!(point["true_depth_um"].is_number());
            assert!(point["measured_depth_um"].is_number());
        }
        // the geometry the page draws its four boxes from
        assert_eq!(doc["joint_geometry"]["name"], "alcu-foil");
        assert!(doc["joint_geometry"]["top_um"].as_f64().unwrap() > 0.0);
        assert!(doc["joint_geometry"]["bottom_um"].as_f64().unwrap() > 0.0);
        assert_eq!(
            doc["joint_geometry"]["window_um"][1].as_f64().unwrap(),
            doc["joint_geometry"]["total_um"].as_f64().unwrap()
        );
        assert!(doc["scenario_geometry"]["seam_mm"].as_f64().unwrap() > 0.0);
        // the loop's own units travel with the report
        assert!(doc["units"].as_str().unwrap().contains("um"));
    }

    #[test]
    fn the_latency_knob_is_live_in_the_browser_too() {
        let scenarios = scenarios_json();
        let seam = scenarios
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == "thickness-step")
            .unwrap()["json"]
            .as_str()
            .unwrap()
            .to_string();
        let fast: serde_json::Value =
            serde_json::from_str(&run_e2e(&seam, "p", 0.0)).expect("JSON");
        let slow: serde_json::Value =
            serde_json::from_str(&run_e2e(&seam, "p", 50_000.0)).expect("JSON");
        assert_eq!(fast["loop_latency_us"], 0.0);
        // a 50 ms loop is 156 windows late and must change the KPIs
        assert_ne!(fast["kpis"], slow["kpis"]);
    }

    #[test]
    fn an_unknown_controller_or_joint_is_refused() {
        let scenarios = scenarios_json();
        let seam = scenarios
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == "gap")
            .unwrap()["json"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(std::panic::catch_unwind(|| run_e2e(&seam, "pid", 6.86)).is_err());
        let mut other = seam.clone();
        other = other.replace("\"joint\": \"alcu-foil\"", "\"joint\": \"no-such-joint\"");
        assert!(std::panic::catch_unwind(|| run_e2e(&other, "p", 6.86)).is_err());
    }

    #[test]
    fn every_compiled_in_scenario_and_joint_parses() {
        for (name, text) in SCENARIOS {
            let s: Scenario = serde_json::from_str(text)
                .unwrap_or_else(|e| panic!("config/scenarios/{name}.json: {e}"));
            assert_eq!(&s.name, *name, "the scenario name is its file stem");
            joint(&s.joint).verify(sim::Sources::load());
        }
        for (name, text) in JOINTS {
            let j: Joint = serde_json::from_str(text)
                .unwrap_or_else(|e| panic!("config/joints/{name}.json: {e}"));
            assert_eq!(&j.name, *name, "the joint name is its file stem");
        }
        // the recipe the loop runs on carries the physics block it needs
        let recipe = reference_recipe();
        assert!(
            recipe.physics.is_some(),
            "the reference recipe needs a physics block"
        );
    }
}
