//! SCIENCE-GROUNDED PARAMETER RANGES — published ranges from oct-research beside
//! the model's operating choices, plus a speed sweep of the reduced-order map.
//!
//! ```text
//! cargo run -q -p pipeline --example science_ranges
//! ```
//!
//! **Model-level only. Synthetic. Not calibrated. No hardware validation. No
//! predicted weld penetration.** The ranges are published anchors; the model
//! position inside them is a comparison, not a calibration.

use sim::{PlantConstants, Sources};

const MODEL_ASCAN_HZ: f64 = 250_000.0;
const MODEL_SPEED_MM_S: f64 = 175.0;
const MODEL_HIL_ERROR_UM: f64 = 5.7;
const MODEL_PASS_FIRST: f64 = 0.90;

struct Range {
    name: &'static str,
    low: f64,
    high: f64,
    unit: &'static str,
    model: f64,
    inside: bool,
    insight: &'static str,
}

fn main() {
    let s = Sources::load();
    let plant = PlantConstants::from_sources(&s);

    let ranges = [
        Range {
            name: "OCT A-scan rate",
            low: s.value("sensor.acquisition_hz"),
            high: s.value("oct.ici_line_rate_hz"),
            unit: "Hz",
            model: MODEL_ASCAN_HZ,
            inside: MODEL_ASCAN_HZ >= s.value("sensor.acquisition_hz")
                && MODEL_ASCAN_HZ <= s.value("oct.ici_line_rate_hz"),
            insight: "published range 40 kHz to 312 kHz; the model sits inside it, near the upper bound",
        },
        Range {
            name: "weld speed",
            low: s.value("joint.alcu.speed_mm_s"),
            high: s.value("oct.weld_speed_max_mm_s"),
            unit: "mm/s",
            model: MODEL_SPEED_MM_S,
            inside: MODEL_SPEED_MM_S >= s.value("joint.alcu.speed_mm_s")
                && MODEL_SPEED_MM_S <= s.value("oct.weld_speed_max_mm_s"),
            insight: "published range 175 to 800 mm/s; the model is at the lower bound and does not validate the upper end",
        },
        Range {
            name: "OCT depth error",
            low: s.value("oct.error_vs_xray_um"),
            high: s.value("joint.alcu.wpd_error_core_mm") * 1.0e3,
            unit: "um",
            model: MODEL_HIL_ERROR_UM,
            inside: MODEL_HIL_ERROR_UM >= s.value("oct.error_vs_xray_um")
                && MODEL_HIL_ERROR_UM <= s.value("joint.alcu.wpd_error_core_mm") * 1.0e3,
            insight: "published errors are 14 um to 220 mm-scale; the model's 5.7 um HIL error is below the band and optimistic",
        },
        Range {
            name: "classifier accuracy",
            low: s.value("oct.fusion_accuracy_pct"),
            high: s.value("oct.gas_tightness_accuracy_pct"),
            unit: "%",
            model: 100.0 * MODEL_PASS_FIRST,
            inside: 100.0 * MODEL_PASS_FIRST >= s.value("oct.fusion_accuracy_pct")
                && 100.0 * MODEL_PASS_FIRST <= s.value("oct.gas_tightness_accuracy_pct"),
            insight: "published classifier accuracies 87% to 96%; the model's 90% pass split is inside but is not a station yield",
        },
        Range {
            name: "micro-weld depth range",
            low: 0.0,
            high: s.value("oct.micro_depth_max_um"),
            unit: "um",
            model: 645.6,
            inside: 645.6 <= s.value("oct.micro_depth_max_um"),
            insight: "published range up to 1 mm; the model's 650 W / 175 mm/s map sits inside it, but the map is not calibrated",
        },
    ];

    println!("SCIENCE-GROUNDED PARAMETER RANGES — published anchors beside model choices");
    println!();
    println!(
        "  {:<30} {:>8} {:>10} {:>10} {:>10} {}",
        "range", "unit", "low", "high", "model", "inside"
    );
    for r in &ranges {
        println!(
            "  {:<30} {:>8} {:>10.3} {:>10.3} {:>10.3} {}",
            r.name, r.unit, r.low, r.high, r.model, r.inside
        );
    }
    println!();
    for r in &ranges {
        println!("  {}: {}", r.name, r.insight);
    }

    println!();
    println!("SPEED SWEEP — the reduced-order map at 650 W, Al 450 / Cu 300 joint");
    println!("  speed mm/s   steady depth um   blow-through");
    for speed in [175.0, 300.0, 500.0, 800.0] {
        let (d, blow) = plant.d_ss_um(650.0, speed, 450.0, 300.0);
        println!("  {:>10.1} {:>15.1} {}", speed, d, blow);
    }
    println!();
    println!("INSIGHTS:");
    println!("  - 250 kHz is inside the published 40-312 kHz range, but the model does not");
    println!("    validate timing, SNR or optical closure at that rate.");
    println!("  - 175 mm/s is the lower bound of the published 175-800 mm/s range; the");
    println!(
        "    model extrapolates to 800 mm/s but no published case at that speed validates it."
    );
    println!("  - the model's 5.7 um software-HIL error is below the published 14-220 um");
    println!("    band; it is optimistic, not calibrated.");
    println!("  - 90% station pass is inside 87-96% classifier accuracy, but classifier");
    println!("    accuracy is not a production pass yield.");
    println!("  - published keyhole depth fluctuations (0.35-0.70 mm) and keyhole lag");
    println!("    increasing with speed are not modelled here; they remain open gaps.");
    println!();
    println!("LABELS: published range | model choice | inside/outside | not calibrated |");
    println!("not a station yield | no hardware validation | no predicted weld penetration |");
    println!("not a weld recipe, not silicon");
}
