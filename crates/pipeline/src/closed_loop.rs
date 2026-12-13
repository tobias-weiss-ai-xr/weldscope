//! The closed loop: **plant → 80 A-scans → chain → action → actuator → plant**.
//!
//! This is the loop that was open before: `fpgasim::control::step` produced a
//! [`ControlAction`] and nothing answered it — "the frames are the input, not
//! the plant's answer". Here the plant *is* the answer, so the depth the loop
//! measures is the depth its own previous action caused.
//!
//! ```text
//!        ┌──────────────────────────── one window (80 A-scans, 320 us at 250 kHz) ───────────────┐
//!        │                                                                                         │
//!        │  sim::KeyholeModel::advance_with_input(delivered W, v)  ── 80 A-scans ──┐             │
//!        │  1 keyhole grows/collapses towards d_ss(P, v)                            │             │
//!        │  2 the A-scan of that keyhole                                             v             │
//!        │                                        pipeline::run_pipeline (mesh → API → features     │
//!        │                                        → ai → control) → one action per window   │
//!        │                                                                     │             │
//!        └─────────────────────────────────────────────────────────────────────┤             ▼
//!                                                              sim::Actuator::request(action W)
//!                                                              first-order lag, 24 ms, -30 W offset,
//!                                                              +/-20 % band  ──► next window's power
//! ```
//!
//! # What is compared, and what is not
//!
//! **Every KPI in [`ClosedLoopReport`] is a *relative* statement between
//! controllers on the same seam** — never a predicted penetration. The plant's
//! steady depth comes from a map with three anchors and a quarter-power shape
//! (`sim::PlantConstants`), the gains are §15's chosen, uncalibrated ones, and
//! the actuator's 24 ms lag is a labelled assumption. What the loop *can* say
//! is: on this seam, with this controller, the true depth spent this fraction of
//! its A-scans inside the joint's acceptance window, and the actuator clipped
//! this fraction of the law's requests.
//!
//! # The loop latency knob
//!
//! `loop_latency_us` is an **extra delay per window**: the action computed at
//! window `k` reaches the actuator at window `k + round(latency / window)`. The
//! FPGA-only comparison passes `0`; the published local-endpoint figure
//! ([`FPGA_LOOP_LATENCY_US`] = 6.86 µs) is a 47th of a window and therefore
//! changes nothing, which is exactly the claim G3 makes. That 6.86 µs figure
//! is **not** a LAN HTTP API: a 20-50 ms HTTP hop is 62-156 windows late and
//! does change the KPIs, so it is a separate operating point.
//!
//! # Model, not silicon
//!
//! Nothing here is a weld recipe, a sensor or a measurement. The mesh is a
//! discrete-event model, the plant is a two-time-constant ODE on a three-anchor
//! map, and the seam KPIs are only as honest as `d_ss(P, v)`.
//!
//! # Three plants, one loop
//!
//! `LoopConfig::plant` picks what the loop closes through
//! ([`PlantKind`](crate::PlantKind)): the empirical map above, which is the
//! **default**, the reduced-order 1-D physical model of `crates/multiphysics`
//! behind `e2e --physical`, or the reduced-order 2-D axisymmetric model behind
//! `e2e --physical2d`
//! ([`PhysicalPlant`](crate::PhysicalPlant)). The loop body below is written
//! once: the chain, the controller, the actuator, the window logic, the
//! acceptance window and the KPI definitions are the same code in every mode,
//! and only the source of the depth changes. The report names its plant
//! (`model`, `plant`, `physical`), carries a mode-specific disclaimer, and never
//! lets the modes' KPIs be read as comparable: neither physical model is
//! anchored on any measured cross-section. See `docs/design-fpga-ai.md` §22 and
//! §24.

use fpgasim::control::{self, ControlAction, GAIN_PER_BIN, MAX_ADJUST};
use fpgasim::DepthProfile;
use serde_json::json;

use crate::plant::{Plant, PlantKind};
use crate::scenario::Scenario;
use crate::{run_pipeline, PipelineReport};

// ---------------------------------------------------------------------------
// Contract constants (stated assumptions and model choices, not tunables)
// ---------------------------------------------------------------------------

/// Transform length of the mesh the closed loop runs the chain on.
///
/// **A compute-budget choice, not a claim about the hardware.** The reference
/// 2048-point / 16-tile mesh costs ~6 ms of *host* time per A-scan inside this
/// discrete-event model, i.e. ~1 s per 80-frame window; a 24 ms seam would then
/// take six minutes per run and no test could afford the comparison this crate
/// exists to make. The 256-point / 4-tile shape runs the *same* mesh model, the
/// same chain and the same control law at ~0.1 s per window. It changes the
/// latency figures the pipeline reports (which is why the loop latency is an
/// explicit input, [`FPGA_LOOP_LATENCY_US`]) and nothing about the depth KPIs.
pub const LOOP_MESH_N: usize = 256;

/// Tiles of that mesh.
pub const LOOP_MESH_TILES: usize = 4;

/// µm per depth bin the closed loop runs at: 128 depth bins x 8 µm = 1.024 mm,
/// which covers the Al-Cu tab (750 µm) and the band the loop can reach.
///
/// **A model choice for the 256-point shape** — the 2048-point reference preset
/// keeps its 5 µm (`config/presets/coaxial-oct-250khz.json`). The measurement
/// is therefore quantised to 8 µm, which is the same order as the ±14 µm
/// ICI-vs-X-ray agreement the ledger carries (`oct.error_vs_xray_um`).
pub const LOOP_DEPTH_BIN_UM: f32 = 8.0;

/// Realtime-API cost of one profile in the loop, in µs — the standing 0.5 µs
/// assumption of the `pipeline` demo.
pub const LOOP_API_LATENCY_US: f64 = 0.5;

/// Frames the loop's realtime queue can hold behind the one being served.
pub const LOOP_QUEUE_CAP: usize = 4;

/// Per-window timing and error draws for a stochastic API trial.
struct LoopTiming {
    latency_windows: Vec<usize>,
    drop: Vec<bool>,
    noise_bins: Vec<f64>,
    power_offset_w: f64,
}

/// Random source for the HTTP Monte Carlo. No third-party dependency.
struct Rng {
    s: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { s: seed.max(1) }
    }
    fn next(&mut self) -> f64 {
        self.s ^= self.s >> 12;
        self.s ^= self.s << 25;
        self.s ^= self.s >> 27;
        let x = self.s.wrapping_mul(0x2545F4914F6CDD1D);
        (x >> 11) as f64 / 9_007_199_254_740_992.0
    }
}

/// Inputs for a stochastic LAN-HTTP API trial.
#[derive(Clone, Debug)]
pub struct HttpApiModel {
    /// Minimum request/response latency, ms.
    pub min_ms: f64,
    /// Maximum request/response latency, ms.
    pub max_ms: f64,
    /// Probability that a window's action is lost, in [0, 1].
    pub drop_prob: f64,
    /// Measurement-noise amplitude, µm.
    pub noise_um: f64,
    /// Command-error amplitude, W.
    pub power_offset_w: f64,
    /// Seed for the draws.
    pub seed: u64,
}

/// Natural-variability band of the **surface reflector fraction**
/// (`SimConfig::surface_amp`): from no surface return at all to twice the
/// reference recipe's `0.25` (`sim::DEFAULT_SURFACE_AMP`), i.e. `0.0 ..= 0.5`.
///
/// **A model band, not a measurement**: no paper in the corpus states how bright
/// the workpiece surface is next to the keyhole bottom (§19.10), so the band is
/// this audit's own choice and it is published here.
pub const NATURAL_SURFACE_BAND: (f64, f64) = (0.0, 0.5);

/// Natural-variability band of the **secondary reflector fraction**
/// (`SimConfig::secondary_amp`): from no second-surface return to twice the
/// reference recipe's `0.15` (`sim::DEFAULT_SECONDARY_AMP`), i.e. `0.0 ..= 0.3`.
///
/// **A model band, not a measurement**, as above: Fleming et al. 2023
/// (doi:10.1016/j.addma.2023.103798) report that multiple-reflection outliers
/// exist and state no amplitude.
pub const NATURAL_SECONDARY_BAND: (f64, f64) = (0.0, 0.3);

/// Natural-variability band of the **detector floor**, as factors of the
/// recipe's own `detector_noise_amp`: `0.5x ..= 1.5x`. The floor is a model
/// choice (`sim::DEFAULT_DETECTOR_NOISE_AMP`), never a datasheet figure, so the
/// band is stated as a factor of that choice rather than in absolute units.
pub const NATURAL_DETECTOR_FACTOR_BAND: (f64, f64) = (0.5, 1.5);

/// Where trial `trial` of `trials` sits in its bands, in `0.0 ..= 1.0`: the
/// deterministic per-trial interpolation of the natural-variability audit.
///
/// Trial 0 sits at the bottom of every band, the last trial at the top, and the
/// trials in between are evenly spaced — **no new RNG**, so the parameter values
/// of a run are a function of `(trials, seed)` alone and a reader can reproduce
/// them. A single trial sits in the *middle* of every band, which is the
/// reference recipe's own operating point (`surface 0.25`, `secondary 0.15`,
/// detector floor `1.0x`).
pub fn natural_band_position(trial: usize, trials: usize) -> f64 {
    band_position(trial, trials, "natural")
}

/// The deterministic per-trial interpolation the audits share — the natural
/// bands of [`natural_band_position`] and the spatter band of
/// [`spatter_band_position`]: trial 0 at `0.0`, the last trial at `1.0`, evenly
/// spaced in between, and a single trial in the middle. No RNG anywhere.
fn band_position(trial: usize, trials: usize, audit: &str) -> f64 {
    assert!(trials > 0, "{audit} trials must be positive, got {trials}");
    assert!(
        trial < trials,
        "trial {trial} outside {trials} {audit} trials"
    );
    if trials == 1 {
        0.5
    } else {
        trial as f64 / (trials - 1) as f64
    }
}

/// Linear interpolation of `position` (in `0..=1`) into the band `[lo, hi]`.
fn band_value(lo: f64, hi: f64, position: f64) -> f64 {
    lo + (hi - lo) * position
}

/// The three parameters a natural trial varies, at `position` of their bands:
/// `(surface_amp, secondary_amp, detector_noise_amp)`, the last one as a factor
/// of the recipe's own floor.
///
/// Returned in `f64` because these are the values the trials *report*: the plant
/// reads them through the recipe's `f32` fields, which differs by less than
/// `1e-7` and changes no KPI.
pub fn natural_band_values(position: f64, reference_detector_noise_amp: f64) -> (f64, f64, f64) {
    let (s_lo, s_hi) = NATURAL_SURFACE_BAND;
    let (c_lo, c_hi) = NATURAL_SECONDARY_BAND;
    let (d_lo, d_hi) = NATURAL_DETECTOR_FACTOR_BAND;
    (
        band_value(s_lo, s_hi, position),
        band_value(c_lo, c_hi, position),
        reference_detector_noise_amp * band_value(d_lo, d_hi, position),
    )
}

/// Summary of a natural-variability run: same seam, varying sensor seed, surface
/// and secondary reflector fractions and detector floor, so the KPIs are a
/// distribution rather than one number.
#[derive(Clone, Debug)]
pub struct NaturalTrialSummary {
    pub trials: usize,
    pub pass: usize,
    pub scrap: usize,
    pub blow_through: usize,
    pub temp_exceeded: usize,
    pub mean_in_tolerance_frac: f64,
    pub min_in_tolerance_frac: f64,
    pub max_in_tolerance_frac: f64,
    pub mean_confidence: f64,
    pub min_confidence: f64,
    pub max_confidence: f64,
    pub mean_abs_error_um: f64,
    pub mean_peak_temp_c: f64,
    pub rows: Vec<serde_json::Value>,
    pub sources: Vec<String>,
}

/// Natural-variability trials: the same seam and controller, with a different
/// sensor seed and with the **surface reflector fraction**, the **secondary
/// reflector fraction** and the **detector floor** each interpolated across its
/// stated model band ([`NATURAL_SURFACE_BAND`], [`NATURAL_SECONDARY_BAND`],
/// [`NATURAL_DETECTOR_FACTOR_BAND`]) by a deterministic per-trial interpolation
/// ([`natural_band_position`]) — no new RNG.
///
/// This is **not** a Monte Carlo of the weld: the plant map, the control law and
/// the actuator lag remain the same model. It answers whether the KPIs move when
/// the sensor's own noise realisation *and* the realism assumptions nobody has
/// measured move.
///
/// **Model-level only: the seed, the surface/secondary reflector fractions and
/// the detector floor are model choices, not measured sensor statistics, and no
/// trial predicts weld penetration.**
pub fn run_natural_trials(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
    trials: usize,
    seed: u64,
) -> NaturalTrialSummary {
    assert!(trials > 0, "natural trials must be positive, got {trials}");
    assert!(
        config.recipe.detector_noise_amp >= 0.0,
        "detector_noise_amp must be non-negative, got {}",
        config.recipe.detector_noise_amp
    );
    let mut rows = Vec::with_capacity(trials);
    let mut pass = 0usize;
    let mut scrap = 0usize;
    let mut blow_through = 0usize;
    let mut temp_exceeded = 0usize;
    let mut sum_in_tol = 0.0f64;
    let mut min_in_tol = f64::MAX;
    let mut max_in_tol = f64::MIN;
    let mut sum_conf = 0.0f64;
    let mut min_conf = f64::MAX;
    let mut max_conf = f64::MIN;
    let mut sum_error = 0.0f64;
    let mut sum_temp = 0.0f64;
    let mut sources = Vec::new();

    for trial in 0..trials {
        // A natural trial changes the sensor's random realisation, its surface
        // and secondary reflector fractions and its detector floor; the seam,
        // joint, controller and actuator stay fixed. The parameters come from a
        // deterministic interpolation of their bands, not from a draw.
        let position = natural_band_position(trial, trials);
        let (surface, secondary, noise) =
            natural_band_values(position, f64::from(config.recipe.detector_noise_amp));
        assert!(
            (NATURAL_SURFACE_BAND.0..=NATURAL_SURFACE_BAND.1).contains(&surface),
            "surface_amp left its band: {surface}"
        );
        assert!(
            (NATURAL_SECONDARY_BAND.0..=NATURAL_SECONDARY_BAND.1).contains(&secondary),
            "secondary_amp left its band: {secondary}"
        );
        let mut recipe = config.recipe.clone();
        recipe.seed = seed.wrapping_add(trial as u64);
        recipe.surface_amp = surface as f32;
        recipe.secondary_amp = secondary as f32;
        recipe.detector_noise_amp = noise as f32;
        let trial_seed = recipe.seed;
        let cfg = LoopConfig::new(recipe);
        let r = run_closed_loop(&cfg, joint, scenario, controller, FPGA_LOOP_LATENCY_US);
        if trial == 0 {
            sources = r.sources.clone();
        }
        match r.verdict {
            Verdict::Pass => pass += 1,
            Verdict::Scrap => scrap += 1,
        }
        if r.blow_through {
            blow_through += 1;
        }
        if r.temp_exceeded {
            temp_exceeded += 1;
        }
        sum_in_tol += r.in_tolerance_frac;
        min_in_tol = min_in_tol.min(r.in_tolerance_frac);
        max_in_tol = max_in_tol.max(r.in_tolerance_frac);
        sum_conf += r.mean_confidence;
        min_conf = min_conf.min(r.mean_confidence);
        max_conf = max_conf.max(r.mean_confidence);
        sum_error += r.mean_abs_error_um;
        sum_temp += r.peak_temp_c;
        rows.push(serde_json::json!({
            "trial": trial,
            "seed": trial_seed,
            "surface_amp": surface,
            "secondary_amp": secondary,
            "detector_noise_amp": noise,
            "in_tolerance_frac": r.in_tolerance_frac,
            "mean_confidence": r.mean_confidence,
            "mean_abs_error_um": r.mean_abs_error_um,
            "verdict": r.verdict.as_str(),
            "blow_through": r.blow_through,
            "temp_exceeded": r.temp_exceeded,
        }));
    }

    NaturalTrialSummary {
        trials,
        pass,
        scrap,
        blow_through,
        temp_exceeded,
        mean_in_tolerance_frac: sum_in_tol / trials as f64,
        min_in_tolerance_frac: min_in_tol,
        max_in_tolerance_frac: max_in_tol,
        mean_confidence: sum_conf / trials as f64,
        min_confidence: min_conf,
        max_confidence: max_conf,
        mean_abs_error_um: sum_error / trials as f64,
        mean_peak_temp_c: sum_temp / trials as f64,
        rows,
        sources,
    }
}

impl NaturalTrialSummary {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "trials": self.trials,
            "pass": self.pass,
            "scrap": self.scrap,
            "pass_frac": self.pass as f64 / self.trials as f64,
            "scrap_frac": self.scrap as f64 / self.trials as f64,
            "blow_through": self.blow_through,
            "blow_through_frac": self.blow_through as f64 / self.trials as f64,
            "temp_exceeded": self.temp_exceeded,
            "mean_in_tolerance_frac": self.mean_in_tolerance_frac,
            "min_in_tolerance_frac": self.min_in_tolerance_frac,
            "max_in_tolerance_frac": self.max_in_tolerance_frac,
            "mean_confidence": self.mean_confidence,
            "min_confidence": self.min_confidence,
            "max_confidence": self.max_confidence,
            "mean_abs_error_um": self.mean_abs_error_um,
            "mean_peak_temp_c": self.mean_peak_temp_c,
            "rows": self.rows,
            "sources": self.sources,
            "units": "um (depth/noise), W (power), fraction (KPIs)",
            "model": "model, not silicon",
            "disclaimer": "Model-level natural-variability trials only: sensor seed, surface and secondary reflector fractions and detector floor vary across stated model bands; not a weld recipe, not silicon, not real sensor data.",
        })
    }
}

// ---------------------------------------------------------------------------
// The spatter amplitude / frequency band audit
// ---------------------------------------------------------------------------

/// The band the spatter audit sweeps, as **factors** of the scenario's own
/// figures: every `spatter` / `instability` disturbance's `amp_um` **and**
/// `freq_hz` run at `0.5x ..= 1.5x` of the value the scenario file carries.
///
/// **A model band, not a measurement.** `config/scenarios/spatter.json` labels
/// its ±60 µm at 1.2 kHz as model choices — Will et al. 2022
/// (doi:10.3390/mi13111937) couple spatter to melt-pool *fluctuation* and state
/// neither an amplitude nor a frequency for a keyhole-depth excursion — so there
/// is no measured tolerance to sweep. The audit sweeps a factor of the choice
/// instead, published here so a reader can see it and change it in one place.
/// The plant map, the control law, the actuator and the sensor's seed are
/// **not** in the band: they stay fixed, so a KPI that moves does so because the
/// excursion did, and not because something else was redrawn.
pub const SPATTER_FACTOR_BAND: (f64, f64) = (0.5, 1.5);

/// Where trial `trial` of `trials` sits in [`SPATTER_FACTOR_BAND`], in
/// `0.0 ..= 1.0`: the same deterministic interpolation the natural-variability
/// audit uses ([`natural_band_position`]) — trial 0 at the bottom, the last trial
/// at the top, evenly spaced in between, a single trial in the middle, and **no
/// new RNG**, so a run's values are a function of `trials` alone.
pub fn spatter_band_position(trial: usize, trials: usize) -> f64 {
    band_position(trial, trials, "spatter")
}

/// The `(amp_um, freq_hz)` **factors** a spatter trial runs at, each inside
/// [`SPATTER_FACTOR_BAND`].
///
/// The amplitude follows the trial's position and the frequency runs the other
/// way round (`1.0 - position`), so three trials read `(0.5x, 1.5x)`,
/// `(1.0x, 1.0x)` and `(1.5x, 0.5x)`: both ends of *both* knobs, with the middle
/// trial at the scenario file's own figures — the deterministic default run.
/// Scaling both the same way would walk only the diagonal of the square, and "a
/// large slow excursion" and "a small fast one" are the two corners an audit of
/// an unmeasured band should not skip.
pub fn spatter_band_factors(trial: usize, trials: usize) -> (f64, f64) {
    let position = spatter_band_position(trial, trials);
    let (lo, hi) = SPATTER_FACTOR_BAND;
    (
        band_value(lo, hi, position),
        band_value(lo, hi, 1.0 - position),
    )
}

/// The disturbances the audit scales: the indices of every `spatter` or
/// `instability` entry of `scenario`.
///
/// Panics when there is none, naming the scenario and what it does carry: the
/// audit has nothing to sweep, and an undisturbed seam run as if it were a
/// spatter band would report a sensitivity the model never tested.
pub fn spatter_disturbances(scenario: &Scenario) -> Vec<usize> {
    let found: Vec<usize> = scenario
        .disturbances
        .iter()
        .enumerate()
        .filter(|(_, d)| d.kind == "spatter" || d.kind == "instability")
        .map(|(i, _)| i)
        .collect();
    assert!(
        !found.is_empty(),
        "{}: the spatter-sensitivity audit needs a 'spatter' or 'instability' disturbance to \
         scale, and this scenario has none (it carries: {})",
        scenario.name,
        if scenario.disturbances.is_empty() {
            "no disturbances at all".to_string()
        } else {
            scenario
                .disturbances
                .iter()
                .map(|d| d.kind.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    found
}

/// `scenario` with every `spatter` / `instability` disturbance's `amp_um`
/// scaled by `amp_factor` and its `freq_hz` by `freq_factor`.
///
/// Nothing else moves — not the joint, the travel, the timing (`at_s`), the
/// other disturbances, `tcrit_c`, the sources or the notes — and the scenario
/// file on disk is never touched: the audit clones what it scales. A factor
/// that would drive either figure to zero or out of range is refused rather than
/// run: `sim::KeyholeModel::set_spatter` *clears* the excursion at `amp_um = 0`,
/// so an unchecked factor could quietly turn a spatter trial into an undisturbed
/// seam and report a sensitivity that was never tested.
pub fn spatter_scaled_scenario(scenario: &Scenario, amp_factor: f64, freq_factor: f64) -> Scenario {
    for factor in [amp_factor, freq_factor] {
        assert!(
            factor.is_finite() && factor > 0.0,
            "the spatter band factors must be finite and positive, got {factor}"
        );
    }
    let mut scaled = scenario.clone();
    for i in spatter_disturbances(scenario) {
        let d = &mut scaled.disturbances[i];
        let amp_um = Scenario::amount_f64(d, "amp_um") * amp_factor;
        let freq_hz = Scenario::amount_f64(d, "freq_hz") * freq_factor;
        assert!(
            amp_um.is_finite() && amp_um > 0.0,
            "{}: amp_um x {amp_factor} is not a usable amplitude: {amp_um}",
            scenario.name
        );
        assert!(
            freq_hz.is_finite() && freq_hz > 0.0,
            "{}: freq_hz x {freq_factor} is not a usable frequency: {freq_hz}",
            scenario.name
        );
        match &mut d.amount {
            serde_json::Value::Object(map) => {
                map.insert("amp_um".to_string(), serde_json::json!(amp_um));
                map.insert("freq_hz".to_string(), serde_json::json!(freq_hz));
            }
            other => panic!(
                "{}: a spatter disturbance needs an object amount with amp_um and freq_hz, got \
                 {other}",
                d.kind
            ),
        }
    }
    scaled
}

/// The `(amp_um, freq_hz)` a trial reports, in µm and Hz: the figures of the
/// scenario's **first** spatter disturbance (every spatter disturbance of a
/// scenario is scaled by the same factors, so one pair labels the trial).
fn spatter_amounts(scenario: &Scenario) -> (f64, f64) {
    let first = spatter_disturbances(scenario)[0];
    let d = &scenario.disturbances[first];
    (
        Scenario::amount_f64(d, "amp_um"),
        Scenario::amount_f64(d, "freq_hz"),
    )
}

/// Summary of a spatter-sensitivity run: the same seam and controller, with the
/// amplitude and the frequency of the scheduled excursion interpolated across
/// their stated model band ([`SPATTER_FACTOR_BAND`]), so the KPIs are a band
/// rather than one excursion's numbers.
#[derive(Clone, Debug)]
pub struct SpatterTrialSummary {
    pub trials: usize,
    pub pass: usize,
    pub scrap: usize,
    pub blow_through: usize,
    pub temp_exceeded: usize,
    pub mean_in_tolerance_frac: f64,
    pub min_in_tolerance_frac: f64,
    pub max_in_tolerance_frac: f64,
    pub mean_confidence: f64,
    pub min_confidence: f64,
    pub max_confidence: f64,
    pub mean_abs_error_um: f64,
    pub rows: Vec<serde_json::Value>,
    pub sources: Vec<String>,
}

/// Spatter-sensitivity trials: the same seam, joint, controller, actuator and
/// **sensor seed**, with the **amplitude** and the **frequency** of every
/// scheduled `spatter` / `instability` excursion scaled across
/// [`SPATTER_FACTOR_BAND`] by a deterministic per-trial interpolation
/// ([`spatter_band_factors`]) — no new RNG.
///
/// The scenario must carry at least one `spatter` or `instability` disturbance;
/// [`spatter_disturbances`] panics naming it when it does not, because there is
/// nothing to audit. Each trial clones the scenario
/// ([`spatter_scaled_scenario`]) and runs the closed loop at
/// [`FPGA_LOOP_LATENCY_US`], so the plant map, the control law, the actuator and
/// the laser's delivery are bit-identical from trial to trial and the only thing
/// that moves is the excursion the scenario file labels as a model choice. The
/// `seed` is the sensor's own, held fixed across trials for the same reason: this
/// mode audits *one* assumption, not the sensor's noise realisation (that is
/// [`run_natural_trials`]).
///
/// **Model-level only: the amplitude and the frequency of a keyhole-depth
/// excursion are model choices, not measured spatter statistics, and no trial
/// predicts weld penetration.**
pub fn run_spatter_trials(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
    trials: usize,
    seed: u64,
) -> SpatterTrialSummary {
    assert!(trials > 0, "spatter trials must be positive, got {trials}");
    // Refused before anything runs: a seam with no scheduled excursion has no
    // band to sweep, and would report a sensitivity the model never tested.
    spatter_disturbances(scenario);
    let mut rows = Vec::with_capacity(trials);
    let mut pass = 0usize;
    let mut scrap = 0usize;
    let mut blow_through = 0usize;
    let mut temp_exceeded = 0usize;
    let mut sum_in_tol = 0.0f64;
    let mut min_in_tol = f64::MAX;
    let mut max_in_tol = f64::MIN;
    let mut sum_conf = 0.0f64;
    let mut min_conf = f64::MAX;
    let mut max_conf = f64::MIN;
    let mut sum_error = 0.0f64;
    let mut sources = Vec::new();

    for trial in 0..trials {
        // One knob per trial, and only that knob: the excursion's amplitude and
        // frequency come from a deterministic interpolation of the band, while
        // the seam, joint, controller, actuator and sensor seed stay put.
        let (amp_factor, freq_factor) = spatter_band_factors(trial, trials);
        let scaled = spatter_scaled_scenario(scenario, amp_factor, freq_factor);
        let (amp_um, freq_hz) = spatter_amounts(&scaled);
        assert!(
            (SPATTER_FACTOR_BAND.0..=SPATTER_FACTOR_BAND.1).contains(&amp_factor)
                && (SPATTER_FACTOR_BAND.0..=SPATTER_FACTOR_BAND.1).contains(&freq_factor),
            "trial {trial} left the spatter band: {amp_factor}x, {freq_factor}x"
        );
        assert!(
            amp_um > 0.0 && freq_hz > 0.0,
            "trial {trial} must still schedule an excursion: {amp_um} um, {freq_hz} Hz"
        );
        let mut cfg = config.clone();
        cfg.recipe.seed = seed;
        let r = run_closed_loop(&cfg, joint, &scaled, controller, FPGA_LOOP_LATENCY_US);
        if trial == 0 {
            sources = r.sources.clone();
        }
        match r.verdict {
            Verdict::Pass => pass += 1,
            Verdict::Scrap => scrap += 1,
        }
        if r.blow_through {
            blow_through += 1;
        }
        if r.temp_exceeded {
            temp_exceeded += 1;
        }
        sum_in_tol += r.in_tolerance_frac;
        min_in_tol = min_in_tol.min(r.in_tolerance_frac);
        max_in_tol = max_in_tol.max(r.in_tolerance_frac);
        sum_conf += r.mean_confidence;
        min_conf = min_conf.min(r.mean_confidence);
        max_conf = max_conf.max(r.mean_confidence);
        sum_error += r.mean_abs_error_um;
        rows.push(serde_json::json!({
            "trial": trial,
            "seed": seed,
            "amp_um": amp_um,
            "freq_hz": freq_hz,
            "amp_factor": amp_factor,
            "freq_factor": freq_factor,
            "in_tolerance_frac": r.in_tolerance_frac,
            "mean_confidence": r.mean_confidence,
            "mean_abs_error_um": r.mean_abs_error_um,
            "verdict": r.verdict.as_str(),
            "blow_through": r.blow_through,
            "temp_exceeded": r.temp_exceeded,
        }));
    }

    SpatterTrialSummary {
        trials,
        pass,
        scrap,
        blow_through,
        temp_exceeded,
        mean_in_tolerance_frac: sum_in_tol / trials as f64,
        min_in_tolerance_frac: min_in_tol,
        max_in_tolerance_frac: max_in_tol,
        mean_confidence: sum_conf / trials as f64,
        min_confidence: min_conf,
        max_confidence: max_conf,
        mean_abs_error_um: sum_error / trials as f64,
        rows,
        sources,
    }
}

impl SpatterTrialSummary {
    /// The JSON object `--report` prints: every field, one row per trial with
    /// the amplitude and frequency it ran at, and the disclaimer that keeps the
    /// band from being read as a measured spatter distribution.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "trials": self.trials,
            "pass": self.pass,
            "scrap": self.scrap,
            "pass_frac": self.pass as f64 / self.trials as f64,
            "scrap_frac": self.scrap as f64 / self.trials as f64,
            "blow_through": self.blow_through,
            "blow_through_frac": self.blow_through as f64 / self.trials as f64,
            "temp_exceeded": self.temp_exceeded,
            "mean_in_tolerance_frac": self.mean_in_tolerance_frac,
            "min_in_tolerance_frac": self.min_in_tolerance_frac,
            "max_in_tolerance_frac": self.max_in_tolerance_frac,
            "mean_confidence": self.mean_confidence,
            "min_confidence": self.min_confidence,
            "max_confidence": self.max_confidence,
            "mean_abs_error_um": self.mean_abs_error_um,
            "rows": self.rows,
            "sources": self.sources,
            "units": "um (depth/amplitude), Hz (excursion frequency), W (power), fraction (KPIs)",
            "model": "model, not silicon",
            "disclaimer": "Model-level spatter-sensitivity trials only: the amplitude and the \
                           frequency of the keyhole-depth excursion are MODEL CHOICES, not \
                           measured spatter statistics, and are swept here as factors of the \
                           scenario file's own labelled figures (0.5x..1.5x); the plant map, \
                           controller, actuator and sensor seed stay fixed. Not a weld recipe, \
                           not silicon, not real sensor data, and no predicted weld penetration.",
        })
    }
}

/// Summary of a Monte Carlo run over the HTTP operating point.
#[derive(Clone, Debug)]
pub struct HttpTrialSummary {
    pub trials: usize,
    pub pass: usize,
    pub scrap: usize,
    pub blow_through: usize,
    pub temp_exceeded: usize,
    pub mean_in_tolerance_frac: f64,
    pub min_in_tolerance_frac: f64,
    pub max_in_tolerance_frac: f64,
    pub mean_abs_error_um: f64,
    pub mean_peak_temp_c: f64,
    pub drop_frac: f64,
    pub latency_ms_min: f64,
    pub latency_ms_max: f64,
    pub rows: Vec<serde_json::Value>,
    pub sources: Vec<String>,
}

/// Loop latency of the FPGA-only comparison, in µs: the published whole-chain
/// figure `sensor + fpga + api + downstream` = 3.3 + 2.86 + 0.5 + 0.2 µs of the
/// reference 2048-point mesh at 250 MHz. A model count, not silicon.
pub const FPGA_LOOP_LATENCY_US: f64 = 6.86;

/// Integral gain of the optional `PI` controller, per accumulated bin of depth
/// error and per window. **Chosen round and uncalibrated**, exactly like §15's
/// `GAIN_PER_BIN`: no paper identifies it, no experiment in this repo does, and
/// it is published so a reader can see it and change it.
pub const KI_PER_BIN: f64 = 0.0005;

/// The loop's **minimum detectable depth**, as a fraction of the recipe's
/// full-scale keyhole return.
///
/// The chain's peak search (`fpgasim::depth_profile`) reports the strongest bin
/// above the 75th-percentile floor, and against *white detector noise* that rule
/// always finds one — a noise-only A-scan is not flat, it is exponentially
/// spiky, so "the strongest bin is twice the floor" is true of pure noise too.
/// The loop therefore adds the rule a real instrument has: **a peak this small
/// is the detector floor, not a depth**, and the loop treats it exactly as it
/// treats a dark A-scan (no measurement, §15's law holds the operating point).
///
/// The scale is the model's own, not a new tunable: a keyhole the spot sits on
/// comes back through the chain as `peak_amp x transform_length` (the inverse
/// transform is unnormalised and the chain's forward transform undoes it), so
/// 1 % of that is the floor. Measured on the reference recipe: a keyhole peak is
/// ~30 500, an offset A-scan's noise peak ~60-100, i.e. the rule rejects the
/// noise with a 3x margin and keeps a real return with a 100x one. Under the
/// quadratic overlap law it means the loop stops measuring at 99.5 % of a spot
/// diameter rather than at exactly 100 %.
pub const MIN_MEASURABLE_FRACTION: f64 = 0.01;

/// Units label every closed-loop JSON report carries.
pub const LOOP_UNITS: &str = "um (depth), W (power), mm/s (speed), s (time), degC (temperature), \
                        us (latency)";

/// Disclaimer every JSON report carries: what this loop is *not*.
pub const DISCLAIMER: &str = "Model-level only. Not a weld recipe, not silicon, not real sensor \
                             data. The plant's steady depth is a three-anchor map with a \
                             quarter-power shape, not a fit; every seam KPI is a RELATIVE \
                             statement between controllers, not a predicted weld penetration.";

/// Short model tag every closed-loop JSON report carries.
pub const LOOP_MODEL: &str = "model, not silicon";

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

/// Which controller closes the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// No controller: the actuator holds the joint's nominal power for the
    /// whole seam. The baseline every closed loop is compared against.
    Open,
    /// §15's law, `fpgasim::control::step`, applied once per window to the
    /// chain's last profile of that window.
    P,
    /// The same law plus an integral term ([`KI_PER_BIN`]).
    PI,
}

impl Controller {
    /// The name the CLI and the JSON report use.
    pub fn as_str(&self) -> &'static str {
        match self {
            Controller::Open => "open",
            Controller::P => "p",
            Controller::PI => "pi",
        }
    }

    /// Parse `open|p|pi` (case-insensitive), or `None` for anything else.
    pub fn parse(s: &str) -> Option<Controller> {
        match s.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Controller::Open),
            "p" => Some(Controller::P),
            "pi" => Some(Controller::PI),
            _ => None,
        }
    }
}

/// Everything the loop needs besides the seam: the sensor's recipe and the
/// mesh the chain runs on.
#[derive(Clone, Debug)]
pub struct LoopConfig {
    /// The sensor: its time base (`physics.ascan_rate_hz`), its amplitudes and
    /// its length scale (`physics.depth_bin_um`, which [`LoopConfig::new`]
    /// rescales to [`LOOP_DEPTH_BIN_UM`] for the loop's mesh).
    pub recipe: sim::SimConfig,
    /// The mesh `run_pipeline` runs the chain on.
    pub mesh: fpgasim::SimConfig,
    /// Realtime-API cost of one profile, in µs (an assumption).
    pub api_latency_us: f64,
    /// Frames the realtime queue can hold behind the one being served.
    pub queue_cap: usize,
    /// Which plant the loop closes through: the empirical map (the default, so
    /// no existing gate or KPI changes) or the reduced-order physical model of
    /// `crates/multiphysics` (`e2e --physical`).
    pub plant: PlantKind,
}

impl LoopConfig {
    /// A loop on `recipe`, running the chain on the 256-point mesh.
    ///
    /// The recipe must carry a `physics` block: without a time base there is no
    /// window, and without a length scale the plant cannot place the keyhole.
    /// Panics, saying which, when it does not.
    pub fn new(mut recipe: sim::SimConfig) -> Self {
        assert!(
            recipe.physics.is_some(),
            "the closed loop needs a recipe with a physics block: no time base, no length scale"
        );
        // The loop's mesh has 128 depth bins; rescale the recipe's length scale
        // so those bins span the joint (see LOOP_DEPTH_BIN_UM).
        recipe.physics.as_mut().expect("checked above").depth_bin_um = LOOP_DEPTH_BIN_UM;
        LoopConfig {
            recipe,
            mesh: fpgasim::SimConfig {
                n: LOOP_MESH_N,
                tiles: LOOP_MESH_TILES,
                ..Default::default()
            },
            api_latency_us: LOOP_API_LATENCY_US,
            queue_cap: LOOP_QUEUE_CAP,
            plant: PlantKind::Map,
        }
    }

    /// The same loop, closing through the reduced-order physical model
    /// (`crates/multiphysics`) instead of the empirical map.
    ///
    /// A comparison, not a replacement: the KPIs it reports are the model's own
    /// and are not comparable with the map's, because the physical model's
    /// keyhole depth is anchored on no measured cross-section
    /// (`docs/design-fpga-ai.md` §22).
    pub fn physical(recipe: sim::SimConfig) -> Self {
        let mut config = Self::new(recipe);
        config.plant = PlantKind::Physical;
        config
    }

    /// The same loop, closing through the reduced-order **2-D axisymmetric**
    /// model (`multiphysics::StationModel2D`) instead of the empirical map.
    ///
    /// A **second comparison**, beside [`Self::physical`] and not an upgrade of
    /// it: same chain, controller, actuator and window logic, a depth x radius
    /// field behind them. Its KPIs are the model's own, comparable neither with
    /// the map's nor with the 1-D mode's, and it is no more validated for having
    /// a second dimension (`docs/design-fpga-ai.md` §24).
    pub fn physical2d(recipe: sim::SimConfig) -> Self {
        let mut config = Self::new(recipe);
        config.plant = PlantKind::Physical2D;
        config
    }

    /// A-scan rate of the seam, in Hz.
    pub fn rate_hz(&self) -> f64 {
        let rate = f64::from(
            self.recipe
                .physics
                .as_ref()
                .map(|p| p.ascan_rate_hz)
                .unwrap_or(sim::LEGACY_ASCAN_RATE_HZ),
        );
        assert!(
            rate.is_finite() && rate > 0.0,
            "the recipe's ascan_rate_hz must be positive"
        );
        rate
    }

    /// Seconds per A-scan.
    pub fn dt_s(&self) -> f64 {
        1.0 / self.rate_hz()
    }

    /// µm per depth bin the loop measures in.
    pub fn depth_bin_um(&self) -> f64 {
        f64::from(
            self.recipe
                .physics
                .as_ref()
                .map(|p| p.depth_bin_um)
                .unwrap_or(LOOP_DEPTH_BIN_UM),
        )
    }

    /// A-scans per control window: the chain's own feature window (`chain::WINDOW`).
    pub fn window_frames(&self) -> usize {
        chain::WINDOW
    }

    /// Duration of one control window, in seconds.
    pub fn window_s(&self) -> f64 {
        self.window_frames() as f64 * self.dt_s()
    }
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// One A-scan's journey: what the keyhole was doing, what the chain measured,
/// and what the verdict on it is.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRecord {
    /// Index of the A-scan in the seam.
    pub frame: usize,
    /// Time of the A-scan, in seconds from the start of the seam.
    pub t_s: f64,
    /// The plant's **true** depth, in µm.
    pub true_depth_um: f64,
    /// The depth the chain measured, in µm (`None` for a dark A-scan).
    pub measured_depth_um: Option<f64>,
    /// The depth the loop was aiming at, in µm.
    pub target_depth_um: f64,
    /// Inside the joint's acceptance window (`top <= depth < top + bottom`).
    pub in_window: bool,
    /// The keyhole has left the joint (blow-through).
    pub blow_through: bool,
    /// At or below the scenario's `T_crit`.
    pub temp_ok: bool,
    /// The actuator clipped the law's last request.
    pub saturated: bool,
    /// Power the laser was asked for, in W.
    pub power_command_w: f64,
    /// Power the laser was delivering, in W.
    pub power_delivered_w: f64,
    /// Peak temperature at the probe, in °C.
    pub peak_temp_c: f64,
    /// The chain's own verdict on this frame (`warmup`, `ok`, `spatter`, ...).
    pub class: String,
}

impl FrameRecord {
    /// The JSON object of one frame, with the units spelled out.
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "frame": self.frame,
            "t_s": self.t_s,
            "true_depth_um": self.true_depth_um,
            "measured_depth_um": self.measured_depth_um,
            "target_depth_um": self.target_depth_um,
            "in_window": self.in_window,
            "blow_through": self.blow_through,
            "temp_ok": self.temp_ok,
            "saturated": self.saturated,
            "power_command_w": self.power_command_w,
            "power_delivered_w": self.power_delivered_w,
            "peak_temp_c": self.peak_temp_c,
            "class": self.class,
            "units": LOOP_UNITS,
        })
    }
}

/// The seam's verdict: one window outside the acceptance window, or one above
/// `T_crit`, scraps the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every A-scan was inside the window and below `T_crit`.
    Pass,
    /// At least one A-scan was not.
    Scrap,
}

impl Verdict {
    /// The name the JSON report uses.
    pub fn as_str(&self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Scrap => "scrap",
        }
    }
}

/// One closed-loop run: the KPIs, the per-frame record, and the provenance.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosedLoopReport {
    /// Scenario that was run.
    pub scenario: String,
    /// Joint the seam was on.
    pub joint: String,
    /// Controller that closed the loop.
    pub controller: Controller,
    /// Extra loop latency that was applied, in µs.
    pub loop_latency_us: f64,
    /// That latency in whole control windows (what the loop actually sees).
    pub latency_windows: usize,
    /// A-scans per control window.
    pub window_frames: usize,
    /// A-scans in the run (the `samples` KPI).
    pub samples: usize,
    /// Control windows in the run.
    pub windows: usize,
    /// Fraction of A-scans whose true depth was inside the acceptance window.
    pub in_tolerance_frac: f64,
    /// Mean `|true depth - target|`, in µm.
    pub mean_abs_error_um: f64,
    /// Fraction of control windows in which the actuator clipped the request.
    pub saturation_frac: f64,
    /// The seam's verdict.
    pub verdict: Verdict,
    /// Highest peak temperature of the seam, in °C.
    pub peak_temp_c: f64,
    /// Whether any A-scan was above `T_crit`.
    pub temp_exceeded: bool,
    /// Whether any A-scan blew through the joint.
    pub blow_through: bool,
    /// Mean classifier confidence over the windows the chain **classified** —
    /// the softmax probability of `ai/weights.json`'s predicted class, in
    /// `0.0..=1.0`, averaged over every frame whose `class` is not
    /// [`chain::WARMUP`]. `0.0` when no window was classified (a seam shorter
    /// than one feature window). **No new scale**: this is the classifier's own
    /// number, and a low mean means the verdicts on this seam were uncertain —
    /// it says nothing about whether they were right.
    pub mean_confidence: f64,
    /// Fraction of the run's A-scans the chain found **no depth** on, in
    /// `0.0..=1.0`: the frames whose `measured_depth_um` is `None`, divided by
    /// [`Self::samples`]. A dark A-scan is one whose strongest return sits
    /// below the loop's minimum detectable depth ([`MIN_MEASURABLE_FRACTION`])
    /// — a spot a diameter off the keyhole, a seam that is not there. **A model
    /// availability statistic, not a sensor measurement and not a weld
    /// result**: it says the chain found nothing above its own floor, and
    /// nothing about *why* (the beam, the detector or the weld). `0.0` on a
    /// seam where every A-scan measured. [`Self::mean_confidence`] hides this
    /// by construction — a dark A-scan carries no verdict and so never enters
    /// that average — which is why the fraction is published on its own.
    pub dark_frac: f64,
    /// One record per A-scan.
    pub frames: Vec<FrameRecord>,
    /// The chain's timing of the last window (identical for every window: the
    /// mesh shape and the frame count do not change).
    pub pipeline: PipelineReport,
    /// DOIs of every ledger entry the run used.
    pub sources: Vec<String>,
    /// Which plant the loop closed through: the empirical map (the default), the
    /// reduced-order 1-D physical model, or the reduced-order 2-D one.
    pub plant: PlantKind,
    /// The 1-D physical model's own state at the end of the seam — the two
    /// depths, the melt film between them, the solved peak temperature and
    /// whether the joint's clamp bound. `None` on the empirical map, which has
    /// no second depth and no field to report, and on the 2-D mode, which
    /// reports [`Self::station_2d`] instead.
    pub station: Option<multiphysics::StationStatus>,
    /// The 2-D physical model's own state at the end of the seam: the same
    /// depths, plus the two quantities the 1-D column cannot produce — the
    /// melt-pool **width** and the keyhole **radius** — and the recoil pressure
    /// and spatter proxy the 2-D terms produce. `None` on the map and on the 1-D
    /// mode. Reported beside the KPIs, never as a measured depth.
    pub station_2d: Option<multiphysics::StationStatus2D>,
}

impl ClosedLoopReport {
    /// Whether this run closed through one of the two reduced-order physical
    /// models. [`Self::model_name`] says which one.
    pub fn is_physical(&self) -> bool {
        self.plant.is_physical()
    }

    /// The `model` field of the report: `"model, not silicon"` on the empirical
    /// map, `"multiphysics"` on the 1-D physical model, `"multiphysics2d"` on the
    /// 2-D one — so a physical report can never be read as the map's, or the
    /// other way round, nor one physical model as the other.
    pub fn model_name(&self) -> &'static str {
        self.plant.model_name()
    }

    /// The disclaimer this run's report carries.
    pub fn disclaimer(&self) -> &'static str {
        self.plant.disclaimer()
    }

    /// The KPIs on their own, as the JSON report and the gate read them.
    pub fn kpis(&self) -> serde_json::Value {
        json!({
            "samples": self.samples,
            "windows": self.windows,
            "in_tolerance_frac": self.in_tolerance_frac,
            "mean_abs_error_um": self.mean_abs_error_um,
            "saturation_frac": self.saturation_frac,
            "verdict": self.verdict.as_str(),
            "peak_temp_c": self.peak_temp_c,
            "temp_exceeded": self.temp_exceeded,
            "blow_through": self.blow_through,
            "mean_confidence": self.mean_confidence,
            "dark_frac": self.dark_frac,
        })
    }

    /// The JSON object that `--report` prints: the KPIs, the provenance, one
    /// trace point per control window, the chain's timing and the disclaimer
    /// that keeps the run from being read as a weld.
    pub fn to_json(&self) -> serde_json::Value {
        // One trace point per control window: the A-scan that closed it, which
        // is also the one the chain classified and the loop acted on.
        let trace: Vec<serde_json::Value> = self
            .frames
            .chunks(self.window_frames.max(1))
            .filter_map(|w| w.last())
            .map(FrameRecord::to_json)
            .collect();
        json!({
            "scenario": self.scenario,
            "joint": self.joint,
            "controller": self.controller.as_str(),
            "loop_latency_us": self.loop_latency_us,
            "latency_windows": self.latency_windows,
            "window_frames": self.window_frames,
            "samples": self.samples,
            "windows": self.windows,
            "kpis": self.kpis(),
            "sources": self.sources,
            "chain": {
                "frames": self.pipeline.frames,
                "end_to_end_us": self.pipeline.end_to_end_us(),
                "service_time_us": self.pipeline.service_time_us,
                "drops": self.pipeline.drops,
                "meets_rate": self.pipeline.meets_rate,
                "classified": self.pipeline.steps.iter().filter(|s| s.class != chain::WARMUP).count(),
            },
            "trace": trace,
            "units": LOOP_UNITS,
            "model": self.model_name(),
            "plant": self.plant.as_str(),
            "physical": self.is_physical(),
            "temp_criterion": self.plant.temp_criterion(),
            // Whichever physical model ran, its own snapshot — and `null` on the
            // empirical map, which has no field to report. The snapshot carries
            // its own `model` name, so the two physical modes stay apart here
            // too; they are never merged into one "station" number.
            "station": match (&self.station, &self.station_2d) {
                (Some(one_d), _) => json!(one_d),
                (None, Some(two_d)) => json!(two_d),
                (None, None) => serde_json::Value::Null,
            },
            "disclaimer": self.disclaimer(),
        })
    }
}

// ---------------------------------------------------------------------------
// The seam's state (the joint can change under the loop)
// ---------------------------------------------------------------------------

/// What the seam currently is: the joint's geometry, which material is on the
/// bottom, and the fraction of it the loop aims at.
#[derive(Clone, Debug, PartialEq)]
struct SeamState {
    top_um: f64,
    bottom_um: f64,
    bottom_penetration_pct: f64,
    bottom_material: String,
}

impl SeamState {
    fn target_depth_um(&self) -> f64 {
        self.top_um + self.bottom_um * self.bottom_penetration_pct / 100.0
    }
}

// ---------------------------------------------------------------------------
// The loop
// ---------------------------------------------------------------------------

/// Run one seam closed loop and report what happened.
///
/// Per control window ([`LoopConfig::window_frames`] A-scans, ~320 µs at
/// 250 kHz): apply the disturbances that have fired, generate the window's
/// A-scans with [`sim::KeyholeModel::advance_with_input`] at the power the
/// laser is delivering, run [`run_pipeline`] over them, turn the chain's last
/// profile into one [`ControlAction`] with [`control::step`], and hand that
/// action to [`sim::Actuator`] — `loop_latency_us` late.
///
/// Both controllers start from the joint's nominal power, so the closed loop's
/// first actuator time constant is a settling transient and not a correction.
/// Panics when the joint disagrees with the ledger, when the scenario cannot be
/// run, when a disturbance kind is unknown, or when the loop latency is not a
/// finite non-negative number.
/// Deterministic closed loop: the published local-endpoint / FPGA-only model.
pub fn run_closed_loop(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
    loop_latency_us: f64,
) -> ClosedLoopReport {
    run_loop(config, joint, scenario, controller, loop_latency_us, None)
}

/// The loop body, with an optional per-window stochastic timing plan.
fn run_loop(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
    loop_latency_us: f64,
    timing: Option<&LoopTiming>,
) -> ClosedLoopReport {
    assert!(
        loop_latency_us.is_finite() && loop_latency_us >= 0.0,
        "loop_latency_us must be finite and non-negative, got {loop_latency_us}"
    );
    let sources = sim::Sources::load();
    joint.verify(sources);
    scenario.validate();

    let dt = config.dt_s();
    let rate = config.rate_hz();
    let depth_bin_um = config.depth_bin_um();
    let window_frames = config.window_frames();
    let window_s = config.window_s();
    let windows = ((scenario.duration_s / dt) as usize) / window_frames;
    assert!(
        windows >= 1,
        "{}: the seam is shorter than one control window ({} us)",
        scenario.name,
        window_s * 1e6
    );
    // The latency knob, in the only units the loop has: whole windows.
    let latency_windows = (loop_latency_us * 1.0e-6 / window_s).round() as usize;
    let max_latency = timing
        .map(|t| t.latency_windows.iter().copied().max().unwrap_or(0))
        .unwrap_or(latency_windows);

    // The loop's minimum detectable depth (see [`MIN_MEASURABLE_FRACTION`]):
    // a peak below it is the detector floor a dark A-scan still carries, not a
    // depth, and §15's law must hold the operating point on it.
    let min_measurable =
        MIN_MEASURABLE_FRACTION * f64::from(config.recipe.peak_amp) * config.mesh.n as f64;

    let mut actuator = sim::Actuator::new(joint.nominal_power_w, sources);
    let base_speed_mm_s = scenario.speed_mm_s;

    let mut seam = SeamState {
        top_um: joint.top_um,
        bottom_um: joint.bottom_um,
        bottom_penetration_pct: joint.bottom_penetration_pct,
        bottom_material: joint.bottom_material.clone(),
    };
    // The scenario's temperature limit is the ledger's, or the run is refused:
    // a scenario cannot invent its own T_crit. Read from the ledger rather than
    // from a plant, because only one of the two plants has a cell-probe line.
    let tcrit_c = sources.value("cell.tcrit_c");
    assert!(
        (scenario.tcrit_c - tcrit_c).abs() < 1e-9,
        "{}: tcrit_c {} is not the ledger's cell.tcrit_c {}",
        scenario.name,
        scenario.tcrit_c,
        tcrit_c
    );
    // Whether the seam's T_crit verdict is evaluated at all: the empirical map
    // has a labelled cell-probe line to compare it against, the reduced-order
    // model has no probe and its peak temperature is the melt pool's.
    let temp_criterion_evaluated = !config.plant.is_physical();
    // The plant the loop closes through, pre-heated at the power the laser is
    // delivering when the seam starts (the physical model's analogue of the
    // map's "begin mid-seam": a seam is a piece of a longer weld).
    let mut plant = Plant::new(
        config,
        (seam.top_um, seam.bottom_um),
        actuator.delivered_w(),
        base_speed_mm_s,
        sources,
    );

    let mut frames: Vec<FrameRecord> = Vec::with_capacity(windows * window_frames);
    let mut scheduled: Vec<Option<f64>> = vec![None; windows + max_latency + 1];
    let mut integral_bins = 0.0f64;
    let mut saturated_windows = 0usize;
    let mut window_saturated = false;
    let mut fired = vec![false; scenario.disturbances.len()];
    let mut pipeline = None;
    // Accumulators of the `mean_confidence` KPI: the classifier's own softmax
    // probability, summed over the frames it gave a verdict to.
    let mut confidence_sum = 0.0f64;
    let mut classified = 0usize;

    for w in 0..windows {
        let t_start = w as f64 * window_s;
        // 1. What hits the seam at this window (each disturbance fires once).
        for (i, d) in scenario.disturbances.iter().enumerate() {
            if !fired[i] && d.at_s <= t_start {
                fired[i] = true;
                apply_disturbance(d, &mut seam, &mut plant, &mut actuator, sources);
            }
        }

        // 2. The window's A-scans: the keyhole answering the delivered power.
        let mut scans: Vec<Vec<f64>> = Vec::with_capacity(window_frames);
        for _ in 0..window_frames {
            let delivered_w = actuator.delivered_w();
            let scan = plant.advance_with_input(delivered_w, base_speed_mm_s);
            let step = actuator.step(dt);
            debug_assert!((step - actuator.delivered_w()).abs() < 1e-9);
            scans.push(scan.iter().map(|&v| f64::from(v)).collect());
        }

        // 3. The chain: mesh → API → features → ai → control, one step per
        //    A-scan. The target bin is the *current* joint's, so a thickness
        //    step moves the goalposts for the loop as well.
        let target_um = seam.target_depth_um();
        let target_bin = (target_um / depth_bin_um).round() as usize;
        let report = run_pipeline(
            &config.mesh,
            &scans,
            target_bin,
            rate,
            config.api_latency_us,
            config.queue_cap,
        );

        // 4. One record per A-scan, measured by the chain's own peak search.
        let t1 = seam.top_um;
        for (i, step) in report.steps.iter().enumerate() {
            let true_depth = plant.true_depth_um();
            let measured = measured_amp(step.peak_amp, min_measurable)
                .gt(&0.0)
                .then(|| step.peak_bin as f64 * depth_bin_um);
            let blow = plant.blow_through();
            let temp = plant.peak_temp_c();
            // `temp_ok` is only a verdict where the criterion can be evaluated.
            let temp_ok = !temp_criterion_evaluated || temp <= tcrit_c;
            if step.class != chain::WARMUP {
                classified += 1;
                confidence_sum += f64::from(step.confidence);
            }
            frames.push(FrameRecord {
                frame: w * window_frames + i,
                t_s: t_start + i as f64 * dt,
                true_depth_um: true_depth,
                measured_depth_um: measured,
                target_depth_um: target_um,
                in_window: true_depth >= t1 && !blow,
                blow_through: blow,
                temp_ok,
                saturated: window_saturated,
                power_command_w: actuator.command_w(),
                power_delivered_w: actuator.delivered_w(),
                peak_temp_c: temp,
                class: step.class.clone(),
            });
        }

        // 5. The action: §15's law on the window's last (freshest) profile,
        //    against the loop's *current* operating point. That is what a P loop
        //    on an actuator means — the law corrects where the laser is, not a
        //    fixed nominal, so the corrections accumulate instead of shrinking
        //    with the error.
        let last = report.steps.last().expect("a window has A-scans");
        let action =
            if matches!(controller, Controller::Open) || t_start < scenario.open_loop_warmup_s {
                None
            } else {
                let noise_bins = timing
                    .map(|t| t.noise_bins.get(w).copied().unwrap_or(0.0))
                    .unwrap_or(0.0);
                let peak_bin = (last.peak_bin as f64 + noise_bins).max(0.0).round() as usize;
                let profile = DepthProfile {
                    bins: Vec::new(),
                    peak_bin,
                    // A peak at the detector floor is *no* peak (`has_peak()` is
                    // false), so the law holds the operating point instead of
                    // correcting towards noise.
                    peak_amp: if measured_amp(last.peak_amp, min_measurable) > 0.0 {
                        last.peak_amp
                    } else {
                        0.0
                    },
                };
                let operating_point_w = actuator.command_w();
                Some(match controller {
                    Controller::PI => pi_step(
                        &profile,
                        target_bin,
                        operating_point_w,
                        base_speed_mm_s,
                        &mut integral_bins,
                    ),
                    _ => control::step(&profile, target_bin, operating_point_w, base_speed_mm_s),
                })
            };
        pipeline = Some(report);

        // 6. The latency: the action is scheduled `latency` windows later.
        // A drop loses the action; a command error shifts the requested power.
        let latency = timing
            .map(|t| t.latency_windows.get(w).copied().unwrap_or(latency_windows))
            .unwrap_or(latency_windows);
        let dropped = timing
            .map(|t| t.drop.get(w).copied().unwrap_or(false))
            .unwrap_or(false);
        let offset = timing.map(|t| t.power_offset_w).unwrap_or(0.0);
        if let Some(a) = action {
            if !dropped {
                scheduled[w + latency] = Some(a.laser_power_w + offset);
            }
        }
        let mut requested = false;
        if let Some(power_w) = scheduled[w] {
            actuator.request(power_w);
            requested = true;
        }
        // The clip state in force for the *next* window's A-scans: a window
        // that asked for nothing (open loop, warm-up, dark A-scan) is not
        // "saturated", because nothing was refused.
        window_saturated = requested && actuator.saturated();
        if window_saturated {
            saturated_windows += 1;
        }
    }

    // ---- the KPIs ----
    let samples = frames.len();
    let in_tol = frames.iter().filter(|f| f.in_window).count();
    // The measurement-quality KPI: how much of the seam the chain could not
    // measure at all. A frame with no measured depth is a *dark* A-scan — no
    // return above the minimum detectable depth (see
    // [`MIN_MEASURABLE_FRACTION`]) — which is not a depth of zero and not a
    // weld verdict. `samples` is non-zero: the loop asserts at least one window.
    let dark = frames
        .iter()
        .filter(|f| f.measured_depth_um.is_none())
        .count();
    let dark_frac = dark as f64 / samples as f64;
    let mean_abs_error = frames
        .iter()
        .map(|f| (f.true_depth_um - f.target_depth_um).abs())
        .sum::<f64>()
        / samples as f64;
    let peak_temp_c = frames
        .iter()
        .map(|f| f.peak_temp_c)
        .fold(f64::MIN, f64::max);
    let temp_exceeded = frames.iter().any(|f| !f.temp_ok);
    let blow = frames.iter().any(|f| f.blow_through);
    // Mean classifier confidence over the windows the chain actually classified
    // (a `warmup` frame carries no verdict and so no confidence to average).
    let mean_confidence = if classified == 0 {
        0.0
    } else {
        confidence_sum / classified as f64
    };
    let mut sources_out = plant.dois(sources);
    for doi in joint.dois().iter().chain(scenario.dois().iter()) {
        if !sources_out.iter().any(|d| d == doi) {
            sources_out.push(doi.clone());
        }
    }

    ClosedLoopReport {
        scenario: scenario.name.clone(),
        joint: joint.name.clone(),
        controller,
        loop_latency_us,
        latency_windows,
        window_frames,
        samples,
        windows,
        in_tolerance_frac: in_tol as f64 / samples as f64,
        mean_abs_error_um: mean_abs_error,
        saturation_frac: saturated_windows as f64 / windows as f64,
        verdict: if in_tol == samples && !temp_exceeded {
            Verdict::Pass
        } else {
            Verdict::Scrap
        },
        peak_temp_c,
        temp_exceeded,
        blow_through: blow,
        mean_confidence,
        dark_frac,
        frames,
        pipeline: pipeline.expect("at least one window"),
        sources: sources_out,
        plant: config.plant,
        station: plant.status(),
        station_2d: plant.status_2d(),
    }
}

/// Monte Carlo over the LAN-HTTP operating point: per-window latency
/// 20-50 ms, dropped actions, measurement noise and command error. Each trial
/// is the same seam and controller; the summary reports the distribution.
///
/// **A model, not an HTTP implementation.** The latency, drop, noise and
/// command error are draws from stated assumptions; they are not measured
/// network traces.
pub fn run_http_trials(
    config: &LoopConfig,
    joint: &sim::Joint,
    scenario: &Scenario,
    controller: Controller,
    api: HttpApiModel,
    trials: usize,
) -> HttpTrialSummary {
    assert!(trials > 0, "trials must be positive, got {trials}");
    assert!(
        api.min_ms.is_finite()
            && api.min_ms > 0.0
            && api.max_ms.is_finite()
            && api.max_ms >= api.min_ms,
        "HTTP latency must be finite and min_ms <= max_ms, got {}..{}",
        api.min_ms,
        api.max_ms
    );
    assert!(
        api.drop_prob.is_finite() && (0.0..=1.0).contains(&api.drop_prob),
        "drop_prob must be in [0, 1], got {}",
        api.drop_prob
    );
    assert!(
        api.noise_um.is_finite() && api.noise_um >= 0.0,
        "noise_um must be finite and non-negative, got {}",
        api.noise_um
    );
    assert!(
        api.power_offset_w.is_finite() && api.power_offset_w >= 0.0,
        "power_offset_w must be finite and non-negative, got {}",
        api.power_offset_w
    );

    // The chain's per-frame API cost is the HTTP minimum, so the pipeline
    // report itself shows meets_rate=false and drops. The loop timing is the
    // per-window request/response draw.
    let mut cfg = config.clone();
    cfg.api_latency_us = api.min_ms * 1000.0;

    let dt = cfg.dt_s();
    let window_s = cfg.window_s();
    let window_frames = cfg.window_frames();
    let windows = ((scenario.duration_s / dt) as usize) / window_frames;
    assert!(
        windows >= 1,
        "{}: the seam is shorter than one control window",
        scenario.name
    );

    let depth_bin_um = cfg.depth_bin_um();
    let mut rng = Rng::new(api.seed);
    let mut rows = Vec::with_capacity(trials);
    let mut pass = 0usize;
    let mut scrap = 0usize;
    let mut blow_through = 0usize;
    let mut temp_exceeded = 0usize;
    let mut sum_in_tol = 0.0f64;
    let mut min_in_tol = f64::MAX;
    let mut max_in_tol = f64::MIN;
    let mut sum_error = 0.0f64;
    let mut sum_temp = 0.0f64;
    let mut drop_total = 0usize;
    let mut latency_min = f64::MAX;
    let mut latency_max = f64::MIN;
    let mut sources = Vec::new();

    for trial in 0..trials {
        let mut timing = LoopTiming {
            latency_windows: Vec::with_capacity(windows),
            drop: Vec::with_capacity(windows),
            noise_bins: Vec::with_capacity(windows),
            power_offset_w: (rng.next() * 2.0 - 1.0) * api.power_offset_w,
        };
        let mut latency_sum_us = 0.0f64;
        let mut trial_drops = 0usize;
        for _ in 0..windows {
            let ms = api.min_ms + (api.max_ms - api.min_ms) * rng.next();
            let latency_windows = ((ms * 1000.0) / (window_s * 1.0e6)).round() as usize;
            timing.latency_windows.push(latency_windows);
            latency_sum_us += latency_windows as f64 * window_s * 1.0e6;
            latency_min = latency_min.min(ms);
            latency_max = latency_max.max(ms);
            let drop = rng.next() < api.drop_prob;
            timing.drop.push(drop);
            if drop {
                trial_drops += 1;
                drop_total += 1;
            }
            timing
                .noise_bins
                .push((rng.next() * 2.0 - 1.0) * (api.noise_um / depth_bin_um));
        }
        let avg_us = latency_sum_us / windows as f64;
        let r = run_loop(&cfg, joint, scenario, controller, avg_us, Some(&timing));
        if trial == 0 {
            sources = r.sources.clone();
        }
        match r.verdict {
            Verdict::Pass => pass += 1,
            Verdict::Scrap => scrap += 1,
        }
        if r.blow_through {
            blow_through += 1;
        }
        if r.temp_exceeded {
            temp_exceeded += 1;
        }
        sum_in_tol += r.in_tolerance_frac;
        min_in_tol = min_in_tol.min(r.in_tolerance_frac);
        max_in_tol = max_in_tol.max(r.in_tolerance_frac);
        sum_error += r.mean_abs_error_um;
        sum_temp += r.peak_temp_c;
        rows.push(serde_json::json!({
            "trial": trial,
            "in_tolerance_frac": r.in_tolerance_frac,
            "mean_abs_error_um": r.mean_abs_error_um,
            "saturation_frac": r.saturation_frac,
            "verdict": r.verdict.as_str(),
            "blow_through": r.blow_through,
            "temp_exceeded": r.temp_exceeded,
            "latency_ms_mean": avg_us / 1000.0,
            "drop_frac": trial_drops as f64 / windows as f64,
        }));
    }

    HttpTrialSummary {
        trials,
        pass,
        scrap,
        blow_through,
        temp_exceeded,
        mean_in_tolerance_frac: sum_in_tol / trials as f64,
        min_in_tolerance_frac: min_in_tol,
        max_in_tolerance_frac: max_in_tol,
        mean_abs_error_um: sum_error / trials as f64,
        mean_peak_temp_c: sum_temp / trials as f64,
        drop_frac: drop_total as f64 / (trials * windows) as f64,
        latency_ms_min: latency_min,
        latency_ms_max: latency_max,
        rows,
        sources,
    }
}

impl HttpTrialSummary {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "trials": self.trials,
            "pass": self.pass,
            "scrap": self.scrap,
            "pass_frac": self.pass as f64 / self.trials as f64,
            "scrap_frac": self.scrap as f64 / self.trials as f64,
            "blow_through": self.blow_through,
            "blow_through_frac": self.blow_through as f64 / self.trials as f64,
            "temp_exceeded": self.temp_exceeded,
            "mean_in_tolerance_frac": self.mean_in_tolerance_frac,
            "min_in_tolerance_frac": self.min_in_tolerance_frac,
            "max_in_tolerance_frac": self.max_in_tolerance_frac,
            "mean_abs_error_um": self.mean_abs_error_um,
            "mean_peak_temp_c": self.mean_peak_temp_c,
            "drop_frac": self.drop_frac,
            "latency_ms_min": self.latency_ms_min,
            "latency_ms_max": self.latency_ms_max,
            "rows": self.rows,
            "sources": self.sources,
            "units": "um (depth/noise), W (power), ms (HTTP latency), fraction (KPIs)",
            "model": "model, not silicon",
            "disclaimer": "Model-level Monte Carlo only: HTTP latency, drops, noise and command error are stated assumptions, not measured network traces; not a weld recipe, not silicon, not real sensor data.",
        })
    }
}

/// The amplitude the loop is willing to call a measurement: `amp` when it
/// clears the minimum detectable depth ([`MIN_MEASURABLE_FRACTION`]), else
/// `0.0` — which is what a dark A-scan looks like to §15's law.
fn measured_amp(amp: f64, min_measurable: f64) -> f64 {
    if amp >= min_measurable {
        amp
    } else {
        0.0
    }
}

/// `PI`: §15's proportional correction plus an integral term.
///
/// The integral accumulates the depth error in **bins, once per window** and is
/// cleared while the chain sees no peak (a dark A-scan is not a correction, the
/// same rule `control::step` applies). Both terms are clamped to
/// [`MAX_ADJUST`], so the action can never leave the actuator's band.
fn pi_step(
    profile: &DepthProfile,
    target_bin: usize,
    base_power_w: f64,
    base_speed_mm_s: f64,
    integral_bins: &mut f64,
) -> ControlAction {
    if !profile.has_peak() {
        return ControlAction::base(base_power_w, base_speed_mm_s);
    }
    let err = profile.peak_bin as isize - target_bin as isize;
    *integral_bins += err as f64;
    let u =
        (err as f64 * GAIN_PER_BIN + KI_PER_BIN * *integral_bins).clamp(-MAX_ADJUST, MAX_ADJUST);
    ControlAction {
        laser_power_w: (base_power_w.max(0.0) * (1.0 - u)).max(0.0),
        speed_mm_s: (base_speed_mm_s.max(0.0) * (1.0 + u)).max(0.0),
        defect: Some(
            if u > 0.0 {
                control::DEFECT_DEEP
            } else {
                control::DEFECT_SHALLOW
            }
            .to_string(),
        ),
    }
}

/// Apply one disturbance to the seam, the plant and the actuator.
///
/// An unknown `kind` panics: a scenario the model does not understand must not
/// run as an undisturbed seam and report a KPI as if it had been disturbed.
fn apply_disturbance(
    d: &crate::scenario::Disturbance,
    seam: &mut SeamState,
    plant: &mut Plant,
    actuator: &mut sim::Actuator,
    // Kept in the signature so every disturbance resolves against the ledger
    // the run was built on; the beam offset now reads the plant's own spot.
    _sources: &sim::Sources,
) {
    let amount = |field: &str| Scenario::amount_f64(d, field);
    match d.kind.as_str() {
        // The joint changes thickness mid-seam: the goalposts move under the
        // loop, because the acceptance window is t1..t1+t2.
        "thickness_step" => {
            seam.top_um = amount("top_um");
            seam.bottom_um = amount("bottom_um");
        }
        // The bottom sheet becomes another material. Only the *geometry* is
        // sourced (2 mm Al 1050 plate, `joint.cual.bottom_um`): the corpus
        // carries no d(P, v) map for an Al bottom, so the map is left alone and
        // the model says so rather than inventing a material factor.
        "material" => {
            seam.bottom_material = amount_str(d, "bottom_material");
            seam.bottom_um = amount("bottom_um");
        }
        // A gap opens under the top sheet: the interface the depth was measured
        // against disappears, and with it the upper edge of the window.
        "gap" => {
            seam.bottom_um = amount("bottom_um");
        }
        // The laser's delivery drifts away from its command, on top of the
        // -30 W the actuator already carries.
        "power_drift" => {
            let drift = amount("offset_w");
            actuator.set_offset_w(actuator.offset_w() + drift);
        }
        // The OCT spot moves off the keyhole: the return scales with what is
        // left of the overlap, and at one spot diameter it is gone.
        "beam_offset" => {
            // The OCT spot moves off the keyhole: the return is the spot's
            // overlap with it, `max(0, 1 - (offset / spot)^2)` — a model
            // choice, not a measured reflectivity curve (see
            // `sim::spot_overlap`). At one spot diameter nothing comes back.
            plant.set_beam_offset_um(amount("offset_um"));
        }
        // Focal offset: the OCT spot is defocused, broadening the depth
        // reflectors. Brezan et al. 2023 name focal offset as a disturbance;
        // the blur width is a **model choice** (see `sim::set_defocus_um`).
        "defocus" => {
            plant.set_defocus_um(amount("defocus_um"));
        }
        // Spatter / keyhole instability: a deterministic depth excursion the
        // plant superimposes on its map state. Both the amplitude and the
        // frequency are **model choices** the scenario file carries and labels
        // — no paper in the corpus states either (see `sim::DepthDisturbance`).
        "spatter" | "instability" => {
            plant.set_spatter(amount("amp_um"), amount("freq_hz"));
        }
        other => panic!("unknown disturbance kind '{other}' (scenario {})", d.kind),
    }
    plant.set_joint((seam.top_um, seam.bottom_um));
}

fn amount_str(d: &crate::scenario::Disturbance, field: &str) -> String {
    match &d.amount {
        serde_json::Value::Object(map) => match map.get(field).and_then(|v| v.as_str()) {
            Some(s) => s.to_string(),
            None => panic!("{}: the amount needs a string '{field}'", d.kind),
        },
        other => panic!("{}: the amount must be an object, got {other}", d.kind),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Scenario;
    use sim::Joint;

    fn root() -> &'static std::path::Path {
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    fn config() -> LoopConfig {
        LoopConfig::new(crate::reference_recipe())
    }

    fn config_with(surface_amp: f32, secondary_amp: f32, detector_noise_amp: f32) -> LoopConfig {
        let mut recipe = crate::reference_recipe();
        recipe.surface_amp = surface_amp;
        recipe.secondary_amp = secondary_amp;
        recipe.detector_noise_amp = detector_noise_amp;
        LoopConfig::new(recipe)
    }

    fn joint() -> Joint {
        Joint::load("alcu-foil", root())
    }

    fn json_disclaimer(run: &ClosedLoopReport) -> String {
        run.to_json()["disclaimer"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    fn run(name: &str, controller: Controller, latency_us: f64) -> ClosedLoopReport {
        run_closed_loop(
            &config(),
            &joint(),
            &Scenario::load(name, root()),
            controller,
            latency_us,
        )
    }

    #[test]
    fn g1_the_closed_loop_beats_the_open_loop_on_the_thickness_step() {
        let closed = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let open = run("thickness-step", Controller::Open, FPGA_LOOP_LATENCY_US);
        assert!(
            closed.in_tolerance_frac > open.in_tolerance_frac,
            "G1: closed loop ({}) must beat open loop ({})",
            closed.in_tolerance_frac,
            open.in_tolerance_frac
        );
        // The step has to hurt: an open loop that never leaves the window
        // would make the comparison meaningless.
        assert!(
            open.in_tolerance_frac < 1.0,
            "the thickness step must push the open loop out of the window: {}",
            open.in_tolerance_frac
        );
        // And the loop is really measuring the plant: the chain's peak tracks
        // the true depth to within a couple of depth bins.
        let err = closed
            .frames
            .iter()
            .filter_map(|f| f.measured_depth_um.map(|m| (m - f.true_depth_um).abs()))
            .fold(0.0, f64::max);
        assert!(
            err <= 2.0 * config().depth_bin_um(),
            "measurement error {err} um"
        );
        assert!(closed.samples > 0 && closed.windows > 0);
        assert_eq!(closed.samples, closed.windows * closed.window_frames);
    }

    #[test]
    fn the_physical_plant_is_opt_in_and_the_loop_is_live_on_it() {
        // The invariant the task hangs on: nothing that does not ask for the
        // physical model gets it, and the default run is unchanged by its
        // existence (every other test in this module runs the map and still
        // passes).
        let map = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        assert!(!map.is_physical());
        assert_eq!(map.model_name(), LOOP_MODEL);
        assert!(
            map.station.is_none(),
            "the map has no second depth to report"
        );
        assert_eq!(map.to_json()["physical"], false);
        assert_eq!(map.to_json()["model"], LOOP_MODEL);
        assert_eq!(map.disclaimer(), DISCLAIMER);

        // The physical mode on the same seam, with the same controller, actuator
        // and window logic: identifiable as itself, finite, and the same KPI
        // shape as the map's.
        let mut config = config();
        config.plant = PlantKind::Physical;
        let scenario = Scenario::load("thickness-step", root());
        let joint = joint();
        let physical = run_closed_loop(
            &config,
            &joint,
            &scenario,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        assert!(physical.is_physical());
        assert_eq!(physical.model_name(), multiphysics::MODEL_NAME);
        let json = physical.to_json();
        assert_eq!(json["model"], multiphysics::MODEL_NAME);
        assert_eq!(json["plant"], multiphysics::MODEL_NAME);
        assert_eq!(json["physical"], true);
        assert_ne!(json["disclaimer"], json_disclaimer(&map));
        assert!(physical.station.is_some());
        let (map_kpis, physical_kpis) = (map.kpis(), physical.kpis());
        assert_eq!(
            map_kpis.as_object().map(|o| o.len()),
            physical_kpis.as_object().map(|o| o.len()),
            "the physical mode must report the same KPI shape: {physical_kpis}"
        );
        for (field, value) in physical_kpis.as_object().expect("an object") {
            if let Some(v) = value.as_f64() {
                assert!(v.is_finite(), "{field} is not finite: {v}");
            }
        }
        assert_eq!(physical.samples, physical.windows * physical.window_frames);
        assert!((0.0..=1.0).contains(&physical.in_tolerance_frac));
        // The scenario's T_crit criterion is not evaluated on a model that has no
        // cell probe, and the report says so instead of inventing a verdict.
        assert!(!physical.temp_exceeded);
        assert!(json["temp_criterion"]
            .as_str()
            .unwrap()
            .contains("NOT evaluated"));

        // The loop is really closing through the physical model: the controller
        // moves the plant, so the closed loop's KPIs are not the open loop's.
        let open = run_closed_loop(
            &config,
            &joint,
            &scenario,
            Controller::Open,
            FPGA_LOOP_LATENCY_US,
        );
        assert!(
            physical.mean_abs_error_um != open.mean_abs_error_um
                || physical.in_tolerance_frac != open.in_tolerance_frac,
            "the controller did nothing on the physical plant: {}",
            physical_kpis
        );
        assert_ne!(physical.saturation_frac, open.saturation_frac);
        // Two depths, kept apart: the OCT observes the keyhole, not the melt pool.
        let station = physical
            .station
            .expect("a physical run reports its station");
        assert!(station.melt_pool_depth_um >= station.keyhole_depth_um);
        assert!(station.melt_film_depth_um >= 0.0);
    }

    /// The 2-D mode is a second comparison: opt-in, identifiable, finite, and
    /// live — and it does not change the default or the 1-D mode's report.
    ///
    /// Nothing here validates the model. The KPIs it checks are the 2-D model's
    /// own, on one seam, and are comparable neither with the map's nor with the
    /// 1-D mode's (`docs/design-fpga-ai.md` §24).
    #[test]
    fn the_physical2d_plant_is_opt_in_and_the_loop_is_live_on_it() {
        // Opt-in: `LoopConfig::new` still yields the map, so no existing run or
        // gate changes because the 2-D model exists.
        assert_eq!(config().plant, PlantKind::Map);
        let mut config = config();
        config.plant = PlantKind::Physical2D;
        assert_eq!(
            LoopConfig::physical2d(crate::reference_recipe()).plant,
            PlantKind::Physical2D
        );

        let scenario = Scenario::load("thickness-step", root());
        let joint = joint();
        let two_d = run_closed_loop(
            &config,
            &joint,
            &scenario,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        // Identifiable as itself and as nothing else: the 2-D name in `model`,
        // `plant` and inside the station snapshot, and the map's fields absent.
        assert!(two_d.is_physical());
        assert_eq!(two_d.model_name(), multiphysics::MODEL_NAME_2D);
        assert_ne!(two_d.model_name(), multiphysics::MODEL_NAME);
        assert_ne!(two_d.model_name(), LOOP_MODEL);
        let json = two_d.to_json();
        assert_eq!(json["model"], multiphysics::MODEL_NAME_2D);
        assert_eq!(json["plant"], multiphysics::MODEL_NAME_2D);
        assert_eq!(json["physical"], true);
        assert_eq!(json["station"]["model"], multiphysics::MODEL_NAME_2D);
        assert!(
            two_d.station.is_none(),
            "the 1-D snapshot stays out of a 2-D report"
        );
        assert!(two_d.disclaimer().contains("NO PREDICTED WELD PENETRATION"));
        assert!(two_d.disclaimer().contains("RELATIVE"));
        // The same KPI shape as the map's, every number finite.
        let map = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let (map_kpis, two_d_kpis) = (map.kpis(), two_d.kpis());
        assert_eq!(
            map_kpis.as_object().map(|o| o.len()),
            two_d_kpis.as_object().map(|o| o.len()),
            "the 2-D mode must report the same KPI shape: {two_d_kpis}"
        );
        for (field, value) in two_d_kpis.as_object().expect("an object") {
            if let Some(v) = value.as_f64() {
                assert!(v.is_finite(), "{field} is not finite: {v}");
            }
        }
        assert_eq!(two_d.samples, two_d.windows * two_d.window_frames);
        assert!((0.0..=1.0).contains(&two_d.in_tolerance_frac));
        assert!((0.0..=1.0).contains(&two_d.saturation_frac));
        // The criterion the model cannot evaluate is not evaluated.
        assert!(!two_d.temp_exceeded);
        assert!(json["temp_criterion"]
            .as_str()
            .unwrap()
            .contains("NOT evaluated"));
        // The four quantities the 2-D model keeps apart, in the report: the two
        // depths the 1-D column also gives, and the width and radius only a
        // second dimension can.
        let station = two_d
            .station_2d
            .as_ref()
            .expect("a 2-D run reports its station");
        assert!(station.melt_pool_depth_um >= station.keyhole_depth_um);
        assert!(station.melt_pool_width_um >= 2.0 * station.keyhole_radius_um);
        assert!(station.melt_pool_width_um.is_finite() && station.melt_pool_width_um > 0.0);
        assert!(station.recoil_pressure_pa.is_finite() && station.recoil_pressure_pa >= 0.0);
        // The loop is really closing through the 2-D model: the controller moves
        // the plant, so the closed loop's KPIs are not the open loop's.
        let open = run_closed_loop(
            &config,
            &joint,
            &scenario,
            Controller::Open,
            FPGA_LOOP_LATENCY_US,
        );
        assert!(
            two_d.mean_abs_error_um != open.mean_abs_error_um
                || two_d.in_tolerance_frac != open.in_tolerance_frac,
            "the controller did nothing on the 2-D plant: {two_d_kpis}"
        );
        // And its KPIs are its own: they are not the 1-D mode's either, which is
        // the whole reason neither physical model replaces the map.
        let one_d = run_closed_loop(
            &LoopConfig::physical(crate::reference_recipe()),
            &joint,
            &scenario,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        assert_eq!(one_d.model_name(), multiphysics::MODEL_NAME);
        assert_ne!(two_d.kpis(), one_d.kpis());
        assert_ne!(json_disclaimer(&two_d), json_disclaimer(&one_d));
    }

    #[test]
    fn g3_the_latency_knob_is_live_but_the_fpga_latency_is_not() {
        let fpga = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let zero = run("thickness-step", Controller::P, 0.0);
        assert_eq!(
            fpga.kpis(),
            zero.kpis(),
            "G3: 6.86 us of FPGA latency is a 47th of a window and must change no KPI"
        );
        assert_eq!(fpga.latency_windows, 0);
        assert_eq!(zero.latency_windows, 0);
        let slow = run("thickness-step", Controller::P, 50_000.0);
        assert_eq!(slow.latency_windows, 156, "50 ms is 156 windows late");
        assert!(
            slow.kpis() != fpga.kpis(),
            "G3: a 50 ms software loop must change the KPIs:\n{}\n{}",
            slow.kpis(),
            fpga.kpis()
        );
        // The latency is refused when it is not a usable number.
        for bad in [-1.0, f64::NAN] {
            let err = std::panic::catch_unwind(|| {
                run_closed_loop(
                    &config(),
                    &joint(),
                    &Scenario::load("thickness-step", root()),
                    Controller::P,
                    bad,
                )
            });
            assert!(err.is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn http_lan_loop_is_too_late_for_the_thickness_step() {
        // A separate operating point from the 6.86 us local-endpoint figure:
        // a LAN HTTP API at 20-50 ms is ~62-156 control windows late.
        for ms in [20.0, 50.0] {
            let r = run("thickness-step", Controller::P, ms * 1000.0);
            assert!(
                r.blow_through,
                "{ms} ms LAN HTTP loop must blow through the joint"
            );
            assert!(
                r.in_tolerance_frac < 1.0,
                "{ms} ms LAN HTTP loop must miss the window"
            );
        }
    }

    #[test]
    fn g2_cu_to_al_drives_the_controller_into_saturation() {
        let cual = run("cu-to-al", Controller::P, FPGA_LOOP_LATENCY_US);
        assert!(
            cual.saturation_frac > 0.0,
            "G2: Cu->Al must saturate the actuator somewhere: {}",
            cual.saturation_frac
        );
        assert!(matches!(cual.verdict, Verdict::Pass | Verdict::Scrap));
        // The material really changed under the loop: the bottom sheet is now
        // the 2 mm Al 1050 plate of the ledger's `joint.cual` entries.
        let last = cual.frames.last().unwrap();
        assert!(last.target_depth_um > 1_000.0, "{}", last.target_depth_um);
        // And the chain still ran to the end of the seam.
        assert_eq!(cual.samples, cual.windows * cual.window_frames);
    }

    #[test]
    fn the_pi_controller_is_live_and_stays_inside_the_band() {
        let p = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let pi = run("thickness-step", Controller::PI, FPGA_LOOP_LATENCY_US);
        assert!(
            pi.kpis() != p.kpis(),
            "the integral term must do something:\nP  {}\nPI {}",
            p.kpis(),
            pi.kpis()
        );
        // Whatever it does, the actuator's band bounds it: no command may
        // leave base +- 20 %, in either controller.
        for report in [&p, &pi] {
            let (lo, hi) = (joint().nominal_power_w * 0.8, joint().nominal_power_w * 1.2);
            for f in &report.frames {
                assert!(
                    (lo - 1e-9..=hi + 1e-9).contains(&f.power_command_w),
                    "command {} left the band [{lo}, {hi}]",
                    f.power_command_w
                );
                assert!(f.power_delivered_w >= 0.0);
            }
        }
    }

    #[test]
    fn the_report_carries_its_kpis_units_sources_and_disclaimer() {
        let r = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let j = r.to_json();
        for key in [
            "scenario",
            "joint",
            "controller",
            "loop_latency_us",
            "samples",
            "windows",
            "kpis",
            "sources",
            "trace",
            "units",
            "model",
            "disclaimer",
        ] {
            assert!(j.get(key).is_some(), "the report must carry `{key}`");
        }
        assert!(j["disclaimer"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("not a weld recipe"));
        assert!(j["model"].as_str().unwrap().contains("not silicon"));
        // Every DOI the report cites is a ledger DOI: the gate enforces it, and
        // so does this test.
        let ledger = sim::Sources::load();
        let known: Vec<String> = ledger
            .keys()
            .filter_map(|k| ledger.doi(k))
            .filter(|d| !d.is_empty())
            .map(str::to_string)
            .collect();
        for doi in &r.sources {
            assert!(known.contains(doi), "{doi} is not in config/sources.json");
        }
        // One trace point per window.
        assert_eq!(j["trace"].as_array().map(Vec::len), Some(r.windows));
        // The measurement-quality KPI travels with the rest: `kpis()` carries it
        // and `to_json()` gets it through `kpis()`, never as a second copy.
        assert!(
            r.kpis().get("dark_frac").is_some(),
            "kpis() must publish dark_frac"
        );
        assert_eq!(j["kpis"]["dark_frac"], r.dark_frac);
        assert!(
            (0.0..=1.0).contains(&r.dark_frac),
            "dark_frac must be a fraction in 0..1: {}",
            r.dark_frac
        );
        // Every KPI the report published before is still there, unchanged.
        for key in [
            "samples",
            "windows",
            "in_tolerance_frac",
            "mean_abs_error_um",
            "saturation_frac",
            "verdict",
            "peak_temp_c",
            "temp_exceeded",
            "blow_through",
            "mean_confidence",
            "dark_frac",
        ] {
            assert!(j["kpis"].get(key).is_some(), "kpis lost '{key}'");
        }
    }

    #[test]
    fn the_seam_kpis_are_relative_not_absolute() {
        // The same seam, three controllers: the KPIs rank them, and the
        // numbers only mean something against each other.
        let open = run("power-drift", Controller::Open, FPGA_LOOP_LATENCY_US);
        let closed = run("power-drift", Controller::P, FPGA_LOOP_LATENCY_US);
        assert!(open.in_tolerance_frac > 0.0 && closed.in_tolerance_frac > 0.0);
        assert!(open.mean_abs_error_um.is_finite() && closed.mean_abs_error_um.is_finite());
        assert_eq!(
            open.saturation_frac, 0.0,
            "the open loop never requests anything"
        );
        // The drift is real: the delivered power is not the commanded power.
        let drifted = closed
            .frames
            .iter()
            .find(|f| f.power_delivered_w < f.power_command_w - 1.0)
            .expect("the -30 W offset (and the drift) must reach the plant");
        assert!(drifted.power_delivered_w < drifted.power_command_w);
    }

    #[test]
    fn a_beam_offset_blinds_the_loop_and_freezes_the_command() {
        // The spot leaves the keyhole, the A-scans go dark at the keyhole (all
        // that is left is the detector floor, which
        // `the_detector_floor_is_not_a_depth` pins down separately), §15's law
        // holds the operating point and the closed loop can no longer close.
        let blind = run("beam-offset", Controller::P, FPGA_LOOP_LATENCY_US);
        assert!(
            blind.frames.iter().any(|f| f.measured_depth_um.is_none()),
            "a spot 34 um off the keyhole must produce dark A-scans"
        );
        let dark = blind
            .frames
            .iter()
            .filter(|f| f.measured_depth_um.is_none())
            .count();
        assert!(
            dark > blind.samples / 2,
            "most of the seam must be dark: {dark}"
        );

        // `dark_frac` is that count over `samples`, published as a KPI so the
        // measurement quality is visible instead of hiding inside
        // `mean_confidence` (a dark A-scan carries no verdict, so it never
        // enters that average at all). It is a *model availability* fraction in
        // 0..1: it says the chain found no depth above the minimum detectable
        // return, and nothing about the beam, the detector or the weld.
        let kpis = blind.kpis();
        assert_eq!(kpis["dark_frac"], blind.dark_frac);
        assert_eq!(blind.to_json()["kpis"]["dark_frac"], blind.dark_frac);
        assert!(
            (blind.dark_frac - dark as f64 / blind.samples as f64).abs() < 1e-12,
            "dark_frac must be the dark count over samples: {} vs {dark}/{}",
            blind.dark_frac,
            blind.samples
        );
        // The offset fires at 8 ms of a 24 ms seam, so exactly the last two
        // thirds of the A-scans *can* be dark: everything before it is measured
        // (the seam is undisturbed there) and everything after it is not.
        let offset_frame =
            (Scenario::load("beam-offset", root()).disturbances[0].at_s / config().dt_s()) as usize;
        assert!(
            blind.frames[..offset_frame]
                .iter()
                .all(|f| f.measured_depth_um.is_some()),
            "the seam before the offset must measure every A-scan"
        );
        assert!(
            (blind.dark_frac - 2.0 / 3.0).abs() < 1e-9,
            "two thirds of the seam is dark, not all of it: {}",
            blind.dark_frac
        );
        assert!(
            (0.0..=1.0).contains(&blind.dark_frac),
            "dark_frac must be a fraction in 0..1: {}",
            blind.dark_frac
        );

        // The limiting case the KPI exists for: a seam whose spot is off the
        // keyhole from its first A-scan has nothing above the floor anywhere, so
        // the fraction is 1.0 -- "a fully offset seam is almost all dark". The
        // shipped scenario fires at 8 ms and therefore reads 2/3; this is the
        // same seam with the disturbance moved to t = 0, not a new scenario.
        let mut from_start = Scenario::load("beam-offset", root());
        from_start.disturbances[0].at_s = 0.0;
        let blind_from_start = run_closed_loop(
            &config(),
            &joint(),
            &from_start,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        assert_eq!(
            blind_from_start.dark_frac, 1.0,
            "a seam offset from its first A-scan is all dark"
        );
        assert!(
            blind_from_start.dark_frac >= 0.9,
            "a fully offset seam is almost all dark"
        );
        assert!(
            blind_from_start
                .frames
                .iter()
                .all(|f| f.measured_depth_um.is_none()),
            "and every one of its A-scans is dark"
        );

        // The clip flag is the state in force *for* a window's A-scans, so the
        // window the offset fires in still carries the previous window's clip.
        // From the whole window after that on, nothing is measured, nothing is
        // requested and nothing is clipped: the command freezes wherever the
        // trim had got to, and the loop has stopped closing.
        let offset_frame =
            (Scenario::load("beam-offset", root()).disturbances[0].at_s / config().dt_s()) as usize;
        let window = config().window_frames();
        let blind_from = (offset_frame / window + 1) * window;
        let held = blind.frames[blind_from].power_command_w;
        assert!(
            held < joint().nominal_power_w,
            "the trim must have moved the command before the spot left: {held}"
        );
        for f in blind.frames.iter().skip(blind_from) {
            assert_eq!(
                f.measured_depth_um, None,
                "frame {} still measured",
                f.frame
            );
            assert!(
                (f.power_command_w - held).abs() < 1e-9,
                "the command must freeze at {held}, got {}",
                f.power_command_w
            );
            assert!(!f.saturated, "nothing requested, nothing clipped");
        }

        // What is left is a constant-power run at the frozen command: the depth
        // only follows the laser's own 24 ms lag towards that command's steady
        // state, so it keeps falling and never turns around — nothing is left
        // to turn it around.
        let sources = sim::Sources::load();
        let frozen_delivered_w = (held + sources.value("laser.power_offset_w")).max(0.0);
        let frozen_ss_um = sim::PlantConstants::from_sources(sources)
            .d_ss_um(
                frozen_delivered_w,
                Scenario::load("beam-offset", root()).speed_mm_s,
                joint().top_um,
                joint().bottom_um,
            )
            .0;
        let tail = &blind.frames[blind_from..];
        for pair in tail.windows(2) {
            assert!(
                pair[1].true_depth_um <= pair[0].true_depth_um + 1e-9,
                "a frozen command leaves the depth falling: {} -> {}",
                pair[0].true_depth_um,
                pair[1].true_depth_um
            );
            assert!(
                pair[1].true_depth_um > frozen_ss_um,
                "the depth settles onto the frozen command's steady state from above: \
                 {} vs {frozen_ss_um}",
                pair[1].true_depth_um
            );
        }

        // It is *not* the open loop, and the model says so: the open loop holds
        // the joint's nominal power, the blind loop froze at its trimmed
        // command, and the two depths are the plant's answers to two different
        // constant powers. A loop that cannot measure is a constant-power run
        // at whatever power it had reached — not a closed loop, and not the
        // open loop's power either.
        let open = run("beam-offset", Controller::Open, FPGA_LOOP_LATENCY_US);
        for f in &open.frames {
            assert!(
                (f.power_command_w - joint().nominal_power_w).abs() < 1e-9,
                "the open loop must hold the nominal power, got {}",
                f.power_command_w
            );
        }
        let (a, b) = (
            &tail[tail.len() / 2],
            &open.frames[blind_from + tail.len() / 2],
        );
        assert!(
            (a.true_depth_um - b.true_depth_um).abs() > 1.0,
            "a frozen trimmed command is not the nominal power: {} vs {}",
            a.true_depth_um,
            b.true_depth_um
        );
        assert_eq!(
            open.saturation_frac, 0.0,
            "the open loop never requests anything"
        );
    }

    #[test]
    fn the_detector_floor_is_not_a_depth() {
        // The chain's peak search reports *a* peak on almost any A-scan: white
        // detector noise is not flat, so "the strongest bin is twice the 75th
        // percentile" holds of pure noise too. The loop's minimum detectable
        // depth is what keeps an offset A-scan dark, and it must sit between the
        // two regimes with a wide margin on both sides.
        let min_measurable =
            MIN_MEASURABLE_FRACTION * f64::from(config().recipe.peak_amp) * config().mesh.n as f64;
        let blind = run("beam-offset", Controller::P, FPGA_LOOP_LATENCY_US);
        let dark: Vec<f64> = blind.pipeline.steps.iter().map(|s| s.peak_amp).collect();
        assert!(
            dark.iter().all(|a| *a > 0.0),
            "the detector floor is *there*: the chain does not report silence, \
             it reports a noise peak (min {})",
            dark.iter().cloned().fold(f64::MAX, f64::min)
        );
        assert!(
            dark.iter().all(|a| *a < min_measurable),
            "and every one of them is below the minimum detectable depth: max {} vs {min_measurable}",
            dark.iter().cloned().fold(0.0, f64::max)
        );
        // ... while the keyhole return of an undisturbed seam clears it by two
        // orders of magnitude, so the rule never eats a real depth.
        let bright = run("thickness-step", Controller::P, FPGA_LOOP_LATENCY_US);
        let keyhole: Vec<f64> = bright.pipeline.steps.iter().map(|s| s.peak_amp).collect();
        let min_keyhole = keyhole.iter().cloned().fold(f64::MAX, f64::min);
        assert!(
            min_keyhole > 50.0 * min_measurable,
            "a keyhole peak must clear the floor by two orders of magnitude: \
             {min_keyhole} vs {min_measurable}"
        );
        assert!(
            bright.frames.iter().all(|f| f.measured_depth_um.is_some()),
            "so no undisturbed frame may be thrown away as noise"
        );
        // That is the `dark_frac` KPI's other end: an undisturbed seam measures
        // every A-scan, so its fraction of A-scans with no measured depth is a
        // clean 0.0 and not a rounding of a small number. A model availability
        // statistic -- it says the chain found a depth, not that the depth was
        // right (that is `mean_abs_error_um` above) or the weld was good.
        assert_eq!(
            bright.dark_frac, 0.0,
            "an undisturbed seam must measure every A-scan"
        );
        assert_eq!(bright.kpis()["dark_frac"], 0.0);
        assert_eq!(bright.to_json()["kpis"]["dark_frac"], 0.0);
        // The rule is what makes the offset seam dark, and it is a *model*
        // choice: it is published, and it is 1 % of the full-scale return.
        assert_eq!(MIN_MEASURABLE_FRACTION, 0.01);
    }

    #[test]
    fn the_spatter_scenario_runs_and_its_verdicts_are_not_certain() {
        let spatter = run("spatter", Controller::P, FPGA_LOOP_LATENCY_US);
        // The KPI is the classifier's own softmax probability, in 0..1, and no
        // new scale: a seam with a disturbed depth cannot be classified with
        // certainty.
        assert!(
            (0.0..=1.0).contains(&spatter.mean_confidence),
            "mean_confidence must be a probability: {}",
            spatter.mean_confidence
        );
        assert!(
            spatter.mean_confidence < 1.0,
            "spatter must not be classified with certainty: {}",
            spatter.mean_confidence
        );
        assert!(spatter.mean_confidence > 0.0, "it is a softmax probability");
        let kpis = spatter.kpis();
        assert_eq!(kpis["mean_confidence"], spatter.mean_confidence);
        // Every pre-existing KPI key is still there, with its unit unchanged.
        for key in [
            "samples",
            "windows",
            "in_tolerance_frac",
            "mean_abs_error_um",
            "saturation_frac",
            "verdict",
            "peak_temp_c",
            "temp_exceeded",
            "blow_through",
        ] {
            assert!(kpis.get(key).is_some(), "kpis lost '{key}'");
        }
        assert_eq!(kpis["samples"], spatter.samples);
        // The disturbance really moves the keyhole: the same seam with the
        // disturbance switched off has a depth that stands still, this one
        // does not. (Open loop, so nothing is chasing the excursion.)
        let open_spatter = run("spatter", Controller::Open, FPGA_LOOP_LATENCY_US);
        let mut quiet = Scenario::load("spatter", root());
        quiet.disturbances.clear();
        let open_quiet = run_closed_loop(
            &config(),
            &joint(),
            &quiet,
            Controller::Open,
            FPGA_LOOP_LATENCY_US,
        );
        let std = |r: &ClosedLoopReport| {
            let tail = &r.frames[r.frames.len() / 2..];
            let n = tail.len() as f64;
            let mean = tail.iter().map(|f| f.true_depth_um).sum::<f64>() / n;
            (tail
                .iter()
                .map(|f| (f.true_depth_um - mean).powi(2))
                .sum::<f64>()
                / n)
                .sqrt()
        };
        assert!(
            std(&open_spatter) > 5.0 * std(&open_quiet),
            "the scheduled excursion must move the depth: {} vs {} um",
            std(&open_spatter),
            std(&open_quiet)
        );
        // And it is deterministic: the same seam replays to the same KPIs.
        let again = run("spatter", Controller::P, FPGA_LOOP_LATENCY_US);
        assert_eq!(
            spatter.kpis(),
            again.kpis(),
            "spatter must replay bit for bit"
        );
        // The excursion is bounded by the scenario's own amplitude.
        let amp =
            Scenario::amount_f64(&Scenario::load("spatter", root()).disturbances[0], "amp_um");
        for f in &open_spatter.frames {
            assert!(
                f.true_depth_um >= 450.0 && f.true_depth_um <= 750.0 + amp,
                "the excursion must stay physical: {} um",
                f.true_depth_um
            );
        }
    }

    #[test]
    fn realism_assumption_bands_do_not_flip_the_thickness_step() {
        // These are the unverified realism amplitudes: surface and secondary
        // reflector fractions and detector-noise amplitude. The test does not
        // claim they are measured; it checks that the model's *relative*
        // conclusion -- the P loop holds the acceptance window better than the
        // open loop on the thickness step -- survives every band.
        let bands = [
            (0.0f32, 0.0f32, 0.0f32),
            (0.5, 0.3, 10.0),
            (0.25, 0.15, 2.0),
            (0.5, 0.0, 10.0),
            (0.0, 0.3, 10.0),
            (0.5, 0.3, 0.0),
        ];
        let seam = Scenario::load("thickness-step", root());
        for (surface, secondary, noise) in bands {
            let cfg = config_with(surface, secondary, noise);
            let closed =
                run_closed_loop(&cfg, &joint(), &seam, Controller::P, FPGA_LOOP_LATENCY_US);
            let open = run_closed_loop(
                &cfg,
                &joint(),
                &seam,
                Controller::Open,
                FPGA_LOOP_LATENCY_US,
            );
            assert!(
                closed.in_tolerance_frac > open.in_tolerance_frac,
                "band ({surface}, {secondary}, {noise}): closed {:.3} must beat open {:.3}",
                closed.in_tolerance_frac,
                open.in_tolerance_frac
            );
            assert!(
                (0.0..=1.0).contains(&closed.mean_confidence),
                "band ({surface}, {secondary}, {noise}): confidence {}",
                closed.mean_confidence
            );
        }
    }

    #[test]
    fn a_defocus_scenario_runs_with_a_broader_peak() {
        let defocus = run("defocus", Controller::P, FPGA_LOOP_LATENCY_US);
        assert!(
            defocus.frames.iter().any(|f| f.measured_depth_um.is_some()),
            "a defocused seam must still return a depth somewhere"
        );
        assert!(
            (0.0..=1.0).contains(&defocus.mean_confidence),
            "mean_confidence must be a probability: {}",
            defocus.mean_confidence
        );
        let kpis = defocus.kpis();
        assert_eq!(kpis["mean_confidence"], defocus.mean_confidence);
        assert!(kpis.get("verdict").is_some());
        // The scenario must carry the focal offset the plant applies.
        let sc = Scenario::load("defocus", root());
        let offset = Scenario::amount_f64(&sc.disturbances[0], "defocus_um");
        assert!((offset - 20.0).abs() < 1e-9, "defocus offset {offset}");
    }

    #[test]
    fn natural_trials_report_a_distribution_not_one_number() {
        let s = run_natural_trials(
            &config(),
            &joint(),
            &Scenario::load("thickness-step", root()),
            Controller::P,
            3,
            17,
        );
        assert_eq!(s.trials, 3);
        assert_eq!(s.pass + s.scrap, 3, "every trial has a verdict");
        assert_eq!(s.rows.len(), 3);
        assert!(s.min_in_tolerance_frac <= s.mean_in_tolerance_frac);
        assert!(s.mean_in_tolerance_frac <= s.max_in_tolerance_frac);
        assert!((0.0..=1.0).contains(&s.min_confidence));
        assert!((0.0..=1.0).contains(&s.max_confidence));
        assert!(s.min_confidence <= s.mean_confidence && s.mean_confidence <= s.max_confidence);
        // The trials are not clones: seed and detector floor move.
        let seeds: Vec<u64> = s.rows.iter().map(|r| r["seed"].as_u64().unwrap()).collect();
        assert_eq!(seeds, vec![17, 18, 19]);
        let json = s.to_json();
        assert_eq!(json["trials"], 3);
        assert_eq!(json["rows"].as_array().unwrap().len(), 3);
        assert!(json["disclaimer"]
            .as_str()
            .unwrap()
            .contains("not a weld recipe"));
    }

    #[test]
    fn natural_trials_vary_reflectors_and_detector_floor_across_their_bands() {
        let s = run_natural_trials(
            &config(),
            &joint(),
            &Scenario::load("thickness-step", root()),
            Controller::P,
            3,
            17,
        );
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let f64_of = |r: &serde_json::Value, key: &str| r[key].as_f64().unwrap();
        assert_eq!(s.rows.len(), 3, "one row per trial");
        let surface: Vec<f64> = s.rows.iter().map(|r| f64_of(r, "surface_amp")).collect();
        let secondary: Vec<f64> = s.rows.iter().map(|r| f64_of(r, "secondary_amp")).collect();
        let noise: Vec<f64> = s
            .rows
            .iter()
            .map(|r| f64_of(r, "detector_noise_amp"))
            .collect();

        // Three trials cover the bands: bottom, reference point, top — the
        // interpolation is deterministic, so these are the values, not draws.
        assert!(
            close(surface[0], 0.0) && close(surface[1], 0.25) && close(surface[2], 0.5),
            "surface band 0..0.5: {surface:?}"
        );
        assert!(
            close(secondary[0], 0.0) && close(secondary[1], 0.15) && close(secondary[2], 0.3),
            "secondary band 0..0.3: {secondary:?}"
        );
        let floor = f64::from(crate::reference_recipe().detector_noise_amp);
        assert!(
            close(noise[0], 0.5 * floor) && close(noise[1], floor) && close(noise[2], 1.5 * floor),
            "detector floor 0.5x..1.5x of {floor}: {noise:?}"
        );

        // Every row carries the three parameters, and they stay inside the bands
        // the audit states — the reflector fractions and the floor alike.
        for r in &s.rows {
            assert!(
                (0.0..=0.5).contains(&f64_of(r, "surface_amp")),
                "surface_amp must stay in 0..0.5: {r}"
            );
            assert!(
                (0.0..=0.3).contains(&f64_of(r, "secondary_amp")),
                "secondary_amp must stay in 0..0.3: {r}"
            );
            assert!(
                f64_of(r, "detector_noise_amp") > 0.0,
                "the detector floor must stay on: {r}"
            );
            assert!(f64_of(r, "seed") >= 17.0, "the seed variation is kept: {r}");
        }
        // The trials are not one parameter set repeated, and the KPIs stay a
        // distribution: a confidence that is a fraction in 0..1, ordered.
        assert_ne!(surface[0], surface[2]);
        assert_ne!(secondary[0], secondary[2]);
        assert_ne!(noise[0], noise[2]);
        assert!((0.0..=1.0).contains(&s.min_confidence) && (0.0..=1.0).contains(&s.max_confidence));
        assert!(s.min_confidence <= s.mean_confidence && s.mean_confidence <= s.max_confidence);
        assert!(s.min_in_tolerance_frac <= s.mean_in_tolerance_frac);
        assert!(s.mean_in_tolerance_frac <= s.max_in_tolerance_frac);
    }

    #[test]
    fn a_single_natural_trial_is_the_reference_operating_point() {
        // One trial has nothing to interpolate across, so it sits in the middle
        // of every band — which is the recipe's own point, not a new assumption.
        let s = run_natural_trials(
            &config(),
            &joint(),
            &Scenario::load("thickness-step", root()),
            Controller::P,
            1,
            17,
        );
        let recipe = crate::reference_recipe();
        let row = &s.rows[0];
        assert_eq!(row["trial"], 0);
        assert!(
            (row["surface_amp"].as_f64().unwrap() - f64::from(recipe.surface_amp)).abs() < 1e-6
        );
        assert!(
            (row["secondary_amp"].as_f64().unwrap() - f64::from(recipe.secondary_amp)).abs() < 1e-6
        );
        assert!(
            (row["detector_noise_amp"].as_f64().unwrap() - f64::from(recipe.detector_noise_amp))
                .abs()
                < 1e-6
        );
        assert!(row["detector_noise_amp"].as_f64().unwrap() > 0.0);
    }

    #[test]
    fn the_natural_bands_are_stated_and_reproducible() {
        // The bands are the audit's own, published as constants: twice the
        // reference recipe's reflector fractions, and the floor as a factor.
        // (Compared with a tolerance: the reference fractions are `f32`, so
        // "twice 0.15" carries the f32's last bit and is not the f64 `0.3`.)
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(NATURAL_SURFACE_BAND.0, 0.0));
        assert!(close(
            NATURAL_SURFACE_BAND.1,
            2.0 * f64::from(sim::DEFAULT_SURFACE_AMP)
        ));
        assert!(close(NATURAL_SECONDARY_BAND.0, 0.0));
        assert!(close(
            NATURAL_SECONDARY_BAND.1,
            2.0 * f64::from(sim::DEFAULT_SECONDARY_AMP)
        ));
        assert_eq!(NATURAL_DETECTOR_FACTOR_BAND, (0.5, 1.5));
        // The interpolation is deterministic: the same (trials, seed) gives the
        // same parameters, and no trial leaves its band — no RNG is involved.
        assert_eq!(natural_band_position(0, 3), 0.0);
        assert_eq!(natural_band_position(1, 3), 0.5);
        assert_eq!(natural_band_position(2, 3), 1.0);
        assert_eq!(natural_band_position(0, 1), 0.5);
        for trials in [1usize, 2, 3, 5, 9] {
            for trial in 0..trials {
                let (surface, secondary, noise) =
                    natural_band_values(natural_band_position(trial, trials), 2.0);
                assert!((NATURAL_SURFACE_BAND.0..=NATURAL_SURFACE_BAND.1).contains(&surface));
                assert!((NATURAL_SECONDARY_BAND.0..=NATURAL_SECONDARY_BAND.1).contains(&secondary));
                assert!((1.0..=3.0).contains(&noise), "detector floor band: {noise}");
                let again = natural_band_values(natural_band_position(trial, trials), 2.0);
                assert_eq!(again, (surface, secondary, noise));
            }
        }
    }

    #[test]
    fn natural_spatter_trials_are_not_all_certain() {
        let s = run_natural_trials(
            &config(),
            &joint(),
            &Scenario::load("spatter", root()),
            Controller::P,
            3,
            17,
        );
        assert!(
            s.max_confidence < 1.0,
            "spatter must not become certain: {}",
            s.max_confidence
        );
        assert!(s.min_confidence <= s.mean_confidence && s.mean_confidence <= s.max_confidence);
        assert!(s
            .rows
            .iter()
            .all(|r| r["verdict"].as_str().unwrap() == "pass"));
    }

    #[test]
    fn an_open_warmup_holds_the_loop_open_first() {
        // The shipped open-warmup scenario is 60 ms long (187 windows) and far
        // too expensive to run in a unit test, so the mechanism is exercised on
        // a short seam with the same shape of warm-up, and the shipped file is
        // checked without being run.
        let shipped = Scenario::load("open-warmup", root());
        assert_eq!(shipped.open_loop_warmup_s, 0.05, "the task's 50 ms figure");
        assert!(shipped.open_loop_warmup_s < shipped.duration_s);
        let short = Scenario {
            name: "open-warmup-short".to_string(),
            joint: "alcu-foil".to_string(),
            seam_mm: 175.0 * 0.012,
            speed_mm_s: 175.0,
            duration_s: 0.012,
            disturbances: vec![],
            tcrit_c: 65.0,
            open_loop_warmup_s: 0.008,
            sources: vec![],
            notes: String::new(),
        };
        let warmed = run_closed_loop(
            &config(),
            &joint(),
            &short,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        let warm_frames = (short.open_loop_warmup_s / config().dt_s()) as usize;
        let during: Vec<&FrameRecord> = warmed.frames.iter().take(warm_frames).collect();
        assert!(!during.is_empty());
        for f in &during {
            assert!(
                (f.power_command_w - joint().nominal_power_w).abs() < 1e-9,
                "the loop must hold the nominal power during the warm-up, got {}",
                f.power_command_w
            );
            assert!(!f.saturated);
        }
        // After the warm-up the loop engages and trims.
        assert!(
            warmed.frames.last().unwrap().power_command_w < joint().nominal_power_w,
            "the loop must engage after the warm-up"
        );
        assert!(warmed.saturation_frac > 0.0);
    }

    #[test]
    fn the_busbar_joint_reports_that_it_is_outside_the_map() {
        // The busbar is not anchored: the map is the Al-Cu tab's, so the loop
        // is asked for a depth it cannot reach, saturates high, and the seam
        // scraps. That is the model saying "no map for this joint", not a
        // prediction about a busbar weld.
        let busbar = Joint::load("busbar-21700", root());
        let scenario = Scenario {
            name: "busbar-probe".to_string(),
            joint: "busbar-21700".to_string(),
            seam_mm: 175.0 * 0.008,
            speed_mm_s: 175.0,
            duration_s: 0.008,
            disturbances: vec![],
            tcrit_c: 65.0,
            open_loop_warmup_s: 0.0,
            sources: vec![],
            notes: String::new(),
        };
        let r = run_closed_loop(
            &config(),
            &busbar,
            &scenario,
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        assert_eq!(r.verdict, Verdict::Scrap);
        assert!(r.saturation_frac > 0.0);
        assert!(r.blow_through || r.frames.iter().any(|f| !f.in_window));
        assert!(
            r.frames.iter().all(|f| f.true_depth_um < busbar.top_um),
            "the Al-Cu map cannot reach through a 900 um busbar"
        );
    }

    #[test]
    fn an_unknown_disturbance_is_refused() {
        let scenario = Scenario {
            name: "bad".to_string(),
            joint: "alcu-foil".to_string(),
            seam_mm: 0.7,
            speed_mm_s: 175.0,
            duration_s: 0.004,
            disturbances: vec![crate::scenario::Disturbance {
                at_s: 0.0,
                kind: "wobble".to_string(),
                amount: serde_json::json!(1.0),
            }],
            tcrit_c: 65.0,
            open_loop_warmup_s: 0.0,
            sources: vec![],
            notes: String::new(),
        };
        let err = std::panic::catch_unwind(|| {
            run_closed_loop(&config(), &joint(), &scenario, Controller::P, 0.0)
        });
        assert!(
            err.is_err(),
            "an unknown disturbance must not run as a quiet seam"
        );
        // A scenario whose T_crit is not the ledger's is refused too.
        let mut hot = Scenario::load("thickness-step", root());
        hot.tcrit_c = 95.0;
        assert!(std::panic::catch_unwind(|| {
            run_closed_loop(&config(), &joint(), &hot, Controller::P, 0.0)
        })
        .is_err());
    }

    // ---- the spatter amplitude / frequency band audit (SPATTER-SENSITIVITY) --

    fn spatter_scenario() -> Scenario {
        Scenario::load("spatter", root())
    }

    #[test]
    fn spatter_trials_sweep_amplitude_and_frequency_across_their_band() {
        let s = run_spatter_trials(
            &config(),
            &joint(),
            &spatter_scenario(),
            Controller::P,
            3,
            17,
        );
        assert_eq!(s.trials, 3);
        assert_eq!(s.rows.len(), 3, "one row per trial");
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let f64_of = |r: &serde_json::Value, key: &str| r[key].as_f64().unwrap();
        let amps: Vec<f64> = s.rows.iter().map(|r| f64_of(r, "amp_um")).collect();
        let freqs: Vec<f64> = s.rows.iter().map(|r| f64_of(r, "freq_hz")).collect();

        // The scenario's own figures: 60 um at 1.2 kHz, both labelled model
        // choices. The band is 0.5x..1.5x of *them*, and the interpolation is
        // deterministic — these are the values, not a sample of them.
        assert!(
            close(amps[0], 30.0) && close(amps[1], 60.0) && close(amps[2], 90.0),
            "amp_um 0.5x..1.5x of 60 um: {amps:?}"
        );
        assert!(
            close(freqs[0], 1_800.0) && close(freqs[1], 1_200.0) && close(freqs[2], 600.0),
            "freq_hz 1.5x..0.5x of 1200 Hz: {freqs:?}"
        );
        // Both knobs really move, and neither leaves the band.
        assert_ne!(amps[0], amps[2]);
        assert_ne!(freqs[0], freqs[2]);
        for r in &s.rows {
            let (a, f) = (f64_of(r, "amp_um"), f64_of(r, "freq_hz"));
            assert!((30.0..=90.0).contains(&a), "amp_um left the band: {r}");
            assert!((600.0..=1_800.0).contains(&f), "freq_hz left the band: {r}");
            assert!(
                (SPATTER_FACTOR_BAND.0..=SPATTER_FACTOR_BAND.1).contains(&f64_of(r, "amp_factor"))
            );
            assert!(
                (SPATTER_FACTOR_BAND.0..=SPATTER_FACTOR_BAND.1).contains(&f64_of(r, "freq_factor"))
            );
            assert_eq!(r["seed"], 17, "the sensor seed stays fixed across the band");
        }

        // Every trial has a verdict, and the KPIs are an ordered distribution.
        assert_eq!(
            s.pass + s.scrap,
            s.trials,
            "every spatter trial has a verdict"
        );
        for r in &s.rows {
            let v = r["verdict"].as_str().unwrap();
            assert!(v == "pass" || v == "scrap", "a verdict per trial, got {v}");
        }
        assert!(
            s.min_in_tolerance_frac <= s.mean_in_tolerance_frac
                && s.mean_in_tolerance_frac <= s.max_in_tolerance_frac
        );
        assert!(s.min_confidence <= s.mean_confidence && s.mean_confidence <= s.max_confidence);

        // The middle trial is the scenario file's own operating point: with the
        // reference recipe's seed it is the deterministic default run, KPI for
        // KPI — which is the proof that 1.0x means "unchanged" and that the
        // amplitude and frequency really reach the plant.
        let default = run_closed_loop(
            &config(),
            &joint(),
            &spatter_scenario(),
            Controller::P,
            FPGA_LOOP_LATENCY_US,
        );
        let centre = run_spatter_trials(
            &config(),
            &joint(),
            &spatter_scenario(),
            Controller::P,
            3,
            7,
        );
        let mid = &centre.rows[1];
        assert!(close(f64_of(mid, "amp_um"), 60.0) && close(f64_of(mid, "freq_hz"), 1_200.0));
        assert!(
            close(f64_of(mid, "in_tolerance_frac"), default.in_tolerance_frac),
            "the 1.0x trial must be the default run: {} vs {}",
            f64_of(mid, "in_tolerance_frac"),
            default.in_tolerance_frac
        );
        assert!(close(
            f64_of(mid, "mean_confidence"),
            default.mean_confidence
        ));
        assert!(close(
            f64_of(mid, "mean_abs_error_um"),
            default.mean_abs_error_um
        ));
        assert_eq!(mid["verdict"], default.verdict.as_str());

        // The report carries the band and says what it is not.
        let j = s.to_json();
        assert_eq!(j["trials"], 3);
        assert_eq!(j["rows"].as_array().unwrap().len(), 3);
        for key in [
            "trials",
            "pass",
            "scrap",
            "blow_through",
            "temp_exceeded",
            "mean_in_tolerance_frac",
            "min_in_tolerance_frac",
            "max_in_tolerance_frac",
            "mean_confidence",
            "min_confidence",
            "max_confidence",
            "rows",
            "sources",
            "units",
            "model",
            "disclaimer",
        ] {
            assert!(
                j.get(key).is_some(),
                "the spatter report must carry `{key}`"
            );
        }
        let disclaimer = j["disclaimer"].as_str().unwrap().to_lowercase();
        assert!(disclaimer.contains("model choices"), "{disclaimer}");
        assert!(disclaimer.contains("not measured"), "{disclaimer}");
        assert!(
            disclaimer.contains("no predicted weld penetration"),
            "{disclaimer}"
        );
        assert_eq!(
            j["units"],
            "um (depth/amplitude), Hz (excursion frequency), W (power), fraction (KPIs)"
        );
        assert!(!s.sources.is_empty(), "the trial must still cite its DOIs");
    }

    #[test]
    fn spatter_trials_stay_below_certain_confidence() {
        // The point of the audit: whatever the amplitude and the frequency do
        // inside the band, the classifier must not become certain, and the
        // confidence stays a probability in 0..1, ordered.
        let s = run_spatter_trials(
            &config(),
            &joint(),
            &spatter_scenario(),
            Controller::P,
            5,
            17,
        );
        assert_eq!(s.rows.len(), 5);
        assert!(
            s.max_confidence < 1.0,
            "no spatter trial may become certain: {}",
            s.max_confidence
        );
        assert!(
            (0.0..=1.0).contains(&s.min_confidence),
            "{}",
            s.min_confidence
        );
        assert!(
            (0.0..=1.0).contains(&s.max_confidence),
            "{}",
            s.max_confidence
        );
        assert!(
            s.min_confidence <= s.mean_confidence && s.mean_confidence <= s.max_confidence,
            "the confidence range must be ordered: {} {} {}",
            s.min_confidence,
            s.mean_confidence,
            s.max_confidence
        );
        for r in &s.rows {
            let c = r["mean_confidence"].as_f64().unwrap();
            assert!(
                (0.0..=1.0).contains(&c) && c < 1.0,
                "per-trial confidence: {r}"
            );
        }
        // The verdicts are stable across the band on this seam: one pass per
        // trial, so the excursion moves the *error* and the *confidence*, not
        // the verdict. (A relative statement between trials of one model seam.)
        assert_eq!(s.pass + s.scrap, s.trials);
        assert_eq!(s.pass, s.trials, "verdicts must stay stable: {:?}", s.rows);
        assert!(
            s.max_in_tolerance_frac - s.min_in_tolerance_frac < 1e-9,
            "the window KPI must stay stable across the band: {} {}",
            s.min_in_tolerance_frac,
            s.max_in_tolerance_frac
        );
        // The excursion is not decorative: it moves the depth, so the mean
        // absolute error is not the same at both ends of the band.
        let err: Vec<f64> = s
            .rows
            .iter()
            .map(|r| r["mean_abs_error_um"].as_f64().unwrap())
            .collect();
        assert!(
            err.iter().any(|e| (e - err[0]).abs() > 1e-6),
            "the amplitude must reach the plant: {err:?}"
        );
    }

    #[test]
    fn a_scenario_without_a_spatter_disturbance_is_refused() {
        // The audit has nothing to sweep on an undisturbed seam, so it must
        // refuse rather than report a sensitivity it never tested.
        for name in ["thickness-step", "beam-offset", "defocus"] {
            let scenario = Scenario::load(name, root());
            let err = std::panic::catch_unwind(|| {
                run_spatter_trials(&config(), &joint(), &scenario, Controller::P, 3, 17)
            });
            assert!(
                err.is_err(),
                "{name} has no spatter disturbance and must be refused"
            );
            let err = std::panic::catch_unwind(|| spatter_disturbances(&scenario));
            assert!(
                err.is_err(),
                "{name}: spatter_disturbances must refuse it too"
            );
        }
        // A seam with no disturbances at all is refused the same way.
        let quiet = Scenario {
            name: "quiet".to_string(),
            joint: "alcu-foil".to_string(),
            seam_mm: 175.0 * 0.008,
            speed_mm_s: 175.0,
            duration_s: 0.008,
            disturbances: vec![],
            tcrit_c: 65.0,
            open_loop_warmup_s: 0.0,
            sources: vec![],
            notes: String::new(),
        };
        assert!(std::panic::catch_unwind(|| {
            run_spatter_trials(&config(), &joint(), &quiet, Controller::P, 1, 17)
        })
        .is_err());
        // A non-positive trial count is refused too.
        assert!(std::panic::catch_unwind(|| {
            run_spatter_trials(
                &config(),
                &joint(),
                &spatter_scenario(),
                Controller::P,
                0,
                17,
            )
        })
        .is_err());
    }

    #[test]
    fn spatter_scaling_moves_only_the_excursion() {
        // The scenario file is never edited: the audit clones it and scales the
        // two figures it audits, leaving the rest of the seam alone.
        let scenario = spatter_scenario();
        let scaled = spatter_scaled_scenario(&scenario, 1.5, 0.5);
        assert_eq!(
            scenario.disturbances[0].amount["amp_um"], 60.0,
            "the input is untouched"
        );
        assert_eq!(scaled.disturbances[0].amount["amp_um"], 90.0);
        assert_eq!(scaled.disturbances[0].amount["freq_hz"], 600.0);
        assert_eq!(scaled.disturbances[0].at_s, scenario.disturbances[0].at_s);
        assert_eq!(scaled.joint, scenario.joint);
        assert_eq!(scaled.seam_mm, scenario.seam_mm);
        assert_eq!(scaled.tcrit_c, scenario.tcrit_c);
        assert_eq!(scaled.notes, scenario.notes);
        assert_eq!(scaled.sources, scenario.sources);
        // A factor that would switch the excursion off is refused: at amp_um = 0
        // the plant clears the disturbance and the trial would be a quiet seam.
        assert!(
            std::panic::catch_unwind(|| { spatter_scaled_scenario(&scenario, 0.0, 1.0) }).is_err()
        );
        assert!(
            std::panic::catch_unwind(|| { spatter_scaled_scenario(&scenario, 1.0, f64::NAN) })
                .is_err()
        );
        // A second spatter disturbance is scaled by the same factors, and an
        // unrelated disturbance beside it is left alone.
        let mut two = scenario.clone();
        two.disturbances.push(crate::scenario::Disturbance {
            at_s: 0.004,
            kind: "power_drift".to_string(),
            amount: serde_json::json!({"offset_w": -10.0}),
        });
        two.disturbances.push(crate::scenario::Disturbance {
            at_s: 0.016,
            kind: "instability".to_string(),
            amount: serde_json::json!({"amp_um": 20.0, "freq_hz": 500.0}),
        });
        assert_eq!(spatter_disturbances(&two), vec![0, 2]);
        let scaled = spatter_scaled_scenario(&two, 0.5, 1.5);
        assert_eq!(scaled.disturbances[0].amount["amp_um"], 30.0);
        assert_eq!(scaled.disturbances[2].amount["amp_um"], 10.0);
        assert_eq!(scaled.disturbances[2].amount["freq_hz"], 750.0);
        assert_eq!(
            scaled.disturbances[1].amount,
            serde_json::json!({"offset_w": -10.0})
        );
    }

    #[test]
    fn the_spatter_band_is_stated_and_reproducible() {
        assert_eq!(SPATTER_FACTOR_BAND, (0.5, 1.5));
        // Deterministic, and a function of `trials` alone — no RNG involved.
        assert_eq!(spatter_band_position(0, 3), 0.0);
        assert_eq!(spatter_band_position(1, 3), 0.5);
        assert_eq!(spatter_band_position(2, 3), 1.0);
        assert_eq!(spatter_band_position(0, 1), 0.5);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let (a, f) = spatter_band_factors(1, 3);
        assert!(
            close(a, 1.0) && close(f, 1.0),
            "one trial in the middle is 1.0x: {a} {f}"
        );
        for trials in [1usize, 2, 3, 5, 9] {
            for trial in 0..trials {
                let (amp, freq) = spatter_band_factors(trial, trials);
                assert!(
                    (0.5..=1.5).contains(&amp),
                    "amp factor left the band: {amp}"
                );
                assert!(
                    (0.5..=1.5).contains(&freq),
                    "freq factor left the band: {freq}"
                );
                assert_eq!(spatter_band_factors(trial, trials), (amp, freq));
            }
        }
        // The extremes of the band are both reached by the first and last trial
        // of a three-trial run, in µm and Hz.
        let (amp_lo, freq_hi) = spatter_band_factors(0, 3);
        let (amp_hi, freq_lo) = spatter_band_factors(2, 3);
        assert!(close(amp_lo, 0.5) && close(freq_hi, 1.5));
        assert!(close(amp_hi, 1.5) && close(freq_lo, 0.5));
    }
}
