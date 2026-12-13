//! OCT-RESEARCH ANCHOR SENSITIVITY — published OCT/weld anchors beside the model's
//! assumptions.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_anchor_sensitivity
//! ```
//!
//! The values are read from `config/sources.json`, whose `sourced` entries quote
//! the embedded `oct-research` snapshot. This compares assumptions to published
//! anchors; it does not calibrate, measure or predict a weld penetration.
//!
//! **Model-level only. Synthetic. Not calibrated. No hardware validation. No
//! predicted weld penetration.**

use sim::Sources;

const MODEL_ASCAN_HZ: f64 = 250_000.0;
const MODEL_DEPTH_BIN_UM: f64 = 5.0;
const MODEL_WORST_DEPTH_ERROR_UM: f64 = 5.7;
const MODEL_PASS_FIRST: f64 = 0.90;

struct Anchor {
    name: &'static str,
    published: f64,
    unit: &'static str,
    model: f64,
    residual: f64,
    label: &'static str,
}

fn main() {
    let s = Sources::load();

    let rows = [
        Anchor {
            name: "ICI line rate",
            published: s.value("oct.ici_line_rate_hz"),
            unit: "Hz",
            model: MODEL_ASCAN_HZ,
            residual: MODEL_ASCAN_HZ - s.value("oct.ici_line_rate_hz"),
            label: "published line-rate anchor; not a WeldScope sensor measurement",
        },
        Anchor {
            name: "fusion acquisition rate",
            published: s.value("sensor.acquisition_hz"),
            unit: "Hz",
            model: MODEL_ASCAN_HZ,
            residual: MODEL_ASCAN_HZ - s.value("sensor.acquisition_hz"),
            label: "published acquisition rate; not the model's operating rate",
        },
        Anchor {
            name: "OCT vs synchrotron X-ray",
            published: s.value("oct.error_vs_xray_um"),
            unit: "um",
            model: MODEL_DEPTH_BIN_UM,
            residual: MODEL_DEPTH_BIN_UM - s.value("oct.error_vs_xray_um"),
            label: "published agreement bound; the model bin is not an accuracy",
        },
        Anchor {
            name: "published OCT depth MAE",
            published: s.value("oct.shen_mae_um"),
            unit: "um",
            model: MODEL_WORST_DEPTH_ERROR_UM,
            residual: MODEL_WORST_DEPTH_ERROR_UM - s.value("oct.shen_mae_um"),
            label: "published ML-assisted OCT error; not a calibration",
        },
        Anchor {
            name: "published depth error",
            published: s.value("oct.depth_error_pct"),
            unit: "%",
            model: 100.0 * MODEL_WORST_DEPTH_ERROR_UM / 615.1,
            residual: 100.0 * MODEL_WORST_DEPTH_ERROR_UM / 615.1 - s.value("oct.depth_error_pct"),
            label: "published metallography comparison; not a sensor measurement",
        },
        Anchor {
            name: "OCT + photodiode classification",
            published: s.value("oct.fusion_accuracy_pct"),
            unit: "%",
            model: 100.0 * MODEL_PASS_FIRST,
            residual: 100.0 * MODEL_PASS_FIRST - s.value("oct.fusion_accuracy_pct"),
            label: "published classifier accuracy; not a station pass yield",
        },
        Anchor {
            name: "SWIR/audio gas-tightness classification",
            published: s.value("oct.gas_tightness_accuracy_pct"),
            unit: "%",
            model: 100.0 * MODEL_PASS_FIRST,
            residual: 100.0 * MODEL_PASS_FIRST - s.value("oct.gas_tightness_accuracy_pct"),
            label: "published classifier accuracy; not a station pass yield",
        },
        Anchor {
            name: "seam-localization RMSE",
            published: s.value("oct.seam_tracking_rmse_um"),
            unit: "um",
            model: 0.0,
            residual: 0.0 - s.value("oct.seam_tracking_rmse_um"),
            label: "published edge-localization error; not an OCT depth error",
        },
        Anchor {
            name: "single-mode OCT weld speed",
            published: s.value("oct.weld_speed_max_mm_s"),
            unit: "mm/s",
            model: 175.0,
            residual: 175.0 - s.value("oct.weld_speed_max_mm_s"),
            label: "published operating speed; not a model limit",
        },
    ];

    println!("OCT-RESEARCH ANCHOR SENSITIVITY — published anchors beside model assumptions");
    println!();
    println!(
        "  {:<36} {:>8} {:>10} {:>10} {:>10} {}",
        "anchor", "unit", "published", "model", "residual", "label"
    );
    for r in rows {
        println!(
            "  {:<36} {:>8} {:>10.3} {:>10.3} {:>10.3} {}",
            r.name, r.unit, r.published, r.model, r.residual, r.label
        );
    }
    println!();
    println!("UNITS: Hz, um, %, mm/s. The residual is model minus published in the same unit;");
    println!("it is a comparison, not a calibration and not a measurement uncertainty.");
    println!();
    println!("WHAT IS ANCHORED: rates and published error/classification figures from the");
    println!("embedded oct-research snapshot, through config/sources.json.");
    println!("WHAT IS NOT ANCHORED: station pass/rework/scrap splits, the model's depth bin,");
    println!("the model's 5.7 um software-HIL error, and the 175 mm/s operating speed.");
    println!("Those remain labelled model choices.");
    println!();
    println!("LABELS: published anchor | model assumption | residual | not calibrated |");
    println!("not a station yield | not a sensor measurement | no hardware validation |");
    println!("no predicted weld penetration | not a weld recipe, not silicon");
}
