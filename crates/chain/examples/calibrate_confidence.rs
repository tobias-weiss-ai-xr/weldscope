//! Synthetic classifier reliability audit.
//!
//! **Not a measured calibration.** The labels come from the recipe's defect
//! windows, not from a real weld or sensor. This reports Brier score,
//! temperature scaling and a reliability table on synthetic plant-born frames.
//! It says nothing about real-world confidence and no number is a predicted
//! weld penetration.
//!
//! Run:
//!   cargo run -p chain --example calibrate_confidence

use ai::Classifier;
use chain::{run_chain, ChainStep, WINDOW};
use features::to_vec;
use fpgasim::control::depth_stimulus;
use sim::{Defect, KeyholeModel, SimConfig};

const RECIPE: &str = include_str!("../../../config/presets/scenarios/battery-tab.json");
const TARGET_BIN: usize = 300;

fn truth_for_window(cfg: &SimConfig, frame: usize) -> String {
    let rate = cfg
        .physics
        .as_ref()
        .map(|p| p.ascan_rate_hz as f64)
        .unwrap_or(80_000.0);
    let t0 = ((frame as f64 + 1.0 - WINDOW as f64) / rate).max(0.0);
    let t1 = frame as f64 / rate;
    let mut last: Option<Defect> = None;
    for (a, b, d) in &cfg.defects {
        if *b > t0 && *a <= t1 {
            last = Some(*d);
        }
    }
    match last {
        None => "ok".to_string(),
        Some(d) => format!("{:?}", d).to_lowercase(),
    }
}

fn brier(clf: &Classifier, steps: &[ChainStep], truths: &[String], temperature: f32) -> f64 {
    let mut sum = 0.0;
    let mut n = 0usize;
    for (step, truth) in steps.iter().zip(truths) {
        if let Some(f) = &step.features {
            let (_, probs) = clf.predict_probs(&to_vec(f), temperature);
            let ti = usize::from(clf.class_index(truth));
            for (c, p) in probs.iter().enumerate() {
                let y = if c == ti { 1.0 } else { 0.0 };
                sum += ((*p as f64) - y).powi(2);
            }
            n += 1;
        }
    }
    sum / n as f64
}

fn accuracy(clf: &Classifier, steps: &[ChainStep], truths: &[String], temperature: f32) -> f64 {
    let mut correct = 0usize;
    let mut n = 0usize;
    for (step, truth) in steps.iter().zip(truths) {
        if let Some(f) = &step.features {
            let (class, _) = clf.predict_probs(&to_vec(f), temperature);
            if class == *truth {
                correct += 1;
            }
            n += 1;
        }
    }
    correct as f64 / n as f64
}

fn main() {
    let cfg: SimConfig = serde_json::from_str(RECIPE).expect("battery-tab recipe parses");
    let n = 2048usize;
    let mut model = KeyholeModel::new(cfg.clone());
    let frames: Vec<Vec<f64>> = (0..n)
        .map(|_| {
            let depth = model.depth().round() as usize;
            let frame = depth_stimulus(2048, depth, 0x5EED_C017);
            model.advance();
            frame
        })
        .collect();
    let fpga_cfg = fpgasim::SimConfig::default();
    let steps = run_chain(&fpga_cfg, &frames, TARGET_BIN);
    let truths: Vec<String> = steps
        .iter()
        .map(|s| truth_for_window(&cfg, s.frame))
        .collect();

    let clf = Classifier::load(include_str!("../../../ai/weights.json")).expect("weights parse");

    let base_brier = brier(&clf, &steps, &truths, 1.0);
    let mut best_t = 1.0;
    let mut best_brier = base_brier;
    for i in 0..=80 {
        let t = 0.5 + 0.05 * i as f32;
        let b = brier(&clf, &steps, &truths, t);
        if b < best_brier {
            best_brier = b;
            best_t = t;
        }
    }

    println!("WeldScope synthetic classifier reliability audit");
    println!("  recipe : battery-tab (250 kHz, 2048 frames)");
    println!("  labels : from the recipe defect windows, synthetic, not measured");
    println!(
        "  steps  : {} with a closed feature window",
        steps.iter().filter(|s| s.features.is_some()).count()
    );
    println!("  Brier  : T=1.00 -> {base_brier:.4}; T*={best_t:.2} -> {best_brier:.4}");
    println!(
        "  accuracy: T=1.00 -> {:.3}; T*={:.2} -> {:.3}",
        accuracy(&clf, &steps, &truths, 1.0),
        best_t,
        accuracy(&clf, &steps, &truths, best_t)
    );
    println!();
    println!("  reliability table at T*={best_t:.2}:");
    println!("  bin     n   mean confidence   accuracy");
    println!("  -----   --  ---------------   --------");
    let mut counts = [0usize; 10];
    let mut conf_sum = [0.0f64; 10];
    let mut correct = [0usize; 10];
    for (step, truth) in steps.iter().zip(&truths) {
        if let Some(f) = &step.features {
            let (class, probs) = clf.predict_probs(&to_vec(f), best_t);
            let c = probs[usize::from(clf.class_index(&class))] as f64;
            let b = (c * 10.0).floor().min(9.0) as usize;
            counts[b] += 1;
            conf_sum[b] += c;
            if class == *truth {
                correct[b] += 1;
            }
        }
    }
    for b in 0..10 {
        if counts[b] == 0 {
            continue;
        }
        println!(
            "  {:.1}-{:.1}  {:>3}  {:>13.3}   {:>8.3}",
            b as f64 / 10.0,
            (b + 1) as f64 / 10.0,
            counts[b],
            conf_sum[b] / counts[b] as f64,
            correct[b] as f64 / counts[b] as f64
        );
    }
    println!();
    println!("  This is a synthetic reliability audit, not a measured confidence calibration.");
    println!("  Labels are recipe windows, not cross-sections or sensor traces.");
    println!("  NOT CALIBRATED against real data. No predicted weld penetration.");
    println!();
    println!(
        "  Reduced-order, model-level and synthetic: not a weld recipe, not real sensor data."
    );
}
