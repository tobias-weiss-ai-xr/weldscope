//! Synthetic two-target calibration self-check.
//!
//! **This is NOT hardware calibration.** No camera, no spectrometer, no
//! measured grid and no reference artefact is used. The "targets" below are
//! synthetic spectra generated in-process at known depth bins, and the
//! physical depth scale (`depth_bin_um`) is a chosen ground truth that the
//! self-check tries to recover. Nothing here calibrates a sensor and no number
//! is a measured weld penetration.
//!
//! What it does (the same shape a real two-point OCT depth calibration would
//! take, exercised on the default *linear* grid — not on any measured grid):
//!
//!   1. Generate two synthetic targets at known depths `z1` and `z2`
//!      (frequency-bin `d = z / depth_bin_um_ground_truth`).
//!   2. Run each through `SdOct::process` + `SdOct::peak_depth` to estimate
//!      the measured peak bins `b1`, `b2`.
//!   3. Derive the first-order depth scale
//!      `depth_bin_um = (z2 - z1) / (b2 - b1)`.
//!   4. Hold out a third synthetic target (the third **held-out** target is
//!      held out of the two-target fit) at known depth `z3` and compare the
//!      predicted depth `z1 + depth_bin_um * (b3 - b1)` against `z3`, reporting
//!      the residual and an uncertainty estimate as a synthetic self-check.
//!
//! Run:
//!   cargo run -p core --example calibrate_synthetic

use core::{SdOct, PAD_LEN, SPEC_BINS};

/// Ground-truth depth per bin that the synthetic targets are built from.
/// This is a model choice, **not** a measured calibration curve.
const GROUND_TRUTH_UM_PER_BIN: f32 = 1.25;

/// Two calibration targets: `(known_depth_um, target_bin)`.
const TARGET_1: (f32, usize) = (300.0, 240); // 300 / 1.25
const TARGET_2: (f32, usize) = (650.0, 520); // 650 / 1.25

/// Held-out third target: `(known_depth_um, target_bin)`.
const TARGET_3: (f32, usize) = (950.0, 760); // 950 / 1.25

/// How far around the known bin the peak searcher looks.
const GATE_RADIUS: usize = 60;

/// An idealised A-scan of a single reflector at `bin`: one cosine at that
/// spatial frequency plus a DC level — the same shape `core`'s own tests use.
fn synthetic_target(spec_bins: usize, bin: usize, amp: f32) -> Vec<f32> {
    (0..spec_bins)
        .map(|i| {
            100.0
                + amp
                    * (2.0 * std::f32::consts::PI * bin as f32 / spec_bins as f32 * i as f32).cos()
        })
        .collect()
}

/// Process one synthetic target and return the measured peak bin.
fn measured_peak_bin(oct: &mut SdOct, bin: usize) -> f32 {
    let spec = synthetic_target(SPEC_BINS, bin, 80.0);
    let mut profile = vec![0.0; oct.depth_bins];
    oct.process(&spec, &mut profile);
    let lo = bin.saturating_sub(GATE_RADIUS);
    let hi = (bin + GATE_RADIUS).min(oct.depth_bins);
    oct.peak_depth(&profile, lo, hi)
        .unwrap_or_else(|| panic!("no peak found near target bin {bin}"))
}

fn main() {
    // Use the DEFAULT linear grid on purpose: a synthetic self-check must not
    // smuggle a measured calibration curve in through the back door.
    let mut oct = SdOct::new(SPEC_BINS, PAD_LEN, vec![0.0; SPEC_BINS]);

    println!("WeldScope synthetic two-target calibration self-check (NOT hardware calibration)");
    println!("  processor  : core::SdOct, default linear k-grid (no measured grid)");
    println!(
        "  grid       : {SPEC_BINS} bins, {PAD_LEN} zero-pad, {} depth bins",
        oct.depth_bins
    );
    println!("  ground truth depth scale (model choice): {GROUND_TRUTH_UM_PER_BIN} um/bin");
    println!();

    // Step 1 & 2: two known synthetic targets through SdOct::process + peak_depth.
    let (z1, d1) = TARGET_1;
    let (z2, d2) = TARGET_2;
    let b1 = measured_peak_bin(&mut oct, d1);
    let b2 = measured_peak_bin(&mut oct, d2);
    println!("  calibration target 1: known depth {z1:.0} um at bin {d1}, measured peak {b1:.3}");
    println!("  calibration target 2: known depth {z2:.0} um at bin {d2}, measured peak {b2:.3}");

    // Step 3: first-order depth scale.
    let depth_bin_um = (z2 - z1) / (b2 - b1);
    let expected_depth_bin_um = (z2 - z1) / (d2 as f32 - d1 as f32);
    println!("  derived depth_bin_um = {depth_bin_um:.4} um/bin (ground truth {GROUND_TRUTH_UM_PER_BIN})");
    println!();

    // Step 4: held-out third target.
    let (z3, d3) = TARGET_3;
    let b3 = measured_peak_bin(&mut oct, d3);
    let predicted_z3 = z1 + depth_bin_um * (b3 - b1);
    let residual_um = predicted_z3 - z3;
    // Uncertainty estimate: half the depth-bin width (the finest the scale can
    // resolve) plus the absolute residual of the held-out check. Synthetic only.
    let bin_unc_um = 0.5 * depth_bin_um;
    let uncertainty_um = (bin_unc_um.powi(2) + residual_um.powi(2)).sqrt();
    println!("  held-out target 3  : known depth {z3:.0} um at bin {d3}, measured peak {b3:.3}");
    println!("  predicted depth    : {predicted_z3:.2} um");
    println!("  residual           : {residual_um:+.2} um (predicted - known)");
    println!("  uncertainty (synthetic self-check): +/- {uncertainty_um:.2} um");
    println!();
    println!(
        "  SELF-CHECK: residual {residual_um:+.2} um, uncertainty +/- {uncertainty_um:.2} um."
    );
    println!("  This is a synthetic self-check of the processing chain, NOT hardware");
    println!("  calibration. No measured grid, target trace or cross-section was used,");
    println!("  and no number above is a predicted weld penetration.");

    // The two-point linear scale is exact here (all peaks lie on one line), so
    // the expected recovered scale should be the model's ground truth.
    let scale_err = (depth_bin_um - expected_depth_bin_um).abs();
    if scale_err > 0.01 {
        panic!(
            "self-check failed: recovered depth_bin_um {depth_bin_um} deviates from \
             the two-target line {expected_depth_bin_um} by {scale_err} um/bin"
        );
    }
    println!("  Self-check scale recovered within {scale_err:.4} um/bin of the two-target line.");
}
