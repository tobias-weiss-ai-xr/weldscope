//! PRODUCTION STATION — the e2e closed loop run as a **batch of joints**, and
//! the KPIs a station answers with.
//!
//! ```text
//! cargo run -q -p pipeline --example production_station
//! ```
//!
//! **Synthetic seams on a model plant. Not calibrated. No hardware validation.
//! No predicted weld penetration. Not measured factory data.** Nothing here
//! was welded, timed on a line or counted off a conveyor: every seam below is
//! `pipeline::run_closed_loop` replaying a scenario file of `config/scenarios`
//! through the empirical depth map, the mesh chain, §15's law and a
//! first-order actuator, and every KPI below is **that model's own arithmetic**
//! on those replays. A station's real throughput is set by its handling
//! equipment, its uptime and its crew, none of which this repo models — so the
//! one handling figure this file needs is a **labelled assumption**
//! ([`HANDLING_S`]), printed next to the sensitivity that shows it dominates.
//!
//! # What this example adds, and what it reuses
//!
//! It adds **nothing** to the loop: the plant, the chain, the controller, the
//! actuator, the verdict rule (`Verdict`) and the per-A-scan record
//! (`FrameRecord`) are the ones `crates/pipeline/src/closed_loop.rs` already
//! publishes and `cargo run -p pipeline --bin e2e` already prints for *one*
//! seam. What it adds is the **station's point of view**: instead of one seam's
//! KPIs, a batch of joints — several seams, several joints, several parts whose
//! sensor realisation differs — aggregated into pass/scrap, first-pass yield,
//! throughput in joints per hour, cycle time, and the four availability
//! statistics a station tracks (dark A-scans, actuator saturation, blow-through,
//! temperature exceedance).
//!
//! ```text
//!  config/scenarios/<seam>.json    config/joints/<joint>.json
//!         (the seam: length, speed,       (the part: two sheets and
//!          what goes wrong, and when)      its acceptance window)
//!               │                                   │
//!               └────────────────┬──────────────────┘
//!                                ▼
//!        ┌───────────────────────────────────────────────────┐
//!        │ ONE JOINT = one run of pipeline::run_closed_loop  │
//!        │   plant -> chain -> controller -> actuator        │
//!        │   -> Verdict (pass / scrap) + one FrameRecord     │
//!        │      per A-scan                                   │
//!        └───────────────────────────────────────────────────┘
//!                                │
//!                                │ x REPEATS per (seam, joint), each at its own
//!                                │ position in the published natural bands
//!                                ▼
//!        ┌───────────────────────────────────────────────────┐
//!        │ BATCH (this file)                                 │
//!        │   pass / scrap / first-pass yield / scrap cause   │
//!        │   cycle time = weld s + handling s (assumed)      │
//!        │   throughput joints/h = 3600 / cycle time         │
//!        │   dark, saturation, blow-through, temp            │
//!        └───────────────────────────────────────────────────┘
//! ```
//!
//! # The three things a reader must not take away
//!
//! 1. **The throughput is not a station's throughput.** It is
//!    `3600 / (weld time + an assumed handling time)`. The weld is 24–48 ms of
//!    it and the assumption is the rest, so the number moves by the assumption
//!    and not by anything the model computed about welding.
//! 2. **The scrap is the model's verdict, not a quality record.** A seam scraps
//!    when one A-scan leaves the joint's acceptance window or exceeds the
//!    ledger's `T_crit` — a rule of this model, applied to a synthetic seam, on
//!    a plant anchored on three published points and fitted to nothing.
//! 3. **Part-to-part variation is not modelled.** Two joints of the same job
//!    differ only in the sensor's seed and three unmeasured realism
//!    assumptions (the natural bands the pipeline already publishes); the weld
//!    itself is identical every time, so the scatter below is the *sensor's*
//!    scatter and not a factory's.

use std::path::Path;
use std::time::Instant;

use pipeline::{
    natural_band_position, natural_band_values, reference_recipe, run_closed_loop, Controller,
    FrameRecord, LoopConfig, Scenario, Verdict, FPGA_LOOP_LATENCY_US,
};

// ---------------------------------------------------------------------------
// The batch (labelled model choices, not measurements)
// ---------------------------------------------------------------------------

/// The joint every scenario file in `config/scenarios` names, and therefore the
/// only joint whose seams are published: `alcu-foil`, Al 1050 450 µm on
/// Ni-plated Cu 300 µm (doi:10.2351/7.0000336).
const PRIMARY_JOINT: &str = "alcu-foil";

/// A second joint, so the batch has more than one part in it: the 0.9 mm
/// busbar on a 0.3 mm 21700 cell terminal (doi:10.1016/j.jmrt.2024.10.012).
/// **The repo publishes no scenario for it** — every scenario file names
/// `alcu-foil` — so its seams here borrow the *seam geometry* of three
/// `alcu-foil` scenarios and say so on every row. Its own file already says the
/// rest: the ledger carries no busbar power or speed, the depth map is anchored
/// on the Al-Cu tab only, and any KPI on this joint is a statement about the
/// model and not about a busbar weld.
const SECOND_JOINT: &str = "busbar-21700";

/// The seams of the batch: one disturbance family each, so the KPIs it
/// produces are attributable rather than blended.
///
/// | seam | what hits the joint | why it is in the batch |
/// |---|---|---|
/// | `spatter` | the keyhole wobbles ±60 µm at 1.2 kHz | a weld-pool disturbance: the loop can see it and cannot fix it |
/// | `power-drift` | the laser's delivery drops −30 W | a delivery disturbance: the loop's reason to exist |
/// | `beam-offset` | the measuring spot leaves the keyhole | blinds the sensor, moves no weld: the dark-A-scan case |
/// | `gap` | an air gap opens in the joint | the one seam that scraps on the primary joint, so the yield is not 1.000 by construction |
///
/// A **stimulus set, not a product mix**: no source states how often any of
/// these occurs on a line, so the batch does not weight them by a frequency
/// nobody has measured.
const SEAMS: [&str; 4] = ["spatter", "power-drift", "beam-offset", "gap"];

/// Joints per (seam, joint) on the primary joint. Three, because the natural
/// bands' deterministic interpolation puts one joint at the bottom of every
/// band, one in the middle (the reference recipe's own operating point) and one
/// at the top — the smallest set that shows the scatter without an RNG.
const REPEATS: usize = 3;

/// The second joint's seams: three of the four, so its rows are comparable with
/// the primary joint's without paying for a fourth.
const SECOND_JOINT_SEAMS: [&str; 3] = ["spatter", "beam-offset", "gap"];

/// Joints per seam on the second joint: one, at the reference operating point.
/// Enough to show what the model says about that joint; not enough to call a
/// distribution.
const SECOND_JOINT_REPEATS: usize = 1;

/// The controller the station runs: §15's law, applied once per control window
/// — the same default `e2e` runs. A station runs one controller, so the batch
/// does; the other two appear once, on one seam, in the A/B block.
const CONTROLLER: Controller = Controller::P;

/// The seam the controller A/B runs on: the disturbance a controller exists to
/// answer, on the primary joint, [`AB_REPEATS`] times per controller.
const AB_SEAM: &str = "spatter";

/// Joints per controller in the A/B block.
const AB_REPEATS: usize = 2;

/// First sensor seed of the batch, and the seed each joint's repeat adds to:
/// the `e2e --natural-seed` default, so a joint of this batch and a trial of
/// that audit are the same kind of object.
const NATURAL_SEED: u64 = 17;

/// Non-weld time per joint, in seconds: clamp, index, laser on/off, unclamp,
/// the station's own inspection record.
///
/// **A LABELLED ASSUMPTION, AND THE ONE NUMBER ON THIS PAGE THAT IS NOT THE
/// MODEL'S.** No paper in `docs/literature.md` and no entry of
/// `config/sources.json` states a takt, a handling time or an uptime for a
/// battery-tab welding station; the corpus is silent, so this file says so
/// instead of inventing a source. It exists because "joints per hour" needs a
/// cycle and a cycle needs a non-weld part; the seam alone would give
/// 75 000–150 000 joints/h, which is a weld's duration and not a station.
/// [`HANDLING_SENSITIVITY_S`] prints the throughput at three values of it, so a
/// reader can see how much of the KPI is this constant.
const HANDLING_S: f64 = 1.5;

/// The handling values the sensitivity block prints, in seconds. The middle one
/// is [`HANDLING_S`]; the first is the "weld only" bound, which is what the
/// model can state without assuming anything about a station.
const HANDLING_SENSITIVITY_S: [f64; 3] = [0.0, 1.5, 3.0];

/// Seconds per hour, spelled once so no KPI hides a unit conversion.
const SECONDS_PER_HOUR: f64 = 3600.0;

/// The state of everything below, printed once at the top of the run and again
/// at the bottom: what this page is, and the four things it is not.
const STATE: &str = "synthetic seams on a model plant — not calibrated, no hardware \
                     validation, no predicted weld penetration, not measured factory data";

fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

// ---------------------------------------------------------------------------
// One joint's KPIs
// ---------------------------------------------------------------------------

/// What one seam's A-scans did, counted off the loop's own `FrameRecord`s.
///
/// Counted here and not read off the report's fractions so that the batch can
/// add them up: a fraction cannot be averaged over seams of different length,
/// a count can.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tally {
    /// A-scans of the seam.
    samples: usize,
    /// A-scans the chain found **no depth** on (`measured_depth_um == None`):
    /// the strongest return sat under the loop's own detector floor.
    dark: usize,
    /// A-scans of windows in which the actuator clipped the law's request.
    saturated: usize,
    /// A-scans whose **true** depth sat inside the joint's acceptance window.
    in_window: usize,
}

impl Tally {
    /// Count a seam's A-scans.
    fn of(frames: &[FrameRecord]) -> Tally {
        let mut t = Tally::default();
        for f in frames {
            t.samples += 1;
            t.dark += usize::from(f.measured_depth_um.is_none());
            t.saturated += usize::from(f.saturated);
            t.in_window += usize::from(f.in_window);
        }
        t
    }

    fn dark_frac(&self) -> f64 {
        frac(self.dark, self.samples)
    }

    fn saturation_frac(&self) -> f64 {
        frac(self.saturated, self.samples)
    }

    fn in_tolerance_frac(&self) -> f64 {
        frac(self.in_window, self.samples)
    }

    /// Add another seam's counts to this one.
    fn add(&mut self, other: Tally) {
        self.samples += other.samples;
        self.dark += other.dark;
        self.saturated += other.saturated;
        self.in_window += other.in_window;
    }
}

/// `part / whole` as a fraction, and `0.0` for an empty seam — never a NaN and
/// never a division by zero, so a batch that ran nothing still prints.
fn frac(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64
    }
}

/// One joint of the batch: a seam, a part, a controller, and what happened.
#[derive(Clone, Debug, PartialEq)]
struct JointRun {
    seam: String,
    joint: String,
    controller: Controller,
    verdict: Verdict,
    blow_through: bool,
    temp_exceeded: bool,
    peak_temp_c: f64,
    mean_abs_error_um: f64,
    /// Seconds the laser was on the seam (`scenario.duration_s`, which the
    /// scenario file derives from `seam_mm / speed_mm_s`).
    weld_s: f64,
    /// Which joint of its job this is, and how many the job has: the two inputs
    /// that place it in the natural bands, kept so a replay reproduces them.
    repeat: usize,
    repeats: usize,
    tally: Tally,
    /// The chain's exposure-to-action latency of the run, in µs.
    chain_us: f64,
    /// Duration of one control window, in µs.
    window_us: f64,
    /// Frames the realtime queue dropped.
    drops: usize,
    /// Whether the chain kept up with the line rate.
    meets_rate: bool,
}

impl JointRun {
    /// Read one joint off the loop's own report. Nothing is recomputed here
    /// that the loop has not already decided: the verdict, the flags and the
    /// per-A-scan records are `run_closed_loop`'s.
    fn of(report: &pipeline::ClosedLoopReport, weld_s: f64, window_us: f64) -> JointRun {
        JointRun {
            seam: report.scenario.clone(),
            joint: report.joint.clone(),
            controller: report.controller,
            verdict: report.verdict,
            blow_through: report.blow_through,
            temp_exceeded: report.temp_exceeded,
            peak_temp_c: report.peak_temp_c,
            mean_abs_error_um: report.mean_abs_error_um,
            weld_s,
            repeat: 0,
            repeats: 1,
            tally: Tally::of(&report.frames),
            chain_us: report.pipeline.end_to_end_us(),
            window_us,
            drops: report.pipeline.drops,
            meets_rate: report.pipeline.meets_rate,
        }
    }

    /// Whether this seam had an A-scan outside the acceptance window — the
    /// first of the three scrap causes (`Verdict` scrap's window rule).
    fn left_window(&self) -> bool {
        self.tally.in_window < self.tally.samples
    }

    /// The scrap causes this seam names, in the order the batch prints them.
    /// **They overlap by construction**: a blow-through also leaves the window,
    /// so a seam can name two causes and the batch says so instead of sharing
    /// one scrap out between them.
    fn causes(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.left_window() {
            out.push("out-of-window");
        }
        if self.blow_through {
            out.push("blow-through");
        }
        if self.temp_exceeded {
            out.push("temp-exceeded");
        }
        out
    }
}

/// The batch: every joint the station attempted, and the KPIs it adds up to.
#[derive(Clone, Debug, Default, PartialEq)]
struct Batch {
    runs: Vec<JointRun>,
}

impl Batch {
    fn new(runs: Vec<JointRun>) -> Batch {
        Batch { runs }
    }

    /// Joints the station attempted.
    fn attempted(&self) -> usize {
        self.runs.len()
    }

    /// Joints that passed every A-scan of the seam.
    fn passed(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| r.verdict == Verdict::Pass)
            .count()
    }

    /// Joints the verdict rule scrapped.
    fn scrapped(&self) -> usize {
        self.attempted() - self.passed()
    }

    /// First-pass yield: passed / attempted. **The model's verdict, not a
    /// quality record** — nothing was reworked, re-inspected or returned.
    fn first_pass_yield(&self) -> f64 {
        frac(self.passed(), self.attempted())
    }

    /// Scrap rate: scrapped / attempted, i.e. `1 - first_pass_yield`.
    fn scrap_rate(&self) -> f64 {
        frac(self.scrapped(), self.attempted())
    }

    /// Scrapped joints that named each cause. The three sum to **more** than
    /// [`Self::scrapped`] whenever a seam names two.
    fn scrapped_by_cause(&self) -> [(&'static str, usize); 3] {
        let scrap = |f: &dyn Fn(&JointRun) -> bool| {
            self.runs
                .iter()
                .filter(|r| r.verdict == Verdict::Scrap && f(r))
                .count()
        };
        [
            ("out-of-window", scrap(&|r| r.left_window())),
            ("blow-through", scrap(&|r| r.blow_through)),
            ("temp-exceeded", scrap(&|r| r.temp_exceeded)),
        ]
    }

    /// Every A-scan of the batch, counted once.
    fn tally(&self) -> Tally {
        let mut t = Tally::default();
        for r in &self.runs {
            t.add(r.tally);
        }
        t
    }

    /// Joints that blew through, whatever their verdict.
    fn blow_through(&self) -> usize {
        self.runs.iter().filter(|r| r.blow_through).count()
    }

    /// Joints that exceeded the ledger's `T_crit`, whatever their verdict.
    fn temp_exceeded(&self) -> usize {
        self.runs.iter().filter(|r| r.temp_exceeded).count()
    }

    /// Hottest A-scan of the batch, in °C.
    fn max_peak_temp_c(&self) -> f64 {
        self.runs
            .iter()
            .map(|r| r.peak_temp_c)
            .fold(f64::MIN, f64::max)
    }

    /// Mean `|true depth - target|` of the batch in µm, **weighted by each
    /// seam's A-scans**: an unweighted mean of seam means would let a 24 ms
    /// seam count as much as a 48 ms one.
    fn mean_abs_error_um(&self) -> f64 {
        let samples = self.tally().samples;
        if samples == 0 {
            return 0.0;
        }
        self.runs
            .iter()
            .map(|r| r.mean_abs_error_um * r.tally.samples as f64)
            .sum::<f64>()
            / samples as f64
    }

    /// Mean weld time per joint, in seconds — the model's own figure, from the
    /// scenario files.
    fn mean_weld_s(&self) -> f64 {
        let n = self.attempted();
        if n == 0 {
            return 0.0;
        }
        self.runs.iter().map(|r| r.weld_s).sum::<f64>() / n as f64
    }

    /// Cycle time per joint: the weld plus the station's non-weld time.
    ///
    /// The weld is the model's; `handling_s` is the caller's labelled
    /// assumption ([`HANDLING_S`]). Adding them is the whole of this KPI.
    fn cycle_time_s(&self, handling_s: f64) -> f64 {
        self.mean_weld_s() + handling_s
    }

    /// Throughput in **attempted** joints per hour: `3600 / cycle time`.
    fn joints_per_hour(&self, handling_s: f64) -> f64 {
        joints_per_hour(self.cycle_time_s(handling_s))
    }

    /// Good joints per hour: the throughput times the first-pass yield, i.e.
    /// the joints that leave the station without a rework loop.
    fn good_joints_per_hour(&self, handling_s: f64) -> f64 {
        self.joints_per_hour(handling_s) * self.first_pass_yield()
    }

    /// Cycle time a *good* joint costs, in seconds: `cycle / first-pass yield`.
    /// [`f64::INFINITY`] when nothing passed, because then no amount of cycles
    /// produces a good joint — printed as `n/a`, never as a number.
    fn seconds_per_good_joint(&self, handling_s: f64) -> f64 {
        let y = self.first_pass_yield();
        if y == 0.0 {
            f64::INFINITY
        } else {
            self.cycle_time_s(handling_s) / y
        }
    }

    /// The bound the model can state without assuming a station: how many
    /// seams fit into an hour if the joint were nothing but its weld.
    fn seam_only_joints_per_hour(&self) -> f64 {
        joints_per_hour(self.mean_weld_s())
    }

    /// The chain's timing of the batch: every run shares one mesh and one frame
    /// count per window, so the first run's figures are the batch's.
    fn chain(&self) -> (f64, f64, usize, bool) {
        self.runs
            .first()
            .map(|r| (r.chain_us, r.window_us, r.drops, r.meets_rate))
            .unwrap_or((0.0, 0.0, 0, false))
    }

    /// The batch split per (seam, joint): what a job's row prints.
    fn jobs(&self) -> Vec<Batch> {
        self.split_by(|r| format!("{}/{}", r.seam, r.joint))
    }

    /// The batch split per part, in first-seen order: what the yield-per-part
    /// line prints.
    fn parts(&self) -> Vec<Batch> {
        self.split_by(|r| r.joint.clone())
    }

    /// Split the batch on a key, preserving first-seen order and every joint
    /// exactly once — the jobs and the parts are both the batch, re-grouped.
    fn split_by(&self, key: impl Fn(&JointRun) -> String) -> Vec<Batch> {
        let mut keys: Vec<String> = Vec::new();
        for r in &self.runs {
            let k = key(r);
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        keys.into_iter()
            .map(|k| Batch::new(self.runs.iter().filter(|r| key(r) == k).cloned().collect()))
            .collect()
    }
}

/// A duration for the page: `1.53 s`, or `n/a` when the model has none — a
/// batch that scrapped every joint has no cycle time per *good* joint, and
/// printing `inf` there would look like a very large station.
fn seconds(s: f64) -> String {
    if s.is_infinite() {
        "n/a".to_string()
    } else {
        format!("{s:.2} s")
    }
}

/// Joints per hour of a cycle time, in seconds. Refuses a non-positive cycle
/// rather than dividing by zero: a station cannot attempt infinite joints.
fn joints_per_hour(cycle_s: f64) -> f64 {
    assert!(
        cycle_s.is_finite() && cycle_s > 0.0,
        "a cycle time must be a positive number of seconds, got {cycle_s}"
    );
    SECONDS_PER_HOUR / cycle_s
}

/// The recipe of joint `repeat` of `repeats`: the reference recipe with its
/// sensor seed and its three realism parameters moved to that repeat's position
/// in the bands the pipeline already publishes
/// ([`natural_band_position`], [`natural_band_values`]).
///
/// **The published interpolation, not a draw**: no RNG, so the batch is a
/// function of `(seam, joint, repeat)` alone and replays bit for bit. What
/// varies is the *sensor*; the weld, the plant, the controller and the actuator
/// are identical on every joint of a job.
fn varied_recipe(base: &sim::SimConfig, repeat: usize, repeats: usize) -> sim::SimConfig {
    let position = natural_band_position(repeat, repeats);
    let (surface, secondary, noise) =
        natural_band_values(position, f64::from(base.detector_noise_amp));
    let mut recipe = base.clone();
    recipe.seed = NATURAL_SEED.wrapping_add(repeat as u64);
    recipe.surface_amp = surface as f32;
    recipe.secondary_amp = secondary as f32;
    recipe.detector_noise_amp = noise as f32;
    recipe
}

/// Run one joint of the batch through the published closed loop and read its
/// KPIs off the report.
fn run_joint(
    base: &sim::SimConfig,
    scenario: &Scenario,
    joint: &sim::Joint,
    controller: Controller,
    repeat: usize,
    repeats: usize,
) -> JointRun {
    let config = LoopConfig::new(varied_recipe(base, repeat, repeats));
    let window_us = config.window_s() * 1e6;
    let report = run_closed_loop(&config, joint, scenario, controller, FPGA_LOOP_LATENCY_US);
    let mut run = JointRun::of(&report, scenario.duration_s, window_us);
    run.repeat = repeat;
    run.repeats = repeats;
    run
}

/// The batch: [`SEAMS`] × [`REPEATS`] on the primary joint, then
/// [`SECOND_JOINT_SEAMS`] × [`SECOND_JOINT_REPEATS`] on the second one.
fn run_batch(base: &sim::SimConfig, root: &Path) -> Vec<JointRun> {
    let mut runs = Vec::with_capacity(SEAMS.len() * REPEATS + SECOND_JOINT_SEAMS.len());
    let primary = sim::Joint::load(PRIMARY_JOINT, root);
    for seam in SEAMS {
        let scenario = Scenario::load(seam, root);
        assert_eq!(
            scenario.joint, primary.name,
            "{seam}: this batch runs the primary joint on the seams published for it"
        );
        for repeat in 0..REPEATS {
            runs.push(run_joint(
                base, &scenario, &primary, CONTROLLER, repeat, REPEATS,
            ));
        }
    }
    // The second joint has no scenario of its own, so it borrows the seam
    // *geometry* of three published seams. `run_closed_loop` takes the joint and
    // the seam separately and the report names both, so the row below says
    // `busbar-21700` next to a seam file whose `joint` field says `alcu-foil` —
    // the mismatch is the finding, and it is printed rather than hidden.
    let second = sim::Joint::load(SECOND_JOINT, root);
    for seam in SECOND_JOINT_SEAMS {
        let scenario = Scenario::load(seam, root);
        for repeat in 0..SECOND_JOINT_REPEATS {
            runs.push(run_joint(
                base,
                &scenario,
                &second,
                CONTROLLER,
                repeat,
                SECOND_JOINT_REPEATS,
            ));
        }
    }
    runs
}

/// The controller A/B: one seam, two more controllers, so the batch's
/// controller is seen next to the ones it is not.
fn run_controller_ab(base: &sim::SimConfig, root: &Path) -> Vec<Batch> {
    let scenario = Scenario::load(AB_SEAM, root);
    let joint = sim::Joint::load(PRIMARY_JOINT, root);
    [Controller::Open, Controller::PI]
        .into_iter()
        .map(|controller| {
            Batch::new(
                (0..AB_REPEATS)
                    .map(|repeat| {
                        run_joint(base, &scenario, &joint, controller, repeat, AB_REPEATS)
                    })
                    .collect(),
            )
        })
        .collect()
}

fn main() {
    let started = Instant::now();
    let root = repo_root();
    let base = reference_recipe();
    let total = SEAMS.len() * REPEATS + SECOND_JOINT_SEAMS.len() * SECOND_JOINT_REPEATS;

    print_header(&base, total);

    let t_batch = Instant::now();
    let batch = Batch::new(run_batch(&base, root));
    // A replay that does not reproduce is not a replay: the first joint of the
    // batch, run again from the same inputs, must give the same KPIs.
    let first = batch.runs[0].clone();
    let replay = {
        let scenario = Scenario::load(&first.seam, root);
        let joint = sim::Joint::load(&first.joint, root);
        run_joint(
            &base,
            &scenario,
            &joint,
            first.controller,
            first.repeat,
            first.repeats,
        )
    };
    let t_ab = Instant::now();
    let ab = run_controller_ab(&base, root);
    let batch_s = t_ab - t_batch;
    let ab_s = t_ab.elapsed();

    // The relations first, the numbers after: a station whose own arithmetic
    // does not hold refuses to print its KPIs rather than printing them with a
    // failing check at the bottom where nobody reads it.
    let checks = check_all(&batch, &ab, &first, &replay);
    let broken = checks.iter().filter(|(_, ok, _)| !ok).count();
    if broken > 0 {
        println!("REFUSING TO PRINT: {broken} of the station's own relations do not hold.");
        print_checks(&checks);
        std::process::exit(1);
    }

    print_jobs(&batch);
    print_station_kpis(&batch);
    print_sensitivity(&batch);
    print_controller_ab(&ab);
    print_checks(&checks);
    print_cost(
        started,
        batch_s,
        ab_s,
        batch.attempted() + ab.iter().map(Batch::attempted).sum::<usize>() + 1,
    );

    println!("STATE: {STATE}");
    println!();
    println!("  {}", pipeline::DISCLAIMER);
}

// ---------------------------------------------------------------------------
// What it prints
// ---------------------------------------------------------------------------

fn print_header(base: &sim::SimConfig, total: usize) {
    let config = LoopConfig::new(base.clone());
    println!("WeldScope PRODUCTION STATION — the e2e closed loop run as a batch of joints");
    println!();
    println!("  STATE     : {STATE}");
    println!();
    println!(
        "  batch     : {total} joints = {} seam(s) x {REPEATS} on '{PRIMARY_JOINT}' + {} seam(s) x \
         {SECOND_JOINT_REPEATS} on '{SECOND_JOINT}' (seams: {} / {})",
        SEAMS.len(),
        SECOND_JOINT_SEAMS.len(),
        SEAMS.join(", "),
        SECOND_JOINT_SEAMS.join(", ")
    );
    println!(
        "  controller: {} (the station runs one controller; open and pi appear in the A/B block)",
        CONTROLLER.as_str()
    );
    println!(
        "  loop      : {} A-scans per control window = {:.0} us, {} pt mesh, line rate {} Hz",
        config.window_frames(),
        config.window_s() * 1e6,
        config.mesh.n,
        config.rate_hz() as u64
    );
    println!(
        "  per joint : sensor seed {} + repeat, surface/secondary/detector interpolated across \
         the pipeline's own natural bands (no RNG, so a joint replays)",
        NATURAL_SEED
    );
    println!();
    println!(
        "  MODEL-LEVEL ONLY: every seam below is a synthetic seam on the empirical depth map;"
    );
    println!(
        "  no weld was made, no station was timed, and no KPI below is measured factory data."
    );
    println!();
}

/// One row per (seam, joint): the job's pass/scrap and its availability.
fn print_jobs(batch: &Batch) {
    println!("1. THE BATCH, PER JOB (each row = the joints of one seam on one part)");
    println!();
    println!(
        "  {:<13} {:<14} {:>4} {:>5} {:>6} {:>6} {:>6} {:>5} {:>5} {:>7} {:>8} {:>8}",
        "seam",
        "joint",
        "n",
        "pass",
        "scrap",
        "dark",
        "sat",
        "blow",
        "temp",
        "err um",
        "in-tol",
        "weld ms"
    );
    for job in batch.jobs() {
        let (seam, joint) = (job.runs[0].seam.clone(), job.runs[0].joint.clone());
        let t = job.tally();
        println!(
            "  {:<13} {:<14} {:>4} {:>5} {:>6} {:>6.3} {:>6.3} {:>5} {:>5} {:>7.1} {:>8.3} {:>8.1}",
            seam,
            joint,
            job.attempted(),
            job.passed(),
            job.scrapped(),
            t.dark_frac(),
            t.saturation_frac(),
            job.blow_through(),
            job.temp_exceeded(),
            job.mean_abs_error_um(),
            t.in_tolerance_frac(),
            job.mean_weld_s() * 1e3
        );
    }
    let t = batch.tally();
    println!(
        "  {:<13} {:<14} {:>4} {:>5} {:>6} {:>6.3} {:>6.3} {:>5} {:>5} {:>7.1} {:>8.3} {:>8.1}",
        "BATCH",
        "all jobs",
        batch.attempted(),
        batch.passed(),
        batch.scrapped(),
        t.dark_frac(),
        t.saturation_frac(),
        batch.blow_through(),
        batch.temp_exceeded(),
        batch.mean_abs_error_um(),
        t.in_tolerance_frac(),
        batch.mean_weld_s() * 1e3
    );
    println!();
    println!(
        "  dark     = A-scans the chain found no depth on (below the loop's own detector floor);"
    );
    println!("  sat      = A-scans of windows in which the actuator clipped the law's request;");
    println!("  blow     = joints that blew through the joint;  temp = joints above the ledger's T_crit;");
    println!(
        "  err um   = mean |true depth - target|;  in-tol = fraction of A-scans inside the window."
    );
    println!();
}

/// The station's own KPIs: yield, scrap and its causes, cycle time,
/// throughput, availability.
fn print_station_kpis(batch: &Batch) {
    let t = batch.tally();
    let (chain_us, window_us, drops, meets_rate) = batch.chain();
    println!("2. STATION KPIs (model-level arithmetic on the batch above)");
    println!();
    println!(
        "  pass / scrap       : {} / {} of {} attempted — first-pass yield {:.3}, scrap rate {:.3}",
        batch.passed(),
        batch.scrapped(),
        batch.attempted(),
        batch.first_pass_yield(),
        batch.scrap_rate()
    );
    let causes = batch.scrapped_by_cause();
    println!(
        "  scrap by cause     : {} out-of-window, {} blow-through, {} temp-exceeded \
         (they overlap: a seam can name two)",
        causes[0].1, causes[1].1, causes[2].1
    );
    // A station tracks its yield per part, and this batch has two parts whose
    // yields are not remotely alike: printed, not averaged away.
    let parts: Vec<String> = batch
        .parts()
        .iter()
        .map(|part| {
            format!(
                "{} {}/{} ({:.3})",
                part.runs[0].joint,
                part.passed(),
                part.attempted(),
                part.first_pass_yield()
            )
        })
        .collect();
    println!("  yield per part     : {}", parts.join(", "));
    println!(
        "  cycle time         : weld {:.4} s (scenario files: seam_mm / speed) + handling \
         {:.2} s (ASSUMPTION) = {:.4} s per joint",
        batch.mean_weld_s(),
        HANDLING_S,
        batch.cycle_time_s(HANDLING_S)
    );
    println!(
        "  throughput         : {:.0} attempted joints/h, {:.0} good joints/h at that yield; \
         {} of cycle per good joint",
        batch.joints_per_hour(HANDLING_S),
        batch.good_joints_per_hour(HANDLING_S),
        seconds(batch.seconds_per_good_joint(HANDLING_S))
    );
    println!(
        "  seam-only bound    : {:.0} joints/h if a joint were nothing but its weld — the weld is \
         {:.1} % of the cycle, so the throughput is the handling assumption's",
        batch.seam_only_joints_per_hour(),
        100.0 * batch.mean_weld_s() / batch.cycle_time_s(HANDLING_S)
    );
    println!(
        "  availability       : dark A-scan fraction {:.3} ({}/{}), so {:.3} of the batch's A-scans \
         carried a depth",
        t.dark_frac(),
        t.dark,
        t.samples,
        1.0 - t.dark_frac()
    );
    println!(
        "  actuator saturation: {:.3} of A-scans ({}/{} in a window that clipped the law's request)",
        t.saturation_frac(),
        t.saturated,
        t.samples
    );
    println!(
        "  joint limits       : {} blow-through(s), {} joint(s) above T_crit, hottest A-scan \
         {:.1} degC",
        batch.blow_through(),
        batch.temp_exceeded(),
        batch.max_peak_temp_c()
    );
    println!(
        "  chain vs cycle     : exposure to action {:.2} us against a {:.0} us window = {:.2} % of a \
         control window; {} frame(s) dropped, line rate {}",
        chain_us,
        window_us,
        100.0 * chain_us / window_us,
        drops,
        if meets_rate { "met" } else { "missed" }
    );
    println!();
}

/// The handling assumption, and how much of the throughput it is.
fn print_sensitivity(batch: &Batch) {
    println!(
        "3. THE ASSUMPTION THE THROUGHPUT HANGS ON (a labelled assumption, not a measurement)"
    );
    println!();
    println!(
        "  {:>10} {:>12} {:>14} {:>16}",
        "handling s", "cycle s", "joints/h", "good joints/h"
    );
    for handling in HANDLING_SENSITIVITY_S {
        println!(
            "  {:>10.2} {:>12.4} {:>14.0} {:>16.0}{}",
            handling,
            batch.cycle_time_s(handling),
            batch.joints_per_hour(handling),
            batch.good_joints_per_hour(handling),
            if handling == 0.0 {
                "   <- weld only: the bound the model states without a station"
            } else if handling == HANDLING_S {
                "   <- this page's assumption"
            } else {
                ""
            }
        );
    }
    println!();
    println!(
        "  No source in docs/literature.md or config/sources.json states a takt, a handling time"
    );
    println!(
        "  or an uptime for this station, so none is quoted: the middle row is a choice, the top"
    );
    println!(
        "  row is the only one the model can defend on its own, and no row is measured factory data.");
    println!();
}

/// The same seam under the station's controller and under the other two.
fn print_controller_ab(ab: &[Batch]) {
    println!(
        "4. CONTROLLER A/B on seam '{AB_SEAM}', {AB_REPEATS} joints each — the station's own \
         controller ({}) is the batch's leg, read it there",
        CONTROLLER.as_str()
    );
    println!();
    println!(
        "  {:<6} {:>4} {:>5} {:>6} {:>6} {:>6} {:>7} {:>8}",
        "ctrl", "n", "pass", "scrap", "dark", "sat", "err um", "in-tol"
    );
    for leg in ab {
        let t = leg.tally();
        println!(
            "  {:<6} {:>4} {:>5} {:>6} {:>6.3} {:>6.3} {:>7.1} {:>8.3}",
            leg.runs[0].controller.as_str(),
            leg.attempted(),
            leg.passed(),
            leg.scrapped(),
            t.dark_frac(),
            t.saturation_frac(),
            leg.mean_abs_error_um(),
            t.in_tolerance_frac()
        );
    }
    println!();
    println!(
        "  A controller changes the error and the saturation, and on this model it barely changes"
    );
    println!(
        "  the verdict: the scrap comes from disturbances no power command answers (an air gap,"
    );
    println!(
        "  a spot off the keyhole, a joint the map cannot reach). That is the model's answer, not a");
    println!("  claim about a line.");
    println!();
}

fn print_checks(checks: &[(&str, bool, String)]) {
    println!("CHECKS (asserted by this station before it printed any of the above):");
    for (name, ok, detail) in checks {
        println!("  [{}] {name}: {detail}", if *ok { "pass" } else { "FAIL" });
    }
    println!();
}

/// What the batch costs to run, and why that is the honest place to say it.
fn print_cost(
    started: Instant,
    batch_s: std::time::Duration,
    ab_s: std::time::Duration,
    joints: usize,
) {
    println!("COST");
    println!();
    println!(
        "  {joints} joints in {:.1} s of wall time ({:.2} s per joint, debug build): the mesh's \
         FFT emulation is the whole of it, and a debug build is what the gate runs.",
        started.elapsed().as_secs_f64(),
        started.elapsed().as_secs_f64() / joints as f64
    );
    println!(
        "  batch {:.1} s, controller A/B {:.1} s. A release build is several times faster and \
         changes no KPI.",
        batch_s.as_secs_f64(),
        ab_s.as_secs_f64()
    );
    println!();
}

// ---------------------------------------------------------------------------
// The relations the station asserts on its own output
// ---------------------------------------------------------------------------

fn check_all(
    batch: &Batch,
    ab: &[Batch],
    first: &JointRun,
    replay: &JointRun,
) -> Vec<(&'static str, bool, String)> {
    let mut out: Vec<(&'static str, bool, String)> = Vec::new();

    // 1. Every joint is one of the two verdicts: pass and scrap partition the
    //    batch, so the yield cannot exceed 1.
    let partition = batch.passed() + batch.scrapped() == batch.attempted();
    out.push((
        "pass and scrap partition the batch",
        partition && (0.0..=1.0).contains(&batch.first_pass_yield()),
        format!(
            "{} + {} = {} attempted, first-pass yield {:.3}",
            batch.passed(),
            batch.scrapped(),
            batch.attempted(),
            batch.first_pass_yield()
        ),
    ));

    // 2. A verdict names its cause or names none: the loop's own rule, read
    //    back off the per-A-scan records instead of trusted.
    let scrap_without_cause = batch
        .runs
        .iter()
        .filter(|r| r.verdict == Verdict::Scrap && r.causes().is_empty())
        .count();
    let pass_with_cause = batch
        .runs
        .iter()
        .filter(|r| r.verdict == Verdict::Pass && !r.causes().is_empty())
        .count();
    out.push((
        "every scrap names a cause and no pass does",
        scrap_without_cause == 0 && pass_with_cause == 0,
        format!("{scrap_without_cause} scrap without a cause, {pass_with_cause} pass with one"),
    ));

    // 3. The availability statistics are fractions of the A-scans the batch
    //    actually ran, so they can be added across seams of different lengths.
    let t = batch.tally();
    out.push((
        "dark and saturation are fractions of the batch's A-scans",
        t.dark <= t.samples
            && t.saturated <= t.samples
            && t.in_window <= t.samples
            && t.samples > 0
            && (0.0..=1.0).contains(&t.dark_frac())
            && (0.0..=1.0).contains(&t.saturation_frac()),
        format!(
            "{} dark, {} saturated, {} in-window of {} A-scans",
            t.dark, t.saturated, t.in_window, t.samples
        ),
    ));

    // 4. Throughput is the cycle time's inverse, and the good-joint rate cannot
    //    exceed the attempted one.
    let cycle = batch.cycle_time_s(HANDLING_S);
    let jph = batch.joints_per_hour(HANDLING_S);
    out.push((
        "throughput is 3600 / cycle time",
        ((jph * cycle) - SECONDS_PER_HOUR).abs() < 1e-6 && jph > 0.0,
        format!("{jph:.0} joints/h x {cycle:.4} s = {:.0}", jph * cycle),
    ));
    out.push((
        "good joints/h cannot exceed attempted joints/h",
        batch.good_joints_per_hour(HANDLING_S) <= jph * (1.0 + 1e-12),
        format!(
            "{:.0} <= {jph:.0} at yield {:.3}",
            batch.good_joints_per_hour(HANDLING_S),
            batch.first_pass_yield()
        ),
    ));

    // 5. The assumption is the KPI: with any handling time at all, the station's
    //    throughput sits below the weld-only bound, and the weld is a small part
    //    of the cycle. If that ever stops being true, the page's headline claim
    //    stops being true and this check says so.
    out.push((
        "the handling assumption dominates the cycle",
        HANDLING_S > 0.0
            && jph < batch.seam_only_joints_per_hour()
            && batch.mean_weld_s() / cycle < 0.25,
        format!(
            "weld {:.4} s of a {cycle:.4} s cycle = {:.1} %; {:.0} joints/h against a weld-only \
             bound of {:.0}",
            batch.mean_weld_s(),
            100.0 * batch.mean_weld_s() / cycle,
            jph,
            batch.seam_only_joints_per_hour()
        ),
    ));

    // 6. The chain keeps up: the model's own timing claim, per window.
    let (chain_us, window_us, drops, meets_rate) = batch.chain();
    out.push((
        "the chain answers inside its control window",
        meets_rate && drops == 0 && chain_us < window_us,
        format!(
            "{chain_us:.2} us exposure to action against a {window_us:.0} us window, {drops} drop(s)"
        ),
    ));

    // 7. The batch's joints are not one seam repeated: the natural bands moved
    //    something, or the scatter printed above would be a fiction.
    let distinct_errors = batch
        .runs
        .iter()
        .map(|r| {
            (
                r.seam.clone(),
                r.joint.clone(),
                r.mean_abs_error_um.to_bits(),
            )
        })
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let per_job = REPEATS.max(SECOND_JOINT_REPEATS);
    out.push((
        "the per-joint variation is real",
        distinct_errors > batch.jobs().len() || per_job == 1,
        format!(
            "{distinct_errors} distinct (job, mean error) pairs over {} jobs",
            batch.jobs().len()
        ),
    ));

    // 8. A replay reproduces: the same inputs give the same KPIs, joint for joint.
    out.push((
        "the batch replays bit for bit",
        first == replay,
        format!(
            "joint 0: verdict {} / {}, {} dark A-scans / {}",
            first.verdict.as_str(),
            replay.verdict.as_str(),
            first.tally.dark,
            replay.tally.dark
        ),
    ));

    // 9. The open loop never saturates: it makes no request for the actuator to
    //    clip. A controller that clips is a closed one.
    let open = ab
        .iter()
        .find(|leg| leg.runs[0].controller == Controller::Open)
        .expect("the A/B block runs the open loop");
    out.push((
        "the open loop never saturates",
        open.tally().saturation_frac() == 0.0,
        format!(
            "open: saturation {:.3} over {} joints",
            open.tally().saturation_frac(),
            open.attempted()
        ),
    ));

    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// One A-scan record, with only the three flags the tally reads.
    fn frame(measured: Option<f64>, in_window: bool, saturated: bool) -> FrameRecord {
        FrameRecord {
            frame: 0,
            t_s: 0.0,
            true_depth_um: 500.0,
            measured_depth_um: measured,
            target_depth_um: 500.0,
            in_window,
            blow_through: false,
            temp_ok: true,
            saturated,
            power_command_w: 650.0,
            power_delivered_w: 620.0,
            peak_temp_c: 60.0,
            class: "ok".to_string(),
        }
    }

    /// A joint with the counts a test wants, so the KPI arithmetic is tested
    /// without running a seam.
    fn run(seam: &str, joint: &str, verdict: Verdict, tally: Tally) -> JointRun {
        JointRun {
            seam: seam.to_string(),
            joint: joint.to_string(),
            controller: CONTROLLER,
            verdict,
            blow_through: false,
            temp_exceeded: false,
            peak_temp_c: 60.0,
            mean_abs_error_um: 10.0,
            weld_s: 0.024,
            repeat: 0,
            repeats: 1,
            tally,
            chain_us: 5.03,
            window_us: 320.0,
            drops: 0,
            meets_rate: true,
        }
    }

    fn full(samples: usize) -> Tally {
        Tally {
            samples,
            dark: 0,
            saturated: 0,
            in_window: samples,
        }
    }

    // ---- the tally --------------------------------------------------------

    #[test]
    fn the_tally_counts_dark_saturated_and_in_window_ascans() {
        let frames = vec![
            frame(Some(500.0), true, false),
            frame(None, true, false),
            frame(Some(480.0), false, true),
            frame(None, false, true),
        ];
        let t = Tally::of(&frames);
        assert_eq!(
            t,
            Tally {
                samples: 4,
                dark: 2,
                saturated: 2,
                in_window: 2
            }
        );
        assert_eq!(t.dark_frac(), 0.5);
        assert_eq!(t.saturation_frac(), 0.5);
        assert_eq!(t.in_tolerance_frac(), 0.5);
    }

    #[test]
    fn an_empty_seam_tallies_to_zero_and_never_divides_by_nothing() {
        let t = Tally::of(&[]);
        assert_eq!(t, Tally::default());
        assert_eq!(t.dark_frac(), 0.0);
        assert_eq!(t.saturation_frac(), 0.0);
        assert_eq!(t.in_tolerance_frac(), 0.0);
        assert_eq!(frac(3, 0), 0.0);
    }

    #[test]
    fn tallies_add_so_a_batch_can_sum_seams_of_different_lengths() {
        let mut a = Tally {
            samples: 4,
            dark: 1,
            saturated: 2,
            in_window: 3,
        };
        a.add(Tally {
            samples: 6,
            dark: 3,
            saturated: 0,
            in_window: 6,
        });
        assert_eq!(
            a,
            Tally {
                samples: 10,
                dark: 4,
                saturated: 2,
                in_window: 9
            }
        );
        // The batch's fraction is the counts' ratio, not the mean of fractions.
        assert_eq!(a.dark_frac(), 0.4);
        assert_ne!(a.dark_frac(), (0.25 + 0.5) / 2.0);
    }

    // ---- the causes -------------------------------------------------------

    #[test]
    fn a_blow_through_names_two_because_it_also_leaves_the_window() {
        let mut r = run(
            "gap",
            PRIMARY_JOINT,
            Verdict::Scrap,
            Tally {
                samples: 10,
                dark: 0,
                saturated: 0,
                in_window: 8,
            },
        );
        r.blow_through = true;
        assert_eq!(r.causes(), vec!["out-of-window", "blow-through"]);
        r.temp_exceeded = true;
        assert_eq!(
            r.causes(),
            vec!["out-of-window", "blow-through", "temp-exceeded"]
        );
    }

    #[test]
    fn a_clean_seam_names_no_cause() {
        let r = run("spatter", PRIMARY_JOINT, Verdict::Pass, full(10));
        assert!(r.causes().is_empty());
        assert!(!r.left_window());
    }

    // ---- the batch's yield ------------------------------------------------

    #[test]
    fn pass_and_scrap_partition_the_batch() {
        let b = Batch::new(vec![
            run("a", PRIMARY_JOINT, Verdict::Pass, full(10)),
            run("b", PRIMARY_JOINT, Verdict::Scrap, full(10)),
            run("c", PRIMARY_JOINT, Verdict::Scrap, full(10)),
        ]);
        assert_eq!(b.attempted(), 3);
        assert_eq!(b.passed(), 1);
        assert_eq!(b.scrapped(), 2);
        assert!((b.first_pass_yield() - 1.0 / 3.0).abs() < 1e-12);
        assert!((b.scrap_rate() - 2.0 / 3.0).abs() < 1e-12);
        assert!((b.first_pass_yield() + b.scrap_rate() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn an_empty_batch_yields_zero_and_scraps_nothing() {
        let b = Batch::new(vec![]);
        assert_eq!(b.attempted(), 0);
        assert_eq!(b.first_pass_yield(), 0.0);
        assert_eq!(b.scrap_rate(), 0.0);
        assert_eq!(b.mean_weld_s(), 0.0);
        assert_eq!(b.mean_abs_error_um(), 0.0);
        assert_eq!(b.chain(), (0.0, 0.0, 0, false));
    }

    #[test]
    fn scrap_causes_are_counted_per_cause_and_may_overlap() {
        let mut blown = run(
            "gap",
            PRIMARY_JOINT,
            Verdict::Scrap,
            Tally {
                samples: 10,
                dark: 0,
                saturated: 0,
                in_window: 5,
            },
        );
        blown.blow_through = true;
        let mut hot = run("gap", SECOND_JOINT, Verdict::Scrap, full(10));
        hot.temp_exceeded = true;
        let b = Batch::new(vec![
            run("spatter", PRIMARY_JOINT, Verdict::Pass, full(10)),
            blown,
            hot,
        ]);
        let causes = b.scrapped_by_cause();
        assert_eq!(causes[0], ("out-of-window", 1));
        assert_eq!(causes[1], ("blow-through", 1));
        assert_eq!(causes[2], ("temp-exceeded", 1));
        assert_eq!(b.scrapped(), 2);
        assert_eq!(
            causes.iter().map(|c| c.1).sum::<usize>(),
            3,
            "causes overlap on purpose"
        );
        assert_eq!(b.blow_through(), 1);
        assert_eq!(b.temp_exceeded(), 1);
    }

    // ---- cycle time and throughput ---------------------------------------

    #[test]
    fn joints_per_hour_is_3600_over_the_cycle_time() {
        assert!((joints_per_hour(1.5) - 2400.0).abs() < 1e-9);
        assert!((joints_per_hour(0.024) - 150_000.0).abs() < 1e-6);
    }

    #[test]
    #[should_panic(expected = "a cycle time must be a positive number of seconds")]
    fn a_zero_cycle_time_is_refused_rather_than_divided_by() {
        joints_per_hour(0.0);
    }

    #[test]
    fn cycle_time_is_the_weld_plus_the_assumed_handling() {
        let b = Batch::new(vec![run("a", PRIMARY_JOINT, Verdict::Pass, full(10))]);
        assert_eq!(b.cycle_time_s(0.0), 0.024);
        assert!((b.cycle_time_s(HANDLING_S) - 1.524).abs() < 1e-12);
        assert!((b.cycle_time_s(3.0) - 3.024).abs() < 1e-12);
        // The weld is the model's; the rest is the assumption's.
        assert!(b.mean_weld_s() < b.cycle_time_s(HANDLING_S));
    }

    #[test]
    fn mean_weld_time_weights_every_joint_once() {
        let mut long = run("gap", PRIMARY_JOINT, Verdict::Scrap, full(10));
        long.weld_s = 0.048;
        let b = Batch::new(vec![run("a", PRIMARY_JOINT, Verdict::Pass, full(10)), long]);
        assert!((b.mean_weld_s() - 0.036).abs() < 1e-12);
        assert!((b.seam_only_joints_per_hour() - 100_000.0).abs() < 1e-6);
    }

    #[test]
    fn good_joints_per_hour_carry_the_yield_and_never_exceed_the_throughput() {
        let b = Batch::new(vec![
            run("a", PRIMARY_JOINT, Verdict::Pass, full(10)),
            run("b", PRIMARY_JOINT, Verdict::Scrap, full(10)),
        ]);
        let jph = b.joints_per_hour(HANDLING_S);
        assert!((b.good_joints_per_hour(HANDLING_S) - jph * 0.5).abs() < 1e-9);
        assert!(b.good_joints_per_hour(HANDLING_S) < jph);
        // A good joint costs twice the cycle when half the joints scrap.
        assert!(
            (b.seconds_per_good_joint(HANDLING_S) - b.cycle_time_s(HANDLING_S) * 2.0).abs() < 1e-9
        );
    }

    #[test]
    fn a_duration_prints_as_seconds_or_as_not_applicable() {
        assert_eq!(seconds(1.5), "1.50 s");
        assert_eq!(seconds(f64::INFINITY), "n/a");
    }

    #[test]
    fn a_batch_that_scraps_everything_has_no_cycle_per_good_joint() {
        let b = Batch::new(vec![run("a", PRIMARY_JOINT, Verdict::Scrap, full(10))]);
        assert_eq!(b.first_pass_yield(), 0.0);
        assert_eq!(b.good_joints_per_hour(HANDLING_S), 0.0);
        assert!(b.seconds_per_good_joint(HANDLING_S).is_infinite());
    }

    #[test]
    fn the_handling_assumption_dominates_the_cycle() {
        let b = Batch::new(vec![run("a", PRIMARY_JOINT, Verdict::Pass, full(10))]);
        for handling in HANDLING_SENSITIVITY_S {
            if handling == 0.0 {
                assert_eq!(b.joints_per_hour(handling), b.seam_only_joints_per_hour());
            } else {
                assert!(b.joints_per_hour(handling) < b.seam_only_joints_per_hour());
            }
        }
        assert!(b.mean_weld_s() / b.cycle_time_s(HANDLING_S) < 0.25);
    }

    // ---- the weighted mean ------------------------------------------------

    #[test]
    fn mean_abs_error_is_weighted_by_each_seams_ascans() {
        let mut short = run("a", PRIMARY_JOINT, Verdict::Pass, full(2));
        short.mean_abs_error_um = 10.0;
        let mut long = run("b", PRIMARY_JOINT, Verdict::Pass, full(6));
        long.mean_abs_error_um = 30.0;
        let b = Batch::new(vec![short, long]);
        // (2 x 10 + 6 x 30) / 8 = 25, not the unweighted mean of 20.
        assert!((b.mean_abs_error_um() - 25.0).abs() < 1e-9);
    }

    // ---- the jobs ---------------------------------------------------------

    #[test]
    fn jobs_split_the_batch_per_seam_and_joint_in_first_seen_order() {
        let b = Batch::new(vec![
            run("spatter", PRIMARY_JOINT, Verdict::Pass, full(10)),
            run("gap", PRIMARY_JOINT, Verdict::Scrap, full(10)),
            run("spatter", SECOND_JOINT, Verdict::Scrap, full(10)),
            run("spatter", PRIMARY_JOINT, Verdict::Scrap, full(10)),
        ]);
        let jobs = b.jobs();
        let keys: Vec<(String, String)> = jobs
            .iter()
            .map(|j| (j.runs[0].seam.clone(), j.runs[0].joint.clone()))
            .collect();
        assert_eq!(
            keys,
            vec![
                ("spatter".to_string(), PRIMARY_JOINT.to_string()),
                ("gap".to_string(), PRIMARY_JOINT.to_string()),
                ("spatter".to_string(), SECOND_JOINT.to_string()),
            ]
        );
        assert_eq!(jobs[0].attempted(), 2);
        assert_eq!(jobs[0].passed(), 1);
        assert_eq!(jobs[2].scrapped(), 1);
        // The jobs are the batch, split: no joint is lost or duplicated.
        assert_eq!(
            jobs.iter().map(Batch::attempted).sum::<usize>(),
            b.attempted()
        );
    }

    #[test]
    fn parts_split_the_batch_per_part_and_keep_every_joint() {
        let b = Batch::new(vec![
            run("spatter", PRIMARY_JOINT, Verdict::Pass, full(10)),
            run("gap", PRIMARY_JOINT, Verdict::Scrap, full(10)),
            run("spatter", SECOND_JOINT, Verdict::Scrap, full(10)),
        ]);
        let parts = b.parts();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].runs[0].joint, PRIMARY_JOINT);
        assert_eq!(parts[0].attempted(), 2);
        assert!((parts[0].first_pass_yield() - 0.5).abs() < 1e-12);
        // The second part scraps everything the model can reach on it.
        assert_eq!(parts[1].attempted(), 1);
        assert_eq!(parts[1].first_pass_yield(), 0.0);
        assert_eq!(
            parts.iter().map(Batch::attempted).sum::<usize>(),
            b.attempted()
        );
    }

    // ---- the per-joint variation -----------------------------------------

    #[test]
    fn a_joint_recipe_sits_inside_the_published_bands_and_moves_with_the_repeat() {
        let base = reference_recipe();
        let low = varied_recipe(&base, 0, 3);
        let mid = varied_recipe(&base, 1, 3);
        let high = varied_recipe(&base, 2, 3);
        assert_eq!(low.seed, NATURAL_SEED);
        assert_eq!(high.seed, NATURAL_SEED + 2);
        // The middle repeat is the reference recipe's own operating point.
        assert!((f64::from(mid.surface_amp) - f64::from(base.surface_amp)).abs() < 1e-6);
        assert!(
            (f64::from(mid.detector_noise_amp) - f64::from(base.detector_noise_amp)).abs() < 1e-6
        );
        // The end repeats sit at the ends of the bands, not outside them.
        assert_eq!(f64::from(low.surface_amp), pipeline::NATURAL_SURFACE_BAND.0);
        assert_eq!(
            f64::from(high.surface_amp),
            pipeline::NATURAL_SURFACE_BAND.1
        );
        assert!(f64::from(low.detector_noise_amp) < f64::from(base.detector_noise_amp));
        assert!(f64::from(high.detector_noise_amp) > f64::from(base.detector_noise_amp));
    }

    #[test]
    fn a_single_repeat_sits_in_the_middle_of_every_band() {
        let base = reference_recipe();
        let only = varied_recipe(&base, 0, 1);
        assert!((f64::from(only.surface_amp) - f64::from(base.surface_amp)).abs() < 1e-6);
        assert!((f64::from(only.secondary_amp) - f64::from(base.secondary_amp)).abs() < 1e-6);
    }

    // ---- the constants ----------------------------------------------------

    #[test]
    fn a_joint_keeps_the_inputs_that_place_it_in_the_bands() {
        let b = Batch::new(vec![run("a", PRIMARY_JOINT, Verdict::Pass, full(10))]);
        assert_eq!(b.runs[0].repeat, 0);
        assert_eq!(b.runs[0].repeats, 1);
        // The batch's joints sit at 0..REPEATS of REPEATS, so the replay of any
        // of them re-runs the same interpolation and not a different one.
        assert!(REPEATS > 1 && SECOND_JOINT_REPEATS >= 1);
    }

    #[test]
    fn the_batch_is_the_size_it_claims_and_the_handling_is_labelled() {
        let total = SEAMS.len() * REPEATS + SECOND_JOINT_SEAMS.len() * SECOND_JOINT_REPEATS;
        assert_eq!(total, 15);
        assert!(HANDLING_S > 0.0);
        assert_eq!(
            HANDLING_SENSITIVITY_S[0], 0.0,
            "the weld-only bound is printed first"
        );
        assert!(HANDLING_SENSITIVITY_S.contains(&HANDLING_S));
        assert!(STATE.contains("not calibrated"));
        assert!(STATE.contains("no predicted weld penetration"));
        assert!(STATE.contains("not measured factory data"));
    }
}
