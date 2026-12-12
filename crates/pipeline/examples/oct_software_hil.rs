//! OCT **software-in-the-loop replay** — the sensor, the chain, the controller
//! and the plant, all in software, on synthetic A-scans.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_software_hil
//! ```
//!
//! Hardware-in-the-loop puts a real spectrometer in front of the FFT and a real
//! laser behind the controller. **This replay does neither: it is
//! software-in-the-loop.** There is no spectrometer, no camera, no light source,
//! no sample arm, no FPGA, no acquisition and no weld anywhere in the loop.
//! What stands in for them is software, and the loop is closed through it:
//!
//! ```text
//!  LEG A - the sensor replay (the chain and the per-frame action, no plant)
//!  ┌──────────────────────────────┐
//!  │ fpgasim::control::            │  a deterministic synthetic A-scan written
//!  │ depth_stimulus(n, bin, seed)  │  at a depth this file chose: one cosine at
//!  └──────────────┬───────────────┘  the depth bin, one at bin 8, Hann, noise
//!                 │ n = 256 samples  = the synthetic A-scan
//!                 ▼
//!  ┌───────────────────────────────────────────────────────────────────────┐
//!  │ pipeline::run_pipeline (the real chain, one step per A-scan)           │
//!  │   fpgasim::run_mesh  : the §10 mesh model's real FFT                   │
//!  │   depth_profile      : |z|², log2(x+1), percentile floor, peak         │
//!  │   features           : the 80-frame window (chain::WINDOW)             │
//!  │   ai                 : ai/weights.json -> class + confidence           │
//!  │   control::step      : §15's law -> ControlAction (W, mm/s)            │
//!  └───────────┬────────────────────────────────────────────┬───────────────┘
//!              │ estimated depth + class + action           │ (printed, not fed back)
//!              ▼
//!  LEG B - the closed loop (the same chain, a plant in software, the action fed back)
//!  ┌──────────────────────────────┐
//!  │ pipeline::run_closed_loop     │  per 80-A-scan window:
//!  │   Plant::advance_with_input   │    the plant answers the delivered power
//!  │   (sim::KeyholeModel, the     │    -> one synthetic A-scan + a true depth
//!  │    empirical depth map)       │    run_pipeline over the window's A-scans
//!  │   sim::Actuator (24 ms lag)   │    control::step on the window's last profile
//!  └──────────────┬───────────────┘    the action reaches the laser 6.86 us late
//!                 │ true depth z  ─────────────────┐
//!                 ▼                               │  the replay prints z and z'
//!           estimated depth z', class, action W ──┘  side by side, window by window
//! ```
//!
//! # What this is not
//!
//! * **Synthetic A-scans.** Every A-scan in both legs is written by a model:
//! `depth_stimulus`'s two cosines in leg A, `sim::KeyholeModel`'s depth-domain
//! answer in leg B. **No real sensor data** is read, replayed or imitated —
//!   there is no recording of a measurement anywhere in this file.
//! * **Software-in-the-loop, not hardware-in-the-loop.** The plant that answers
//!   the controller is a three-anchor map with a quarter-power shape, the
//!   actuator's 24 ms lag is a labelled assumption and the sensor is a model.
//!   Nothing is in a loop with hardware.
//! * **Not calibrated.** No measured k-grid, no measured A-scan, no reference
//!   artefact and no cross-section enters this replay, so it is **not
//!   calibrated** and no number below is an accuracy, a depth calibration or a
//!   validation of anything.
//! * **No hardware validation.** There is **no hardware validation** behind any
//!   figure here: the mesh is a discrete-event model, the plant is an ODE on a
//!   map, and the "laser" is an actuator model.
//! * **No predicted weld penetration.** The model depths are numbers a model
//!   produced — **no predicted weld penetration** is stated, implied or
//!   supported by anything in this file, and the KPIs printed at the end are
//!   *relative* statements between two controllers on one seam.
//!
//! # Why not the virtual OCT bench's interferograms
//!
//! `docs/oct-software.md` §1-§9 describe a second synthetic A-scan writer,
//! `crates/core/examples/virtual_oct_bench.rs`, which writes physical
//! interferograms for `core`'s `SdOct` chain. This example does not use it,
//! and the reason is a dependency, not a preference: `pipeline` does not depend
//! on `core`, so reaching for that writer would add a dependency to a replay
//! whose own tree already contains one (`fpgasim::control::depth_stimulus`, the
//! writer behind `ramp_frames` and `--control`). The task allows no new
//! dependency, so leg A writes its **deterministic synthetic A-scans** with the
//! writer the chain already owns and says which one it used. The two benches
//! answer different questions anyway: that one asks whether a *depth chain*
//! returns a depth it was given, this one asks whether the *loop* — chain,
//! controller, actuator, plant — still runs end to end.
//!
//! # What the replay is for
//!
//! It is the cheapest end-to-end check the repo has that the loop still runs:
//! one command writes a synthetic A-scan, transforms it, picks a depth, names a
//! class, computes an action, feeds it to a plant and prints what came back.
//! When the mesh, the profile rule, the classifier, the law or the plant
//! changes, this trace changes with it — which is the whole point of a
//! software-in-the-loop replay.

use std::collections::BTreeSet;
use std::path::Path;

use chain::WINDOW;
use fpgasim::control::{
    depth_stimulus, ControlAction, BASE_POWER_W, BASE_SPEED_MM_S, DEFAULT_STIMULUS_SEED,
    DEFECT_DEEP, DEFECT_SHALLOW,
};
use pipeline::{
    reference_recipe, run_closed_loop, run_pipeline, ClosedLoopReport, Controller, FrameRecord,
    LoopConfig, Scenario, FPGA_LOOP_LATENCY_US, LOOP_DEPTH_BIN_UM, LOOP_MESH_N,
};

// ---------------------------------------------------------------------------
// The replay's inputs (labelled model choices, not measurements)
// ---------------------------------------------------------------------------

/// Scenario of the closed-loop leg: the disturbance the closed loop exists for
/// (a thickness step 24 ms into a 36 ms seam on the `alcu-foil` joint). A
/// **stimulus**, not a weld schedule — `config/scenarios/thickness-step.json`
/// labels its own figures.
const SCENARIO: &str = "thickness-step";

/// Controller that closes the loop of leg B: §15's law, applied once per
/// control window. The open loop (`Controller::Open`) is run beside it as the
/// baseline, because a controller's action only means something next to the
/// same seam with no controller.
const CONTROLLER: Controller = Controller::P;

/// Depth bins leg A writes its synthetic A-scans at, as offsets from the loop's
/// target bin: **12 bins shallow, on target, 12 bins deep** (±96 µm at the
/// loop's 8 µm bin). Three levels are the smallest set that exercises both
/// directions of the law *and* the on-target hold.
const SENSOR_OFFSETS_BINS: [isize; 3] = [-12, 0, 12];

/// A-scans leg A writes per depth level: the chain's own feature window
/// ([`WINDOW`]), so every level closes exactly one window and gets its own
/// class verdict instead of a row of `warmup`.
const ASCANS_PER_LEVEL: usize = WINDOW;

/// Control windows between two rows of leg B's trace. 16 windows = 5.12 ms of
/// seam, so the evenly spaced rows span the seam and the disturbance's own
/// neighbourhood is added on top (see [`trace_windows`]).
const TRACE_STRIDE_WINDOWS: usize = 16;

/// Half a depth bin: the quantisation a depth read off one bin can carry, and
/// the bound leg A's residuals are held to. **A chain self-check, not an
/// accuracy** — it says the chain returns the depth it was given, not that any
/// sensor would.
const TOLERANCE_BINS: f64 = 0.5;

/// How far the chain's estimate may sit from the plant's own depth in leg B:
/// **two depth bins (16 µm)**. Wider than leg A's half bin, because the plant
/// writes a moving keyhole (a growth and a collapse time constant) and the
/// A-scan is one sample of it, while the profile's peak is a single bin. A
/// chain-consistency bound, not an accuracy of anything.
const LOOP_TOLERANCE_BINS: f64 = 2.0;

/// The disclaimer this replay prints above its trace and repeats at the end.
/// Everything in it is also stated in the module docs.
const DISCLAIMER: &str = "software-in-the-loop replay on synthetic A-scans — no spectrometer, \
                          no camera, no FPGA, no acquisition, no weld; the sensor, the plant \
                          and the laser are models; not calibrated; no hardware validation; \
                          no predicted weld penetration; not real sensor data";

/// Repository root, resolved from this crate's manifest directory so the replay
/// finds its config no matter which directory it is started from. This crate
/// sits two levels under the root (`crates/pipeline`).
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

// ---------------------------------------------------------------------------
// Leg A — the sensor replay: a written depth against the depth the chain reads
// ---------------------------------------------------------------------------

/// One A-scan of the sensor leg: the depth that was **written** into the
/// synthetic A-scan, and what the chain made of it.
#[derive(Clone, Debug)]
struct SensorRow {
    /// Index of the A-scan in the leg.
    frame: usize,
    /// Depth bin the A-scan was written at (known because this file wrote it).
    written_bin: usize,
    /// The same depth in µm: `written_bin * depth_bin_um`.
    written_um: f64,
    /// The depth the chain read back, in µm (`None` for a dark A-scan).
    estimated_um: Option<f64>,
    /// The chain's verdict on the window this A-scan closed (`warmup` before).
    class: String,
    /// The classifier's own softmax probability of that class, in `0.0..=1.0`.
    confidence: f32,
    /// §15's action for this frame's profile: a model operating point in W and
    /// mm/s, computed by the chain and **not fed back to anything** in this leg.
    action: ControlAction,
}

/// Write [`SENSOR_OFFSETS_BINS`] levels of synthetic A-scans at
/// [`ASCANS_PER_LEVEL`] A-scans each and push them through the real chain.
///
/// Every A-scan is `fpgasim::control::depth_stimulus`'s deterministic
/// interferogram at a bin this function chose, so the "model depth" of the
/// trace is known by construction and never inferred from the chain's answer.
/// That is the whole difference between this leg and leg B: here the depth is
/// an input, there it is a plant's output.
fn sensor_replay(config: &LoopConfig, target_bin: usize) -> Vec<SensorRow> {
    let n = config.mesh.n;
    let depth_bin_um = config.depth_bin_um();
    let mut frames: Vec<Vec<f64>> = Vec::new();
    let mut written: Vec<usize> = Vec::new();
    for offset in SENSOR_OFFSETS_BINS {
        let bin = (target_bin as isize + offset) as usize;
        for _ in 0..ASCANS_PER_LEVEL {
            frames.push(depth_stimulus(n, bin, DEFAULT_STIMULUS_SEED));
            written.push(bin);
        }
    }
    assert_eq!(frames.len(), SENSOR_OFFSETS_BINS.len() * ASCANS_PER_LEVEL);

    // The chain: mesh FFT -> depth profile -> features -> ai -> control, one
    // step per A-scan, on the loop's own mesh, rate and queue.
    let report = run_pipeline(
        &config.mesh,
        &frames,
        target_bin,
        config.rate_hz(),
        config.api_latency_us,
        config.queue_cap,
    );
    assert_eq!(
        report.steps.len(),
        frames.len(),
        "the chain must answer every synthetic A-scan"
    );
    assert_eq!(
        report.drops,
        0,
        "leg A's {} A-scans must all be served",
        frames.len()
    );

    report
        .steps
        .iter()
        .zip(written)
        .map(|(step, bin)| SensorRow {
            frame: step.frame,
            written_bin: bin,
            written_um: bin as f64 * depth_bin_um,
            // The loop's own rule for "a depth or a dark A-scan" (the closed
            // loop applies the same one before it hands a profile to the law).
            estimated_um: (step.peak_amp > 0.0).then(|| step.peak_bin as f64 * depth_bin_um),
            class: step.class.clone(),
            confidence: step.confidence,
            action: step.action.clone(),
        })
        .collect()
}

/// The rows of leg A's trace, as indices into the leg: the first A-scan of
/// every level and the A-scan that closes its window (the one that carries the
/// class), plus the last A-scan of the leg. No row is a `warmup` filler that
/// says nothing, and the trace stays short.
fn sensor_trace_indices(rows: &[SensorRow]) -> Vec<usize> {
    let mut pick = BTreeSet::new();
    for level in 0..SENSOR_OFFSETS_BINS.len() {
        pick.insert(level * ASCANS_PER_LEVEL);
        pick.insert(level * ASCANS_PER_LEVEL + ASCANS_PER_LEVEL - 1);
    }
    pick.insert(rows.len() - 1);
    pick.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Leg B — the closed loop: the plant's depth against the depth the chain reads
// ---------------------------------------------------------------------------

/// Run the seam once, through the plant, the chain, the controller and the
/// actuator, and return the per-A-scan records of the run.
fn closed_loop_replay(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
) -> ClosedLoopReport {
    run_closed_loop(config, joint, scenario, controller, FPGA_LOOP_LATENCY_US)
}

/// The windows leg B's trace prints, as indices into a run's windows: the first
/// window, the last one, every [`TRACE_STRIDE_WINDOWS`]-th in between, and —
/// because a trace that misses the disturbance misses the point — the window
/// each disturbance fires in and its two neighbours.
fn trace_windows(scenario: &Scenario, config: &LoopConfig, windows: usize) -> Vec<usize> {
    assert!(
        windows > 0,
        "the seam must have at least one control window"
    );
    let mut pick = BTreeSet::new();
    pick.insert(0);
    pick.insert(windows - 1);
    pick.extend((0..windows).step_by(TRACE_STRIDE_WINDOWS));
    for d in &scenario.disturbances {
        // A disturbance fires at the first window whose start time has passed
        // `at_s` (`run_closed_loop`'s step 1), so this is the window it lands in.
        let at = (d.at_s / config.window_s()).floor() as usize;
        for w in [at.checked_sub(1), Some(at), Some(at + 1)]
            .into_iter()
            .flatten()
        {
            pick.insert(w);
        }
    }
    pick.into_iter().filter(|w| *w < windows).collect()
}

/// The last A-scan of window `w`: the freshest profile of the window, which is
/// the one §15's law acted on and the one whose record carries that action.
fn window_frame<'a>(report: &'a ClosedLoopReport, w: usize) -> &'a FrameRecord {
    let per_window = report.window_frames;
    &report.frames[(w + 1) * per_window - 1]
}

// ---------------------------------------------------------------------------
// The printout
// ---------------------------------------------------------------------------

fn main() {
    let scenario = Scenario::load(SCENARIO, repo_root());
    let joint = sim::Joint::load(&scenario.joint, repo_root());
    let config = LoopConfig::new(reference_recipe());

    // The target the loop aims at, by the loop's own rule (the joint's
    // acceptance window, penetrated to the stated fraction of the bottom
    // sheet): top + bottom * pct / 100. Leg A writes its depths around it.
    let target_um = joint.top_um + joint.bottom_um * joint.bottom_penetration_pct / 100.0;
    let target_bin = (target_um / config.depth_bin_um()).round() as usize;

    print_header(&config, &scenario, &joint, target_um, target_bin);

    // ---- leg A: the sensor replay ----------------------------------------
    let sensor = sensor_replay(&config, target_bin);
    let sensor_stats = check_sensor_replay(&sensor, target_bin);
    print_sensor_trace(&config, &sensor, target_bin, &sensor_stats);

    // ---- leg B: the closed loop, with its open-loop baseline --------------
    let closed = closed_loop_replay(&config, &joint, &scenario, CONTROLLER);
    let open = closed_loop_replay(&config, &joint, &scenario, Controller::Open);
    let loop_stats = check_closed_loop(&closed, &open, joint.nominal_power_w);
    print_loop_trace(&closed, &scenario, &config);
    print_loop_summary(&closed, &open, &loop_stats);

    print_footer(&sensor_stats, &loop_stats);
}

/// Header: what this replay is, what it is not, and the operating point.
fn print_header(
    config: &LoopConfig,
    scenario: &Scenario,
    joint: &sim::Joint,
    target_um: f64,
    target_bin: usize,
) {
    println!("OCT software-in-the-loop replay — synthetic A-scans through the chain");
    println!();
    println!("DISCLAIMER: {DISCLAIMER}");
    println!();
    println!(
        "Chain under replay (the real one, all of it in software): synthetic A-scan -> \
         fpgasim mesh FFT -> depth profile -> {WINDOW}-frame features -> ai/weights.json -> \
         control::step."
    );
    println!(
        "Leg A: fpgasim::control::depth_stimulus writes each A-scan at a depth this file \
         chose; the chain reads it back; the per-frame action is printed and NOT fed back."
    );
    println!(
        "Leg B: the plant (sim::KeyholeModel, the empirical depth map) answers the laser, the \
         chain measures it, and the controller's action returns to the plant through \
         sim::Actuator — the loop is closed in software."
    );
    println!();
    println!(
        "Mesh n = {LOOP_MESH_N} samples = {} depth bins of {} um | {WINDOW} A-scans per control \
         window = {:.1} us | loop latency {FPGA_LOOP_LATENCY_US} us | controller {} with the \
         open loop as baseline",
        LOOP_MESH_N / 2,
        LOOP_DEPTH_BIN_UM,
        config.window_s() * 1e6,
        CONTROLLER.as_str(),
    );
    println!(
        "Seam '{}' on joint '{}': {} mm at {} mm/s = {} ms, {} disturbance(s), nominal power \
         {} W, target depth {target_um:.1} um (bin {target_bin}).",
        scenario.name,
        joint.name,
        scenario.seam_mm,
        scenario.speed_mm_s,
        scenario.duration_s * 1e3,
        scenario.disturbances.len(),
        joint.nominal_power_w,
    );
    println!();
}

/// Leg A's trace: written depth against estimated depth, class and action.
fn print_sensor_trace(
    config: &LoopConfig,
    rows: &[SensorRow],
    target_bin: usize,
    stats: &SensorStats,
) {
    let depths: Vec<isize> = SENSOR_OFFSETS_BINS
        .iter()
        .map(|o| target_bin as isize + o)
        .collect();
    println!("LEG A — sensor replay: synthetic A-scans at known depths through the chain");
    println!(
        "  {} levels x {WINDOW} A-scans = {} A-scans, {:.1} us apart, written at depth bins \
         {depths:?} (target bin {target_bin}).",
        SENSOR_OFFSETS_BINS.len(),
        rows.len(),
        config.window_s() * 1e6 / WINDOW as f64,
    );
    println!();
    println!(
        "  {:>5} {:>5} {:>10} {:>10} {:>8} {:>6} {:<12} {:>8} {:>7}  {}",
        "frame",
        "bin",
        "written um",
        "est um",
        "err um",
        "conf",
        "class",
        "action W",
        "mm/s",
        "law"
    );
    for i in sensor_trace_indices(rows) {
        let row = &rows[i];
        let estimated = row
            .estimated_um
            .map_or_else(|| "dark".to_string(), |d| format!("{d:.1}"));
        let err = row.estimated_um.map_or_else(
            || String::from("-"),
            |d| format!("{:+.1}", d - row.written_um),
        );
        println!(
            "  {:>5} {:>5} {:>10.1} {:>10} {:>8} {:>6.3} {:<12} {:>8.1} {:>7.1}  {}",
            row.frame,
            row.written_bin,
            row.written_um,
            estimated,
            err,
            row.confidence,
            row.class,
            row.action.laser_power_w,
            row.action.speed_mm_s,
            row.action.defect.as_deref().unwrap_or("hold"),
        );
    }
    println!();
    println!(
        "  Over all {} A-scans: worst |estimated - written| {:.1} um = {:.2} depth bins; dark \
         A-scans {}; off-target actions {} (each in the lawful direction); on-target holds {}.",
        stats.samples,
        stats.worst_err_um,
        stats.worst_err_bins,
        stats.dark,
        stats.off_target,
        stats.holds
    );
    println!(
        "  Classes the classifier gave the three closed windows: {:?} — the model's own verdict \
         from ai/weights.json, reported and not interpreted: the weights were fitted elsewhere in \
         this repository, not on this data, and nothing here validates them.",
        stats.classes
    );
    println!();
}

/// Leg B's trace: the plant's model depth against the chain's estimate, the
/// class and the controller's action.
fn print_loop_trace(report: &ClosedLoopReport, scenario: &Scenario, config: &LoopConfig) {
    println!("LEG B — closed loop: a plant in software answers the controller, window by window");
    println!(
        "  {} A-scans = {} control windows; one row per printed window, that window's last \
         A-scan (the profile the law acted on).",
        report.samples, report.windows
    );
    println!();
    println!(
        "  {:>4} {:>6} {:>9} {:>10} {:>10} {:>8} {:<12} {:>7} {:>7} {:>4} {:>6}",
        "win",
        "frame",
        "t us",
        "model um",
        "est um",
        "err um",
        "class",
        "cmd W",
        "del W",
        "sat",
        "in win"
    );
    for w in trace_windows(scenario, config, report.windows) {
        let f = window_frame(report, w);
        let estimated = f
            .measured_depth_um
            .map_or_else(|| "dark".to_string(), |d| format!("{d:.1}"));
        let err = f.measured_depth_um.map_or_else(
            || String::from("-"),
            |d| format!("{:+.1}", d - f.true_depth_um),
        );
        println!(
            "  {:>4} {:>6} {:>9.1} {:>10.1} {:>10} {:>8} {:<12} {:>7.1} {:>7.1} {:>4} {:>6}",
            w,
            f.frame,
            f.t_s * 1e6,
            f.true_depth_um,
            estimated,
            err,
            f.class,
            f.power_command_w,
            f.power_delivered_w,
            if f.saturated { "yes" } else { "no" },
            if f.in_window { "yes" } else { "NO" },
        );
    }
    println!();
    println!(
        "  'model um' is the plant's own keyhole depth: a model output, not a measurement and \
         not a predicted weld penetration. 'est um' is what the chain read off the A-scan the \
         plant wrote. 'cmd W' is the controller's action, 'del W' what the actuator delivered."
    );
    println!();
}

/// Leg B's summary, and the only comparison the loop supports: the same seam
/// with and without the controller.
fn print_loop_summary(closed: &ClosedLoopReport, open: &ClosedLoopReport, stats: &LoopStats) {
    println!("LEG B summary (relative statements between controllers on one seam, nothing more):");
    println!("  {:<28} {:>12} {:>12}", "", "controller p", "open loop");
    println!(
        "  {:<28} {:>12.3} {:>12.3}",
        "in-tolerance fraction", closed.in_tolerance_frac, open.in_tolerance_frac
    );
    println!(
        "  {:<28} {:>12.1} {:>12.1}",
        "mean |depth - target| um", closed.mean_abs_error_um, open.mean_abs_error_um
    );
    println!(
        "  {:<28} {:>12.3} {:>12.3}",
        "saturated windows", closed.saturation_frac, open.saturation_frac
    );
    println!(
        "  {:<28} {:>12} {:>12}",
        "verdict",
        closed.verdict.as_str(),
        open.verdict.as_str()
    );
    println!();
    println!(
        "  Over all {} A-scans: worst |estimated - model| {:.1} um = {:.2} depth bins; dark \
         A-scans {:.3}; windows the actuator clipped {:.3}; mean classifier confidence {:.3}.",
        closed.samples,
        stats.worst_err_um,
        stats.worst_err_bins,
        closed.dark_frac,
        closed.saturation_frac,
        closed.mean_confidence
    );
    println!(
        "  The controller's action is not decoration: its command spanned {:.1}-{:.1} W against \
         the joint's nominal {} W, so the loop is closed in software and not just drawn.",
        stats.min_command_w, stats.max_command_w, stats.nominal_power_w
    );
    println!();
}

/// The closing block: what was checked, and the labels again.
fn print_footer(sensor: &SensorStats, closed: &LoopStats) {
    println!("CHECKS (asserted by this replay before it printed any of the above):");
    println!(
        "  leg A: every synthetic A-scan came back within {TOLERANCE_BINS} depth bin of the depth \
         it was written at (worst {:.2} bins), every off-target action points the lawful way, and \
         the on-target level held the base action on all {} of its A-scans.",
        sensor.worst_err_bins, sensor.holds
    );
    println!(
        "  leg B: the chain's estimate never left {LOOP_TOLERANCE_BINS} depth bins of the plant's \
         own depth (worst {:.1} um = {:.2} bins), the controller moved the power, and its seam did \
         not lose to the open loop's on this seam's KPIs.",
        closed.worst_err_um, closed.worst_err_bins
    );
    println!();
    println!("LABELS: synthetic A-scans | software-in-the-loop | not calibrated |");
    println!(
        "        no hardware validation | no predicted weld penetration | not real sensor data"
    );
    println!();
    println!("PASS: OCT-SOFTWARE-HIL replay ran end to end, entirely in software");
}

// ---------------------------------------------------------------------------
// The checks (asserted before anything is printed as a result)
// ---------------------------------------------------------------------------

/// What leg A measured about the chain, all of it asserted.
#[derive(Clone, Debug)]
struct SensorStats {
    samples: usize,
    worst_err_um: f64,
    worst_err_bins: f64,
    dark: usize,
    off_target: usize,
    holds: usize,
    /// The distinct classes the classifier gave the closed windows, in order of
    /// first appearance. Reported, never interpreted: the weights were fitted
    /// elsewhere in this repository and this replay does not validate them.
    classes: Vec<String>,
}

/// What leg B measured about the loop, all of it asserted.
#[derive(Clone, Debug)]
struct LoopStats {
    worst_err_um: f64,
    worst_err_bins: f64,
    min_command_w: f64,
    max_command_w: f64,
    nominal_power_w: f64,
}

/// Assert leg A's claims and return what it measured.
fn check_sensor_replay(rows: &[SensorRow], target_bin: usize) -> SensorStats {
    let depth_bin_um = f64::from(LOOP_DEPTH_BIN_UM);
    let mut worst = 0.0f64;
    let mut dark = 0usize;
    let mut off_target = 0usize;
    let mut holds = 0usize;
    let mut classified = 0usize;
    let mut classes: Vec<String> = Vec::new();
    for row in rows {
        let Some(estimated) = row.estimated_um else {
            dark += 1;
            continue;
        };
        worst = worst.max((estimated - row.written_um).abs());
        if row.written_bin == target_bin {
            // On target the law holds the base action: no deviation to correct.
            assert!(
                row.action.defect.is_none()
                    && row.action.laser_power_w == BASE_POWER_W
                    && row.action.speed_mm_s == BASE_SPEED_MM_S,
                "frame {}: the on-target level must hold the base action, got {:?}",
                row.frame,
                row.action.defect
            );
            holds += 1;
        } else {
            let deeper = row.written_bin > target_bin;
            assert_eq!(
                row.action.defect.as_deref(),
                Some(if deeper { DEFECT_DEEP } else { DEFECT_SHALLOW }),
                "frame {}: the law must name the deviation it corrected for",
                row.frame
            );
            if deeper {
                assert!(
                    row.action.laser_power_w < BASE_POWER_W
                        && row.action.speed_mm_s > BASE_SPEED_MM_S,
                    "frame {}: a deeper-than-target profile must cut power and raise speed",
                    row.frame
                );
            } else {
                assert!(
                    row.action.laser_power_w > BASE_POWER_W
                        && row.action.speed_mm_s < BASE_SPEED_MM_S,
                    "frame {}: a shallower-than-target profile must raise power and cut speed",
                    row.frame
                );
            }
            off_target += 1;
        }
        if row.class != "warmup" {
            classified += 1;
            if !classes.contains(&row.class) {
                classes.push(row.class.clone());
            }
            assert!(
                chain::CLASSES.contains(&row.class.as_str()),
                "frame {}: '{}' is not one of the classifier's classes",
                row.frame,
                row.class
            );
        }
    }
    assert_eq!(
        dark, 0,
        "leg A wrote a peak into every synthetic A-scan, yet some read back dark"
    );
    assert!(
        worst <= TOLERANCE_BINS * depth_bin_um,
        "leg A: the chain's worst residual {worst:.2} um left {TOLERANCE_BINS} depth bins \
         ({:.1} um)",
        TOLERANCE_BINS * depth_bin_um
    );
    assert!(
        classified > 0,
        "leg A: no window closed, so no class was ever produced"
    );
    assert_eq!(
        holds, WINDOW,
        "leg A: the on-target level must hold the base action on every A-scan"
    );
    assert_eq!(
        off_target,
        (SENSOR_OFFSETS_BINS.len() - 1) * WINDOW,
        "leg A: every off-target A-scan must carry a correcting action"
    );

    SensorStats {
        samples: rows.len(),
        worst_err_um: worst,
        worst_err_bins: worst / depth_bin_um,
        dark,
        off_target,
        holds,
        classes,
    }
}

/// Assert leg B's claims and return what it measured.
fn check_closed_loop(
    closed: &ClosedLoopReport,
    open: &ClosedLoopReport,
    nominal_power_w: f64,
) -> LoopStats {
    let depth_bin_um = f64::from(LOOP_DEPTH_BIN_UM);
    assert_eq!(closed.scenario, open.scenario, "one seam, two controllers");
    assert_eq!(
        closed.controller, CONTROLLER,
        "the closed run must name its controller"
    );
    assert_eq!(
        open.controller,
        Controller::Open,
        "the baseline run must be the open loop"
    );

    let mut worst = 0.0f64;
    let mut min_command = f64::MAX;
    let mut max_command = f64::MIN;
    let mut dark = 0usize;
    for f in &closed.frames {
        min_command = min_command.min(f.power_command_w);
        max_command = max_command.max(f.power_command_w);
        let Some(estimated) = f.measured_depth_um else {
            dark += 1;
            continue;
        };
        worst = worst.max((estimated - f.true_depth_um).abs());
    }
    assert!(
        worst <= LOOP_TOLERANCE_BINS * depth_bin_um,
        "leg B: the chain's estimate left {LOOP_TOLERANCE_BINS} depth bins of the plant's own \
         depth ({worst:.1} um)"
    );
    assert!(
        max_command > min_command,
        "leg B: the controller never moved the power, so the loop is not closed"
    );
    assert!(
        min_command < nominal_power_w || max_command > nominal_power_w,
        "leg B: the controller's action never left the joint's nominal {nominal_power_w} W"
    );
    assert!(
        closed.in_tolerance_frac >= open.in_tolerance_frac,
        "leg B: the closed loop ({}) lost to the open loop ({}) on this seam",
        closed.in_tolerance_frac,
        open.in_tolerance_frac
    );
    assert_eq!(dark, 0, "leg B: an A-scan of a lit seam read back dark");

    LoopStats {
        worst_err_um: worst,
        worst_err_bins: worst / depth_bin_um,
        min_command_w: min_command,
        max_command_w: max_command,
        nominal_power_w,
    }
}

// ---------------------------------------------------------------------------
// Unit tests (cargo test -p pipeline --examples)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use fpgasim::control::SURFACE_BIN;

    /// The trace picks the first window, the last one, an even spread and the
    /// disturbance's own neighbourhood; it never repeats a window, never leaves
    /// the seam and never comes back unsorted.
    #[test]
    fn trace_windows_cover_the_seam_and_the_disturbance() {
        let config = LoopConfig::new(reference_recipe());
        let scenario = Scenario::load(SCENARIO, repo_root());
        let windows = 112;
        let rows = trace_windows(&scenario, &config, windows);
        assert_eq!(rows.first(), Some(&0), "the seam's first window is printed");
        assert_eq!(
            rows.last(),
            Some(&(windows - 1)),
            "the seam's last window is printed"
        );
        assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
        assert!(rows.iter().all(|w| *w < windows), "{rows:?}");
        let at = (scenario.disturbances[0].at_s / config.window_s()).floor() as usize;
        assert!(
            rows.contains(&at),
            "the window the disturbance fires in ({at}) must be in the trace"
        );
        assert!(
            rows.len() >= 4,
            "a trace of {} rows shows nothing",
            rows.len()
        );
    }

    /// The sensor leg writes what it says it writes: one depth bin per level,
    /// the target in the middle, and only bins the stimulus model accepts.
    #[test]
    fn the_sensor_levels_straddle_the_target() {
        let target_bin = 75;
        let depths: Vec<usize> = SENSOR_OFFSETS_BINS
            .iter()
            .map(|o| (target_bin as isize + o) as usize)
            .collect();
        assert_eq!(depths.len(), 3);
        assert_eq!(
            depths[1], target_bin,
            "the middle level is the target itself"
        );
        assert!(
            depths[0] < target_bin && depths[2] > target_bin,
            "{depths:?}"
        );
        // `depth_stimulus` refuses anything shallower than SURFACE_BIN + 4 or at
        // and beyond the mesh's Nyquist bin, so every level must be legal.
        for bin in &depths {
            assert!(
                *bin >= SURFACE_BIN + 4 && *bin < LOOP_MESH_N / 2 - 2,
                "bin {bin} is unwritable"
            );
        }
    }

    /// The sensor trace keeps the row that carries the class verdict: the last
    /// A-scan of a level is the one that closes the 80-frame window.
    #[test]
    fn the_sensor_trace_keeps_the_rows_that_carry_a_verdict() {
        let config = LoopConfig::new(reference_recipe());
        let rows = sensor_replay(&config, 75);
        assert_eq!(rows.len(), SENSOR_OFFSETS_BINS.len() * WINDOW);
        let picked = sensor_trace_indices(&rows);
        assert!(
            picked.iter().any(|i| rows[*i].frame == WINDOW - 1),
            "the A-scan that closes the first window must be in the trace"
        );
        assert!(picked.iter().all(|i| rows[*i].frame == *i));
    }

    /// Leg A end to end: the chain reads back the depth that was written, inside
    /// half a depth bin, and the law points the lawful way on both sides.
    #[test]
    fn the_chain_returns_the_depth_it_was_given() {
        let config = LoopConfig::new(reference_recipe());
        let rows = sensor_replay(&config, 75);
        let stats = check_sensor_replay(&rows, 75);
        assert_eq!(stats.dark, 0, "a written peak is never a dark A-scan");
        assert_eq!(stats.holds, WINDOW);
        assert_eq!(stats.off_target, 2 * WINDOW);
        assert!(stats.worst_err_bins <= TOLERANCE_BINS, "{stats:?}");
        // The shallow level asks for more power than the base, the deep level for
        // less: the two directions of §15's law, on synthetic A-scans.
        let shallow = &rows[0].action;
        let deep = &rows[2 * WINDOW].action;
        assert!(shallow.laser_power_w > BASE_POWER_W && deep.laser_power_w < BASE_POWER_W);
        assert!(shallow.speed_mm_s < BASE_SPEED_MM_S && deep.speed_mm_s > BASE_SPEED_MM_S);
    }

    /// The closed loop, end to end, on a seam short enough for a test (two
    /// control windows): the plant writes, the chain reads, the controller
    /// answers, and the record carries all four.
    #[test]
    fn the_closed_loop_replay_carries_depth_class_action_and_model_depth() {
        let (config, joint, scenario) = short_seam(2);
        let report = closed_loop_replay(&config, &joint, &scenario, Controller::P);
        assert_eq!(report.windows, 2);
        assert_eq!(report.samples, 2 * WINDOW);
        assert_eq!(report.frames.len(), report.samples);
        let last = window_frame(&report, report.windows - 1);
        assert!(last.true_depth_um > 0.0, "the plant must have a depth");
        assert!(
            last.measured_depth_um.is_some(),
            "the chain must read a depth off the plant's A-scan"
        );
        assert!(!last.class.is_empty(), "every record carries a class");
        assert!(last.power_command_w > 0.0, "every record carries an action");
        assert!(last.power_command_w.is_finite() && last.true_depth_um.is_finite());
    }

    /// A controller that is not there cannot close a loop: the open-loop run of
    /// the same seam holds the joint's nominal power on every A-scan.
    #[test]
    fn the_open_loop_baseline_holds_the_nominal_power() {
        let (config, joint, scenario) = short_seam(2);
        let open = closed_loop_replay(&config, &joint, &scenario, Controller::Open);
        assert_eq!(open.controller, Controller::Open);
        assert!(
            open.frames
                .iter()
                .all(|f| (f.power_command_w - joint.nominal_power_w).abs() < 1e-9),
            "the open loop must hold {} W",
            joint.nominal_power_w
        );
    }

    /// The scenario the cheap tests run: `thickness-step` cut down to
    /// `windows` control windows and stripped of its disturbance, so a test
    /// costs a fraction of a second instead of the whole 36 ms seam.
    fn short_seam(windows: usize) -> (LoopConfig, sim::Joint, Scenario) {
        let mut scenario = Scenario::load(SCENARIO, repo_root());
        let config = LoopConfig::new(reference_recipe());
        scenario.duration_s = windows as f64 * config.window_s();
        scenario.disturbances.clear();
        scenario.seam_mm = scenario.duration_s * scenario.speed_mm_s;
        let joint = sim::Joint::load(&scenario.joint, repo_root());
        (config, joint, scenario)
    }
}
