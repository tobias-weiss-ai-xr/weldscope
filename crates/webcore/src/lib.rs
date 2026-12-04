use core::{SdOct, PAD_LEN, SPEC_BINS};
use pipeline::{run_closed_loop, LoopConfig};
use sim::{KeyholeModel, SimConfig};
use wasm_bindgen::prelude::*;

/// Generate `n` interferometric spectra in the browser from a sim recipe
/// given as a JSON string (same schema as config/sim.json).
/// Returns one big f32 slice: n * SPEC_BINS values (row-major).
#[wasm_bindgen]
pub fn generate_spectra(sim_json: &str, n: usize) -> Vec<f32> {
    let cfg: SimConfig = serde_json::from_str(sim_json).expect("valid sim json");
    let mut model = KeyholeModel::new(cfg);
    let mut out = Vec::with_capacity(n * SPEC_BINS);
    for _ in 0..n {
        out.extend_from_slice(&model.advance());
    }
    out
}

/// Process one spectrum -> depth profile (`depth_bins` values).
#[wasm_bindgen]
pub fn process_spectrum(spec: &[f32]) -> Vec<f32> {
    // PAD_LEN (not 4096): a padded FFT doubles bin indices, so padding to
    // 2*SPEC_BINS would silently double all depth units vs the trained model.
    let mut oct = SdOct::new(SPEC_BINS, PAD_LEN, vec![50.0; SPEC_BINS]);
    let mut profile = vec![0.0; oct.depth_bins];
    oct.process(spec, &mut profile);
    profile
}

/// Depth trace for a full generated run: returns `depth_bins * n` f32 values.
/// Internally re-runs the same SdOct instance for coherence.
#[wasm_bindgen]
pub fn process_run(sim_json: &str, n: usize) -> Vec<f32> {
    let cfg: SimConfig = serde_json::from_str(sim_json).expect("valid sim json");
    let mut model = KeyholeModel::new(cfg);
    let mut oct = SdOct::new(SPEC_BINS, PAD_LEN, vec![50.0; SPEC_BINS]);
    let mut out = Vec::with_capacity(n * oct.depth_bins);
    for _ in 0..n {
        let spec = model.advance();
        let mut profile = vec![0.0; oct.depth_bins];
        oct.process(&spec, &mut profile);
        out.extend_from_slice(&profile);
    }
    out
}

/// Simulated keyhole depth in bins at frame `i` (mirrors sim::KeyholeModel).
#[wasm_bindgen]
pub fn sim_keyhole_depth(sim_json: &str, frame: usize) -> f32 {
    let cfg: SimConfig = serde_json::from_str(sim_json).expect("valid sim json");
    let mut m = KeyholeModel::new(cfg);
    for _ in 0..frame {
        m.advance();
    }
    m.depth()
}

mod detect_binding;
mod e2e;
mod presets;
mod report_binding;

/// Run **one seam closed loop** in the browser and return the
/// `ClosedLoopReport` as JSON — one deterministic WASM call, the same Rust and
/// the same provenance ledger (`config/sources.json`, compiled in) the `e2e`
/// binary and the acceptance gate use.
///
/// * `scenario_json` — a `config/scenarios/*.json` file, verbatim (the page
///   takes it from [`e2e_scenarios_json`], so nothing is typed in by hand);
/// * `controller` — `open`, `p` or `pi` (the binary's `--controller`);
/// * `latency_us` — the extra loop delay per control window (the binary's
///   `--loop-latency-us`; `6.86` is the published whole-chain figure, `0` the
///   FPGA-only comparison).
///
/// The returned object is exactly what `e2e --report` prints, plus the two
/// blocks the page needs to *draw* the seam instead of guessing it:
/// `joint_geometry` (the two sheets, their materials, the acceptance window and
/// the DOIs the geometry comes from) and `scenario_geometry` (seam length,
/// travel speed, duration, the disturbances and the scenario's DOIs). Every
/// number the page shows comes out of this string.
///
/// Panics — naming the problem, never defaulting — when the scenario JSON does
/// not parse, when the controller is not `open|p|pi`, or when the scenario
/// names a joint that is not compiled in. **Model-level only**: the report says
/// in `disclaimer`/`model`/`units` that it is not a weld recipe, not silicon
/// and not real sensor data.
#[wasm_bindgen]
pub fn run_e2e(scenario_json: &str, controller: &str, latency_us: f64) -> String {
    let (scenario, controller) = e2e::parse(scenario_json, controller);
    let joint = e2e::joint(&scenario.joint);
    let config = LoopConfig::new(e2e::reference_recipe());
    let run = run_closed_loop(&config, &joint, &scenario, controller, latency_us);

    let mut doc = run.to_json();
    doc["joint_geometry"] = serde_json::json!({
        "name": joint.name,
        "architecture": joint.architecture,
        "top_um": joint.top_um,
        "top_material": joint.top_material,
        "bottom_um": joint.bottom_um,
        "bottom_material": joint.bottom_material,
        "total_um": joint.total_um(),
        "window_um": [joint.window_um().0, joint.window_um().1],
        "target_depth_um": joint.target_depth_um(),
        "nominal_power_w": joint.nominal_power_w,
        "sources": joint.sources,
    });
    doc["scenario_geometry"] = serde_json::json!({
        "seam_mm": scenario.seam_mm,
        "speed_mm_s": scenario.speed_mm_s,
        "duration_s": scenario.duration_s,
        "tcrit_c": scenario.tcrit_c,
        "open_loop_warmup_s": scenario.open_loop_warmup_s,
        "disturbances": scenario.disturbances.iter().map(|d| serde_json::json!({
            "at_s": d.at_s, "kind": d.kind, "amount": d.amount,
        })).collect::<Vec<_>>(),
    });
    doc["ascan_rate_hz"] = serde_json::json!(config.rate_hz());
    doc["depth_bin_um"] = serde_json::json!(config.depth_bin_um());
    serde_json::to_string(&doc).expect("a JSON object always serialises")
}

/// The seams of `config/scenarios/` as a JSON array, compiled in so the
/// playback page needs no fetch and no server:
///
/// ```json
/// [{"name": "<file stem>", "json": "<scenario file verbatim>"}]
/// ```
#[wasm_bindgen]
pub fn e2e_scenarios_json() -> String {
    serde_json::to_string(&e2e::scenarios_json()).expect("a JSON array always serialises")
}

/// The loop latency the `e2e` binary defaults to, in µs
/// ([`pipeline::FPGA_LOOP_LATENCY_US`]: the published whole-chain figure
/// `sensor + fpga + api + downstream`). The playback page reads it instead of
/// typing it in, so the figure a reader sees is the Rust constant's.
#[wasm_bindgen]
pub fn e2e_loop_latency_us() -> f64 {
    pipeline::FPGA_LOOP_LATENCY_US
}
