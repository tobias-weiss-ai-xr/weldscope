//! **Machine error budget** — run the simulated machine and print a synthetic
//! error budget, one line per error source.
//!
//! ```text
//! cargo run -q -p sim --example machine_error
//! ```
//!
//! The example loads the `battery-tab` recipe
//! (`config/presets/scenarios/battery-tab.json`), resolves every constant from
//! the ledger (`sim::Sources`), builds a reactive `KeyholeModel`, an `Actuator`
//! at the ledger's 650 W operating point and a `WeldingMachine` at the ledger's
//! 175 mm/s, then applies a **labelled** `MachineError` — power drift, speed
//! error, tracking offset, defocus, calibration bias and spatter — and runs a
//! short sequence, printing true depth, measured depth, delivered power,
//! saturation, tracking gain and the error inputs.
//!
//! The budget is built the only way an error budget can be built honestly:
//! every error source is switched on **alone**, against the same seam with
//! every source off, so each line is one term's doing and nothing else's. Then
//! all of them are switched on together, to show that the terms do **not** add
//! up — the depth map is a quarter power, so the whole is not the sum of its
//! parts.
//!
//! # What this is not
//!
//! * **Synthetic.** There is no welding machine, no laser, no robot and no
//!   sensor behind any number printed here. The A-scans are the reactive
//!   plant's, the joint is a geometry file, and the depth comes from a
//!   three-anchor map (`docs/literature.md`, Sokolov et al. 2020,
//!   doi:10.2351/7.0000336), not from a fit to cross-sections.
//! * **Not calibrated.** Every error amplitude below is a round **model
//!   choice** this example carries and labels: `assumption` grade, none of them
//!   measured, identified or fitted to a real cell. This is an error *budget*
//!   of a model, which is **not calibrated** against anything, so it states no
//!   measured machine accuracy and no confidence interval: a real machine's
//!   power drift, tracking error and calibration bias are unknown here.
//! * **No predicted weld penetration.** Nothing below says how deep a weld
//!   goes. Every depth is the model's own, and the deltas are relative
//!   statements between two runs of the same model.
//! * **Not a weld recipe, not a process window, not silicon.**

use sim::{Actuator, KeyholeModel, MachineError, SimConfig, Sources, WeldingMachine};

/// The recipe: the battery-tab scenario, compiled in so the example runs from
/// any working directory (its `physics` block is what the machine needs — a
/// length scale and a time base; its scripted `defects` windows belong to the
/// legacy `advance()` path and are not read by the reactive machine).
const RECIPE: &str = include_str!("../../../config/presets/scenarios/battery-tab.json");

/// Transform length of the mesh the machine emits A-scans on.
///
/// The mesh only sets how many samples the emitted A-scan carries, and this
/// budget detects nothing on an A-scan — every depth below is the plant's own
/// state. A 1024-point mesh still images the whole seam (460 bins of 2 µm =
/// 920 µm against a 638 µm keyhole) at a quarter of the reference mesh's cost.
const SPECTRUM_BINS: usize = 1024;

/// A-scans per run: 10 ms of seam at the recipe's 250 kHz.
const FRAMES: usize = 2_500;

/// A-scans dropped before the budget is read, so the keyhole's own time
/// constant (hundreds of µs) is not mistaken for an error term.
const SETTLE: usize = 500;

// ---------------------------------------------------------------------------
// The labelled error inputs: round model choices, none measured
// ---------------------------------------------------------------------------

/// Extra power the machine delivers on top of the laser's own delivery, in W.
const POWER_DRIFT_W: f64 = 60.0;
/// How fast that drift grows over the seam, in W/s.
const POWER_DRIFT_RATE_W_S: f64 = 1_500.0;
/// Fractional travel-speed error (`+0.05` = the stage really moves 5 % faster).
const SPEED_ERROR_FRAC: f64 = 0.05;
/// Lateral miss of the measuring spot, in µm (the ledger's spot is 34 µm).
const TRACKING_OFFSET_UM: f64 = 20.0;
/// Focal offset of the measuring spot, in µm.
const DEFOCUS_UM: f64 = 20.0;
/// What the reported depth is off by, in µm.
const CALIBRATION_BIAS_UM: f64 = 25.0;
/// Half-amplitude of the spatter / instability depth excursion, in µm ...
const SPATTER_AMP_UM: f64 = 30.0;
/// ... and its frequency, in Hz.
const SPATTER_FREQ_HZ: f64 = 500.0;

// ---------------------------------------------------------------------------
// One line of the budget
// ---------------------------------------------------------------------------

/// A budget term: a label, the input that produced it, and the error set.
struct Term {
    label: &'static str,
    input: String,
    errors: MachineError,
}

/// What a run of the machine produced, averaged over the read window.
struct Line {
    term: &'static str,
    input: String,
    /// Mean delivered power, in W.
    delivered_w: f64,
    /// Mean true speed of the seam, in mm/s.
    speed_mm_s: f64,
    /// Mean true keyhole depth, in µm.
    true_um: f64,
    /// Mean reported depth, in µm.
    measured_um: f64,
    /// Mean `measured - true`, in µm: the report's own error, and nothing else.
    report_err_um: f64,
    /// Peak-to-peak spread of the true depth over the window, in µm.
    spread_um: f64,
    /// Mean measurement gain (how much keyhole light came back).
    gain: f64,
    /// A-scans whose request the laser clipped.
    saturated: usize,
}

/// The gain a tracking offset leaves, from the ledger's own spot.
fn gain_of(offset_um: f64, spot_um: f64) -> f64 {
    f64::from(sim::spot_overlap(offset_um, spot_um))
}

/// Run one term: build the machine, weld `FRAMES` A-scans at the operating
/// point, and average everything over the read window.
fn run(cfg: &SimConfig, base_w: f64, speed_mm_s: f64, joint_um: (f64, f64), term: &Term) -> Line {
    let mut machine = WeldingMachine::new(
        cfg.clone(),
        base_w,
        speed_mm_s,
        joint_um,
        SPECTRUM_BINS,
        Sources::load(),
    )
    .with_errors(term.errors);
    let (mut n, mut sat) = (0usize, 0usize);
    let (mut w, mut v, mut t, mut m, mut e, mut g) =
        (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for frame in 0..FRAMES {
        let s = machine.advance(base_w);
        if s.saturated {
            sat += 1;
        }
        if frame < SETTLE {
            continue;
        }
        n += 1;
        w += s.delivered_w;
        v += s.speed_mm_s;
        t += s.true_depth_um;
        m += s.measured_depth_um;
        e += s.depth_error_um();
        g += f64::from(s.measurement_gain);
        lo = lo.min(s.true_depth_um);
        hi = hi.max(s.true_depth_um);
    }
    assert!(n > 0, "the read window is empty");
    let d = n as f64;
    Line {
        term: term.label,
        input: term.input.clone(),
        delivered_w: w / d,
        speed_mm_s: v / d,
        true_um: t / d,
        measured_um: m / d,
        report_err_um: e / d,
        spread_um: hi - lo,
        gain: g / d,
        saturated: sat,
    }
}

fn signed(v: f64, unit: &str) -> String {
    // `-0.0` is a rounding artefact of a mean, not a sign: print it as +0.0.
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v:+.1} {unit}")
}

fn main() {
    let cfg: SimConfig = serde_json::from_str(RECIPE).expect("the battery-tab recipe parses");
    let sources = Sources::load();
    // Fail closed, like everything else in `sim`: an absent ledger key panics
    // naming itself rather than silently substituting a number.
    let base_w = sources.value("joint.alcu.core_min_w");
    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    let joint_um = (
        sources.value("joint.alcu.top_um"),
        sources.value("joint.alcu.bottom_um"),
    );
    let spot_um = sources.value("sensor.oct_spot_um");
    let laser_offset_w = sources.value("laser.power_offset_w");
    let rate_hz = cfg
        .physics
        .as_ref()
        .map(|p| f64::from(p.ascan_rate_hz))
        .unwrap_or(f64::from(sim::LEGACY_ASCAN_RATE_HZ));
    let bin_um = cfg
        .physics
        .as_ref()
        .map(|p| f64::from(p.depth_bin_um))
        .expect("the scenario carries a physics block with depth_bin_um");

    println!("WeldScope machine error budget - SYNTHETIC");
    println!("  recipe    : config/presets/scenarios/battery-tab.json");
    println!(
        "             {rate_hz:.0} A-scans/s, {bin_um:.1} um per depth bin, {FRAMES} A-scans = {:.1} ms of seam",
        FRAMES as f64 / rate_hz * 1.0e3
    );
    println!(
        "             read after the first {SETTLE} A-scans ({:.1} ms), averaged over {}",
        SETTLE as f64 / rate_hz * 1.0e3,
        FRAMES - SETTLE
    );
    println!(
        "  ledger    : joint.alcu.core_min_w = {base_w:.0} W, joint.alcu.speed_mm_s = {speed_mm_s:.0} mm/s, laser.power_offset_w = {laser_offset_w:.0} W"
    );
    println!(
        "  joint     : Al {:.0} um on Ni-plated Cu {:.0} um ({:.0} um total)",
        joint_um.0,
        joint_um.1,
        joint_um.0 + joint_um.1
    );
    println!("  optics    : sensor.oct_spot_um = {spot_um:.0} um, {SPECTRUM_BINS}-sample spectra");
    println!("  scope     : error budget of a model - synthetic, not calibrated, no hardware.");
    println!();

    // ---- 1. the chain, with every error source off ------------------------
    println!("1. The chain, every error source off (an ideal machine)");
    println!(
        "   command {base_w:.0} W -> Actuator band {:.0}-{:.0} W, step limit {:.0} W, lag {:.0} ms",
        base_w * (1.0 - sim::MAX_ADJUST),
        base_w * (1.0 + sim::MAX_ADJUST),
        base_w * sim::MAX_ADJUST,
        sources.value("laser.step_response_s") * 1.0e3
    );
    println!(
        "   delivered = lagged command + the laser's own {laser_offset_w:.0} W offset + the machine's power drift, never negative"
    );
    println!("   true depth     = the keyhole's answer to the delivered power and the true speed");
    println!("   measured depth = true depth + the calibration bias, and nothing else");
    println!();

    // The machine wraps the actuator and the plant, it does not replace them:
    // with every error source off, a bare Actuator + reactive KeyholeModel must
    // reproduce its power and its depth A-scan for A-scan.
    let mut bare_actuator = Actuator::new(base_w, sources);
    let mut bare_plant = KeyholeModel::reactive(cfg.clone(), sources, SPECTRUM_BINS);
    bare_plant.set_joint(joint_um.0, joint_um.1);
    let mut machine = WeldingMachine::new(
        cfg.clone(),
        base_w,
        speed_mm_s,
        joint_um,
        SPECTRUM_BINS,
        sources,
    )
    .with_errors(MachineError::none());
    let dt = machine.dt_s();
    let (mut dev_w, mut dev_um) = (0.0f64, 0.0f64);
    for _ in 0..FRAMES {
        let s = machine.advance(base_w);
        bare_actuator.request(base_w);
        let lagged = bare_actuator.step(dt);
        let _ = bare_plant.advance_with_input(lagged, speed_mm_s);
        dev_w = dev_w.max((s.delivered_w - lagged).abs());
        dev_um = dev_um.max((s.true_depth_um - bare_plant.true_depth_um()).abs());
    }
    println!("   cross-check: a bare Actuator + reactive KeyholeModel reproduce the ideal machine");
    println!(
        "               max |delivered W| deviation = {dev_w:.1e}, max |true depth| deviation = {dev_um:.1e} um"
    );

    // Saturation is the laser's own clamp, not a machine error, and it is
    // reported rather than silently applied. Probe it on a fresh machine: the
    // budget below asks for the operating point only, so it never clips.
    let mut probe = WeldingMachine::new(
        cfg.clone(),
        base_w,
        speed_mm_s,
        joint_um,
        SPECTRUM_BINS,
        sources,
    )
    .with_errors(MachineError::none());
    println!("   saturation probe (a fresh machine, every error source off):");
    println!(
        "   {:>6} {:>12} {:>11} {:>12} {:>10}",
        "A-scan", "requested W", "command W", "delivered W", "saturated"
    );
    for (i, ask) in [base_w, 900.0, 900.0, base_w].into_iter().enumerate() {
        let s = probe.advance(ask);
        println!(
            "   {i:>6} {:>12.0} {:>11.1} {:>12.1} {:>10}",
            s.requested_w, s.command_w, s.delivered_w, s.saturated
        );
    }
    // The clamp is instantaneous, the answer is not: on the recipe's 250 kHz
    // time base the laser's own time constant is thousands of A-scans, so a
    // four-A-scan probe shows the clamp and almost none of the lag. A bare
    // actuator stepped in units of its own tau shows the lag for free.
    let mut lag = Actuator::new(base_w, sources);
    let tau_s = sources.value("laser.step_response_s");
    let hi = lag.band_w().1;
    lag.request(hi);
    let after_one = lag.step(tau_s);
    let mut after_ten = after_one;
    for _ in 0..9 {
        after_ten = lag.step(tau_s);
    }
    let tau_ms = tau_s * 1.0e3;
    let tau_ascans = tau_s * rate_hz;
    println!(
        "   the clamp is immediate, the answer is not: asked for the band's {hi:.0} W ceiling, a \
              bare Actuator delivers {after_one:.1} W after one tau ({tau_ms:.0} ms) and \
              {after_ten:.1} W after ten. One tau is {tau_ascans:.0} A-scans at this recipe's \
              rate, so a four-A-scan probe shows the clamp and none of the lag; the budget below \
              holds the command, so the lag is settled in every run."
    );
    println!();

    // ---- 2. the error inputs ----------------------------------------------
    println!("2. The error inputs - every one a labelled model choice, none measured");
    println!("   (kind: assumption. No amplitude below was measured, identified or fitted,");
    println!("    and this budget is not calibrated against any machine.)");
    let input = |name: &str, value: String, acts_on: &str, effect: &str| {
        println!("   {name:<18} {value:>17}   {acts_on:<19} -> {effect}");
    };
    input(
        "power drift",
        format!("{POWER_DRIFT_W:+.1} W"),
        "delivered power",
        "moves the true depth",
    );
    input(
        "power drift rate",
        format!("{POWER_DRIFT_RATE_W_S:+.1} W/s"),
        "delivered power",
        "moves the true depth",
    );
    input(
        "speed error",
        format!("{SPEED_ERROR_FRAC:+.3} frac"),
        "true travel speed",
        "moves the true depth",
    );
    input(
        "tracking offset",
        format!("{TRACKING_OFFSET_UM:.1} um"),
        "measurement gain",
        &format!(
            "costs light, not weld (gain {:.3} of the {spot_um:.0} um spot)",
            gain_of(TRACKING_OFFSET_UM, spot_um)
        ),
    );
    input(
        "defocus",
        format!("{DEFOCUS_UM:.1} um"),
        "reflector width",
        "widens the peak, no depth",
    );
    input(
        "calibration bias",
        format!("{CALIBRATION_BIAS_UM:+.1} um"),
        "the reported number",
        "moves the report only",
    );
    input(
        "spatter",
        format!("{SPATTER_AMP_UM:.1} um at {SPATTER_FREQ_HZ:.0} Hz"),
        "the depth an A-scan shows",
        "a zero-mean excursion",
    );
    println!();

    // ---- 3. the budget ----------------------------------------------------
    println!("3. The budget: each source alone, then all of them together");
    let ideal = MachineError::none();
    let terms = vec![
        Term {
            label: "ideal",
            input: "all sources off".to_string(),
            errors: ideal,
        },
        Term {
            label: "power drift",
            input: format!("{POWER_DRIFT_W:+.0} W, {POWER_DRIFT_RATE_W_S:+.0} W/s"),
            errors: ideal
                .with_power_drift_w(POWER_DRIFT_W)
                .with_power_drift_rate_w_s(POWER_DRIFT_RATE_W_S),
        },
        Term {
            label: "speed error",
            input: format!("{:+.0} %", SPEED_ERROR_FRAC * 100.0),
            errors: ideal.with_speed_error_frac(SPEED_ERROR_FRAC),
        },
        Term {
            label: "tracking",
            input: format!("{TRACKING_OFFSET_UM:.0} um off the keyhole"),
            errors: ideal.with_tracking_offset_um(TRACKING_OFFSET_UM),
        },
        Term {
            label: "defocus",
            input: format!("{DEFOCUS_UM:.0} um focal offset"),
            errors: ideal.with_defocus_um(DEFOCUS_UM),
        },
        Term {
            label: "calibration",
            input: format!("{CALIBRATION_BIAS_UM:+.0} um bias"),
            errors: ideal.with_calibration_bias_um(CALIBRATION_BIAS_UM),
        },
        Term {
            label: "spatter",
            input: format!("{SPATTER_AMP_UM:.0} um at {SPATTER_FREQ_HZ:.0} Hz"),
            errors: ideal.with_spatter(SPATTER_AMP_UM, SPATTER_FREQ_HZ),
        },
        Term {
            label: "all on",
            input: "every source above, together".to_string(),
            errors: ideal
                .with_power_drift_w(POWER_DRIFT_W)
                .with_power_drift_rate_w_s(POWER_DRIFT_RATE_W_S)
                .with_speed_error_frac(SPEED_ERROR_FRAC)
                .with_tracking_offset_um(TRACKING_OFFSET_UM)
                .with_defocus_um(DEFOCUS_UM)
                .with_calibration_bias_um(CALIBRATION_BIAS_UM)
                .with_spatter(SPATTER_AMP_UM, SPATTER_FREQ_HZ),
        },
    ];
    let lines: Vec<Line> = terms
        .iter()
        .map(|t| run(&cfg, base_w, speed_mm_s, joint_um, t))
        .collect();
    let base = &lines[0];

    println!(
        "   {:<13} {:<24} {:>10} {:>9} {:>10} {:>11} {:>6} {:>8} {:>4}",
        "term",
        "input",
        "delivered W",
        "speed mm/s",
        "true um",
        "measured um",
        "gain",
        "spread um",
        "sat"
    );
    for l in &lines {
        println!(
            "   {:<13} {:<24} {:>10.1} {:>9.1} {:>10.1} {:>11.1} {:>6.3} {:>8.1} {:>4}",
            l.term,
            l.input,
            l.delivered_w,
            l.speed_mm_s,
            l.true_um,
            l.measured_um,
            l.gain,
            l.spread_um,
            l.saturated
        );
    }
    println!();

    // The budget proper: every line against the ideal machine.
    println!(
        "   against the ideal machine ({:.1} W delivered, {:.1} um true, {:.1} um reported):",
        base.delivered_w, base.true_um, base.measured_um
    );
    println!(
        "   {:<13} {:>10} {:>12} {:>13} {:>13} {:>7}",
        "term", "dW", "d true um", "d meas um", "report err um", "gain"
    );
    let mut sum_true = 0.0;
    let mut sum_meas = 0.0;
    let mut sum_err = 0.0;
    for l in lines.iter().skip(1).filter(|l| l.term != "all on") {
        sum_true += l.true_um - base.true_um;
        sum_meas += l.measured_um - base.measured_um;
        sum_err += l.report_err_um;
        println!(
            "   {:<13} {:>10} {:>12} {:>13} {:>13} {:>7.3}",
            l.term,
            signed(l.delivered_w - base.delivered_w, "W"),
            signed(l.true_um - base.true_um, "um"),
            signed(l.measured_um - base.measured_um, "um"),
            signed(l.report_err_um, "um"),
            l.gain
        );
    }
    let all = lines.last().expect("the all-on line");
    // The sum is arithmetic on the six single-term lines; the all-on line is a
    // seventh run of the model. Comparing them is the point of the budget.
    println!(
        "   {:<13} {:>10} {:>12} {:>13} {:>13} {:>7}",
        "sum of terms",
        "",
        signed(sum_true, "um"),
        signed(sum_meas, "um"),
        signed(sum_err, "um"),
        "-"
    );
    println!(
        "   {:<13} {:>10} {:>12} {:>13} {:>13} {:>7.3}",
        "all on",
        signed(all.delivered_w - base.delivered_w, "W"),
        signed(all.true_um - base.true_um, "um"),
        signed(all.measured_um - base.measured_um, "um"),
        signed(all.report_err_um, "um"),
        all.gain
    );
    println!();

    // The budget is checked, not only printed. These are the relations the
    // separation of the error sources promises; a change to the model that
    // breaks one of them must fail the example instead of producing a
    // plausible-looking table.
    let power = &lines[1];
    let speed = &lines[2];
    let tracking = &lines[3];
    let defocus = &lines[4];
    let calibration = &lines[5];
    let spatter = &lines[6];
    let checks = 10;
    assert!(
        (base.delivered_w - (base_w + laser_offset_w)).abs() < 1e-9,
        "an ideal machine delivers the operating point plus the laser's own offset: {}",
        base.delivered_w
    );
    assert_eq!(base.report_err_um, 0.0, "no bias, no report error");
    assert!(
        power.delivered_w > base.delivered_w && power.true_um > base.true_um,
        "a positive power drift must deliver more and dig deeper"
    );
    assert!(
        (speed.delivered_w - base.delivered_w).abs() < 1e-9 && speed.true_um < base.true_um,
        "a speed error moves the depth and not the power"
    );
    assert!(
        (tracking.true_um - base.true_um).abs() < 1e-9 && tracking.gain < 1.0,
        "a tracking offset costs light and not weld"
    );
    assert!(
        (defocus.true_um - base.true_um).abs() < 1e-9 && (defocus.gain - 1.0).abs() < 1e-9,
        "defocus is not a miss and moves no depth"
    );
    assert!(
        (calibration.report_err_um - CALIBRATION_BIAS_UM).abs() < 1e-9
            && (calibration.true_um - base.true_um).abs() < 1e-9,
        "the calibration bias is the report error, all of it"
    );
    assert!(
        (spatter.true_um - base.true_um).abs() < 10.0 && spatter.spread_um > base.spread_um,
        "spatter widens the depth and leaves its mean"
    );
    assert!(
        (all.report_err_um - CALIBRATION_BIAS_UM).abs() < 1e-9,
        "with every source on, the report error is still exactly the bias"
    );
    assert!(
        lines.iter().all(|l| l.saturated == 0),
        "the operating point is inside the band: nothing may clip"
    );
    println!(
        "   checked: {checks} relations asserted on the lines above - the separation promises \
              them, and a model change that breaks one fails this example instead of printing a \
              plausible table."
    );
    println!();

    // ---- 4. the reading ---------------------------------------------------
    println!("4. Reading");
    println!(
        "   * Power drift and speed error are the only terms that move the weld: a mean {:+.0} W \
              delivered (the {POWER_DRIFT_W:+.0} W drift plus its rate integrated over the read \
              window) moves the true depth {:+.1} um, and {:+.0} % speed moves it {:+.1} um. Both \
              move the reported depth with them and neither leaves a report error (their report \
              errors are {:+.1} and {:+.1} um).",
        power.delivered_w - base.delivered_w,
        power.true_um - base.true_um,
        SPEED_ERROR_FRAC * 100.0,
        speed.true_um - base.true_um,
        power.report_err_um,
        speed.report_err_um
    );
    println!(
        "   * The tracking offset moves nothing but the light: the true depth is unchanged to {:.1e} um while the measurement gain falls from {:.3} to {:.3}. A report that reads a dark A-scan as a depth is reading noise, which is why the gain travels with every sample.",
        (tracking.true_um - base.true_um).abs(),
        base.gain,
        tracking.gain
    );
    println!(
        "   * Defocus widens the reflectors and touches no depth at all: true depth unchanged to {:.1e} um, gain {:.3}, report error {:+.1} um.",
        (defocus.true_um - base.true_um).abs(),
        defocus.gain,
        defocus.report_err_um
    );
    println!(
        "   * The calibration bias is the whole of the report error and nothing but the report error: measured depth {:+.1} um, true depth unchanged to {:.1e} um, report error {:+.1} um for a {:+.0} um bias.",
        calibration.measured_um - base.measured_um,
        (calibration.true_um - base.true_um).abs(),
        calibration.report_err_um,
        CALIBRATION_BIAS_UM
    );
    println!(
        "   * Spatter widens the true depth (spread {:.1} um against {:.1} um ideal) and leaves its mean where it was ({:+.1} um) with the report error at {:+.1} um: it is a zero-mean excursion of the depth the A-scan shows, not a bias.",
        spatter.spread_um,
        base.spread_um,
        spatter.true_um - base.true_um,
        spatter.report_err_um
    );
    println!(
        "   * The budget is not additive. Summed term by term the true depth moves {:+.1} um; all at once it moves {:+.1} um. The depth map is a quarter power of the delivered power and inversely proportional to the speed, so a power drift and a speed error do not simply add, and no single scalar 'error' can stand in for the terms.",
        sum_true,
        all.true_um - base.true_um
    );
    println!(
        "   * Saturation: {} of {} A-scans clipped in every budget run, because every run asks \
              for the operating point, which sits inside the laser's band. The probe in section 1 \
              asks the same machine for 900 W: clipped to the band's {} W ceiling and flagged, \
              never silent. Saturation is the laser's clamp, not a machine error.",
        base.saturated,
        FRAMES,
        base_w * (1.0 + sim::MAX_ADJUST)
    );
    println!();
    println!("5. Status");
    println!("   synthetic   : no machine, no laser, no robot and no sensor behind any number;");
    println!("                every amplitude above is a labelled model choice (assumption).");
    println!("   not calibrated: nothing here was fitted to a real cell or to a cross-section,");
    println!("                and no measured machine accuracy is claimed or implied.");
    println!("   no predicted weld penetration: the depth is the model's own, from a");
    println!(
        "                three-anchor map; no line above is a weld recipe or a process window."
    );
    println!();
    println!(
        "   An error budget is a statement about which term moved which number in this model."
    );
    println!("   Replace any amplitude with a measured one and the line it belongs to becomes a");
    println!("   statement about a machine; until then it is a statement about the model.");
}
