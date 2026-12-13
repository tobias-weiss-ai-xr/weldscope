//! KEYHOLE LAG AND FLUCTUATION — the two published observations the earlier
//! science-range audit left unmodelled.
//!
//! ```text
//! cargo run -q -p pipeline --example keyhole_lag_fluctuation
//! ```
//!
//! **Model-level only. Synthetic. Not calibrated. No hardware validation. No
//! predicted weld penetration.** The lag coefficient and fluctuation amplitude
//! are labelled model choices; the papers print the phenomenon and, for Ti80,
//! a range that is not transferred to this Al-Cu joint.

use sim::{KeyholeModel, Physics, SimConfig, Sources};

fn recipe() -> SimConfig {
    SimConfig {
        seed: 7,
        noise_amp: 4.0,
        dc_level: 50.0,
        peak_amp: 120.0,
        peak_width_bins: 5.333,
        depth0_bins: 400.0,
        osc_amp_bins: 0.0,
        osc_hz: 120.0,
        defects: vec![],
        surface_amp: 0.25,
        secondary_amp: 0.15,
        detector_noise_amp: 2.0,
        physics: Some(Physics {
            name: "test sensor".to_string(),
            source: "a test recipe, not a datasheet".to_string(),
            ascan_rate_hz: 250_000.0,
            axial_resolution_um: 12.0,
            depth_range_mm: [0.0, 1.024],
            wavelength_nm: [820.0, 860.0],
            depth_bin_um: 8.0,
        }),
    }
}

fn main() {
    let sources = Sources::load();

    println!("KEYHOLE LAG AND FLUCTUATION — 650 W, Al 450 / Cu 300 joint");
    println!();
    println!("  speed mm/s   map depth um   lag um   shown low   shown high");
    for speed in [175.0, 300.0, 500.0, 800.0] {
        let mut m = KeyholeModel::reactive(recipe(), &sources, 256);
        m.set_joint(450.0, 300.0);
        m.set_keyhole_lag_um_per_mm_s(sources.value("keyhole.lag_um_per_mm_s"));
        m.set_keyhole_fluctuation_std_um(sources.value("keyhole.fluctuation_std_um"));
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for _ in 0..2_000 {
            let _ = m.advance_with_input(650.0, speed);
            let d = m.true_depth_um();
            lo = lo.min(d);
            hi = hi.max(d);
        }
        println!(
            "  {:>10.1} {:>13.1} {:>8.1} {:>11.1} {:>11.1}",
            speed,
            m.map_depth_um(),
            m.keyhole_lag_um(speed),
            lo,
            hi
        );
    }
    println!();
    println!("INSIGHTS:");
    println!("  - the lag grows linearly with speed: 17.5 um at 175 mm/s, 80 um at 800 mm/s;");
    println!("    the coefficient 0.10 um/(mm/s) is a labelled model choice, not a measured lag.");
    println!("  - the fluctuation is a per-frame hash excursion with 20 um standard deviation;");
    println!("    it spreads the shown depth but does not move the plant's map state.");
    println!("  - the published Ti80 fluctuation of 0.59-0.70 mm (linear) and 0.35-0.51 mm");
    println!("    (oscillating) is a different material and operating envelope; this model");
    println!("    does not transfer it to the Al-Cu joint.");
    println!("  - the published lag paper says the lag increases proportionally with speed");
    println!("    but prints no coefficient; 0.10 is a labelled choice, not a calibration.");
    println!();
    println!("LABELS: model-level | synthetic | not calibrated | no hardware validation |");
    println!("no predicted weld penetration | not a weld recipe, not silicon");
}
