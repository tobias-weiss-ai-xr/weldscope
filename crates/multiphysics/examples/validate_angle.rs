//! Diagnostics of the 2-D model's scalar beam-incidence projection.
//!
//! This is inspired by Aryan et al. 2026 (temperature- and angle-dependent
//! absorption), but it is **not** their Fresnel + ray-tracing solver. The model
//! uses only `cos(theta)` as a geometric projection of delivered power, clamped
//! at zero. That projection is not a Fresnel law, not an angle-resolved ray trace
//! and not a measured path angle. The sweep is a diagnostic of one labelled model choice, not a
//! calibration, not a sensor measurement, and not a predicted weld penetration.

use multiphysics::{Station2DConfig, StationModel2D};
use sim::Sources;

fn main() {
    let sources = Sources::load();
    let published = sources.value("joint.alcu.pwc_core_only_mm");
    println!("WeldScope beam-incidence diagnostic (model vs published anchor)");
    println!("  model: multiphysics2d, reduced-order axisymmetric 2-D");
    println!("  joint: Al 450 um over Cu 300 um (ledger geometry, not a weld recipe)");
    println!("  run: 20 ms simulated time at 800 W, 175 mm/s");
    println!("  published anchor: Sokolov et al. 2020, 0.680 +- 0.03 mm");
    println!();
    println!("theta   cos(theta)   keyhole depth   melt-pool depth   residual (model - published)");
    for theta_deg in [0.0f64, 30.0, 60.0, 75.0] {
        let theta = theta_deg.to_radians();
        let mut cfg = Station2DConfig::alcu_tab(&sources);
        cfg.beam_incidence_rad = theta;
        let mut station = StationModel2D::new(cfg);
        station.advance_for_s(800.0, 175.0, 0.020);
        println!(
            "{:5.1}   {:9.4}   {:10.3} mm   {:11.3} mm   {:9.3} mm",
            theta_deg,
            station.config().incidence_factor(),
            station.depth_um() as f64 / 1000.0,
            station.melt_pool_depth_um() as f64 / 1000.0,
            station.depth_um() as f64 / 1000.0 - published
        );
    }
    println!();
    println!("The projection is geometric: cos(theta), clamped at zero. It is not a");
    println!("Fresnel law, not an angle-resolved ray trace, and not a measured path angle.");
    println!("The sweep is a diagnostic of a labelled model choice, not a calibration.");
    println!("No number above is a predicted weld penetration.");
}
