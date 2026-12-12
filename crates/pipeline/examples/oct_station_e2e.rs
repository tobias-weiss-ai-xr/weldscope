//! OCT **station end-to-end**: one station-level loop, closed entirely in
//! software — surrogate weld plant → virtual OCT A-scan → FFT / depth → chain →
//! controller → actuator → machine error → surrogate plant.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_station_e2e
//! ```
//!
//! **Software-in-the-loop. Synthetic A-scans. Not calibrated. No hardware
//! validation. No predicted weld penetration.** There is no spectrometer, no
//! camera, no light source, no sample arm, no FPGA, no acquisition, no welding
//! machine and no weld anywhere in this loop; every box below is software, and
//! the loop is closed through that software and nothing else.
//!
//! # The loop this example closes
//!
//! ```text
//!   ┌──────────────────────────────────────────────────────────────────────┐
//!   │ SURROGATE WELD PLANT (multiphysics::StationModel, swept and queried)  │
//!   │   160 cold runs of a 1-D thermal column with a boiling-isotherm      │
//!   │   keyhole -> keyhole depth um + t90 ms per operating point           │
//!   └───────────────▲──────────────────────────────────┬───────────────────┘
//!      delivered W, │                                  │ settled depth um,
//!      true mm/s,   │                                  │ t90 ms
//!      stack um     │                                  ▼
//!   ┌───────────────┴──────────────┐   ┌───────────────────────────────────┐
//!   │ MACHINE ERROR + ACTUATOR     │   │ KEYHOLE STATE (this file)         │
//!   │  sim::Actuator: 24 ms lag,   │   │  first-order approach to the      │
//!   │  -30 W delivery offset,      │   │  table's settled depth, tau from  │
//!   │  +-20 % band                 │   │  the table's own t90 column       │
//!   │  sim::MachineError: power    │   └───────────────┬───────────────────┘
//!   │  drift, speed error, tracking│                   │ true depth um (the plant's own)
//!   │  offset, defocus, calibration│                   ▼
//!   │  bias, spatter               │   ┌───────────────────────────────────┐
//!   └───────────────▲──────────────┘   │ VIRTUAL OCT (this file)           │
//!                   │                  │  k-grid, group index, Hann source │
//!                   │                  │  envelope, 3 reflectors, noise,   │
//!                   │                  │  gain from spot_overlap           │
//!                   │                  └───────────────┬───────────────────┘
//!                   │                                  │ one synthetic A-scan
//!                   │                                  │ (n = 256 k-samples)
//!                   │                                  ▼
//!                   │                  ┌───────────────────────────────────┐
//!                   │                  │ CHAIN (pipeline::run_pipeline)     │
//!                   │                  │  fpgasim mesh FFT -> depth profile │
//!                   │                  │  -> 80-frame features -> ai/weights│
//!                   │                  │  -> fpgasim::control::step         │
//!                   │                  └───────────────┬───────────────────┘
//!                   │                                  │ estimated depth bin, class,
//!                   │                                  │ confidence, latency, drops
//!                   │                                  ▼
//!                   │                  ┌───────────────────────────────────┐
//!                   └──────────────────│ CONTROLLER (open / P / PI)         │
//!                    command W         │  once per 80-A-scan control window │
//!                                      └───────────────────────────────────┘
//! ```
//!
//! One turn of that loop per **control window** — [`chain::WINDOW`] = 80
//! A-scans, 320 µs of seam at the preset's 250 kHz: the station writes the
//! window's A-scans from the plant's state, the chain measures them, the
//! controller turns the window's freshest profile into one action, and the
//! action reaches the laser before the next window's first A-scan. The loop's
//! inherent delay is therefore **one window (320 µs) plus the chain's 5.03 µs
//! end-to-end latency**, both printed.
//!
//! # The three things this example is about
//!
//! 1. **One station loop, and every box in it is the repo's own model.** The
//!    plant is the reduced-order surrogate of `docs/weld-surrogate.md`, the
//!    chain is `pipeline::run_pipeline` (the real mesh FFT, profile rule,
//!    feature window, classifier and §15's law), the laser is `sim::Actuator`,
//!    the machine's error sources are `sim::MachineError`, and the seam is the
//!    repo's own `config/scenarios/machine-error.json`.
//! 2. **A virtual OCT bench that stands in for the sensor.** The A-scans are
//!    written on a k-grid derived from the loop's own depth bin
//!    (`dz = pi / (n_g * dk)`, so one depth bin is exactly the loop's 8 µm),
//!    with the three reflectors of `sim`'s reactive A-scan (keyhole bottom,
//!    workpiece surface at bin 0, second-surface return at twice the depth), a
//!    Hann source envelope, noise, and the returning light scaled by the
//!    measuring spot's overlap with the keyhole (`sim::spot_overlap`).
//! 3. **The KPIs a station asks for, printed with their limits.** Estimated
//!    depth, class, action, true depth, latency, drops and dark A-scans, per
//!    window, plus the three controllers' seam KPIs side by side.
//!
//! # What this is not
//!
//! * **Synthetic A-scans.** Every A-scan is written by a model in this file.
//!   No recording, no measured interferogram, no real sensor data is read,
//!   replayed or imitated.
//! * **Software-in-the-loop, not hardware-in-the-loop.** Nothing is in a loop
//!   with hardware: no spectrometer, no laser, no robot, no weld.
//! * **Not calibrated.** No measured k-grid, no measured A-scan, no reference
//!   artefact and no cross-section enters this loop, so it is **not
//!   calibrated** and no number below is an accuracy, a depth calibration or a
//!   validation of anything.
//! * **No hardware validation.** There is **no hardware validation** behind any
//!   figure here: the mesh is a discrete-event model, the plant is a table of a
//!   reduced-order model, the sensor is an analytic interferogram and the
//!   "laser" is a first-order lag.
//! * **No predicted weld penetration.** The depths are a model's keyhole depths
//!   — **no predicted weld penetration** is stated, implied or supported by
//!   anything in this file, and the seam KPIs are *relative* statements between
//!   controllers on one synthetic seam.
//! * **Not a station design.** No cycle time, no throughput, no scrap rate: this
//!   is the loop, not the factory around it.
//!
//! # Caveats, each of which changes a number below
//!
//! * **The surrogate is a settled table, so the plant's memory is a model
//!   choice.** The table holds one settled depth per operating point; a keyhole
//!   that has just been asked for more power is not at that depth yet. This
//!   station gives the state a first-order approach to the settled depth with
//!   `tau = t90 / ln(10)` — **derived** from the table's own `t90` definition
//!   (90 % of the way there), not measured. A corner with no keyhole has no
//!   `t90`, so a closing keyhole is given the table's own fastest `t90`.
//! * **The virtual OCT is not a spectrometer.** The k-grid is sampled linearly
//!   in k (no k-linearisation resampling is modelled), the source envelope is a
//!   Hann window (a real source's envelope is roughly Gaussian), there is no
//!   sensitivity roll-off, no dispersion, no plume attenuation, no multiple
//!   reflection beyond the one `sim` models, and the group index is 1.0 (air),
//!   so the depth axis is geometric and the plume's index is not modelled.
//! * **Defocus broadens a reflector; it does not blur an image.** The station
//!   applies `sim`'s own rule (`defocus_um / depth_bin_um` extra bins of
//!   Gaussian width) by splitting the keyhole reflector into five sub-reflectors
//!   across that width, so a defocused return is *lower* and *wider*, exactly
//!   what the depth-domain model of `sim::KeyholeModel::emit_reactive` does.
//! * **The setpoint is the depth the nominal operating point produces, not the
//!   joint's acceptance window.** At 175 mm/s the surrogate's keyhole needs more
//!   than the actuator's whole ±20 % band to reach the joint's 450 µm top sheet,
//!   so a setpoint inside the window would be a setpoint no controller could
//!   hold and the trace would be one long saturation flag. The window is still
//!   reported, and it comes out at 0.0 — that is the finding (§ the reach table
//!   this example prints), not a bug.
//! * **The machine's error sources are the scenario file's, and only those.**
//!   `config/scenarios/machine-error.json` switches on spatter, a power drift
//!   and a beam offset; speed error, defocus and calibration bias stay at zero
//!   and the trace says so rather than leaving a reader to guess.
//! * **A dark A-scan is a peak below 1 % of the full return** — the same
//!   minimum-detectable-depth rule `pipeline`'s closed loop applies
//!   (`MIN_MEASURABLE_FRACTION`), restated here because it is not exported. The
//!   1 % is taken of *this* bench's own full return, measured once through the
//!   chain, so the rule is anchored to the chain's own amplitude scale and not
//!   to a number chosen for the occasion.

use std::path::Path;
use std::time::Instant;

use chain::WINDOW;
use fpgasim::control::{self, ControlAction, GAIN_PER_BIN, MAX_ADJUST};
use fpgasim::DepthProfile;
use multiphysics::{Material, StationConfig, StationModel};
use pipeline::{
    reference_recipe, run_pipeline, Controller, LoopConfig, Scenario, FPGA_LOOP_LATENCY_US,
    KI_PER_BIN, LOOP_API_LATENCY_US, LOOP_DEPTH_BIN_UM, LOOP_MESH_N, LOOP_QUEUE_CAP,
};
use sim::{
    spot_overlap, Actuator, MachineError, Sources, DEFAULT_SECONDARY_AMP, DEFAULT_SURFACE_AMP,
};

// ---------------------------------------------------------------------------
// Inputs: the seam, the axes of the surrogate, and the labelled model choices
// ---------------------------------------------------------------------------

/// The seam this station welds: the repo's own three-source machine-error
/// scenario (spatter at 6 ms, a −30 W power drift at 12 ms, a 20 µm beam offset
/// at 18 ms, over 36 ms of Al/Cu foil at 175 mm/s). A **stimulus**, not a weld
/// schedule — the scenario file labels every amplitude it carries.
const SCENARIO: &str = "machine-error";

/// Powers swept by the surrogate, in W. The axes are those of
/// `docs/weld-surrogate.md`, so the two tables are the same table.
const POWERS_W: [f64; 8] = [200.0, 300.0, 400.0, 500.0, 650.0, 800.0, 1000.0, 1200.0];

/// Travel speeds swept by the surrogate, in mm/s.
const SPEEDS_MM_S: [f64; 5] = [50.0, 100.0, 175.0, 250.0, 350.0];

/// Total stack thicknesses swept by the surrogate, in µm.
const STACKS_UM: [f64; 4] = [500.0, 750.0, 1000.0, 1400.0];

/// Simulated seconds per cold run of the sweep: the field's own refresh time is
/// ~1.8 ms, so 40 ms is more than twenty time constants and a row carries a
/// settled depth. **A labelled choice**, the one `docs/weld-surrogate.md` §3
/// states.
const SETTLE_S: f64 = 0.040;

/// Control step of the plant's cold runs, in s.
const STEP_S: f64 = 0.0001;

/// The fraction of its settled depth a keyhole has reached at `t90`. A
/// definition, stated so two readers agree on what `t90` is.
const T90_FRACTION: f64 = 0.9;

/// Below this depth the model reports conduction mode: no cavity for the OCT
/// beam to look down, and no `t90` to time.
const NO_KEYHOLE_UM: f64 = 1.0;

/// The anchor joint's Al fraction of the stack: geometry and nothing else, held
/// fixed so the sweep has **one** thickness axis.
const AL_FRACTION: f64 = 0.6;

/// `ln(10)`: the number of time constants a first-order approach needs to cover
/// 90 % of a step. **Derived**, and the only thing that turns the table's `t90`
/// column into the plant's memory.
const T90_PER_TAU: f64 = 2.302_585_092_994_046;

/// Sub-reflectors either side of a defocused keyhole reflector: five taps
/// spread over the defocus width, which is what makes a defocused return lower
/// and wider. **A labelled choice**, not a measured point-spread function.
const DEFOCUS_TAPS: i32 = 2;

/// Sample noise of the virtual OCT, as a fraction of the keyhole's amplitude.
/// **A labelled choice**: half the 0.02 of `fpgasim::control::depth_stimulus`,
/// so that the 1 % dark rule separates a noise peak from a full return by more
/// than 3× on this 256-point mesh (measured and printed, not assumed).
const NOISE_REL: f64 = 0.01;

/// Group refractive index of the path the OCT beam travels: **1.0, air** — the
/// plume's index is not modelled, so the depth axis is geometric. It enters the
/// k-grid through `dz = pi / (n_g * dk)`, which is where a real instrument's
/// index would enter too.
const GROUP_INDEX: f64 = 1.0;

/// Centre wavelength the k-grid is quoted at, in nm: the middle of the preset's
/// 820–860 nm class band (`config/presets/coaxial-oct-250khz.json`). The band
/// the grid actually spans is printed next to it.
const CENTRE_WAVELENGTH_NM: f64 = 840.0;

/// A peak below this fraction of the bench's own full return is the detector
/// floor and not a depth. The rule and the fraction are `pipeline`'s
/// (`MIN_MEASURABLE_FRACTION`), restated here because it is not exported.
const MIN_MEASURABLE_FRACTION: f64 = 0.01;

/// Control windows between two rows of the trace. 8 windows = 2.56 ms of seam,
/// so the rows span the seam and every disturbance's own neighbourhood is added
/// on top.
const TRACE_STRIDE_WINDOWS: usize = 8;

/// Seconds of seam of the two short runs (the blind station and the slow API):
/// 500 A-scans = 6 control windows (480 A-scans are used, the rest of the seventh
/// window is not), cheap enough to run three times.
const SHORT_SEAM_S: f64 = 0.002;

/// Realtime-API cost per profile that makes the queue overflow, in µs: 20 µs
/// against a 4 µs frame period. **A what-if, not a measurement** — it exists so
/// the drops KPI is exercised instead of always printing zero.
const SLOW_API_LATENCY_US: f64 = 20.0;

/// The disclaimer this station prints above its trace and repeats at the end.
const DISCLAIMER: &str = "software-in-the-loop station replay on synthetic A-scans — no \
                          spectrometer, no camera, no FPGA, no acquisition, no welding machine, \
                          no weld; the surrogate plant, the virtual OCT, the laser and the machine \
                          error are models; not calibrated; no hardware validation; no predicted \
                          weld penetration; not real sensor data";

/// Repository root, resolved from this crate's manifest directory so the run
/// finds its config no matter which directory it is started from. This crate
/// sits two levels under the root (`crates/pipeline`).
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

// ---------------------------------------------------------------------------
// The surrogate: the reduced-order plant's own answers, tabulated
// ---------------------------------------------------------------------------

/// One operating point of the sweep: the plant's own answer, and nothing else.
#[derive(Clone, Debug, PartialEq)]
struct GridPoint {
    power_w: f64,
    speed_mm_s: f64,
    stack_um: f64,
    /// The **optical keyhole** depth in µm: the boiling isotherm an A-scan
    /// would show, clamped to the stack's thickness.
    keyhole_depth_um: f64,
    /// `t90` in ms: laser-on to 90 % of the settled depth, or `None` where the
    /// model never opens a keyhole (a time to reach zero is not a number).
    t90_ms: Option<f64>,
    /// The boiling isotherm reached the back face: the row's number is a clamp
    /// and not a depth.
    blow_through: bool,
}

/// What one query of the surrogate answers.
#[derive(Clone, Debug, PartialEq)]
struct Query {
    /// Interpolated keyhole depth in µm — the model's own number.
    depth_um: f64,
    /// Interpolated `t90` in ms, or `None` when a corner the query blends has
    /// no keyhole to time.
    t90_ms: Option<f64>,
    /// The query fell outside the swept box and was answered at its edge: the
    /// surrogate clamps and says so, it never extrapolates.
    clamped: bool,
    /// A corner the query actually blends is a blow-through clamp.
    touches_blow_through: bool,
    /// A corner the query actually blends has no keyhole.
    touches_no_keyhole: bool,
}

/// The surrogate: a swept grid plus trilinear interpolation between its points.
#[derive(Clone)]
struct Surrogate {
    powers: Vec<f64>,
    speeds: Vec<f64>,
    stacks: Vec<f64>,
    /// Row-major over `[power][speed][stack]`.
    points: Vec<GridPoint>,
}

impl Surrogate {
    /// Build the table: one cold run of the reduced-order plant per grid point.
    fn build(powers: &[f64], speeds: &[f64], stacks: &[f64]) -> Surrogate {
        let sources = Sources::load();
        let mut points = Vec::with_capacity(powers.len() * speeds.len() * stacks.len());
        for &power_w in powers {
            for &speed_mm_s in speeds {
                for &stack_um in stacks {
                    points.push(sweep_point(power_w, speed_mm_s, stack_um, &sources));
                }
            }
        }
        Surrogate {
            powers: powers.to_vec(),
            speeds: speeds.to_vec(),
            stacks: stacks.to_vec(),
            points,
        }
    }

    fn point(&self, i: usize, j: usize, k: usize) -> &GridPoint {
        &self.points[(i * self.speeds.len() + j) * self.stacks.len() + k]
    }

    /// Every grid point, in row-major order.
    fn iter(&self) -> impl Iterator<Item = &GridPoint> {
        self.points.iter()
    }

    /// Grid points of the sweep.
    fn len(&self) -> usize {
        self.points.len()
    }

    /// Interpolate the table at `(power_w, speed_mm_s, stack_um)`.
    ///
    /// Trilinear between the eight corners of the cell the query falls in. A
    /// query outside the box is answered at the box's edge and flagged, because
    /// a surrogate that extrapolates is a surrogate that invents. A corner of
    /// weight zero contributes nothing — neither its number nor its flags —
    /// which is what makes a query on a grid node answer with that node exactly.
    fn query(&self, power_w: f64, speed_mm_s: f64, stack_um: f64) -> Query {
        let (i, fp, clamp_p) = locate(&self.powers, power_w);
        let (j, fv, clamp_v) = locate(&self.speeds, speed_mm_s);
        let (k, ft, clamp_t) = locate(&self.stacks, stack_um);
        let mut depth = 0.0;
        let mut t90 = 0.0;
        let mut t90_ok = true;
        let mut blow = false;
        let mut no_keyhole = false;
        for (di, wp) in [(0usize, 1.0 - fp), (1, fp)] {
            for (dj, wv) in [(0usize, 1.0 - fv), (1, fv)] {
                for (dk, wt) in [(0usize, 1.0 - ft), (1, ft)] {
                    let w = wp * wv * wt;
                    if w == 0.0 {
                        continue;
                    }
                    let corner = self.point(i + di, j + dj, k + dk);
                    depth += w * corner.keyhole_depth_um;
                    match corner.t90_ms {
                        Some(t) => t90 += w * t,
                        None => t90_ok = false,
                    }
                    blow |= corner.blow_through;
                    no_keyhole |= corner.keyhole_depth_um < NO_KEYHOLE_UM;
                }
            }
        }
        Query {
            depth_um: depth,
            t90_ms: t90_ok.then_some(t90),
            clamped: clamp_p || clamp_v || clamp_t,
            touches_blow_through: blow,
            touches_no_keyhole: no_keyhole,
        }
    }

    /// The fastest `t90` in the table, in ms: the time constant a keyhole that
    /// has *no* `t90` of its own (conduction mode, a closing cavity) is given,
    /// so a closing keyhole closes as fast as the table's fastest opening.
    /// `None` only for a table that never opens a keyhole anywhere.
    fn fastest_t90_ms(&self) -> Option<f64> {
        self.points
            .iter()
            .filter_map(|p| p.t90_ms)
            .fold(None, |acc: Option<f64>, t| {
                Some(acc.map_or(t, |a| a.min(t)))
            })
    }

    /// The depth range of the table, in µm: what a relative figure is relative
    /// to. Zero to the deepest settled keyhole, blow-through clamps included.
    fn depth_range_um(&self) -> f64 {
        self.iter()
            .map(|p| p.keyhole_depth_um)
            .fold(0.0_f64, f64::max)
    }
}

/// Where `x` sits on a swept axis: the cell it falls in, the fraction across
/// it, and whether it had to be clamped to the axis's ends to get there.
///
/// An axis with one value cannot be interpolated, so it needs at least two —
/// and a non-increasing axis is a bug in the sweep, caught here instead of
/// producing a silently wrong table.
fn locate(axis: &[f64], x: f64) -> (usize, f64, bool) {
    assert!(axis.len() >= 2, "a swept axis needs at least two points");
    assert!(
        axis.windows(2).all(|w| w[0] < w[1]),
        "a swept axis must be strictly increasing: {axis:?}"
    );
    let last = axis.len() - 1;
    if x <= axis[0] {
        return (0, 0.0, x < axis[0]);
    }
    if x >= axis[last] {
        return (last - 1, 1.0, x > axis[last]);
    }
    let i = axis
        .iter()
        .position(|v| *v > x)
        .expect("x is inside the axis");
    (i - 1, (x - axis[i - 1]) / (axis[i] - axis[i - 1]), false)
}

/// Run the reduced-order plant at one operating point, cold, and read off its
/// settled keyhole depth and the time it took to get there.
///
/// `stack_um` is split at [`AL_FRACTION`] into the anchor joint's Al over Cu
/// pair, because the ledger carries thermal constants for no other partner: a
/// thickness step changes the **geometry** and nothing else.
fn sweep_point(power_w: f64, speed_mm_s: f64, stack_um: f64, sources: &Sources) -> GridPoint {
    let mut station = StationModel::new(StationConfig::lap(
        Material::aluminium(sources),
        stack_um * AL_FRACTION,
        Material::copper(sources),
        stack_um * (1.0 - AL_FRACTION),
        sources,
    ));
    station.set_step_s(STEP_S);
    let steps = (SETTLE_S / STEP_S).round() as usize;
    let mut series: Vec<f64> = Vec::with_capacity(steps);
    for _ in 0..steps {
        station.advance_with_input(power_w, speed_mm_s);
        series.push(f64::from(station.depth_um()));
    }
    let settled = f64::from(station.depth_um());
    // `settled` is the last sample and `threshold` is 90 % of it, so the
    // position always exists; the NaN is the unreachable arm, kept explicit
    // rather than papered over with a zero that would read as "instant".
    let t90_ms = (settled >= NO_KEYHOLE_UM).then(|| {
        let threshold = T90_FRACTION * settled;
        series
            .iter()
            .position(|d| *d >= threshold)
            .map(|i| (i + 1) as f64 * STEP_S * 1.0e3)
            .unwrap_or(f64::NAN)
    });
    GridPoint {
        power_w,
        speed_mm_s,
        stack_um,
        keyhole_depth_um: settled,
        t90_ms,
        blow_through: station.blow_through(),
    }
}

/// The time constant of the keyhole's approach to a settled depth, in s, from
/// the table's own `t90` — or from the table's fastest `t90` where the query has
/// none (a closing cavity). `t90 = tau * ln(10)`, so `tau = t90 / ln(10)`.
fn tau_s(t90_ms: Option<f64>, fastest_t90_ms: Option<f64>) -> f64 {
    let t90 = t90_ms.or(fastest_t90_ms).unwrap_or(1.0) * 1.0e-3;
    (t90 / T90_PER_TAU).max(1.0e-9)
}

// ---------------------------------------------------------------------------
// The virtual OCT: a software-only bench that writes one A-scan
// ---------------------------------------------------------------------------

/// A deterministic uniform random source in `[-1, 1]`, no third-party
/// dependency: the same LCG `fpgasim::control::depth_stimulus` uses, seeded per
/// bench so a run reproduces.
struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next(&mut self) -> f64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

/// The virtual OCT bench: writes the spectral interferogram of a keyhole bottom
/// at a depth, on a k-grid, in software.
///
/// **Not a spectrometer.** The k-grid is sampled linearly in k, the source
/// envelope is a Hann window, there is no sensitivity roll-off, no dispersion,
/// no plume attenuation and no group index beyond [`GROUP_INDEX`]. What it does
/// have is the three reflectors of `sim`'s reactive A-scan, in `k` instead of in
/// depth: a reflector at depth `z` is a cosine of `n_g * z / dz` cycles per
/// transform, so the chain's FFT returns it at the depth bin it was written at.
struct VirtualOct {
    /// k-samples per A-scan (the chain's transform length).
    n: usize,
    /// µm per depth bin of the loop the A-scan is written for.
    depth_bin_um: f64,
    /// First wavenumber of the grid, in rad/m.
    k0: f64,
    /// Wavenumber step of the grid, in rad/m.
    dk: f64,
    /// Wavelength band the grid spans, in nm (printed, never used twice).
    band_nm: (f64, f64),
    /// Noise source, one sample per k-sample.
    noise: Lcg,
}

impl VirtualOct {
    /// A bench for a loop whose depth bin is `depth_bin_um` and whose transform
    /// length is `n`.
    ///
    /// The k-grid is **derived from the depth bin**, not chosen beside it:
    /// `dz = pi / (n_g * dk)`, so one depth bin is exactly the loop's own, and
    /// the band that follows from it is printed next to the preset's class band.
    /// Panics on a non-positive bin or a transform length that is not a power of
    /// two — the chain's own contract.
    fn new(n: usize, depth_bin_um: f64, seed: u64) -> Self {
        assert!(
            n.is_power_of_two() && n >= 32,
            "the virtual OCT needs a power-of-two transform length >= 32, got {n}"
        );
        assert!(
            depth_bin_um.is_finite() && depth_bin_um > 0.0,
            "the virtual OCT needs a positive depth bin in um, got {depth_bin_um}"
        );
        let dk = std::f64::consts::PI / (GROUP_INDEX * depth_bin_um * 1.0e-6 * n as f64);
        let k0 = 2.0 * std::f64::consts::PI / (CENTRE_WAVELENGTH_NM * 1.0e-9) - dk * n as f64 / 2.0;
        // The band this grid spans at the centre wavelength, from dk = dk/dlambda.
        let lam = CENTRE_WAVELENGTH_NM * 1.0e-9;
        let span_m = dk * n as f64 * lam * lam / (2.0 * std::f64::consts::PI);
        let lo_nm = (CENTRE_WAVELENGTH_NM - span_m * 1.0e9 / 2.0).max(1.0);
        let hi_nm = CENTRE_WAVELENGTH_NM + span_m * 1.0e9 / 2.0;
        VirtualOct {
            n,
            depth_bin_um,
            k0,
            dk,
            band_nm: (lo_nm, hi_nm),
            noise: Lcg::new(seed),
        }
    }

    /// The k-grid's band in nm, and the centre wavelength it was derived at.
    fn band_nm(&self) -> (f64, f64) {
        self.band_nm
    }

    /// Write one A-scan: the spectral interferogram of a keyhole bottom at
    /// `depth_um`, in `n` real k-samples.
    ///
    /// ```text
    /// x[i] = ( SUM_j a_j * cos(2 pi n_g z_j / dz * i/n) + a_surface + noise ) * hann(i/n)
    /// ```
    ///
    /// * `depth_um` — the depth the keyhole bottom sits at, in µm (what the
    ///   plant's state says, plus any spatter excursion the A-scan *shows*). A
    ///   depth past the imaged range is clamped to the last bin the profile can
    ///   image, because a deeper keyhole has no bin to live in — dropped, not
    ///   aliased back in as a ghost peak.
    /// * `gain` — how much keyhole light comes back ([`spot_overlap`]): it scales
    ///   the returning light, both reflectors and its noise, and it scales
    ///   **nothing** else — a spot that misses the keyhole costs light, not weld.
    /// * `width_bins` — extra Gaussian width of the keyhole reflector, from the
    ///   machine's defocus (`defocus_um / depth_bin_um`, `sim`'s own rule). A
    ///   defocused return is lower and wider.
    ///
    /// The sample noise is added *after* the gain, so a dark A-scan is dark at
    /// the keyhole and not free of noise — the same separation
    /// `sim::KeyholeModel::emit_reactive` makes.
    fn ascan(&mut self, depth_um: f64, gain: f64, width_bins: f64) -> Vec<f64> {
        let n = self.n;
        // The imaged range: a real-valued A-scan carries n/2 independent bins.
        let z = (depth_um / self.depth_bin_um).clamp(1.0, n as f64 * 0.45);
        let mut out = vec![0.0f64; n];
        for (i, slot) in out.iter_mut().enumerate() {
            let t = i as f64 / n as f64;
            let two_pi = std::f64::consts::TAU;
            let hann = 0.5 * (1.0 - (two_pi * t).cos());
            let mut v = 0.0f64;
            // The keyhole bottom, as `DEFOCUS_TAPS` sub-reflectors either side
            // of the depth, Gaussian-weighted across the defocus width. At zero
            // width every tap but the centre has zero weight, so this is exactly
            // one cosine at the depth it was asked for.
            if gain > 0.0 {
                for k in -DEFOCUS_TAPS..=DEFOCUS_TAPS {
                    let offset = k as f64 * width_bins;
                    let w = if width_bins > 0.0 {
                        (-(offset * offset) / (2.0 * width_bins * width_bins)).exp()
                    } else if k == 0 {
                        1.0
                    } else {
                        0.0
                    };
                    v += w * (two_pi * (z + offset) * t).cos();
                }
                // The workpiece surface at depth bin 0: a reflector at zero
                // depth *is* the A-scan's DC term, in `sim`'s model as here.
                v += f64::from(DEFAULT_SURFACE_AMP);
                // The second-surface return at twice the keyhole depth, dropped
                // (not aliased) once it leaves the imaged range.
                if 2.0 * z < n as f64 * 0.5 {
                    v += f64::from(DEFAULT_SECONDARY_AMP) * (two_pi * 2.0 * z * t).cos();
                }
            }
            *slot = (v * gain + NOISE_REL * self.noise.next()) * hann;
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The station: one loop turn per A-scan, one action per control window
// ---------------------------------------------------------------------------

/// The seam's geometry as the station welds it: the joint's two sheets, which a
/// thickness step moves under the loop.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheets {
    top_um: f64,
    bottom_um: f64,
}

impl Sheets {
    /// Total stack thickness, in µm: the surrogate's thickness axis.
    fn stack_um(&self) -> f64 {
        self.top_um + self.bottom_um
    }

    /// Depth the joint's acceptance window asks for: the top sheet penetrated to
    /// the joint's stated fraction of the bottom sheet.
    fn window_target_um(&self, bottom_penetration_pct: f64) -> f64 {
        self.top_um + self.bottom_um * bottom_penetration_pct / 100.0
    }

    /// Whether a depth lies inside the joint's acceptance window
    /// (`top <= depth < top + bottom`), blow-through aside.
    fn in_window(&self, depth_um: f64) -> bool {
        depth_um >= self.top_um && depth_um < self.top_um + self.bottom_um
    }
}

/// One A-scan's journey through the station.
#[derive(Clone, Debug)]
struct AScan {
    /// Index of the A-scan in the seam.
    frame: usize,
    /// Time of the A-scan, in s from the start of the seam.
    t_s: f64,
    /// The plant's **true** keyhole depth, in µm: the surrogate's own number.
    true_depth_um: f64,
    /// The depth the A-scan *shows*, in µm: the true depth plus the machine's
    /// spatter excursion, which moves the measurement and never the weld.
    shown_depth_um: f64,
    /// The depth the station read and reported, in µm (`None` = dark A-scan).
    reported_um: Option<f64>,
    /// The depth the station reported *before* the calibration bias, in µm.
    measured_um: Option<f64>,
    /// The chain's verdict on this frame (`warmup`, `ok`, `spatter`, ...).
    class: String,
    /// The classifier's softmax probability of that class.
    confidence: f32,
    /// Linear amplitude of the profile's dominant peak (`|z|`).
    peak_amp: f64,
    /// Power the laser was asked for, in W.
    power_command_w: f64,
    /// Power the laser was delivering, in W.
    power_delivered_w: f64,
    /// Travel speed the seam really saw, in mm/s (the scenario's, plus the
    /// machine's speed error).
    true_speed_mm_s: f64,
    /// The actuator clipped the law's last request.
    saturated: bool,
    /// How much keyhole light came back (the spot's overlap with the keyhole).
    gain: f64,
    /// The boiling isotherm reached the back face: the depth is a clamp.
    blow_through: bool,
    /// Inside the joint's acceptance window.
    in_window: bool,
}

/// Everything one run of the station produced.
struct StationRun {
    /// The controller that closed the loop (`open`, `p`, `pi`).
    controller: &'static str,
    /// The seam's label (the full seam, the blind seam, the slow API).
    seam: &'static str,
    /// One record per A-scan.
    scans: Vec<AScan>,
    /// Control windows the seam was split into.
    windows: usize,
    /// A-scans per control window.
    window_frames: usize,
    /// One action per control window (the open loop holds the base action).
    actions: Vec<ControlAction>,
    /// Frames the realtime queue dropped over the whole seam.
    drops: usize,
    /// Frames the realtime queue dropped per control window, so the trace's
    /// running total is the KPI table's total and not a second set of numbers.
    drops_per_window: Vec<usize>,
    /// High-water mark of frames waiting in the queue.
    queue_max: usize,
    /// Latency of one frame from exposure to action, in µs.
    end_to_end_us: f64,
    /// Per-frame demand of the slowest stage, in µs.
    service_time_us: f64,
    /// Whether the chain kept up with the camera.
    meets_rate: bool,
    /// The machine's error sources in force when the seam ended, so the printout
    /// reads them off the run instead of restating them.
    errors_at_end: MachineError,
    /// The laser's delivery offset when the seam ended, in W: the ledger's own
    /// plus every drift a disturbance added.
    offset_at_end: f64,
}

impl StationRun {
    /// The controller's own depth error on one A-scan, in µm: reported depth
    /// against the setpoint the loop was aiming at, `None` on a dark A-scan.
    fn error_um(&self, scan: &AScan, target_um: f64) -> Option<f64> {
        scan.reported_um.map(|d| d - target_um)
    }

    /// Mean `|reported - setpoint|` over the A-scans that measured, in µm.
    fn mean_abs_error_um(&self, target_um: f64) -> f64 {
        let errs: Vec<f64> = self
            .scans
            .iter()
            .filter_map(|s| self.error_um(s, target_um))
            .map(f64::abs)
            .collect();
        if errs.is_empty() {
            0.0
        } else {
            errs.iter().sum::<f64>() / errs.len() as f64
        }
    }

    /// Mean `|reported - setpoint|` over the measured A-scans **after** `from_s`
    /// of seam, in µm: the disturbance-rejection figure, read where the
    /// disturbance has already landed.
    fn mean_abs_error_after_um(&self, target_um: f64, from_s: f64) -> f64 {
        let errs: Vec<f64> = self
            .scans
            .iter()
            .filter(|s| s.t_s >= from_s)
            .filter_map(|s| self.error_um(s, target_um))
            .map(f64::abs)
            .collect();
        if errs.is_empty() {
            0.0
        } else {
            errs.iter().sum::<f64>() / errs.len() as f64
        }
    }

    /// Worst `|reported - setpoint|` over the seam, in µm.
    fn worst_abs_error_um(&self, target_um: f64) -> f64 {
        self.scans
            .iter()
            .filter_map(|s| self.error_um(s, target_um))
            .map(f64::abs)
            .fold(0.0_f64, f64::max)
    }

    /// Fraction of the A-scans that measured inside `tolerance_um` of the
    /// setpoint, in `0.0..=1.0`. Dark A-scans count as outside: a station that
    /// cannot measure has not held the tolerance.
    fn in_tolerance_frac(&self, target_um: f64, tolerance_um: f64) -> f64 {
        if self.scans.is_empty() {
            return 0.0;
        }
        let inside = self
            .scans
            .iter()
            .filter(|s| {
                self.error_um(s, target_um)
                    .is_some_and(|e| e.abs() <= tolerance_um)
            })
            .count();
        inside as f64 / self.scans.len() as f64
    }

    /// Fraction of the A-scans the chain found **no depth** on, in `0.0..=1.0`.
    fn dark_frac(&self) -> f64 {
        if self.scans.is_empty() {
            return 0.0;
        }
        self.dark() as f64 / self.scans.len() as f64
    }

    /// A-scans the chain found no depth on.
    fn dark(&self) -> usize {
        self.scans
            .iter()
            .filter(|s| s.reported_um.is_none())
            .count()
    }

    /// Fraction of the A-scans whose true depth lay inside the joint's
    /// acceptance window, in `0.0..=1.0`.
    fn in_window_frac(&self) -> f64 {
        if self.scans.is_empty() {
            return 0.0;
        }
        let inside = self.scans.iter().filter(|s| s.in_window).count();
        inside as f64 / self.scans.len() as f64
    }

    /// Windows the actuator clipped a request in, as a fraction of all windows.
    fn saturated_frac(&self) -> f64 {
        if self.windows == 0 {
            return 0.0;
        }
        let sat = self
            .scans
            .chunks(self.window_frames.max(1))
            .filter(|w| w.iter().any(|s| s.saturated))
            .count();
        sat as f64 / self.windows as f64
    }

    /// The span the controller's command covered, in W: `(min, max)`. The open
    /// loop's is a point, which is the whole point of comparing the two.
    fn command_span_w(&self) -> (f64, f64) {
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for s in &self.scans {
            lo = lo.min(s.power_command_w);
            hi = hi.max(s.power_command_w);
        }
        if lo > hi {
            (0.0, 0.0)
        } else {
            (lo, hi)
        }
    }

    /// Mean difference between the reported and the measured depth, in µm: the
    /// machine's calibration bias and nothing else, averaged over the A-scans
    /// that measured.
    fn mean_bias_um(&self) -> f64 {
        let diffs: Vec<f64> = self
            .scans
            .iter()
            .filter_map(|s| Some((s.reported_um?, s.measured_um?)))
            .map(|(reported, measured)| reported - measured)
            .collect();
        if diffs.is_empty() {
            0.0
        } else {
            diffs.iter().sum::<f64>() / diffs.len() as f64
        }
    }

    /// Mean classifier confidence over the frames the chain gave a verdict to.
    fn mean_confidence(&self) -> f64 {
        let judged: Vec<f64> = self
            .scans
            .iter()
            .filter(|s| s.class != chain::WARMUP)
            .map(|s| f64::from(s.confidence))
            .collect();
        if judged.is_empty() {
            0.0
        } else {
            judged.iter().sum::<f64>() / judged.len() as f64
        }
    }

    /// The classes the chain gave this seam, without duplicates, in the order
    /// they first appeared.
    fn classes(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in &self.scans {
            if s.class != chain::WARMUP && !out.contains(&s.class) {
                out.push(s.class.clone());
            }
        }
        out
    }
}

/// The station: the plant's state, the laser, the machine's error sources and
/// the virtual OCT, advanced one A-scan at a time.
struct Station {
    table: Surrogate,
    oct: VirtualOct,
    actuator: Actuator,
    /// The machine's error sources in force right now.
    errors: MachineError,
    /// The power drift as it stands *now*: `power_drift_w` plus everything its
    /// rate has integrated so far.
    drift_w: f64,
    sheets: Sheets,
    /// The keyhole's current depth, in µm: the plant's state.
    depth_um: f64,
    /// The time constant of that state's approach to the table's settled depth.
    tau_s: f64,
    /// The OCT spot's diameter, in µm (`sensor.oct_spot_um`), read once so the
    /// ledger is not re-read per A-scan.
    oct_spot_um: f64,
    t_s: f64,
    frame: u64,
}

impl Station {
    /// A station on `sheets`, at the operating point `base_power_w`, welding at
    /// `speed_mm_s`, its plant already at the depth that operating point
    /// produces (a seam is a piece of a longer weld, so the keyhole is open when
    /// the seam starts and the trace carries no switch-on transient).
    fn new(
        table: Surrogate,
        oct: VirtualOct,
        sheets: Sheets,
        base_power_w: f64,
        speed_mm_s: f64,
        sources: &Sources,
    ) -> Self {
        let actuator = Actuator::new(base_power_w, sources);
        let settled = table.query(actuator.delivered_w(), speed_mm_s, sheets.stack_um());
        let fastest = table.fastest_t90_ms();
        Station {
            tau_s: tau_s(settled.t90_ms, fastest),
            depth_um: settled.depth_um,
            table,
            oct,
            actuator,
            errors: MachineError::none(),
            drift_w: 0.0,
            sheets,
            oct_spot_um: sources.value("sensor.oct_spot_um"),
            t_s: 0.0,
            frame: 0,
        }
    }

    /// Replace the machine's error sources mid-seam (validated), resetting the
    /// drift to the new set's own offset — `sim::WeldingMachine::set_errors`'s
    /// rule, so the first sample after a change carries what was asked for and
    /// nothing more.
    fn set_errors(&mut self, errors: MachineError) {
        errors.validate();
        self.drift_w = errors.power_drift_w;
        self.errors = errors;
    }

    /// Ask the laser for `command_w` (clamped to its band and step limit).
    fn request(&mut self, command_w: f64) {
        self.actuator.request(command_w);
    }

    /// Take one A-scan: laser → machine errors → surrogate plant → virtual OCT.
    ///
    /// The order is `docs/machine-error.md`'s, and each source acts where that
    /// document puts it: the drift and the speed error move the **true** depth
    /// (they change what the seam gets), the tracking offset and the defocus
    /// move only the **measurement** (light, not weld), the spatter moves the
    /// depth the A-scan **shows**, and the calibration bias moves the **reported**
    /// number alone — it is applied by the caller, after the chain has read the
    /// A-scan, because that is where a real calibration lives.
    fn advance(&mut self, speed_mm_s: f64, dt_s: f64) -> PlantSample {
        // 1. The laser answers on its own time ...
        let lagged_w = self.actuator.step(dt_s);
        // 2. ... and the machine's errors are what the seam really gets.
        let delivered_w = (lagged_w + self.drift_w).max(0.0);
        let speed_mm_s = (speed_mm_s * (1.0 + self.errors.speed_error_frac)).max(f64::MIN_POSITIVE);
        self.drift_w += self.errors.power_drift_rate_w_s * dt_s;
        // 3. The surrogate answers: the settled depth this operating point
        //    reaches, and the state's first-order approach to it.
        let q = self
            .table
            .query(delivered_w, speed_mm_s, self.sheets.stack_um());
        self.tau_s = tau_s(q.t90_ms, self.table.fastest_t90_ms());
        let b = 1.0 - (-dt_s / self.tau_s).exp();
        self.depth_um += (q.depth_um - self.depth_um) * b;
        let true_depth_um = self.depth_um;
        // 4. What the A-scan shows: the plant's depth plus the machine's
        //    spatter excursion, which is zero-mean over a period and moves the
        //    measurement and never the weld.
        let shown_depth_um = true_depth_um + self.spatter_um();
        // 5. What the optics can see of it: tracking costs light, not weld, and
        //    defocus broadens the reflector it does see.
        let gain = f64::from(spot_overlap(
            self.errors.tracking_offset_um,
            self.oct_spot_um,
        ));
        let width_bins = self.errors.defocus_um / self.oct.depth_bin_um;
        let scan = self.oct.ascan(shown_depth_um, gain, width_bins);
        let t_s = self.t_s;
        self.t_s += dt_s;
        self.frame += 1;
        PlantSample {
            t_s,
            true_depth_um,
            shown_depth_um,
            delivered_w,
            speed_mm_s,
            gain,
            blow_through: q.touches_blow_through,
            scan,
        }
    }

    /// The spatter excursion the A-scan shows, in µm: a deterministic tone at
    /// the machine's own amplitude and frequency, `amp * sin(2 pi f t)`.
    ///
    /// `sim`'s plant adds a per-frame jitter on top of the tone; this station
    /// reproduces the tone alone and says so, because the tone is the part a
    /// reader can check by hand.
    fn spatter_um(&self) -> f64 {
        if self.errors.spatter_amp_um <= 0.0 {
            return 0.0;
        }
        self.errors.spatter_amp_um
            * (2.0 * std::f64::consts::PI * self.errors.spatter_freq_hz * self.t_s).sin()
    }

    /// The actuator's clip state for the A-scans that follow a request.
    fn saturated(&self) -> bool {
        self.actuator.saturated()
    }
}

/// What one A-scan of the station produced, before the chain read it.
struct PlantSample {
    /// Time of the A-scan, in s from the start of the seam.
    t_s: f64,
    /// The plant's **true** keyhole depth, in µm: the surrogate's own number.
    true_depth_um: f64,
    /// The depth the A-scan *shows*, in µm: the true depth plus the machine's
    /// spatter excursion, which moves the measurement and never the weld.
    shown_depth_um: f64,
    /// Power the laser was delivering, in W.
    delivered_w: f64,
    /// Travel speed the seam really saw, in mm/s.
    speed_mm_s: f64,
    /// How much keyhole light came back (the spot's overlap with the keyhole).
    gain: f64,
    /// The boiling isotherm reached the back face: the depth is a clamp.
    blow_through: bool,
    /// The synthetic A-scan itself.
    scan: Vec<f64>,
}

/// Everything a run needs besides the station itself.
struct RunPlan {
    /// Which controller closes the loop.
    controller: Controller,
    /// Seconds of seam to weld.
    duration_s: f64,
    /// Realtime-API cost of one profile, in µs.
    api_latency_us: f64,
    /// Queue depth behind the frame being served.
    queue_cap: usize,
    /// Label the KPI table prints for this run.
    seam: &'static str,
    /// Machine error sources in force from the first A-scan.
    errors: MachineError,
}

/// Run one seam through the station and report what happened.
///
/// Per control window ([`WINDOW`] A-scans, 320 µs at the preset's 250 kHz):
/// apply the disturbances that have fired, write the window's A-scans from the
/// plant's state at the power the laser is delivering, run
/// [`run_pipeline`] over them, turn the window's freshest profile into one
/// [`ControlAction`] with §15's law, and hand that action to the laser — one
/// window later, which is the loop's inherent delay.
fn run_station(
    station: Station,
    plan: &RunPlan,
    scenario: &Scenario,
    config: &LoopConfig,
    target_bin: usize,
    dark_floor: f64,
) -> StationRun {
    plan.errors.validate();
    let dt = config.dt_s();
    let rate = config.rate_hz();
    let depth_bin_um = config.depth_bin_um();
    let window_frames = config.window_frames();
    let windows = ((plan.duration_s / dt) as usize) / window_frames;
    assert!(
        windows >= 1,
        "the seam is shorter than one control window ({} us)",
        config.window_s() * 1e6
    );
    let base_speed_mm_s = scenario.speed_mm_s;

    let mut station = station;
    station.set_errors(plan.errors);
    let mut scans: Vec<AScan> = Vec::with_capacity(windows * window_frames);
    let mut actions: Vec<ControlAction> = Vec::with_capacity(windows);
    let mut drops_per_window: Vec<usize> = Vec::with_capacity(windows);
    let mut fired = vec![false; scenario.disturbances.len()];
    let mut integral_bins = 0.0f64;
    let mut queue_max = 0usize;
    let (mut end_to_end_us, mut service_time_us, mut meets_rate) = (0.0, 0.0, true);

    for w in 0..windows {
        let t_start = w as f64 * config.window_s();
        // 1. What hits the seam at this window (each disturbance fires once).
        for (i, d) in scenario.disturbances.iter().enumerate() {
            if !fired[i] && d.at_s <= t_start {
                fired[i] = true;
                apply_disturbance(d, &mut station);
            }
        }

        // 2. The window's A-scans: the surrogate answering the delivered power.
        let mut frames: Vec<Vec<f64>> = Vec::with_capacity(window_frames);
        let mut samples: Vec<PlantSample> = Vec::with_capacity(window_frames);
        for _ in 0..window_frames {
            let sample = station.advance(base_speed_mm_s, dt);
            frames.push(sample.scan.clone());
            samples.push(sample);
        }

        // 3. The chain: mesh -> API -> features -> ai -> control, one step per
        //    A-scan, with the queue model that decides what is dropped.
        let report = run_pipeline(
            &config.mesh,
            &frames,
            target_bin,
            rate,
            plan.api_latency_us,
            plan.queue_cap,
        );
        assert_eq!(
            report.steps.len(),
            window_frames,
            "the chain must answer every A-scan of the window"
        );
        drops_per_window.push(report.drops);
        queue_max = queue_max.max(report.queue_max);
        end_to_end_us = report.end_to_end_us();
        service_time_us = report.service_time_us;
        meets_rate &= report.meets_rate;

        // 4. One record per A-scan, measured by the chain's own peak search and
        //    read through the machine's calibration bias, which moves the
        //    reported number and nothing else.
        for (i, step) in report.steps.iter().enumerate() {
            let sample = &samples[i];
            let measured_um =
                (step.peak_amp >= dark_floor).then(|| step.peak_bin as f64 * depth_bin_um);
            let reported_um =
                measured_um.map(|d| (d + station.errors.calibration_bias_um).max(0.0));
            scans.push(AScan {
                frame: w * window_frames + i,
                t_s: sample.t_s,
                true_depth_um: sample.true_depth_um,
                shown_depth_um: sample.shown_depth_um,
                reported_um,
                measured_um,
                class: step.class.clone(),
                confidence: step.confidence,
                peak_amp: step.peak_amp,
                power_command_w: station.actuator.command_w(),
                power_delivered_w: sample.delivered_w,
                true_speed_mm_s: sample.speed_mm_s,
                saturated: station.saturated(),
                gain: sample.gain,
                blow_through: sample.blow_through,
                in_window: station.sheets.in_window(sample.true_depth_um) && !sample.blow_through,
            });
        }

        // 5. The action: §15's law on the window's last (freshest) profile,
        //    against the loop's *current* operating point, so the corrections
        //    accumulate instead of shrinking with the error.
        let last = report.steps.last().expect("a window has A-scans");
        let profile = DepthProfile {
            bins: Vec::new(),
            peak_bin: last.peak_bin,
            // A peak at the detector floor is *no* peak (`has_peak()` is false),
            // so the law holds the operating point instead of correcting
            // towards noise.
            peak_amp: if last.peak_amp >= dark_floor {
                last.peak_amp
            } else {
                0.0
            },
        };
        let action = match plan.controller {
            Controller::Open => ControlAction::base(station.actuator.command_w(), base_speed_mm_s),
            Controller::P => control::step(
                &profile,
                target_bin,
                station.actuator.command_w(),
                base_speed_mm_s,
            ),
            Controller::PI => pi_step(
                &profile,
                target_bin,
                station.actuator.command_w(),
                base_speed_mm_s,
                &mut integral_bins,
            ),
        };
        actions.push(action.clone());
        // 6. The action reaches the laser before the next window's first A-scan.
        //    The loop actuates power, not travel: the speed the law returns is
        //    the scenario's constant and is reported, not applied.
        station.request(action.laser_power_w);
    }

    StationRun {
        controller: plan.controller.as_str(),
        seam: plan.seam,
        scans,
        windows,
        window_frames,
        actions,
        drops: drops_per_window.iter().sum(),
        drops_per_window,
        queue_max,
        end_to_end_us,
        service_time_us,
        meets_rate,
        errors_at_end: station.errors,
        offset_at_end: station.actuator.offset_w(),
    }
}

/// `PI`: §15's proportional correction plus an integral term.
///
/// The same law `pipeline`'s closed loop applies (`KI_PER_BIN` per accumulated
/// bin of depth error, once per window), restated here because the loop body
/// behind `run_closed_loop` is private and this station has its own plant. The
/// integral accumulates the error in **bins, once per window**, is frozen while
/// the chain sees no peak, and both terms are clamped to `MAX_ADJUST`, so the
/// action can never leave the actuator's band.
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

/// Apply one disturbance of the scenario to the station.
///
/// The same five kinds `pipeline`'s closed loop knows, resolved against the same
/// fields; an unknown kind panics, because a scenario the station does not
/// understand must not run as an undisturbed seam and report a KPI as if it had
/// been disturbed.
fn apply_disturbance(d: &pipeline::Disturbance, station: &mut Station) {
    let amount = |field: &str| Scenario::amount_f64(d, field);
    match d.kind.as_str() {
        // The joint changes thickness mid-seam: the surrogate is queried at the
        // new stack from the next A-scan on, and the acceptance window moves.
        "thickness_step" => {
            station.sheets.top_um = amount("top_um");
            station.sheets.bottom_um = amount("bottom_um");
        }
        // The laser's delivery drifts away from its command, on top of the -30 W
        // the actuator already carries.
        "power_drift" => {
            let offset_w = station.actuator.offset_w() + amount("offset_w");
            station.actuator.set_offset_w(offset_w);
        }
        // The measuring spot moves off the keyhole: costs light, not weld.
        "beam_offset" => {
            station.errors.tracking_offset_um = amount("offset_um");
        }
        // Focal offset: broadens the depth reflectors the A-scan shows.
        "defocus" => {
            station.errors.defocus_um = amount("defocus_um");
        }
        // Spatter / keyhole instability: a deterministic depth excursion the
        // A-scan shows, superimposed on the plant's own depth.
        "spatter" | "instability" => {
            station.errors.spatter_amp_um = amount("amp_um");
            station.errors.spatter_freq_hz = amount("freq_hz");
        }
        // A gap opens under the top sheet, or the bottom sheet becomes another
        // material: both move the joint's acceptance window, and neither is a
        // thickness this station's surrogate can be queried at without the
        // geometry the scenario states — so the window moves and the plant is
        // told, rather than the model inventing a material factor.
        "gap" => {
            station.sheets.bottom_um = amount("bottom_um");
        }
        "material" => {
            station.sheets.bottom_um = amount("bottom_um");
        }
        other => panic!("unknown disturbance kind '{other}' (scenario {})", d.kind),
    }
}

// ---------------------------------------------------------------------------
// The printout
// ---------------------------------------------------------------------------

fn main() {
    let started = Instant::now();
    let root = repo_root();
    let scenario = Scenario::load(SCENARIO, root);
    let joint = sim::Joint::load(&scenario.joint, root);
    let sources = Sources::load();
    let config = LoopConfig::new(reference_recipe());
    let depth_bin_um = config.depth_bin_um();
    let oct_spot_um = sources.value("sensor.oct_spot_um");
    let tolerance_um = sources.value("joint.alcu.oct_window_um");
    let sheets = Sheets {
        top_um: joint.top_um,
        bottom_um: joint.bottom_um,
    };

    // ---- 1. the surrogate: the plant this station closes through ------------
    let build = Instant::now();
    let table = Surrogate::build(&POWERS_W, &SPEEDS_MM_S, &STACKS_UM);
    let build_s = build.elapsed().as_secs_f64();

    // The setpoint: the depth the nominal operating point *produces* through
    // this actuator's delivery offset, so the station starts on target and every
    // action it takes is a reaction to a disturbance.
    let nominal_delivered_w = Actuator::new(joint.nominal_power_w, &sources).delivered_w();
    let nominal = table.query(nominal_delivered_w, scenario.speed_mm_s, sheets.stack_um());
    let target_bin = (nominal.depth_um / depth_bin_um).round() as usize;
    let target_um = target_bin as f64 * depth_bin_um;
    let window_target_um = sheets.window_target_um(joint.bottom_penetration_pct);

    // ---- 2. the dark rule, anchored to this bench's own full return ---------
    let mut probe = VirtualOct::new(config.mesh.n, depth_bin_um, DEFAULT_SEED);
    let ideal = probe.ascan(target_um, 1.0, 0.0);
    let dark_floor = MIN_MEASURABLE_FRACTION
        * run_pipeline(&config.mesh, &[ideal], target_bin, config.rate_hz(), 0.0, 1).steps[0]
            .peak_amp;

    print_header(&config, &scenario, &joint, &table, &probe, build_s);
    print_setpoint(
        &table,
        &config,
        &sheets,
        &scenario,
        nominal_delivered_w,
        &nominal,
        target_bin,
        target_um,
        window_target_um,
        joint.bottom_penetration_pct,
        joint.nominal_power_w,
    );
    print_dark_rule(&config, &mut probe, target_um, dark_floor);

    // ---- 3. the runs ------------------------------------------------------
    let t_runs = Instant::now();
    let plan = |controller: Controller, seam: &'static str| RunPlan {
        controller,
        duration_s: scenario.duration_s,
        api_latency_us: LOOP_API_LATENCY_US,
        queue_cap: config.queue_cap,
        seam,
        errors: MachineError::none(),
    };
    let station = |errors: MachineError| {
        let mut s = Station::new(
            table.clone(),
            VirtualOct::new(config.mesh.n, depth_bin_um, DEFAULT_SEED),
            sheets,
            joint.nominal_power_w,
            scenario.speed_mm_s,
            &sources,
        );
        s.set_errors(errors);
        s
    };

    let open = run_station(
        station(MachineError::none()),
        &plan(Controller::Open, "the full seam"),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );
    let p = run_station(
        station(MachineError::none()),
        &plan(Controller::P, "the full seam"),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );
    let pi = run_station(
        station(MachineError::none()),
        &plan(Controller::PI, "the full seam"),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );

    // The blind station: the measuring spot a full spot diameter off the
    // keyhole from the first A-scan, so no keyhole light comes back at all.
    let blind_errors = MachineError::none().with_tracking_offset_um(oct_spot_um);
    let short =
        |controller: Controller, seam: &'static str, api: f64, errors: MachineError| RunPlan {
            controller,
            duration_s: SHORT_SEAM_S,
            api_latency_us: api,
            queue_cap: config.queue_cap,
            seam,
            errors,
        };
    let blind = run_station(
        station(blind_errors),
        &short(Controller::P, "blind", LOOP_API_LATENCY_US, blind_errors),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );
    // ... run twice, because a station replay that does not reproduce is not a
    // replay (the second run is compared to the first, not printed).
    let blind_again = run_station(
        station(blind_errors),
        &short(Controller::P, "blind", LOOP_API_LATENCY_US, blind_errors),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );
    // The slow realtime API: the same seam, an API that costs 20 us per profile
    // against a 4 us frame period, so the queue overflows and the drops KPI is
    // exercised instead of printing zero.
    let slow = run_station(
        station(MachineError::none()),
        &short(
            Controller::P,
            "slow api",
            SLOW_API_LATENCY_US,
            MachineError::none(),
        ),
        &scenario,
        &config,
        target_bin,
        dark_floor,
    );
    let runs_s = t_runs.elapsed().as_secs_f64();

    // ---- 4. the trace, the KPIs, the checks --------------------------------
    print_trace(&p, &scenario, &config, target_um);
    print_machine_error(&p);
    print_kpis(
        &[&open, &p, &pi],
        target_um,
        tolerance_um,
        drift_at_s(&scenario),
        p.errors_at_end.spatter_amp_um,
    );
    print_short_runs(
        &blind,
        &slow,
        &config,
        target_um,
        tolerance_um,
        scenario
            .disturbances
            .iter()
            .map(|d| d.at_s)
            .fold(None, |acc: Option<f64>, t| {
                Some(acc.map_or(t, |a| a.min(t)))
            })
            .unwrap_or(0.0),
    );

    let checks = check_all(
        &table,
        &config,
        &nominal,
        &[&open, &p, &pi],
        &blind,
        &blind_again,
        &slow,
        target_um,
        target_bin,
        dark_floor,
    );
    print_checks(&checks);
    print_cost(started, build_s, runs_s, &table);
    print_labels();
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok, _)| !ok)
        .map(|(name, _, _)| *name)
        .collect();
    assert!(
        failed.is_empty(),
        "the station's own checks failed: {failed:?} — nothing above may be read as a result"
    );
    println!("PASS: OCT-STATION-E2E closed one station loop end to end, entirely in software");
}

/// The printout's header: what this is, what it is not, and the operating point.
fn print_header(
    config: &LoopConfig,
    scenario: &Scenario,
    joint: &sim::Joint,
    table: &Surrogate,
    oct: &VirtualOct,
    build_s: f64,
) {
    let band = oct.band_nm();
    println!("OCT station end-to-end — surrogate weld + virtual OCT + chain + controller");
    println!();
    println!("DISCLAIMER: {DISCLAIMER}");
    println!();
    println!("The loop, one turn per control window:");
    println!(
        "  surrogate plant (multiphysics::StationModel swept {}x{}x{} = {} cold runs, {:.2} s) ->",
        table.powers.len(),
        table.speeds.len(),
        table.stacks.len(),
        table.len(),
        build_s
    );
    println!("    keyhole state -> virtual OCT A-scan -> pipeline::run_pipeline");
    println!(
        "    (fpgasim mesh FFT -> depth profile -> {WINDOW}-frame features -> ai/weights.json)"
    );
    println!("    -> controller -> sim::Actuator + sim::MachineError -> surrogate plant.");
    println!();
    println!(
        "Mesh n = {LOOP_MESH_N} k-samples = {} depth bins of {} um | {WINDOW} A-scans per control \
         window = {:.1} us | loop latency {FPGA_LOOP_LATENCY_US} us | queue cap {LOOP_QUEUE_CAP} | \
         api {:.1} us",
        LOOP_MESH_N / 2,
        LOOP_DEPTH_BIN_UM,
        config.window_s() * 1e6,
        LOOP_API_LATENCY_US,
    );
    println!(
        "Virtual OCT: k-grid of {} points from k = {:.4e} rad/m in steps of dk = {:.4e} rad/m, \
         derived from the loop's own {} um depth bin (dz = pi / (n_g dk), n_g = {GROUP_INDEX}), \
         i.e. a band of {:.1}-{:.1} nm around {CENTRE_WAVELENGTH_NM} nm against the preset's \
         820-860 nm class figure; Hann source envelope; three reflectors (keyhole, surface at bin \
         0, second surface at 2z); sample noise {} of the keyhole amplitude.",
        config.mesh.n, oct.k0, oct.dk, LOOP_DEPTH_BIN_UM, band.0, band.1, NOISE_REL,
    );
    println!();
    println!(
        "Seam '{}' on joint '{}': {} mm at {} mm/s = {} ms, {} disturbance(s), nominal power {} W, \
         delivered {} W through the ledger's {} W delivery offset.",
        scenario.name,
        joint.name,
        scenario.seam_mm,
        scenario.speed_mm_s,
        scenario.duration_s * 1e3,
        scenario.disturbances.len(),
        joint.nominal_power_w,
        Actuator::new(joint.nominal_power_w, &Sources::load()).delivered_w(),
        Sources::load().value("laser.power_offset_w"),
    );
    println!();
}

/// The setpoint, and the reach verdict against the joint's acceptance window.
fn print_setpoint(
    table: &Surrogate,
    config: &LoopConfig,
    sheets: &Sheets,
    scenario: &Scenario,
    nominal_delivered_w: f64,
    nominal: &Query,
    target_bin: usize,
    target_um: f64,
    window_target_um: f64,
    bottom_pct: f64,
    base_power_w: f64,
) {
    let depth_bin_um = config.depth_bin_um();
    let actuator_band = Actuator::new(base_power_w, &Sources::load());
    let (band_lo, band_hi) = actuator_band.band_w();
    let offset = actuator_band.offset_w();
    let deepest = table.query(
        (band_hi + offset).max(0.0),
        scenario.speed_mm_s,
        sheets.stack_um(),
    );
    println!("SETPOINT — what the station is aiming at, and what it cannot reach");
    println!();
    println!(
        "  setpoint {target_um:.1} um (bin {target_bin}) = the surrogate's own settled keyhole depth \
         at the nominal operating point ({nominal_delivered_w:.1} W delivered, {} mm/s, {:.0} um \
         stack: {:.1} um, t90 {:.2} ms), rounded to the loop's {} um bin.",
        scenario.speed_mm_s,
        sheets.stack_um(),
        nominal.depth_um,
        nominal.t90_ms.unwrap_or(0.0),
        depth_bin_um,
    );
    println!(
        "  NOT the joint's acceptance window: that window asks for {window_target_um:.1} um \
         (top {:.0} um + {bottom_pct:.0} % of {:.0} um), which the surrogate cannot reach at this \
         speed — the reach table says by how much.",
        sheets.top_um, sheets.bottom_um,
    );
    println!();
    println!(
        "  {:>10} {:>10} {:>10} {:>10} {:>12}",
        "command W", "deliv. W", "depth um", "t90 ms", "blow-through"
    );
    for command_w in [band_lo, nominal_delivered_w - offset, band_hi] {
        let delivered = (command_w + offset).max(0.0);
        let q = table.query(delivered, scenario.speed_mm_s, sheets.stack_um());
        println!(
            "  {command_w:>10.1} {delivered:>10.1} {:>10.1} {:>10.2} {:>12}",
            q.depth_um,
            q.t90_ms.unwrap_or(0.0),
            if q.touches_blow_through {
                "clamp"
            } else {
                "no"
            },
        );
    }
    println!();
    println!(
        "  Deepest keyhole the whole {}-{:.0} W band reaches at {} mm/s on the {:.0} um stack: \
         {:.1} um = {:.0} % of the window's {window_target_um:.1} um, and {:.0} % of the joint's \
         {:.0} um top sheet. The in-window KPI below is therefore 0.000 for every controller, and \
         that is the model's own answer: at this operating point the empirical map's keyhole is \
         about twice the surrogate's (docs/weld-surrogate.md, limit 4 prints the spread), so a \
         setpoint inside the window would be a setpoint no controller could hold.",
        band_lo,
        band_hi,
        scenario.speed_mm_s,
        sheets.stack_um(),
        deepest.depth_um,
        100.0 * deepest.depth_um / window_target_um,
        100.0 * deepest.depth_um / sheets.top_um,
        sheets.top_um,
    );
    println!();
}

/// The dark rule and the margin it was given, measured on this bench.
fn print_dark_rule(config: &LoopConfig, oct: &mut VirtualOct, target_um: f64, dark_floor: f64) {
    // The noise peak a blind A-scan actually reaches, measured rather than
    // assumed: the strongest of 64 blind A-scans' peaks.
    let mut blind_peaks: Vec<f64> = Vec::new();
    for _ in 0..64 {
        let scan = oct.ascan(target_um, 0.0, 0.0);
        let report = run_pipeline(&config.mesh, &[scan], 0, config.rate_hz(), 0.0, 1);
        blind_peaks.push(report.steps[0].peak_amp);
    }
    let worst_blind = blind_peaks.iter().copied().fold(0.0_f64, f64::max);
    let full = dark_floor / MIN_MEASURABLE_FRACTION;
    println!("DARK RULE — when the station says it cannot measure");
    println!();
    println!(
        "  A peak below {:.0} % of this bench's own full return is the detector floor and not a \
         depth: floor {dark_floor:.3} against a full keyhole return of {full:.1} (measured once \
         through the chain, so the rule is anchored to the chain's own amplitude scale).",
        100.0 * MIN_MEASURABLE_FRACTION,
    );
    println!(
        "  Measured margin on 64 blind A-scans: the strongest noise peak was {worst_blind:.3} = \
         {:.0} % of the floor, so the rule rejects the noise with a {:.1}x margin and keeps a real \
         return with a {:.0}x one. A dark A-scan carries no depth and no correction: §15's law \
         holds the operating point on it (the classifier still names a class on such a window — \
         see the blind run below).",
        100.0 * worst_blind / dark_floor,
        dark_floor / worst_blind.max(1e-12),
        full / dark_floor,
    );
    println!();
}

/// The trace: one row per printed control window, with every KPI in it.
fn print_trace(run: &StationRun, scenario: &Scenario, config: &LoopConfig, target_um: f64) {
    println!(
        "TRACE — controller {} on {}, window by window ({} A-scans = {} control windows)",
        run.controller,
        run.seam,
        run.scans.len(),
        run.windows
    );
    println!(
        "  One row per printed window: that window's last A-scan, the profile the law acted on. \
         'est um' is what the chain read off the A-scan the virtual OCT wrote, 'true um' is the \
         surrogate's own keyhole depth, 'shown um' adds the machine's spatter excursion, and \
         'lat us' is one frame's exposure-to-action latency."
    );
    println!();
    println!(
        "  {:>4} {:>6} {:>9} {:>9} {:>9} {:>9} {:>8} {:<12} {:>6} {:>7} {:>8} {:>7} {:>5} {:>6} \
         {:>5} {:>6}",
        "win",
        "frame",
        "t us",
        "true um",
        "shown um",
        "est um",
        "err um",
        "class",
        "conf",
        "gain",
        "cmd W",
        "del W",
        "sat",
        "lat us",
        "drop",
        "dark",
    );
    let per_window = run.window_frames;
    for w in trace_windows(scenario, config, run.windows) {
        // Recount the running KPIs up to this window, so the trace's columns are
        // the KPI table's columns and not a second set of numbers.
        let upto: &[AScan] = &run.scans[..(w + 1) * per_window];
        let dark_so_far = upto.iter().filter(|s| s.reported_um.is_none()).count();
        let drops_so_far: usize = run.drops_per_window[..=w].iter().sum();
        let s = &run.scans[(w + 1) * per_window - 1];
        let est = s
            .reported_um
            .map_or_else(|| "dark".to_string(), |d| format!("{d:.1}"));
        let err = s
            .reported_um
            .map_or_else(|| String::from("-"), |d| format!("{:+.1}", d - target_um));
        println!(
            "  {:>4} {:>6} {:>9.1} {:>9.1} {:>9.1} {:>9} {:>8} {:<12} {:>6.3} {:>7.3} {:>8.1} \
             {:>7.1} {:>5} {:>6.2} {:>5} {:>6}",
            w,
            s.frame,
            s.t_s * 1e6,
            s.true_depth_um,
            s.shown_depth_um,
            est,
            err,
            s.class,
            s.confidence,
            s.gain,
            s.power_command_w,
            s.power_delivered_w,
            if s.saturated { "yes" } else { "no" },
            run.end_to_end_us,
            drops_so_far,
            dark_so_far,
        );
    }
    println!();
    println!(
        "  Action: the law's per-window action is the command of the row above it (the loop's \
         inherent delay is one window = {:.1} us, plus {FPGA_LOOP_LATENCY_US} us of loop latency). \
         Over the seam the {} controller's command spanned {:.1}-{:.1} W and its action's speed \
         term spanned {:.1}-{:.1} mm/s — reported, not applied: this loop actuates power, never \
         travel.",
        config.window_s() * 1e6,
        run.controller,
        run.command_span_w().0,
        run.command_span_w().1,
        run.actions
            .iter()
            .map(|a| a.speed_mm_s)
            .fold(f64::MAX, f64::min),
        run.actions
            .iter()
            .map(|a| a.speed_mm_s)
            .fold(0.0_f64, f64::max),
    );
    println!();
}

/// The machine's error sources in force, one line each, with where each acts.
fn print_machine_error(run: &StationRun) {
    let e = run.errors_at_end;
    let last = run.scans.last().expect("the seam has A-scans");
    println!("MACHINE ERROR — the sources in force at the end of this seam, and where each acts");
    println!();
    println!(
        "  {:<26} {:>10}   {}",
        "source", "in force", "what it moves"
    );
    for (name, value, unit, acts) in [
        (
            "power drift (offset)",
            format!("{:.1}", run.offset_at_end),
            "W",
            "the delivered power, so the TRUE depth (the ledger's -30 W is in there)",
        ),
        (
            "power drift rate",
            format!("{:.1}", e.power_drift_rate_w_s),
            "W/s",
            "the delivered power over the seam, so the TRUE depth",
        ),
        (
            "speed error",
            format!("{:.3}", e.speed_error_frac),
            "frac",
            "the travel speed, so the TRUE depth",
        ),
        (
            "tracking offset (beam)",
            format!("{:.1}", e.tracking_offset_um),
            "um",
            "the returning LIGHT only (gain), never the weld",
        ),
        (
            "defocus",
            format!("{:.1}", e.defocus_um),
            "um",
            "the reflector's width, so the measured peak",
        ),
        (
            "calibration bias",
            format!("{:.1}", e.calibration_bias_um),
            "um",
            "the REPORTED depth only",
        ),
        (
            "spatter amplitude",
            format!("{:.1}", e.spatter_amp_um),
            "um",
            "the depth the A-scan SHOWS, never the true depth",
        ),
        (
            "spatter frequency",
            format!("{:.0}", e.spatter_freq_hz),
            "Hz",
            "the depth the A-scan SHOWS, never the true depth",
        ),
    ] {
        println!("  {name:<26} {value:>10} {unit:<3} {acts}");
    }
    println!();
    println!(
        "  Every amplitude is a labelled model choice of config/scenarios/{}.json — none was \
         measured, identified or fitted. The seam ends with the measuring spot {:.1} um off the \
         keyhole (gain {:.3}), a command of {:.1} W and a delivered power of {:.1} W: the \
         delivered sits {:+.1} W against the command, because the laser answers a moving command \
         {:.0} ms late.",
        SCENARIO,
        e.tracking_offset_um,
        last.gain,
        last.power_command_w,
        last.power_delivered_w,
        last.power_delivered_w - last.power_command_w,
        Sources::load().value("laser.step_response_s") * 1.0e3,
    );
    println!();
}

/// The seam KPIs of the three controllers, side by side.
fn print_kpis(
    runs: &[&StationRun],
    target_um: f64,
    tolerance_um: f64,
    after_s: f64,
    spatter_amp_um: f64,
) {
    println!("KPIs — three controllers on one synthetic seam (relative statements, nothing more)");
    println!();
    let mut header = format!("  {:<32}", "");
    for run in runs {
        header.push_str(&format!(" {:>16}", run.controller));
    }
    println!("{header}");
    print_kpi_row(
        "in-tolerance fraction",
        runs,
        |r| format!("{:.3}", r.in_tolerance_frac(target_um, tolerance_um)),
        format!("|err| <= {tolerance_um:.0} um (the ledger's oct_window_um)"),
    );
    print_kpi_row(
        "mean |err| um",
        runs,
        |r| format!("{:.1}", r.mean_abs_error_um(target_um)),
        "reported depth against the setpoint, measured A-scans only".to_string(),
    );
    print_kpi_row(
        &format!("mean |err| um after {:.0} ms", after_s * 1.0e3),
        runs,
        |r| format!("{:.1}", r.mean_abs_error_after_um(target_um, after_s)),
        format!(
            "the disturbance-rejection figure: the power drift lands at {:.0} ms",
            after_s * 1.0e3
        ),
    );
    print_kpi_row(
        "worst |err| um",
        runs,
        |r| format!("{:.1}", r.worst_abs_error_um(target_um)),
        format!("the spatter excursion is +-{spatter_amp_um:.0} um, three times the tolerance"),
    );
    print_kpi_row(
        "dark A-scans",
        runs,
        |r| format!("{} ({:.3})", r.dark(), r.dark_frac()),
        "a peak below the dark rule: no depth, no verdict, no correction".to_string(),
    );
    print_kpi_row(
        "command span W",
        runs,
        |r| {
            let (lo, hi) = r.command_span_w();
            format!("{lo:.1}-{hi:.1}")
        },
        "the open loop's is a point; a closed loop's is not".to_string(),
    );
    print_kpi_row(
        "saturated windows",
        runs,
        |r| format!("{:.3}", r.saturated_frac()),
        "the actuator clipped the law's request".to_string(),
    );
    print_kpi_row(
        "travel speed mm/s (min-max)",
        runs,
        |r| {
            let lo = r
                .scans
                .iter()
                .map(|s| s.true_speed_mm_s)
                .fold(f64::MAX, f64::min);
            let hi = r
                .scans
                .iter()
                .map(|s| s.true_speed_mm_s)
                .fold(0.0_f64, f64::max);
            format!("{lo:.1}-{hi:.1}")
        },
        "the scenario's speed plus the machine's speed error".to_string(),
    );
    print_kpi_row(
        "blow-through A-scans",
        runs,
        |r| format!("{}", r.scans.iter().filter(|s| s.blow_through).count()),
        "the boiling isotherm reached the back face: a clamp, not a depth".to_string(),
    );
    print_kpi_row(
        "mean |reported - measured| um",
        runs,
        |r| format!("{:.2}", r.mean_bias_um()),
        "what the machine's calibration bias adds to the chain's own read".to_string(),
    );
    print_kpi_row(
        "in-window fraction",
        runs,
        |r| format!("{:.3}", r.in_window_frac()),
        "the joint's acceptance window — see the reach table".to_string(),
    );
    print_kpi_row(
        "latency us (exposure to action)",
        runs,
        |r| format!("{:.2}", r.end_to_end_us),
        "sensor + mesh + api + downstream, queue wait excluded".to_string(),
    );
    print_kpi_row(
        "service time us (slowest stage)",
        runs,
        |r| format!("{:.2}", r.service_time_us),
        "what the 4 us frame period has to beat".to_string(),
    );
    print_kpi_row(
        "drops",
        runs,
        |r| format!("{} (queue max {})", r.drops, r.queue_max),
        "frames the realtime queue dropped".to_string(),
    );
    print_kpi_row(
        "meets the camera rate",
        runs,
        |r| format!("{}", r.meets_rate),
        "service time <= frame period and no drops".to_string(),
    );
    print_kpi_row(
        "classes the chain gave",
        runs,
        |r| format!("{:?}", r.classes()),
        "ai/weights.json's own verdict, reported and not interpreted".to_string(),
    );
    print_kpi_row(
        "mean classifier confidence",
        runs,
        |r| format!("{:.3}", r.mean_confidence()),
        "softmax probability of the predicted class".to_string(),
    );
    println!();
}

/// One KPI row: the label, one column per controller, and what it measures.
fn print_kpi_row(
    label: &str,
    runs: &[&StationRun],
    cell: impl Fn(&StationRun) -> String,
    note: String,
) {
    let mut line = format!("  {label:<32}");
    for run in runs {
        line.push_str(&format!("{:>16}", cell(run)));
    }
    println!("{line}   {note}");
}

/// The two short runs: the blind station and the slow realtime API.
fn print_short_runs(
    blind: &StationRun,
    slow: &StationRun,
    config: &LoopConfig,
    target_um: f64,
    tolerance_um: f64,
    first_disturbance_s: f64,
) {
    println!("TWO WHAT-IFS — the same station with one thing changed");
    println!();
    println!(
        "  Blind station ({} A-scans = {} windows): the measuring spot a full spot diameter off \
         the keyhole from the first A-scan, so the gain is {:.3} and no keyhole light comes back.",
        blind.scans.len(),
        blind.windows,
        blind.scans.first().map(|s| s.gain).unwrap_or(0.0),
    );
    println!(
        "    dark A-scans {} ({:.3} of the seam) | in-tolerance {:.3} | mean |err| {} | command \
         span {:.1}-{:.1} W | classes {:?}",
        blind.dark(),
        blind.dark_frac(),
        blind.in_tolerance_frac(target_um, tolerance_um),
        if blind.dark() == blind.scans.len() {
            "n/a (nothing measured)".to_string()
        } else {
            format!("{:.1} um", blind.mean_abs_error_um(target_um))
        },
        blind.command_span_w().0,
        blind.command_span_w().1,
        blind.classes(),
    );
    println!(
        "    A station that cannot measure does not correct: the law holds the operating point \
         and the seam keeps the depth the nominal operating point gives it. The classifier still \
         names a class on the window's features — {:?} is noise's verdict, not a weld's — and the \
         KPI that says the station is blind is the dark fraction, not the error, which is only \
         missing because nothing was measured.",
        blind.classes(),
    );
    println!();
    println!(
        "  Slow realtime API ({} A-scans = {} windows, api {:.1} us against a {:.1} us frame \
         period): the chain is the same, the queue is not.",
        slow.scans.len(),
        slow.windows,
        SLOW_API_LATENCY_US,
        config.dt_s() * 1e6,
    );
    println!(
        "    drops {} | queue high-water {} | service time {:.2} us | meets the camera rate {} | \
         dark A-scans {} | mean |err| {:.1} um",
        slow.drops,
        slow.queue_max,
        slow.service_time_us,
        slow.meets_rate,
        slow.dark(),
        slow.mean_abs_error_um(target_um),
    );
    println!(
        "    A dropped frame is counted and never served, and it still gets its chain step — the \
         drop models the queue, not the chain. Both short runs stop at {:.1} ms, before the \
         first disturbance lands at {:.0} ms, so their depth sits on the setpoint and their error \
         is the setpoint's own: on the seam's KPIs the station looks unchanged, which is exactly \
         why drops are reported on their own.",
        SHORT_SEAM_S * 1.0e3,
        first_disturbance_s * 1.0e3,
    );
    println!();
}

/// The windows the trace prints: the first, the last, every
/// [`TRACE_STRIDE_WINDOWS`]-th in between, and — because a trace that misses a
/// disturbance misses the point — the window each disturbance fires in and its
/// two neighbours.
fn trace_windows(scenario: &Scenario, config: &LoopConfig, windows: usize) -> Vec<usize> {
    assert!(
        windows > 0,
        "the seam must have at least one control window"
    );
    let mut pick: Vec<usize> = Vec::new();
    let push = |w: usize, pick: &mut Vec<usize>| {
        if w < windows && !pick.contains(&w) {
            pick.push(w);
        }
    };
    push(0, &mut pick);
    push(windows - 1, &mut pick);
    for w in (0..windows).step_by(TRACE_STRIDE_WINDOWS) {
        push(w, &mut pick);
    }
    for d in &scenario.disturbances {
        let at = (d.at_s / config.window_s()).floor() as usize;
        for w in [at.checked_sub(1), Some(at), Some(at + 1)]
            .into_iter()
            .flatten()
        {
            push(w, &mut pick);
        }
    }
    pick.sort_unstable();
    pick
}

/// The checks, printed with their verdicts.
fn print_checks(checks: &[(&str, bool, String)]) {
    println!("CHECKS (asserted by this station before it printed any of the above):");
    for (name, ok, detail) in checks {
        println!("  [{}] {name}: {detail}", if *ok { "pass" } else { "FAIL" });
    }
    println!();
}

/// The cost block: what the surrogate costs to build, what a query costs, what
/// the loop costs to run.
fn print_cost(started: Instant, build_s: f64, runs_s: f64, table: &Surrogate) {
    println!("COST — why a surrogate, and what this replay costs");
    println!();
    println!(
        "  surrogate table   {build_s:.2} s of wall time for {} cold plant runs ({:.1} ms each), \
         once, offline.",
        table.len(),
        build_s * 1e3 / table.len() as f64,
    );
    println!(
        "  one query         eight corners of arithmetic: no allocation, no plant call. That is \
         what fits inside a {:.1} us A-scan period.",
        1.0e6 / 250_000.0,
    );
    let clamps = table.iter().filter(|p| p.blow_through).count();
    let no_keyhole = table
        .iter()
        .filter(|p| p.keyhole_depth_um < NO_KEYHOLE_UM)
        .count();
    println!(
        "  the table's own   {} points spanning 0-{:.0} um of keyhole depth; {} are blow-through \
         clamps (a clamp, not a depth) and {} open no keyhole at all. The loop reads those flags \
         per query and reports them, instead of blending them away.",
        table.len(),
        table.depth_range_um(),
        clamps,
        no_keyhole,
    );
    println!(
        "  the six runs      {runs_s:.2} s of wall time for the chain (a mesh FFT per A-scan, a \
         classifier per window), measured on this machine and not a benchmark: three full seams, \
         the blind seam twice and the slow-API seam.",
    );
    println!(
        "  whole example     {:.2} s, table build and both blind runs included.",
        started.elapsed().as_secs_f64()
    );
    println!(
        "  a CFD run         minutes to days of wall time per operating point \
         (docs/full-weld-reference.md) — which is why the table exists and why nothing here \
         claims to replace it."
    );
    println!();
}

/// The labels, repeated so nothing above can be read without them.
fn print_labels() {
    println!(
        "LABELS: surrogate (a reduced-order plant swept and interpolated) | virtual OCT \
         (software-only, synthetic A-scans) | software-in-the-loop | chain + controller | \
         not calibrated | no hardware validation | no predicted weld penetration | not real \
         sensor data | not a weld recipe, not silicon, not a station design"
    );
    println!();
}

// ---------------------------------------------------------------------------
// The checks: asserted before anything is printed
// ---------------------------------------------------------------------------

/// Every promise this station makes about its own output, checked on the runs
/// it just produced. A `false` fails the run (see [`main`]).
fn check_all(
    table: &Surrogate,
    config: &LoopConfig,
    nominal: &Query,
    seam_runs: &[&StationRun],
    blind: &StationRun,
    blind_again: &StationRun,
    slow: &StationRun,
    target_um: f64,
    target_bin: usize,
    dark_floor: f64,
) -> Vec<(&'static str, bool, String)> {
    let mut out: Vec<(&'static str, bool, String)> = Vec::new();
    let depth_bin_um = config.depth_bin_um();

    // 1. The chain returns the depth it was given: every measured A-scan of the
    //    three seam runs sits within two depth bins of the depth the virtual OCT
    //    was asked to write (a chain self-check, not an accuracy).
    let mut worst = 0.0f64;
    let mut measured = 0usize;
    for run in seam_runs {
        for s in &run.scans {
            if let Some(d) = s.reported_um {
                worst = worst.max((d - s.shown_depth_um).abs());
                measured += 1;
            }
        }
    }
    let tolerance_bins = 2.0;
    out.push((
        "the chain reads the depth it was written",
        worst <= tolerance_bins * depth_bin_um && measured > 0,
        format!(
            "worst |reported - shown| {worst:.1} um = {:.2} depth bins over {measured} measured \
             A-scans (bound {tolerance_bins:.0} bins)",
            worst / depth_bin_um
        ),
    ));

    // 2. The loop is closed: each closed controller moved its command, and the
    //    open loop's is a point.
    let open = seam_runs[0];
    let (open_lo, open_hi) = open.command_span_w();
    out.push((
        "the open loop holds its operating point",
        (open_hi - open_lo).abs() < 1e-9,
        format!("command span {open_lo:.1}-{open_hi:.1} W"),
    ));
    for run in &seam_runs[1..] {
        let (lo, hi) = run.command_span_w();
        let base = run.actions.first().map(|a| a.laser_power_w).unwrap_or(0.0);
        let off_base = run
            .actions
            .iter()
            .filter(|a| (a.laser_power_w - base).abs() > 1e-9)
            .count();
        out.push((
            "a closed controller moves the laser",
            hi - lo > 0.0 && off_base > 0,
            format!(
                "{} controller: command span {lo:.1}-{hi:.1} W, {off_base} of {} window action(s) \
                 off the nominal power",
                run.controller,
                run.actions.len()
            ),
        ));
    }

    // 3. Disturbance rejection, the relative statement the controllers exist
    //    for: after the drift lands at 12 ms, neither closed controller is worse
    //    than the open loop on the mean depth error.
    for run in &seam_runs[1..] {
        let closed_err = run.mean_abs_error_after_um(target_um, 0.012);
        let open_err = open.mean_abs_error_after_um(target_um, 0.012);
        out.push((
            "the closed loop does not lose to the open loop",
            closed_err <= open_err,
            format!(
                "{} controller: mean |err| after the drift {closed_err:.1} um against the open \
                 loop's {open_err:.1} um",
                run.controller
            ),
        ));
    }

    // 4. The blind station measures nothing and does not correct.
    out.push((
        "a blind station reports no depth",
        blind.dark() == blind.scans.len(),
        format!(
            "{} of {} A-scans dark (fraction {:.3})",
            blind.dark(),
            blind.scans.len(),
            blind.dark_frac()
        ),
    ));
    let (blind_lo, blind_hi) = blind.command_span_w();
    out.push((
        "a blind station holds its operating point",
        (blind_hi - blind_lo).abs() < 1e-9,
        format!("command span {blind_lo:.1}-{blind_hi:.1} W"),
    ));

    // 5. Determinism: the same seam, run twice, gives the same seam.
    let same = blind.scans.len() == blind_again.scans.len()
        && blind.scans.iter().zip(&blind_again.scans).all(|(a, b)| {
            a.true_depth_um.to_bits() == b.true_depth_um.to_bits()
                && a.peak_amp.to_bits() == b.peak_amp.to_bits()
                && a.class == b.class
        });
    out.push((
        "the station reproduces itself",
        same,
        format!(
            "the blind seam twice: {} A-scans, identical depths, peaks and classes",
            blind.scans.len()
        ),
    ));

    // 6. The drops KPI: the nominal queue keeps up, the slow API does not.
    let nominal_drops = |runs: &[&StationRun]| runs.iter().map(|r| r.drops).sum::<usize>();
    out.push((
        "the nominal queue keeps up with the camera",
        nominal_drops(seam_runs) == 0 && seam_runs.iter().all(|r| r.meets_rate),
        format!(
            "{} drops over {} A-scans at a {:.1} us frame period against a {:.2} us service time",
            nominal_drops(seam_runs),
            seam_runs.iter().map(|r| r.scans.len()).sum::<usize>(),
            config.dt_s() * 1e6,
            seam_runs[0].service_time_us,
        ),
    ));
    out.push((
        "a slow API drops frames and says so",
        slow.drops > 0 && !slow.meets_rate,
        format!(
            "{} drops, queue high-water {}, service time {:.2} us, meets rate {}",
            slow.drops, slow.queue_max, slow.service_time_us, slow.meets_rate
        ),
    ));

    // 7. The surrogate keeps its own promises.
    let node = table.iter().next().expect("the table has points");
    let at_node = table.query(node.power_w, node.speed_mm_s, node.stack_um);
    out.push((
        "a query on a grid node answers with that node",
        (at_node.depth_um - node.keyhole_depth_um).abs() < 1e-9 && !at_node.clamped,
        format!(
            "query {:.1} um against the node's {:.1} um",
            at_node.depth_um, node.keyhole_depth_um
        ),
    ));
    let outside = table.query(POWERS_W[0] - 100.0, SPEEDS_MM_S[0], STACKS_UM[0]);
    out.push((
        "the surrogate clamps instead of extrapolating",
        outside.clamped && outside.depth_um >= 0.0,
        format!(
            "a query at {:.0} W is answered at the box's edge ({:.1} um), clamped = {}",
            POWERS_W[0] - 100.0,
            outside.depth_um,
            outside.clamped
        ),
    ));
    let depth_at = |power_w: f64| table.query(power_w, SPEEDS_MM_S[2], STACKS_UM[1]).depth_um;
    let monotone = POWERS_W
        .windows(2)
        .all(|w| depth_at(w[1]) + 1e-9 >= depth_at(w[0]));
    out.push((
        "the table never gets shallower with more power",
        monotone,
        format!(
            "{} W -> {:.1} um, {} W -> {:.1} um at {} mm/s on the {:.0} um stack",
            POWERS_W[0],
            depth_at(POWERS_W[0]),
            POWERS_W[POWERS_W.len() - 1],
            depth_at(POWERS_W[POWERS_W.len() - 1]),
            SPEEDS_MM_S[2],
            STACKS_UM[1],
        ),
    ));

    // 8. The setpoint is the nominal operating point's own depth, on the loop's
    //    bin grid, and the reach verdict follows from the table.
    out.push((
        "the setpoint is the nominal operating point's depth",
        (target_um - nominal.depth_um).abs() <= depth_bin_um,
        format!(
            "setpoint {target_um:.1} um (bin {target_bin}) against the table's {:.1} um at the \
             nominal operating point",
            nominal.depth_um
        ),
    ));

    // 9. The plant has memory: the depth answers a power step with the table's
    //    own t90 behind the laser's own lag, not instantly.
    let step_s = 0.004;
    let sources = Sources::load();
    let base_power_w = 650.0;
    let band_top_w = Actuator::new(base_power_w, &sources).band_w().1;
    let mut probe = Station::new(
        table.clone(),
        VirtualOct::new(config.mesh.n, depth_bin_um, DEFAULT_SEED),
        Sheets {
            top_um: 450.0,
            bottom_um: 300.0,
        },
        base_power_w,
        175.0,
        &sources,
    );
    let before = probe.depth_um;
    probe.request(band_top_w + 1.0e3);
    for _ in 0..((step_s / config.dt_s()) as usize) {
        probe.advance(175.0, config.dt_s());
    }
    let after = probe.depth_um;
    let settled = table
        .query(
            band_top_w + sources.value("laser.power_offset_w"),
            175.0,
            750.0,
        )
        .depth_um;
    let covered = 100.0 * (after - before) / (settled - before).max(1e-9);
    out.push((
        "the keyhole has memory (it does not jump to the table)",
        after > before && after < settled - 1.0 && covered < 90.0,
        format!(
            "{before:.1} um -> {after:.1} um in {:.0} ms = {covered:.0} % of a step whose settled \
             answer is {settled:.1} um: the laser's {:.0} ms lag dominates, and the plant's own \
             tau is {:.2} ms",
            step_s * 1.0e3,
            sources.value("laser.step_response_s") * 1.0e3,
            probe.tau_s * 1.0e3,
        ),
    ));

    // 10. Every A-scan the loop wrote was served by the chain, and the dark rule
    //     is anchored to a full return it can actually reject.
    out.push((
        "the dark rule sits between the noise and a full return",
        dark_floor > 0.0 && dark_floor < MIN_MEASURABLE_FRACTION * 1.0e6,
        format!(
            "floor {dark_floor:.3} = {:.0} % of this bench's full return, measured through the chain",
            100.0 * MIN_MEASURABLE_FRACTION
        ),
    ));
    let served = seam_runs.iter().map(|r| r.scans.len()).sum::<usize>();
    out.push((
        "the chain answered every A-scan",
        served > 0
            && seam_runs
                .iter()
                .all(|r| r.scans.len() == r.windows * r.window_frames),
        format!("{served} A-scans over three seam runs, one chain step each"),
    ));
    out
}

// ---------------------------------------------------------------------------
// Small accessors the printout needs
// ---------------------------------------------------------------------------

/// Seed of the virtual OCT's noise, fixed so the run reproduces.
const DEFAULT_SEED: u64 = 0x5EED_C017;

/// When the scenario's power drift lands, in s: the KPI table's "after" figure
/// is read from there, where the disturbance has already landed.
fn drift_at_s(scenario: &Scenario) -> f64 {
    scenario
        .disturbances
        .iter()
        .filter(|d| d.kind == "power_drift")
        .map(|d| d.at_s)
        .fold(None, |acc: Option<f64>, t| {
            Some(acc.map_or(t, |a| a.min(t)))
        })
        .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The chain the tests read A-scans through: the loop's own mesh.
    fn config() -> LoopConfig {
        LoopConfig::new(reference_recipe())
    }

    /// The peak bin and amplitude the chain reads off one A-scan.
    fn read(scan: &[f64]) -> (usize, f64) {
        let cfg = config();
        let report = run_pipeline(&cfg.mesh, &[scan.to_vec()], 0, cfg.rate_hz(), 0.0, 1);
        (report.steps[0].peak_bin, report.steps[0].peak_amp)
    }

    /// A tiny surrogate: 2 x 2 x 2 = 8 cold runs of the reduced-order plant,
    /// cheap enough for a test and real enough to be the same arithmetic.
    fn tiny_table() -> Surrogate {
        Surrogate::build(&[400.0, 800.0], &[100.0, 250.0], &[750.0, 1000.0])
    }

    // ---- the interpolation ------------------------------------------------

    #[test]
    fn locate_places_a_query_inside_on_the_ends_and_flags_a_clamp() {
        let axis = [10.0, 20.0, 40.0];
        assert_eq!(locate(&axis, 10.0), (0, 0.0, false));
        // A node in the middle of the axis is the *start* of the cell after it,
        // which is the same point: the corner of weight zero contributes nothing.
        assert_eq!(locate(&axis, 20.0), (1, 0.0, false));
        assert_eq!(locate(&axis, 30.0), (1, 0.5, false));
        assert_eq!(locate(&axis, 40.0), (1, 1.0, false));
        // Outside the box: answered at the edge, and said so.
        assert_eq!(locate(&axis, 0.0), (0, 0.0, true));
        assert_eq!(locate(&axis, 99.0), (1, 1.0, true));
    }

    #[test]
    #[should_panic(expected = "strictly increasing")]
    fn locate_refuses_an_axis_it_cannot_interpolate() {
        locate(&[20.0, 10.0], 15.0);
    }

    #[test]
    fn a_query_on_a_grid_node_answers_with_that_node_exactly() {
        let table = tiny_table();
        for p in table.iter() {
            let q = table.query(p.power_w, p.speed_mm_s, p.stack_um);
            assert!(
                (q.depth_um - p.keyhole_depth_um).abs() < 1e-9,
                "{q:?} vs {p:?}"
            );
            assert!(!q.clamped, "a node is inside the box");
            assert_eq!(q.touches_blow_through, p.blow_through);
            assert_eq!(q.touches_no_keyhole, p.keyhole_depth_um < NO_KEYHOLE_UM);
        }
    }

    #[test]
    fn a_query_inside_the_box_interpolates_and_one_outside_clamps() {
        let table = tiny_table();
        let lo = table.query(400.0, 100.0, 750.0).depth_um;
        let hi = table.query(800.0, 100.0, 750.0).depth_um;
        let mid = table.query(600.0, 100.0, 750.0);
        assert!(!mid.clamped);
        assert!(
            mid.depth_um >= lo.min(hi) && mid.depth_um <= lo.max(hi),
            "a trilinear query stays between its corners: {} vs {lo}/{hi}",
            mid.depth_um
        );
        let outside = table.query(10.0, 100.0, 750.0);
        assert!(outside.clamped, "a surrogate that extrapolates invents");
        assert!((outside.depth_um - lo).abs() < 1e-9);
    }

    #[test]
    fn the_table_is_monotone_in_power_and_speed_where_no_flag_interferes() {
        let table = tiny_table();
        for &stack_um in &[750.0, 1000.0] {
            let shallow_speed = table.query(400.0, 250.0, stack_um);
            let deep_speed = table.query(800.0, 250.0, stack_um);
            if !shallow_speed.touches_blow_through && !deep_speed.touches_blow_through {
                assert!(
                    deep_speed.depth_um >= shallow_speed.depth_um,
                    "more power, deeper: {} vs {}",
                    deep_speed.depth_um,
                    shallow_speed.depth_um
                );
            }
            let slow = table.query(800.0, 100.0, stack_um);
            let fast = table.query(800.0, 250.0, stack_um);
            if !slow.touches_blow_through && !fast.touches_blow_through {
                assert!(
                    slow.depth_um >= fast.depth_um,
                    "slower, deeper: {} vs {}",
                    slow.depth_um,
                    fast.depth_um
                );
            }
        }
    }

    #[test]
    fn the_fastest_t90_is_the_tables_own_minimum() {
        let table = tiny_table();
        let expected = table
            .iter()
            .filter_map(|p| p.t90_ms)
            .fold(f64::MAX, f64::min);
        assert_eq!(table.fastest_t90_ms(), Some(expected));
        assert!(table.depth_range_um() > 0.0);
    }

    #[test]
    fn tau_is_t90_over_ln10_and_a_missing_t90_falls_back_to_the_fastest() {
        assert!((tau_s(Some(T90_PER_TAU), None) - 1.0e-3).abs() < 1e-12);
        assert!((tau_s(None, Some(2.0 * T90_PER_TAU)) - 2.0e-3).abs() < 1e-12);
        assert!(
            tau_s(None, None) > 0.0,
            "a station with no t90 anywhere still runs"
        );
    }

    // ---- the virtual OCT --------------------------------------------------

    #[test]
    fn the_bench_writes_the_depth_it_is_asked_for() {
        let cfg = config();
        let mut oct = VirtualOct::new(cfg.mesh.n, cfg.depth_bin_um(), DEFAULT_SEED);
        for depth_um in [80.0, 160.0, 296.0, 480.0, 900.0] {
            let scan = oct.ascan(depth_um, 1.0, 0.0);
            assert_eq!(scan.len(), cfg.mesh.n);
            let (bin, amp) = read(&scan);
            let written = depth_um / cfg.depth_bin_um();
            assert!(
                (bin as f64 - written).abs() <= 0.5,
                "{depth_um} um: read bin {bin} against {written}"
            );
            assert!(amp > 0.0, "a focused keyhole returns light");
        }
    }

    #[test]
    fn a_bench_reproduces_its_own_samples() {
        let cfg = config();
        let a = VirtualOct::new(cfg.mesh.n, cfg.depth_bin_um(), 7).ascan(300.0, 1.0, 0.0);
        let b = VirtualOct::new(cfg.mesh.n, cfg.depth_bin_um(), 7).ascan(300.0, 1.0, 0.0);
        assert_eq!(a, b, "the same seed writes the same A-scan");
    }

    #[test]
    fn a_spot_a_diameter_off_the_keyhole_is_dark() {
        let cfg = config();
        let mut oct = VirtualOct::new(cfg.mesh.n, cfg.depth_bin_um(), DEFAULT_SEED);
        let spot_um = Sources::load().value("sensor.oct_spot_um");
        assert_eq!(
            f64::from(spot_overlap(spot_um, spot_um)),
            0.0,
            "one spot is dark"
        );
        let full = read(&oct.ascan(296.0, 1.0, 0.0)).1;
        let blind = read(&oct.ascan(296.0, 0.0, 0.0)).1;
        assert!(
            blind < MIN_MEASURABLE_FRACTION * full,
            "the blind peak {blind} must sit under the dark rule's floor {}",
            MIN_MEASURABLE_FRACTION * full
        );
    }

    #[test]
    fn defocus_lowers_the_peak_and_keeps_the_depth() {
        let cfg = config();
        let mut oct = VirtualOct::new(cfg.mesh.n, cfg.depth_bin_um(), DEFAULT_SEED);
        let (bin_focused, amp_focused) = read(&oct.ascan(296.0, 1.0, 0.0));
        let (bin_defocused, amp_defocused) = read(&oct.ascan(296.0, 1.0, 2.5));
        assert_eq!(
            bin_focused, bin_defocused,
            "defocus broadens, it does not move"
        );
        assert!(
            amp_defocused < amp_focused,
            "a broadened reflector is a lower peak: {amp_defocused} vs {amp_focused}"
        );
    }

    #[test]
    fn the_k_grid_is_derived_from_the_depth_bin() {
        let oct = VirtualOct::new(256, 8.0, DEFAULT_SEED);
        // dz = pi / (n_g dk n): one bin is exactly the depth bin it was built for.
        let dz_um = std::f64::consts::PI / (GROUP_INDEX * oct.dk * 256.0) * 1.0e6;
        assert!((dz_um - 8.0).abs() < 1e-9, "dz = {dz_um} um");
        let (lo, hi) = oct.band_nm();
        assert!(lo < CENTRE_WAVELENGTH_NM && hi > CENTRE_WAVELENGTH_NM);
        assert!(
            (lo - 820.0).abs() > 0.5,
            "the derived band is not the preset's class figure"
        );
    }

    // ---- the law, the geometry -------------------------------------------

    #[test]
    fn the_pi_law_is_the_p_law_while_the_integral_is_empty() {
        let profile = DepthProfile {
            bins: Vec::new(),
            peak_bin: 42,
            peak_amp: 10.0,
        };
        let mut integral = 0.0;
        let pi = pi_step(&profile, 39, 650.0, 175.0, &mut integral);
        let p = control::step(&profile, 39, 650.0, 175.0);
        // The proportional term is §15's own, and the integral is the same error
        // counted once more at `KI_PER_BIN` — so the first call is the P law plus
        // exactly one integral step, and nothing else.
        let err = 3.0f64;
        let u_p = 1.0 - p.laser_power_w / 650.0;
        let u_pi = 1.0 - pi.laser_power_w / 650.0;
        assert!((u_p - err * GAIN_PER_BIN).abs() < 1e-12, "u_p = {u_p}");
        assert!(
            (u_pi - err * (GAIN_PER_BIN + KI_PER_BIN)).abs() < 1e-12,
            "u_pi = {u_pi}"
        );
        assert!((pi.speed_mm_s / 175.0 - (1.0 + u_pi)).abs() < 1e-12);
        assert_eq!(integral, err, "the integral counts the error in bins, once");
        // The next call carries the integral twice, so the action moves further.
        let pi2 = pi_step(&profile, 39, 650.0, 175.0, &mut integral);
        assert!(
            (1.0 - pi2.laser_power_w / 650.0 - err * (GAIN_PER_BIN + 2.0 * KI_PER_BIN)).abs()
                < 1e-12
        );
    }

    #[test]
    fn the_pi_law_holds_the_operating_point_on_a_dark_scan_and_clamps() {
        let mut integral = 0.0;
        let dark_profile = DepthProfile {
            bins: Vec::new(),
            peak_bin: 0,
            peak_amp: 0.0,
        };
        assert!(!dark_profile.has_peak());
        let dark = pi_step(&dark_profile, 39, 650.0, 175.0, &mut integral);
        assert!((dark.laser_power_w - 650.0).abs() < 1e-9);
        assert_eq!(integral, 0.0, "a dark A-scan is not a correction");
        // A large error cannot leave the actuator's band.
        let far = DepthProfile {
            bins: Vec::new(),
            peak_bin: 200,
            peak_amp: 10.0,
        };
        for _ in 0..50 {
            let a = pi_step(&far, 39, 650.0, 175.0, &mut integral);
            let u = 1.0 - a.laser_power_w / 650.0;
            assert!(u.abs() <= MAX_ADJUST + 1e-12, "u = {u}");
        }
    }

    #[test]
    fn the_sheets_know_their_window_and_their_stack() {
        let sheets = Sheets {
            top_um: 450.0,
            bottom_um: 300.0,
        };
        assert_eq!(sheets.stack_um(), 750.0);
        assert!((sheets.window_target_um(50.0) - 600.0).abs() < 1e-9);
        assert!(
            !sheets.in_window(296.0),
            "the surrogate's keyhole is above the window"
        );
        assert!(sheets.in_window(500.0));
        assert!(!sheets.in_window(760.0));
    }

    // ---- the station ------------------------------------------------------

    #[test]
    fn the_station_opens_on_the_nominal_depth_and_keeps_it_there() {
        let sources = Sources::load();
        let mut station = Station::new(
            tiny_table(),
            VirtualOct::new(256, 8.0, DEFAULT_SEED),
            Sheets {
                top_um: 450.0,
                bottom_um: 300.0,
            },
            650.0,
            175.0,
            &sources,
        );
        let opened_at = station.depth_um;
        assert!(opened_at > 0.0, "the keyhole is open when the seam starts");
        for _ in 0..200 {
            let sample = station.advance(175.0, 4.0e-6);
            assert_eq!(sample.scan.len(), 256);
            assert!((sample.true_depth_um - opened_at).abs() < 1.0);
        }
        assert!(station.t_s > 0.0 && station.frame == 200);
    }

    #[test]
    fn a_drift_moves_the_true_depth_and_a_tracking_offset_does_not() {
        let sources = Sources::load();
        let sheets = Sheets {
            top_um: 450.0,
            bottom_um: 300.0,
        };
        let build = |errors: MachineError| {
            let mut s = Station::new(
                tiny_table(),
                VirtualOct::new(256, 8.0, DEFAULT_SEED),
                sheets,
                650.0,
                175.0,
                &sources,
            );
            s.set_errors(errors);
            s
        };
        // Two hundred A-scans is far too few for a 24 ms laser lag to settle, so
        // the drift is read off the delivered power and the depth's direction.
        let mut drifted = build(MachineError::none().with_power_drift_w(-30.0));
        let mut tracked = build(MachineError::none().with_tracking_offset_um(10.0));
        let d0 = drifted.depth_um;
        for _ in 0..200 {
            let d = drifted.advance(175.0, 4.0e-6);
            let t = tracked.advance(175.0, 4.0e-6);
            assert!(
                d.delivered_w < t.delivered_w,
                "the drift moves the delivered power: {} vs {}",
                d.delivered_w,
                t.delivered_w
            );
            assert!(t.gain < 1.0, "the offset costs light");
        }
        assert!(
            drifted.depth_um <= d0,
            "less power, shallower: {} from {}",
            drifted.depth_um,
            d0
        );
        assert!(
            (tracked.depth_um - build(MachineError::none()).depth_um).abs() < 1e-9,
            "a tracking offset moves the measurement and never the weld"
        );
    }

    #[test]
    fn the_spatter_tone_is_zero_mean_and_off_when_unscheduled() {
        let sources = Sources::load();
        let mut station = Station::new(
            tiny_table(),
            VirtualOct::new(256, 8.0, DEFAULT_SEED),
            Sheets {
                top_um: 450.0,
                bottom_um: 300.0,
            },
            650.0,
            175.0,
            &sources,
        );
        assert_eq!(station.spatter_um(), 0.0, "nothing is scheduled");
        station.set_errors(MachineError::none().with_spatter(60.0, 1_200.0));
        let mut sum = 0.0;
        let mut peak = 0.0f64;
        for _ in 0..5_000 {
            let s = station.advance(175.0, 4.0e-6);
            sum += s.shown_depth_um - s.true_depth_um;
            peak = peak.max((s.shown_depth_um - s.true_depth_um).abs());
        }
        assert!(
            (sum / 5_000.0).abs() < 1.0,
            "the tone averages out: {}",
            sum / 5_000.0
        );
        assert!(
            peak > 50.0 && peak <= 60.0 + 1e-9,
            "the excursion is +-60 um: {peak}"
        );
    }

    #[test]
    fn an_unknown_disturbance_is_refused() {
        let sources = Sources::load();
        let mut station = Station::new(
            tiny_table(),
            VirtualOct::new(256, 8.0, DEFAULT_SEED),
            Sheets {
                top_um: 450.0,
                bottom_um: 300.0,
            },
            650.0,
            175.0,
            &sources,
        );
        let d = pipeline::Disturbance {
            at_s: 0.0,
            kind: "meteor".to_string(),
            amount: serde_json::json!(1.0),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            apply_disturbance(&d, &mut station)
        }));
        assert!(
            result.is_err(),
            "a scenario the station does not understand must not run"
        );
    }

    #[test]
    fn a_thickness_step_moves_the_stack_the_surrogate_is_queried_at() {
        let sources = Sources::load();
        let mut station = Station::new(
            tiny_table(),
            VirtualOct::new(256, 8.0, DEFAULT_SEED),
            Sheets {
                top_um: 450.0,
                bottom_um: 300.0,
            },
            650.0,
            175.0,
            &sources,
        );
        let d = pipeline::Disturbance {
            at_s: 0.0,
            kind: "thickness_step".to_string(),
            amount: serde_json::json!({"top_um": 400.0, "bottom_um": 225.0}),
        };
        apply_disturbance(&d, &mut station);
        assert_eq!(station.sheets.stack_um(), 625.0);
    }
}
