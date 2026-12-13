//! Sensitivity band around the published-anchor audit.
//!
//! **A diagnostic, not a calibration.** It varies two labelled model choices —
//! the effective absorptivity of each foil and the effective deposition radius —
//! and reports how the residual moves. It does not fit anything, does not change
//! the default model, and no number is a predicted weld penetration.
//!
//! Run:
//!   cargo run -p multiphysics --example validate_band

use multiphysics::{Station2DConfig, StationModel2D, DISCLAIMER, MODEL_NAME_2D};
use sim::Sources;

const ANCHOR_MM: f64 = 0.68;
const RUN_S: f64 = 0.020;

fn keyhole_mm(station: &StationModel2D) -> f64 {
    f64::from(station.depth_um()) * 1.0e-3
}

fn main() {
    let sources = Sources::load();
    let power_w =
        sources.value("joint.alcu.core_min_w") + sources.value("laser.power_step_limit_w");
    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    let run_ms = RUN_S * 1.0e3;

    println!("WeldScope sensitivity band around the published anchor");
    println!("  model      : {MODEL_NAME_2D} (reduced-order axisymmetric 2-D)");
    println!("  anchor     : {ANCHOR_MM:.3} mm (Sokolov et al. 2020, doi:10.2351/7.0000336)");
    println!("  operating  : {power_w:.0} W, {speed_mm_s:.0} mm/s, {run_ms:.0} ms");
    println!();
    println!("  factor   keyhole depth   residual (model - published)");
    println!("  ------   -------------   ----------------------------");

    let mut residuals: Vec<f64> = Vec::new();
    for factor in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 8.0] {
        let mut cfg = Station2DConfig::alcu_tab(&sources);
        for layer in &mut cfg.layers {
            layer.material.absorptivity *= factor;
        }
        let mut station = StationModel2D::new(cfg);
        station.advance_for_s(power_w, speed_mm_s, RUN_S);
        let depth = keyhole_mm(&station);
        let residual = depth - ANCHOR_MM;
        residuals.push(residual);
        println!("  {factor:>5.2}   {depth:>11.3} mm   {residual:>+10.3} mm");
    }

    let lo = residuals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = residuals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    println!();
    println!("  residual band: {lo:+.3} .. {hi:+.3} mm");
    println!("  The band is a sensitivity of labelled assumptions, not an uncertainty");
    println!("  of a measurement and not a calibration. The default is factor 1.0.");
    println!("  NOT CALIBRATED: no cross-section, no sensor trace and no fit was used.");
    println!("  No number above is a predicted weld penetration.");
    println!();
    println!("  {DISCLAIMER}");
}
