//! Published-anchor validation audit: the 2-D model against the literature.
//!
//! **This is a model-vs-published comparison, and nothing else.** It is not a
//! real sensor measurement, it is not a calibration against a cross-section, it
//! is not an accuracy figure, and no number it prints is a predicted weld
//! penetration. It runs `multiphysics::StationModel2D::alcu_tab()` at the
//! operating point of a published anchor, prints the model's keyhole depth next
//! to the depth the paper reports, and prints the residual — which is large, and
//! which is the honest content of this example. See `docs/validation.md`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p multiphysics --example validate_anchors
//! ```
//!
//! Every number the comparison needs comes from the provenance ledger
//! (`config/sources.json`, read through `sim::Sources`), so the audit compares
//! the model with the *ledger's* copy of the paper and not with a number typed
//! into an example. The one number the ledger does not carry as an entry — the
//! anchor's `± 0.03 mm` — is quoted from the anchor entry's own `evidence` text
//! and printed next to that text, so it cannot drift away from its source.

use multiphysics::{StationModel2D, DISCLAIMER, MODEL_NAME_2D};
use sim::Sources;

/// `joint.alcu.pwc_core_only_mm`: the published anchor — the weld penetration
/// depth Sokolov et al. 2020 report for **800 W core only at 175 mm/s** on the
/// Al 1050 450 µm / Ni-plated Cu 300 µm lap joint.
const ANCHOR_KEY: &str = "joint.alcu.pwc_core_only_mm";

/// The anchor's DOI, as the ledger entry cites it.
const ANCHOR_DOI: &str = "10.2351/7.0000336";

/// Simulated time the model is run for before its depth is read.
///
/// **A model choice, not a measured weld time.** It is the ledger's own
/// `plant.thermal_tau_s` (a labelled `assumption`, 20 ms) — the melt pool's
/// thermal time constant — and the depth has stopped moving by then: the audit
/// prints the 5/10/20 ms history that says so. Sokolov's weld is a continuous
/// seam and the paper states no dwell time to compare with, so none is claimed.
const RUN_S: f64 = 0.020;

/// The keyhole depth of `station` in millimetres.
fn keyhole_mm(station: &StationModel2D) -> f64 {
    f64::from(station.depth_um()) * 1.0e-3
}

fn main() {
    let sources = Sources::load();

    // --- the published side, straight from the ledger ---------------------
    let anchor_mm = sources.value(ANCHOR_KEY);
    let anchor_unit = sources.unit(ANCHOR_KEY).unwrap_or("?");
    let evidence = sources.note(ANCHOR_KEY).unwrap_or_default();
    assert_eq!(
        sources.doi(ANCHOR_KEY),
        Some(ANCHOR_DOI),
        "the anchor entry must cite {ANCHOR_DOI}"
    );
    // The published uncertainty has no ledger entry of its own: it is quoted in
    // the anchor's `evidence` text ("0.68 +- 0.03 mm"), so it is read from that
    // text and printed next to it. Where the text does not carry it, the audit
    // says "not stated" instead of inventing one.
    let anchor_uncertainty_mm = evidence.contains("+- 0.03").then_some(0.03);

    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    // 800 W core only = 650 W (the minimum that penetrates) + the ledger's
    // 150 W power step: the same derivation `sim::PlantConstants` uses, so the
    // audit reads the anchor's operating point instead of typing it in.
    let power_lo_w = sources.value("joint.alcu.core_min_w");
    let power_hi_w = power_lo_w + sources.value("laser.power_step_limit_w");

    println!("WeldScope published-anchor validation audit (model vs published)");
    println!("  model      : {MODEL_NAME_2D} (reduced-order axisymmetric 2-D)");
    println!(
        "  joint      : Al {:.0} um over Cu {:.0} um (ledger geometry, not a weld recipe)",
        sources.value("joint.alcu.top_um"),
        sources.value("joint.alcu.bottom_um")
    );
    println!(
        "  run        : {:.0} ms simulated time at {:.0} mm/s",
        RUN_S * 1e3,
        speed_mm_s
    );
    println!();

    println!("published anchor (Sokolov et al. 2020, J. Laser Appl. 32, 1; doi:{ANCHOR_DOI})");
    println!("  ledger key : {ANCHOR_KEY} = {anchor_mm:.3} {anchor_unit} (kind: sourced)");
    println!("  evidence   : {evidence}");
    match anchor_uncertainty_mm {
        Some(u) => println!("  uncertainty: +/- {u:.2} mm, as quoted by that evidence text"),
        None => println!("  uncertainty: not stated in the ledger entry"),
    }
    println!();

    // --- the model side ---------------------------------------------------
    println!("  power   speed   keyhole depth   melt-pool depth   published    residual (model - published)");
    let mut residual_mm = 0.0;
    for power_w in [power_hi_w, power_lo_w] {
        let mut station = StationModel2D::alcu_tab();
        station.advance_for_s(power_w, speed_mm_s, RUN_S);
        let predicted_mm = keyhole_mm(&station);
        let melt_mm = f64::from(station.melt_pool_depth_um()) * 1.0e-3;

        // The ledger carries a core-only anchor at 800 W only: in the paper,
        // 650 W appears next to a 900 W ring, a modality this model does not
        // represent. No anchor is invented for it.
        if power_w != power_hi_w {
            println!(
                "  {power_w:>5.0} W {speed_mm_s:>5.0}   {predicted_mm:>11.3} mm   \
                 {melt_mm:>13.3} mm       (none)    (no core-only anchor in the ledger)"
            );
            continue;
        }
        residual_mm = predicted_mm - anchor_mm;
        println!(
            "  {power_w:>5.0} W {speed_mm_s:>5.0}   {predicted_mm:>11.3} mm   \
             {melt_mm:>13.3} mm   {anchor_mm:>9.3} mm   {residual_mm:>+9.3} mm"
        );
        let mut compared = format!(
            "          the residual is {:.3} mm = {:.0}% of the anchor",
            residual_mm.abs(),
            100.0 * residual_mm.abs() / anchor_mm
        );
        if let Some(u) = anchor_uncertainty_mm {
            compared.push_str(&format!(
                ", {:.0}x the published +/- {u:.2} mm",
                residual_mm.abs() / u
            ));
        }
        println!("{compared}");
    }
    println!();

    // --- why 20 ms --------------------------------------------------------
    let mut station = StationModel2D::alcu_tab();
    let mut history = Vec::new();
    for step_s in [0.005, 0.005, 0.010] {
        station.advance_for_s(power_hi_w, speed_mm_s, step_s);
        history.push(format!(
            "{:.0} ms -> {:.3} mm",
            station.time_s() * 1e3,
            keyhole_mm(&station)
        ));
    }
    println!(
        "  why 20 ms (a model choice, not a weld dwell time): keyhole depth at {}",
        history.join(", ")
    );
    println!();

    // --- what this is and is not -----------------------------------------
    let predicted_mm = keyhole_mm(&station);
    assert!(
        residual_mm.is_finite() && anchor_mm > 0.0,
        "a validation audit needs a finite residual and a positive anchor"
    );
    // Whether the residual fits inside the published uncertainty is *computed*,
    // never asserted either way: the audit reports the gap it finds.
    let inside_uncertainty = anchor_uncertainty_mm.is_some_and(|u| residual_mm.abs() <= u);
    if inside_uncertainty {
        println!("  VERDICT: the residual lies inside the published spread. That is neither a");
        println!("  validation nor a calibration: no cross-section, no sensor trace, no fit.");
    } else {
        println!("  VERDICT: the model does NOT reproduce the published anchor.");
    }
    println!(
        "  predicted {:.3} mm against a published {:.3} mm at {:.0} W, {:.0} mm/s: residual {:+.3} mm,",
        predicted_mm, anchor_mm, power_hi_w, speed_mm_s, residual_mm
    );
    println!(
        "  i.e. {} the published{}.",
        if inside_uncertainty {
            "inside"
        } else {
            "well outside"
        },
        anchor_uncertainty_mm
            .map(|u| format!(" +/- {u:.2} mm"))
            .unwrap_or_else(|| " (uncertainty not stated)".to_string())
    );
    if predicted_mm > 0.0 {
        println!(
            "  The modelled keyhole is {:.1}x too shallow at this operating point; the gap is",
            anchor_mm / predicted_mm
        );
        println!("  reported, not closed.");
    }
    println!("  NOT CALIBRATED: no cross-section, no sensor trace and no fit was used to make");
    println!("  these numbers meet; the residual is a calibration gap, not an accuracy figure.");
    println!("  Not a real sensor measurement; no number above is a predicted weld penetration.");
    println!();
    println!("  {DISCLAIMER}");
}
