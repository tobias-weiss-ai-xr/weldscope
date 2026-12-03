//! `chain` — the downstream chain, end to end, as a report.
//!
//! ```
//! cargo run -q -p chain --bin chain -- --report   # one JSON object on the last line
//! cargo run -q -p chain --bin chain               # human-readable summary
//! ```
//!
//! The demo feeds the chain 192 deterministic A-scans of a depth ramp that
//! crosses the target bin (§15's `ramp_frames`, target 300 — the keyhole bin of
//! the crate's own stimulus). The first 79 frames fill the 80-frame feature
//! window and report `warmup`; the frame that closes it gets a class, a
//! confidence and a control action, and so does the frame that closes the next
//! one (frame 159) — so the report carries two verdicts and the warmup that
//! precedes each of them.
//!
//! **A model, not silicon and not a weld recipe**: the spectra come out of the
//! §10 mesh model, the profiles out of §11's extraction rule, the classes out
//! of `ai/weights.json` and the actions out of §15's chosen, uncalibrated law.
//! Depth is in bins, confidence is unitless, and the action is a model
//! operating point in W and mm/s. Every step says so in its `units` label, and
//! the report says so in `model`.

use fpgasim::control::DEFAULT_TARGET_BIN;

/// Frames of the demo: two full feature windows (80 frames each) plus the
/// tail of a third, so the report shows two verdicts and the warmup that
/// surrounds them.
const DEMO_FRAMES: usize = 192;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = fpgasim::SimConfig::default();
    let target = DEFAULT_TARGET_BIN;
    let frames = fpgasim::control::ramp_frames(&config, target, DEMO_FRAMES);
    let steps = chain::run_chain(&config, &frames, target);

    if args.iter().any(|a| a == "--report") {
        // Exactly one JSON object on the last line — the acceptance gate
        // parses the last `{`-prefixed line of stdout.
        println!("{}", chain::report(&steps));
        return;
    }

    let geom = config.geometry();
    println!(
        "WeldScope downstream chain: {} A-scans on a {}-pt / {}-tile mesh (model — not silicon)",
        steps.len(),
        geom.n,
        geom.tiles
    );
    println!(
        "  stages    : spectrum -> depth profile -> 80-frame features -> ai/weights.json -> control::step"
    );
    println!(
        "  depth     : bins (no `physics` block read); confidence unitless in 0..1; action {}",
        chain::UNITS
    );
    for s in steps.iter().filter(|s| s.class != chain::WARMUP) {
        println!(
            "  frame {:>3} : peak bin {:>4} (|z| = {:.3}) -> {:<11} conf={:.3} -> {:.0} W, {:.1} mm/s, defect {}",
            s.frame,
            s.peak_bin,
            s.peak_amp,
            s.class,
            s.confidence,
            s.action.laser_power_w,
            s.action.speed_mm_s,
            s.action.defect.as_deref().unwrap_or("none")
        );
    }
    let warmup = steps.iter().filter(|s| s.class == chain::WARMUP).count();
    let with_peak = steps.iter().filter(|s| s.peak_amp > 0.0).count();
    let held = steps.iter().filter(|s| s.action.defect.is_none()).count();
    let powers: Vec<f64> = steps.iter().map(|s| s.action.laser_power_w).collect();
    println!(
        "  verdicts  : {} classified, {} warmup (window {} frames); {} frames with a peak",
        steps.len() - warmup,
        warmup,
        chain::WINDOW,
        with_peak
    );
    println!(
        "  control   : {} held the base action, {} corrected; power {:.0}..{:.0} W (model operating point, not a weld recipe)",
        held,
        steps.len() - held,
        powers.iter().cloned().fold(f64::INFINITY, f64::min),
        powers.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
    );
    println!(
        "  classes   : {} (from ai/weights.json)",
        chain::CLASSES.join(", ")
    );
    println!(
        "  stimulus  : {} frames walking the +-{}-bin ramp span around target bin {} (a stimulus, not a weld pool)",
        DEMO_FRAMES,
        fpgasim::control::RAMP_SPAN_BINS,
        target
    );
    println!(
        "  (chain of models on simulated A-scans: not silicon, not synthesis, not a measurement)"
    );
}
