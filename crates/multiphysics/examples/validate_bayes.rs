//! A small Bayesian uncertainty layer around the published anchor.
//!
//! **Not a calibration, not a measurement, not a validation.** It conditions a
//! reduced-order model on one published depth anchor and a labelled
//! modality-offset prior, then reports posterior credible intervals and their
//! sensitivity to the prior. No cross-section, sensor trace or fit is used.
//!
//! Run:
//!   cargo run -p multiphysics --example validate_bayes

use multiphysics::{StationModel2D, Station2DConfig, DISCLAIMER, MODEL_NAME_2D};
use sim::Sources;

const ANCHOR_KEY: &str = "joint.alcu.pwc_core_only_mm";
const ANCHOR_SIGMA_MM: f64 = 0.03;
const RUN_S: f64 = 0.020;
const A_MIN: f64 = 0.5;
const A_MAX: f64 = 16.0;
const A_STEPS: usize = 48;
const DELTA_MIN: f64 = 0.0;
const DELTA_MAX: f64 = 0.44;
const DELTA_STEPS: usize = 25;

fn keyhole_mm(station: &StationModel2D) -> f64 {
    f64::from(station.depth_um()) * 1.0e-3
}

fn model_depth_mm(sources: &Sources, a: f64) -> f64 {
    let mut cfg = Station2DConfig::alcu_tab(sources);
    for layer in &mut cfg.layers {
        layer.material.absorptivity *= a;
    }
    let mut station = StationModel2D::new(cfg);
    let power_w = sources.value("joint.alcu.core_min_w") + sources.value("laser.power_step_limit_w");
    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    station.advance_for_s(power_w, speed_mm_s, RUN_S);
    keyhole_mm(&station)
}

fn log_uniform_prior(a: f64) -> f64 {
    1.0 / a
}

fn normal_prior(a: f64) -> f64 {
    // Sensitivity prior: centred at the default a = 1.0. Labeled model choice.
    (-0.5 * ((a - 1.0) / 0.5).powi(2)).exp()
}

fn modality_prior(delta: f64) -> f64 {
    // Uniform over the published OCT-vs-penetration error range 0.11 .. 0.22 mm,
    // widened to 0 .. 0.44 mm as a labelled sensitivity range. Not a distribution
    // measured by this repository.
    if delta < DELTA_MIN || delta > DELTA_MAX { return 0.0; }
    1.0
}

fn posterior(sources: &Sources, anchor_mm: f64, prior_a: fn(f64) -> f64) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    for i in 0..A_STEPS {
        let t = i as f64 / (A_STEPS - 1) as f64;
        let a = A_MIN * (A_MAX / A_MIN).powf(t);
        let d = model_depth_mm(sources, a);
        for j in 0..DELTA_STEPS {
            let delta = DELTA_MIN + (DELTA_MAX - DELTA_MIN) * (j as f64 / (DELTA_STEPS - 1) as f64);
            let pred = d + delta;
            let lik = (-0.5 * ((pred - anchor_mm) / ANCHOR_SIGMA_MM).powi(2)).exp();
            let w = lik * prior_a(a) * modality_prior(delta);
            if w > 0.0 { out.push((a, delta, pred - anchor_mm, w)); }
        }
    }
    out
}

fn weighted_quantile(mut values: Vec<(f64, f64)>, q: f64) -> f64 {
    values.sort_by(|x, y| x.0.total_cmp(&y.0));
    let total: f64 = values.iter().map(|(_, w)| *w).sum();
    let mut acc = 0.0;
    for (v, w) in &values {
        acc += *w;
        if acc >= q * total { return *v; }
    }
    values.last().map(|(v, _)| *v).unwrap_or(f64::NAN)
}

fn ci(values: &[(f64, f64)]) -> (f64, f64, f64) {
    let v = values.to_vec();
    let lo = weighted_quantile(v.clone(), 0.025);
    let mid = weighted_quantile(v.clone(), 0.5);
    let hi = weighted_quantile(v, 0.975);
    (lo, mid, hi)
}

fn main() {
    let sources = Sources::load();
    let anchor_mm = sources.value(ANCHOR_KEY);
    let evidence = sources.note(ANCHOR_KEY).unwrap_or_default();
    assert_eq!(sources.doi(ANCHOR_KEY), Some("10.2351/7.0000336"));
    assert!(evidence.contains("+- 0.03"), "anchor evidence must state +/- 0.03 mm");

    println!("WeldScope Bayesian uncertainty layer (one anchor, labelled priors)");
    println!("  model   : {MODEL_NAME_2D} (reduced-order axisymmetric 2-D)");
    println!("  anchor  : {anchor_mm:.3} mm +/- {ANCHOR_SIGMA_MM:.2} mm");
    println!("  priors  : absorptivity multiplier a in [{A_MIN}, {A_MAX}], log-uniform;");
    println!("            modality offset delta in [{DELTA_MIN}, {DELTA_MAX}] mm, uniform.");
    println!("  likelihood: Gaussian on the published anchor, sigma = {ANCHOR_SIGMA_MM:.2} mm.");
    println!();

    let post = posterior(&sources, anchor_mm, log_uniform_prior);
    let a_vals: Vec<(f64, f64)> = post.iter().map(|r| (r.0, r.3)).collect();
    let deltas: Vec<(f64, f64)> = post.iter().map(|r| (r.1, r.3)).collect();
    let disc: Vec<(f64, f64)> = post.iter().map(|r| (r.2, r.3)).collect();
    let (a_lo, a_mid, a_hi) = ci(&a_vals);
    let (d_lo, d_mid, d_hi) = ci(&deltas);
    let (r_lo, r_mid, r_hi) = ci(&disc);

    println!("  posterior, 95% credible intervals:");
    println!("    a       [{a_lo:.2}, {a_hi:.2}]  median {a_mid:.2}");
    println!("    delta   [{d_lo:.3}, {d_hi:.3}] mm  median {d_mid:.3} mm");
    println!("    discrepancy [{r_lo:+.3}, {r_hi:+.3}] mm  median {r_mid:+.3} mm");
    println!("    (discrepancy = model keyhole + assumed modality offset - published anchor)");
    println!();

    // Prior sensitivity: same likelihood, different prior on a.
    let post2 = posterior(&sources, anchor_mm, normal_prior);
    let a2: Vec<(f64, f64)> = post2.iter().map(|r| (r.0, r.3)).collect();
    let d2: Vec<(f64, f64)> = post2.iter().map(|r| (r.2, r.3)).collect();
    let (a2_lo, a2_mid, a2_hi) = ci(&a2);
    let (r2_lo, r2_mid, r2_hi) = ci(&d2);
    println!("  prior sensitivity (normal prior centred at a=1, sd=0.5):");
    println!("    a       [{a2_lo:.2}, {a2_hi:.2}]  median {a2_mid:.2}");
    println!("    discrepancy [{r2_lo:+.3}, {r2_hi:+.3}] mm  median {r2_mid:+.3} mm");
    println!();

    println!("  What this does: it reports how a single published anchor plus labelled");
    println!("  priors constrain the model. The posterior is prior-dominated and wide;");
    println!("  it is not a calibration, not a measurement, and not a weld prediction.");
    println!("  A credible interval here is an interval over assumptions, not a weld tolerance.");
    println!("  NOT CALIBRATED: no cross-section, no sensor trace and no fit was used.");
    println!("  No predicted weld penetration.");
    println!();
    println!("  {DISCLAIMER}");
}
