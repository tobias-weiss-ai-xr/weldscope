//! A small Bayesian uncertainty layer around the published anchor.
//!
//! **Not a calibration, not a measurement, not a validation.** It conditions a
//! reduced-order model on one published depth anchor and labelled priors over
//! absorptivity, beam divergence, incidence angle and modality offset, then
//! reports posterior credible intervals and their sensitivity to the priors.
//!
//! Run:
//!   cargo run -p multiphysics --example validate_bayes

use multiphysics::{Station2DConfig, StationModel2D, DISCLAIMER, MODEL_NAME_2D};
use sim::Sources;

const ANCHOR_KEY: &str = "joint.alcu.pwc_core_only_mm";
const ANCHOR_SIGMA_MM: f64 = 0.03;
const RUN_S: f64 = 0.020;

const A_MIN: f64 = 0.5;
const A_MAX: f64 = 16.0;
const A_STEPS: usize = 8;
const DIV_MIN: f64 = 0.0;
const DIV_MAX: f64 = 0.15;
const DIV_STEPS: usize = 5;
const INC_MIN: f64 = 0.0;
const INC_MAX: f64 = 1.0;
const INC_STEPS: usize = 5;
const DELTA_MIN: f64 = 0.0;
const DELTA_MAX: f64 = 0.44;
const DELTA_STEPS: usize = 8;

fn keyhole_mm(station: &StationModel2D) -> f64 {
    f64::from(station.depth_um()) * 1.0e-3
}

fn model_depth_mm(sources: &Sources, a: f64, div: f64, inc: f64) -> f64 {
    let mut cfg = Station2DConfig::alcu_tab(sources);
    for layer in &mut cfg.layers {
        layer.material.absorptivity *= a;
    }
    cfg.beam_divergence_m_per_m = div;
    cfg.beam_incidence_rad = inc;
    let mut station = StationModel2D::new(cfg);
    let power_w =
        sources.value("joint.alcu.core_min_w") + sources.value("laser.power_step_limit_w");
    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    station.advance_for_s(power_w, speed_mm_s, RUN_S);
    keyhole_mm(&station)
}

fn log_uniform_prior(a: f64) -> f64 {
    1.0 / a
}

fn normal_a_prior(a: f64) -> f64 {
    (-0.5 * ((a - 1.0) / 0.5).powi(2)).exp()
}

fn narrow_div_prior(div: f64) -> f64 {
    (-0.5 * ((div - 0.05) / 0.02).powi(2)).exp()
}

fn modality_prior(delta: f64) -> f64 {
    if delta < DELTA_MIN || delta > DELTA_MAX {
        return 0.0;
    }
    1.0
}

struct Sample {
    a: f64,
    div: f64,
    inc: f64,
    delta: f64,
    discrepancy: f64,
    w: f64,
}

fn posterior(
    sources: &Sources,
    anchor_mm: f64,
    prior_a: fn(f64) -> f64,
    prior_div: fn(f64) -> f64,
) -> Vec<Sample> {
    let mut out = Vec::new();
    for i in 0..A_STEPS {
        let t = i as f64 / (A_STEPS - 1) as f64;
        let a = A_MIN * (A_MAX / A_MIN).powf(t);
        for j in 0..DIV_STEPS {
            let div = DIV_MIN + (DIV_MAX - DIV_MIN) * (j as f64 / (DIV_STEPS - 1) as f64);
            for k in 0..INC_STEPS {
                let inc = INC_MIN + (INC_MAX - INC_MIN) * (k as f64 / (INC_STEPS - 1) as f64);
                let d = model_depth_mm(sources, a, div, inc);
                for l in 0..DELTA_STEPS {
                    let delta =
                        DELTA_MIN + (DELTA_MAX - DELTA_MIN) * (l as f64 / (DELTA_STEPS - 1) as f64);
                    let pred = d + delta;
                    let lik = (-0.5 * ((pred - anchor_mm) / ANCHOR_SIGMA_MM).powi(2)).exp();
                    let w = lik * prior_a(a) * prior_div(div) * modality_prior(delta);
                    if w > 0.0 {
                        out.push(Sample {
                            a,
                            div,
                            inc,
                            delta,
                            discrepancy: pred - anchor_mm,
                            w,
                        });
                    }
                }
            }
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
        if acc >= q * total {
            return *v;
        }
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

fn report(name: &str, samples: &[Sample]) {
    let a: Vec<(f64, f64)> = samples.iter().map(|s| (s.a, s.w)).collect();
    let div: Vec<(f64, f64)> = samples.iter().map(|s| (s.div, s.w)).collect();
    let inc: Vec<(f64, f64)> = samples.iter().map(|s| (s.inc, s.w)).collect();
    let delta: Vec<(f64, f64)> = samples.iter().map(|s| (s.delta, s.w)).collect();
    let disc: Vec<(f64, f64)> = samples.iter().map(|s| (s.discrepancy, s.w)).collect();
    let (a_lo, a_mid, a_hi) = ci(&a);
    let (d_lo, d_mid, d_hi) = ci(&div);
    let (i_lo, i_mid, i_hi) = ci(&inc);
    let (x_lo, x_mid, x_hi) = ci(&delta);
    let (r_lo, r_mid, r_hi) = ci(&disc);

    println!("  {name}:");
    println!("    a           [{a_lo:.2}, {a_hi:.2}]  median {a_mid:.2}");
    println!("    divergence  [{d_lo:.3}, {d_hi:.3}] m/m  median {d_mid:.3}");
    println!("    incidence   [{i_lo:.2}, {i_hi:.2}] rad  median {i_mid:.2}");
    println!("    delta       [{x_lo:.3}, {x_hi:.3}] mm  median {x_mid:.3}");
    println!("    discrepancy [{r_lo:+.3}, {r_hi:+.3}] mm  median {r_mid:+.3}");
    println!("    (discrepancy = model keyhole + assumed modality offset - published anchor)");
}

fn main() {
    let sources = Sources::load();
    let anchor_mm = sources.value(ANCHOR_KEY);
    let evidence = sources.note(ANCHOR_KEY).unwrap_or_default();
    assert_eq!(sources.doi(ANCHOR_KEY), Some("10.2351/7.0000336"));
    assert!(
        evidence.contains("+- 0.03"),
        "anchor evidence must state +/- 0.03 mm"
    );

    println!("WeldScope Bayesian uncertainty layer (one anchor, labelled priors)");
    println!("  model   : {MODEL_NAME_2D} (reduced-order axisymmetric 2-D)");
    println!("  anchor  : {anchor_mm:.3} mm +/- {ANCHOR_SIGMA_MM:.2} mm");
    println!("  priors  : a in [{A_MIN}, {A_MAX}] log-uniform;");
    println!("            divergence in [{DIV_MIN}, {DIV_MAX}] m/m uniform;");
    println!("            incidence in [{INC_MIN}, {INC_MAX}] rad uniform;");
    println!("            delta in [{DELTA_MIN}, {DELTA_MAX}] mm uniform.");
    println!("  likelihood: Gaussian on the published anchor, sigma = {ANCHOR_SIGMA_MM:.2} mm.");
    println!();

    let base = posterior(&sources, anchor_mm, log_uniform_prior, |_| 1.0);
    report("base priors", &base);

    let a_sens = posterior(&sources, anchor_mm, normal_a_prior, |_| 1.0);
    report(
        "a-prior sensitivity (normal centred at a=1, sd=0.5)",
        &a_sens,
    );

    let div_sens = posterior(&sources, anchor_mm, log_uniform_prior, narrow_div_prior);
    report(
        "divergence-prior sensitivity (normal centred at 0.05, sd=0.02)",
        &div_sens,
    );

    println!();
    println!("  What this does: it reports how one published anchor plus labelled priors");
    println!("  constrain the model. The posterior is prior-dominated and wide; divergence");
    println!("  and incidence are not identified by one anchor. It is not a calibration,");
    println!("  not a measurement, and not a weld prediction. A credible interval here is");
    println!("  an interval over assumptions, not a weld tolerance.");
    println!("  NOT CALIBRATED: no cross-section, no sensor trace and no fit was used.");
    println!("  No predicted weld penetration.");
    println!();
    println!("  {DISCLAIMER}");
}
